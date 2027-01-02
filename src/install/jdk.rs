//! Full Temurin JDKs, kept separate from Mojang's bundled Java runtimes.
use super::*;
use flate2::read::GzDecoder;
use std::io::Seek;

pub const MAJORS: [u64; 5] = [25, 21, 17, 16, 8];

fn home(root: &Path, major: u64) -> PathBuf {
    let dir = root.join("runtime");
    if cfg!(target_arch = "aarch64") {
        dir.join(format!("temurin-{major}-aarch64"))
    } else {
        dir.join(format!("temurin-{major}"))
    }
}
pub fn installed(root: &Path, major: u64) -> bool {
    let path = home(root, major);
    path.join("bin/java").is_file() && path.join("bin/javac").is_file()
}
pub fn matching(root: &Path, major: u64) -> Option<PathBuf> {
    installed(root, major).then(|| home(root, major).join("bin/java"))
}
pub fn version(root: &Path, major: u64) -> Option<String> {
    let release = fs::read_to_string(home(root, major).join("release")).ok()?;
    release.lines().find_map(|s| {
        s.strip_prefix("JAVA_VERSION=")
            .map(|v| v.trim_matches('"').into())
    })
}
pub fn download(root: &Path, major: u64, progress: impl Fn(String)) -> Result<()> {
    ensure!(MAJORS.contains(&major), "不支持的 JDK");
    let _lock = lock_target(root, &format!("jdk-{major}"))?;
    let target = home(root, major);
    ensure!(!target.try_exists()?, "该 JDK 目录已存在");
    let agent = client();
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        other => anyhow::bail!("暂不支持 {other} 的 JDK 下载"),
    };
    let index = manifest(
        &agent,
        &format!(
            "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type=jdk&os=linux"
        ),
    )?;
    let package = &index[0]["binary"]["package"];
    let size = package["size"]
        .as_u64()
        .filter(|s| *s > 0 && *s <= 700 << 20)
        .context("无法获取安装包大小")?;
    let hash = field(package, "checksum")?;
    let url = field(package, "link")?;
    ensure!(
        url.starts_with("https://github.com/adoptium/") && hash.len() == 64,
        "JDK 来源无效"
    );
    let runtimes = root.join("runtime");
    fs::create_dir_all(&runtimes)?;
    let mut archive = tempfile::tempfile_in(&runtimes)?;
    download_verified(
        &agent,
        url,
        hash,
        Some(size),
        &mut archive,
        &format!("JDK {major}"),
        &progress,
    )?;
    progress("正在解压并检查 Java 和 javac…".into());
    archive.rewind()?;
    let temp = tempfile::tempdir_in(&runtimes)?;
    let mut tar = tar::Archive::new(GzDecoder::new(archive));
    tar.unpack(temp.path())?;
    let mut dirs = fs::read_dir(temp.path())?;
    let dir = dirs.next().context("空的 JDK 安装包")??.path();
    ensure!(
        dirs.next().is_none() && dir.symlink_metadata()?.is_dir(),
        "JDK 目录无效"
    );
    for name in ["bin/java", "bin/javac", "release"] {
        let file = dir.join(name);
        ensure!(
            file.canonicalize()?.starts_with(dir.canonicalize()?) && file.is_file(),
            "缺少 {name}"
        );
    }
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        &dir,
        rustix::fs::CWD,
        &target,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "live JDK download"]
    fn live_jdk() -> Result<()> {
        let root = tempfile::tempdir()?;
        download(root.path(), 17, |s| println!("{s}"))?;
        assert!(installed(root.path(), 17));
        assert!(version(root.path(), 17).unwrap().starts_with("17"));
        Ok(())
    }
}
