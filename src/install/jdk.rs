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
    unpack(root, &target, major, (&agent, url, hash, size), progress)
}

pub fn crac_home(root: &Path, major: u64) -> PathBuf {
    root.join("runtime")
        .join(format!("zulu-crac-{major}-{}", std::env::consts::ARCH))
}
pub fn crac_ready(home: &Path) -> bool {
    ["bin/java", "bin/javac", "lib/libwarp.so", "release"]
        .iter()
        .all(|p| home.join(p).is_file())
}

pub fn crac_download(root: &Path, major: u64, progress: impl Fn(String)) -> Result<()> {
    // Pinned glibc bundles from Azul's Zulu metadata API. Never replace Temurin.
    let (name, hash, size) = match (major, std::env::consts::ARCH) {
        (21, "x86_64") => (
            "zulu21.54.203-ca-crac-jdk21.0.13.1.1-linux_x64.tar.gz",
            "4c9c1f084be21b20d14d8e6a6502e86662b93b0e7b564de2a9e1e83af68b8205",
            220085087,
        ),
        (21, "aarch64") => (
            "zulu21.54.203-ca-crac-jdk21.0.13.1.1-linux_aarch64.tar.gz",
            "4d47c97f542998dc22bf69c623e0f72a7f41fd157fc1c18b9736ef59f76061cb",
            219373394,
        ),
        (25, "x86_64") => (
            "zulu25.38.203-ca-crac-jdk25.0.5.1.1-linux_x64.tar.gz",
            "0ba3798577c1de5a54853174bfb48846c0b2f1679c06a91c6ed144085e69bb44",
            238596527,
        ),
        (25, "aarch64") => (
            "zulu25.38.203-ca-crac-jdk25.0.5.1.1-linux_aarch64.tar.gz",
            "e380b2fc0f93895829c00c8a1dd0e808debf85a90ce830314224494992b31eaa",
            237707873,
        ),
        _ => anyhow::bail!("不支持此 CRaC JDK"),
    };
    let _lock = lock_target(root, &format!("crac-jdk-{major}"))?;
    let target = crac_home(root, major);
    ensure!(!target.try_exists()?, "CRaC JDK 目录已存在");
    let url = format!("https://cdn.azul.com/zulu/bin/{name}");
    unpack(
        root,
        &target,
        major,
        (&client(), &url, hash, size),
        progress,
    )
}

fn unpack(
    root: &Path,
    target: &Path,
    major: u64,
    source: (&Agent, &str, &str, u64),
    progress: impl Fn(String),
) -> Result<()> {
    let (agent, url, hash, size) = source;
    let runtimes = root.join("runtime");
    fs::create_dir_all(&runtimes)?;
    let mut archive = tempfile::tempfile_in(&runtimes)?;
    download_verified(
        agent,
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
    if target == crac_home(root, major) {
        ensure!(crac_ready(&dir), "缺少 Warp 引擎");
    }
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        &dir,
        rustix::fs::CWD,
        target,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "downloads the pinned Zulu CRaC JDK"]
    fn live_crac_jdk() -> Result<()> {
        let root = tempfile::tempdir()?;
        crac_download(root.path(), 21, |_| {})?;
        assert!(crac_ready(&crac_home(root.path(), 21)));
        Ok(())
    }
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
