//! Horizon signs, registers and prepares game releases through its launcher.
//! Keep that launcher's account store separate from Lemon's Microsoft session.
use super::*;
use flate2::read::GzDecoder;
use std::{
    io::Seek,
    process::{Command, Stdio},
};

const RELEASES: &str = "https://api.github.com/repos/horizon-rust/horizon/releases?per_page=20";
const PACKAGE: &str = "horizon-launcher-linux-x86_64.tar.gz";
const BINARY: &str = "horizon-launcher";

#[derive(Default)]
pub struct Status {
    pub launcher: String,
    pub game: Option<String>,
}

pub fn location() -> Result<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .context("找不到用户数据目录")?;
    Ok(data.join("cocktail-lemon/horizon"))
}

struct Release<'a> {
    version: &'a str,
    url: &'a str,
    hash: &'a str,
    size: u64,
}

fn package(doc: &Value) -> Result<Release<'_>> {
    let release = doc
        .as_array()
        .context("无法读取 Horizon 发行列表")?
        .iter()
        .find(|r| {
            r["draft"] == false
                && r["prerelease"] == false
                && r["tag_name"]
                    .as_str()
                    .is_some_and(|tag| tag.starts_with("launcher@"))
        })
        .context("暂无 Horizon 正式启动器")?;
    let version = field(release, "tag_name")?.trim_start_matches("launcher@");
    ensure!(
        version.split('.').all(|part| part.parse::<u32>().is_ok()),
        "无效的 Horizon 版本"
    );
    let asset = release["assets"]
        .as_array()
        .context("找不到发行文件")?
        .iter()
        .find(|a| a["name"] == PACKAGE)
        .context("暂无 Linux x64 下载")?;
    let url = field(asset, "browser_download_url")?;
    ensure!(
        url.replace("%40", "@")
            == format!(
                "https://github.com/horizon-rust/horizon/releases/download/launcher@{version}/{PACKAGE}"
            ),
        "Horizon 下载地址不匹配"
    );
    let hash = field(asset, "digest")?
        .strip_prefix("sha256:")
        .context("缺少 Horizon 校验值")?;
    let size = asset["size"]
        .as_u64()
        .filter(|n| (1..=128 << 20).contains(n))
        .context("Horizon 文件大小异常")?;
    Ok(Release {
        version,
        url,
        hash,
        size,
    })
}

fn executable(dir: &Path) -> Result<(PathBuf, String)> {
    let meta: Value = serde_json::from_reader(File::open(dir.join("launcher.json"))?)?;
    let version = field(&meta, "version")?;
    ensure!(catalog::token(version), "无效的 Horizon 配置");
    let bin = dir.join(version).join(BINARY);
    ensure!(
        bin.symlink_metadata()?.is_file() && sha256(&bin)? == field(&meta, "sha256")?,
        "Horizon 启动器已改变，请重新安装"
    );
    Ok((bin, version.into()))
}

fn provision(dir: &Path, progress: &dyn Fn(String)) -> Result<PathBuf> {
    ensure!(
        cfg!(all(target_os = "linux", target_arch = "x86_64")),
        "目前仅支持 Linux x64"
    );
    progress("读取 Horizon 官方发行信息…".into());
    let agent = client();
    let doc = manifest(&agent, RELEASES)?;
    let release = package(&doc)?;
    if let Ok((bin, version)) = executable(dir)
        && version == release.version
    {
        return Ok(bin);
    }
    let mut archive = tempfile::tempfile_in(dir)?;
    download_verified(
        &agent,
        release.url,
        release.hash,
        Some(release.size),
        &mut archive,
        "Horizon 启动器",
        progress,
    )?;
    archive.rewind()?;
    let temp = tempfile::tempdir_in(dir)?;
    let bin = temp.path().join(BINARY);
    let mut tar = tar::Archive::new(GzDecoder::new(archive));
    for entry in tar.entries()? {
        let mut entry = entry?;
        if entry.path()?.as_ref() != Path::new(BINARY) {
            continue;
        }
        ensure!(
            entry.header().entry_type().is_file() && (1..=256 << 20).contains(&entry.size()),
            "Horizon 程序文件无效"
        );
        let mut out = File::create_new(&bin)?;
        ensure!(
            io::copy(&mut entry, &mut out)? == entry.size(),
            "Horizon 启动器解压失败"
        );
        out.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    let hash = sha256(&bin).context("归档中缺少 Horizon 启动器")?;
    let target = dir.join(release.version);
    fs::create_dir_all(&target)?;
    ensure!(target.symlink_metadata()?.is_dir(), "Horizon 安装目录无效");
    let dest = target.join(BINARY);
    fs::rename(&bin, &dest)?;
    let mut meta = NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut meta, &json!({"version":release.version,"sha256":hash}))?;
    meta.persist(dir.join("launcher.json"))?;
    Ok(dest)
}

