//! HotSpot AppCDS. Learn from one successful process, then build the archive
//! in a separate JVM with no game arguments, account information or main class.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    os::unix::fs::{DirBuilderExt, MetadataExt},
    process::Stdio,
};
use tempfile::TempDir;

pub(super) enum Snapshot {
    Off,
    Unavailable,
    Reuse(File),
    Learn(Box<Training>),
}

pub(super) struct Training {
    _lock: File,
    tmp: TempDir,
    cache: PathBuf,
    key: String,
    java: PathBuf,
    cp: String,
    heap: String,
}

pub(super) fn java_binary(program: &Path) -> Option<PathBuf> {
    if program.is_absolute() {
        return program.canonicalize().ok();
    }
    if program != Path::new("java") {
        return None;
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("java"))
        .find(|path| path.is_file() && path.metadata().is_ok_and(|m| m.mode() & 0o111 != 0))?
        .canonicalize()
        .ok()
}

pub(super) fn stamp(path: &Path) -> Result<String> {
    let m = path.metadata()?;
    ensure!(m.is_file(), "非普通文件");
    Ok(format!(
        "{}:{}:{}:{}:{}:{}:{}",
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec()
    ))
}

pub(super) fn fingerprint(
    launch: &Launch<'_>,
    java: &Path,
    cp: &str,
    jvm: &[String],
) -> Result<String> {
    let home = java
        .parent()
        .and_then(Path::parent)
        .context("无 Java 目录")?;
    let release = home.join("release");
    let supported = fs::read_to_string(&release)?
        .lines()
        .find_map(|line| line.strip_prefix("JAVA_VERSION=\""))
        .and_then(|s| s.split(['.', '-', '"']).next()?.parse::<u32>().ok())
        .is_some_and(|major| major >= 17);
    ensure!(supported, "需要 Java 17+");
    let mut hash = Sha256::new();
    hash.update(format!(
        "v1|{}|{:?}|{:?}|{}",
        launch.version,
        (
            launch.tuning.initial_heap,
            launch.tuning.g1,
            launch.tuning.dedup,
            launch.tuning.parallel_refs
        ),
        jvm,
        launch.memory.mib()
    ));
    hash.update(serde_json::to_vec(launch.options)?);
    let mut file = |p: &Path| -> Result<()> {
        hash.update(p.as_os_str().as_encoded_bytes());
        hash.update([0]);
        hash.update(stamp(p)?);
        Ok(())
    };
    file(java)?;
    file(&release)?;
    file(&home.join("lib/modules"))?;
    file(&home.join("lib/server/libjvm.so"))?;
    for jar in std::env::split_paths(cp) {
        file(&jar)?;
    }
    let mods = launch.dir.join("mods");
    if mods.try_exists()? {
        let mut jars = fs::read_dir(mods)?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        jars.sort_unstable();
        for jar in jars {
            if jar.extension().is_some_and(|v| v == "jar") {
                file(&jar)?;
            }
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

// HotSpot cannot share signed client classes. The client is always the
// final classpath entry, so we can archive the exact library prefix while
// retaining the full classpath and normal signature checks at runtime.
pub(super) fn archive_classpath(cp: &str) -> &str {
    if let Some((libraries, client)) = cp.rsplit_once(':')
        && let Ok(file) = File::open(client)
        && let Ok(zip) = zip::ZipArchive::new(file)
        && zip
            .file_names()
            .any(|name| name.starts_with("META-INF/") && name.ends_with(".SF"))
    {
        return libraries;
    }
    cp
}

impl Snapshot {
    pub(super) fn plan(launch: &Launch<'_>, cmd: &mut Command, cp: &str, jvm: &[String]) -> Self {
        if !launch.tuning.snapshot {
            return Self::Off;
        }
        Self::try_plan(launch, cmd, cp, jvm).unwrap_or(Self::Unavailable)
    }

    fn try_plan(launch: &Launch<'_>, cmd: &mut Command, cp: &str, jvm: &[String]) -> Result<Self> {
        ensure!(
            !jvm.iter().any(|s| s.starts_with("-Xshare:")
                || s.contains("SharedArchiveFile")
                || s.contains("ArchiveClassesAtExit")
                || s.contains("DumpLoadedClassList")
                || s.starts_with("-XX:AOT")),
            "已有类共享配置"
        );
        let java = java_binary(cmd.get_program().as_ref()).context("找不到 Java")?;
        let key = fingerprint(launch, &java, cp, jvm)?;
        let (cache, lock) = private_cache(launch, ".lemon-snapshots")?;
        let archive = cache.join("classes.jsa");
        let marker = cache.join("stamp");
        if archive
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
            && marker
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 512)
            && fs::read_to_string(marker)
                .is_ok_and(|s| stamp(&archive).is_ok_and(|v| s == format!("{key} {v}")))
        {
            cmd.arg("-Xshare:auto")
                .arg(format!("-XX:SharedArchiveFile={}", archive.display()));
            return Ok(Self::Reuse(lock));
        }
        let tmp = tempfile::tempdir_in(&cache)?;
        let list = tmp.path().join("classes.lst");
        cmd.arg(format!("-XX:DumpLoadedClassList={}", list.display()));
        Ok(Self::Learn(Box::new(Training {
            _lock: lock,
            tmp,
            cache,
            key,
            java,
            cp: cp.to_owned(),
            heap: format!("-Xmx{}M", launch.memory.mib()),
        })))
    }

    pub(super) fn message(&self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Unavailable => Some("快照不可用，常规启动"),
            Self::Reuse(_) => Some("使用 JVM 类快照启动"),
            Self::Learn(_) => Some("正在记录本次加载的 Java 类"),
        }
    }

    pub(super) fn finish(self, mut progress: impl FnMut(&str)) -> &'static str {
        match self {
            Self::Learn(t) => {
                progress("正在生成 JVM 类快照…");
                if t.publish().is_ok() {
                    "已生成 JVM 类快照"
                } else {
                    "未能生成快照，下次启动将重试"
                }
            }
            Self::Reuse(lock) => {
                drop(lock);
                "本次启动已指定 JVM 类快照"
            }
            Self::Off => "",
            Self::Unavailable => "快照不可用，已常规启动",
        }
    }
}