fn cli(bin: &Path, args: &[&str]) -> Result<Value> {
    let output = Command::new(bin)
        .arg("--json")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("无法运行 Horizon 启动器")?;
    ensure!(
        output.status.success(),
        "Horizon 执行失败，请打开 Horizon 查看详情或检查网络后重试"
    );
    serde_json::from_slice(&output.stdout).context("Horizon 状态无效")
}

pub fn status(dir: &Path) -> Result<Status> {
    if !dir.join("launcher.json").try_exists()? {
        return Ok(Status::default());
    }
    let (bin, launcher) = executable(dir)?;
    let data = cli(&bin, &["versions", "--installed"])?;
    let installed = data["installed"]
        .as_array()
        .context("无法读取已安装的 Horizon 版本")?;
    let game = installed
        .iter()
        .find(|v| **v == data["selected"])
        .or_else(|| installed.first())
        .and_then(Value::as_str)
        .map(String::from);
    Ok(Status { launcher, game })
}

pub fn install(dir: &Path, progress: impl Fn(String)) -> Result<Status> {
    let _lock = lock_target(dir, "horizon")?;
    let bin = provision(dir, &progress)?;
    progress("Horizon 正在下载并验证游戏客户端…".into());
    // Preserve an existing Horizon user's selected version and instance.
    let mut args = vec!["install", "latest"];
    if status(dir)?.game.is_some() {
        args.push("--download-only");
    }
    let outcome = cli(&bin, &args)?;
    let tag = field(&outcome, "installed")?;
    let installed = cli(&bin, &["versions", "--installed"])?;
    ensure!(
        installed["installed"]
            .as_array()
            .is_some_and(|list| list.iter().any(|v| v == tag)),
        "Horizon 未登记该版本"
    );
    let (_, launcher) = executable(dir)?;
    Ok(Status {
        launcher,
        game: Some(tag.to_string()),
    })
}

pub fn open(dir: &Path) -> Result<()> {
    let (bin, _) = executable(dir)?;
    let mut child = Command::new(bin)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("无法打开 Horizon")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_official_launcher_tarball() -> Result<()> {
        let mut data = json!([{"draft":false,"prerelease":false,"tag_name":"nightly"},
            {"draft":false,"prerelease":false,"tag_name":"launcher@0.2.179","assets":[{
            "name":PACKAGE,"size":40000,"digest":format!("sha256:{}","a".repeat(64)),
            "browser_download_url":format!("https://github.com/horizon-rust/horizon/releases/download/launcher%400.2.179/{PACKAGE}")}]}]);
        assert_eq!(package(&data)?.version, "0.2.179");
        data[1]["assets"][0]["browser_download_url"] = json!("https://example.org/file");
        assert!(package(&data).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "runs the official Horizon installer in an isolated data directory"]
    fn live_horizon() -> Result<()> {
        let temp = tempfile::tempdir()?;
        // Child process avoids modifying other tests' environment or the player's data.
        if std::env::var_os("LEMON_HORIZON_CHILD").is_some() {
            let dir = location()?;
            let info = install(&dir, |s| println!("{s}"))?;
            println!("{}  {:?}", info.launcher, info.game);
            assert!(info.game.is_some());
            assert_eq!(status(&dir)?.game, info.game);
        } else {
            let ok = Command::new(std::env::current_exe()?)
                .args(["live_horizon", "--ignored", "--nocapture"])
                .env("LEMON_HORIZON_CHILD", "1")
                .env("HOME", temp.path())
                .env("XDG_DATA_HOME", temp.path().join("data"))
                .env("XDG_CONFIG_HOME", temp.path().join("config"))
                .env("XDG_CACHE_HOME", temp.path().join("cache"))
                .status()?;
            assert!(ok.success());
        }
        Ok(())
    }
}