// Only the disposable archive builder and verifier are time-limited.
fn helper(cmd: &mut Command, seconds: u64) -> Result<bool> {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let mut child = cmd.spawn()?;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        if start.elapsed() >= Duration::from_secs(seconds) {
            let _ = child.kill();
            child.wait()?;
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Training {
    fn publish(&self) -> Result<()> {
        let list = self.tmp.path().join("classes.lst");
        ensure!(
            list.symlink_metadata()?.is_file() && (1..=64 << 20).contains(&list.metadata()?.len()),
            "无有效类清单"
        );
        let output = self.tmp.path().join("new.jsa");
        let cp = archive_classpath(&self.cp);
        let base = |path: &str| {
            let mut cmd = Command::new(&self.java);
            cmd.current_dir(self.tmp.path())
                .arg(&self.heap)
                .arg(format!("-XX:SharedArchiveFile={}", output.display()))
                .arg("-cp")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            cmd
        };
        ensure!(
            helper(
                base(cp)
                    .arg("-Xshare:dump")
                    .arg(format!("-XX:SharedClassListFile={}", list.display())),
                180
            )? && helper(base(&self.cp).args(["-Xshare:on", "-version"]), 15)?,
            "快照校验失败"
        );
        let archive = self.cache.join("classes.jsa");
        fs::rename(&output, &archive)?;
        let marker = self.tmp.path().join("stamp");
        fs::write(&marker, format!("{} {}", self.key, stamp(&archive)?))?;
        fs::rename(marker, self.cache.join("stamp"))?;
        Ok(())
    }
}

pub(super) fn private_cache(launch: &Launch<'_>, folder: &str) -> Result<(PathBuf, File)> {
    let slot = Sha256::digest(launch.dir.as_os_str().as_encoded_bytes());
    let base = launch.root.join(folder);
    let cache = base.join(format!("{slot:x}"));
    for dir in [&base, &cache] {
        if !dir.try_exists()? {
            fs::DirBuilder::new().mode(0o700).create(dir)?
        }
        let meta = dir.symlink_metadata()?;
        ensure!(
            meta.is_dir() && meta.mode() & 0o077 == 0,
            "快照目录权限不安全"
        );
    }
    let cache = cache.canonicalize()?;
    ensure!(
        cache.to_str().is_some_and(|s| !s.contains(':')),
        "快照路径不兼容"
    );
    let lock = File::open(&cache)?;
    lock.try_lock()?;
    Ok((cache, lock))
}
