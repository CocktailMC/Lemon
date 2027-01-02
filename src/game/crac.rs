//! Experimental Fabric/NeoForge C1 bootstrap. Never checkpoint a running game.
use super::*;
use crate::install::jdk;
use sha2::{Digest, Sha256};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::{
    io::Write,
    process::{Child, Stdio},
    time::{Duration, Instant},
};

const BRIDGE: &str = include_str!("LemonBridge.java");
const FABRIC: &str = "net.fabricmc.loader.impl.launch.knot.KnotClient";
const NEO: &str = "cpw.mods.bootstraplauncher.BootstrapLauncher";
const NEO_DIRECT: &str = "net.neoforged.fml.startup.Client";
/// A click during loading must win over a concurrent menu notification.
#[derive(Clone, Default)]
pub(crate) struct Warm(Arc<AtomicU8>);
impl Warm {
    pub fn ready(&self) -> bool {
        self.0.load(Ordering::Acquire) == 1
    }
    pub fn pending(&self) -> bool {
        self.0.load(Ordering::Acquire) < 2
    }
    pub fn reveal(&self) {
        self.0.store(2, Ordering::Release);
    }
    fn menu(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

pub(super) struct Running {
    child: Child,
    warm: Option<Warm>,
    ipc: tempfile::TempDir,
    _lock: File,
}
impl Running {
    pub(super) fn wait(
        mut self,
        progress: &mut impl FnMut(&str),
    ) -> Result<std::process::ExitStatus> {
        let frame = self.ipc.path().join("frame");
        let start = Instant::now();
        let mut submitted = false;
        let mut requested = false;
        while self.warm.is_some() || (!submitted && start.elapsed() < Duration::from_secs(305)) {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status);
            }
            if let Some(warm) = &self.warm {
                let ipc = self.ipc.path();
                if ipc.join("shown").is_file() {
                    warm.reveal();
                    progress("游戏窗口已交给玩家");
                    break;
                }
                if !warm.pending() && !requested {
                    requested = fs::write(ipc.join("show"), []).is_ok();
                } else if !warm.ready() && ipc.join("menu").is_file() && warm.menu() {
                    progress("主菜单已就绪 · 点击进入游戏");
                }
            }
            if !submitted && frame.is_file() {
                submitted = true;
                if self.warm.is_none() {
                    progress("CRaC · 已检测到游戏渲染线程提交画面");
                }
            }
            std::thread::sleep(Duration::from_millis(if self.warm.is_some() {
                45
            } else {
                200
            }));
        }
        Ok(self.child.wait()?)
    }
}

pub(crate) fn runtime(root: &Path, major: u64, selected: Option<&Path>) -> Option<PathBuf> {
    let explicit = selected
        .and_then(snapshot::java_binary)
        .and_then(|p| p.parent()?.parent().map(Path::to_owned));
    [
        explicit,
        std::env::var_os("LEMON_CRAC_HOME").map(PathBuf::from),
        Some(jdk::crac_home(root, major)),
    ]
    .into_iter()
    .flatten()
    .filter_map(|p| p.canonicalize().ok())
    .find(|home| {
        jdk::crac_ready(home)
            && fs::read_to_string(home.join("release")).is_ok_and(|s| {
                s.lines()
                    .any(|v| v.starts_with(&format!("JAVA_VERSION=\"{major}.")))
            })
    })
}

fn limit(child: &mut Child, start: Instant, seconds: u64) -> Result<()> {
    if start.elapsed() >= Duration::from_secs(seconds) {
        let _ = child.kill();
        let _ = child.wait();
        anyhow::bail!("CRaC 超时")
    }
    std::thread::sleep(Duration::from_millis(15));
    Ok(())
}

fn helper(cmd: &mut Command, dir: &Path, log: &File) -> Result<std::process::ExitStatus> {
    let mut child = cmd
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        limit(&mut child, start, 60)?;
    }
}

fn replace_dir(src: &Path, dst: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    let flag = if dst.try_exists()? {
        ensure!(dst.symlink_metadata()?.is_dir(), "目录冲突");
        RenameFlags::EXCHANGE
    } else {
        RenameFlags::NOREPLACE
    };
    renameat_with(CWD, src, CWD, dst, flag)?;
    Ok(())
}

fn stamp(image: &Path, key: &str) -> Result<String> {
    let mut value = key.to_owned();
    for name in ["core.img", "engine"] {
        let path = image.join(name);
        ensure!(
            path.symlink_metadata()?.is_file() && path.metadata()?.len() > 0,
            "检查点文件无效"
        );
        value.push_str(&snapshot::stamp(&path)?);
    }
    Ok(value)
}

pub(super) fn start(
    launch: &Launch<'_>,
    normal: &Command,
    progress: &mut impl FnMut(&str),
    probe: bool,
    warm: Option<Warm>,
) -> Result<Running> {
    ensure!(
        launch.options.can_restore(),
        "自定义 Java、JVM 参数、环境、包装器或优先级需要常规启动"
    );
    let data = resolve(launch.root, launch.version, 0)?;
    let major = data["javaVersion"]["majorVersion"]
        .as_u64()
        .context("缺少 Java 版本")?;
    let main = data["mainClass"].as_str().context("缺少加载器入口")?;
    let neo = data["libraries"].as_array().is_some_and(|list| {
        list.iter().any(|v| {
            v["name"].as_str().is_some_and(|s| {
                s.starts_with("net.neoforged:neoforge:")
                    || s.starts_with("net.neoforged.fancymodloader:loader:")
            })
        })
    });
    ensure!(
        matches!(major, 21 | 25) && (main == FABRIC || (matches!(main, NEO | NEO_DIRECT) && neo)),
        "C1 仅支持 Java 21 或 25 的 Fabric 和 NeoForge 实例"
    );
    let home = runtime(launch.root, major, Some(normal.get_program().as_ref()))
        .context("请在实验功能中安装 Zulu CRaC JDK")?;
    let java = home.join("bin/java");
    let args = normal
        .get_args()
        .map(|s| s.to_str().context("启动参数编码错误"))
        .collect::<Result<Vec<_>>>()?;
    let split = args
        .iter()
        .position(|s| *s == main)
        .context("缺少客户端入口")?;
    let (jvm, game) = args.split_at(split);
    let cp_at = jvm.iter().position(|s| *s == "-cp").context("缺少类路径")?;
    let cp = *jvm.get(cp_at + 1).context("类路径无效")?;
    if let crate::auth::Identity::Microsoft(session) = launch.identity {
        ensure!(
            !jvm.iter().any(|arg| arg.contains(&session.access)),
            "JVM 参数包含会话令牌"
        );
    }
    let templates = arguments(&data["arguments"]["jvm"])?;
    // Do not allow credential expansion or additional agents in the training JVM.
    ensure!(
        templates.iter().all(|v| !v.contains("${auth_")
            && !v.contains("${clientid}")
            && !v.starts_with('@')
            && !v.starts_with("-javaagent")
            && !v.starts_with("-agent")
            && !v.contains("CRaC")
            && !v.contains("SharedArchiveFile")
            && !v.starts_with("-Xbootclasspath")),
        "不兼容的 JVM 参数"
    );
    ensure!(
        cp == classpath(
            launch.root,
            data["jar"].as_str().unwrap_or(launch.version),
            &data
        )?,
        "非标准类路径"
    );
    let (cache, _lock) =
        snapshot::private_cache(launch, ".lemon-crac").context("检查点目录不可用或正在使用")?;
    let image = cache.join("image");
    let bridge = cache.join("bridge");
    let marker = image.join("stamp");
    let log = File::options()
        .append(true)
        .open(launch.dir.join("lemon.log"))?;
    let mask = launch
        .options
        .get("cpu")
        .map(affinity::resolve)
        .transpose()?;
    let mut hash = Sha256::new();
    if let Some(mask) = mask {
        hash.update(affinity::format_list(mask));
    }
    hash.update(snapshot::fingerprint(launch, &java, cp, &templates)?);
    hash.update(snapshot::stamp(&home.join("lib/libwarp.so"))?);
    hash.update(BRIDGE);
    hash.update(format!("{main}|{jvm:?}"));
    let key = format!("{:x}", hash.finalize());
    let tmp = tempfile::tempdir_in(&cache)?;
    let cached = image.symlink_metadata().is_ok_and(|m| m.is_dir())
        && marker
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 1024)
        && stamp(&image, &key)
            .is_ok_and(|expected| fs::read_to_string(&marker).is_ok_and(|s| s == expected));
    if !cached {
        progress("CRaC · Lemon Bridge 正在创建 C1 检查点…");
        let src = tmp.path().join("LemonBridge.java");
        let classes = tmp.path().join("classes");
        fs::write(&src, BRIDGE)?;
        fs::create_dir(&classes)?;
        ensure!(
            helper(
                Command::new(home.join("bin/javac"))
                    .args(["-proc:none", "-d"])
                    .arg(&classes)
                    .arg(&src),
                tmp.path(),
                &log
            )?
            .success(),
            "CRaC 引导程序编译失败"
        );
        replace_dir(&classes, &bridge)?;
        // A transient open JAR can prevent checkpointing. Only repeat the
        // credential-free builder, never a restored or running client.
        for attempt in 0..2 {
            let output = tmp.path().join(format!("image-{attempt}"));
            let mut build = Command::new(&java);
            if let Some(mask) = mask {
                affinity::bind(&mut build, mask);
            }
            build
                .args(jvm)
                .arg(format!("-Xbootclasspath/a:{}", bridge.display()))
                .arg("-XX:CRaCEngine=warp")
                .arg(format!("-XX:CRaCCheckpointTo={}", output.display()))
                .arg("lemon.crac.LemonBridge")
                .arg(main);
            let status = helper(&mut build, launch.dir, &log)?;
            if status.code() == Some(75) && attempt == 0 {
                progress("CRaC · 检查点存在未关闭文件，正在重试…");
                continue;
            }
            // Warp normally terminates the original JVM by signal.
            let signature = stamp(&output, &key).context("创建 C1 检查点失败，请查看 lemon.log")?;
            fs::write(output.join("stamp"), signature)?;
            replace_dir(&output, &image)?;
            break;
        }
    }
    let ready = tmp.path().join("ready");
    let mut restore = Command::new(java);
    if let Some(mask) = mask {
        affinity::bind(&mut restore, mask);
    }
    launch.options.environment(&mut restore)?;
    let mut child = restore
        .current_dir(launch.dir)
        .arg(format!("-XX:CRaCRestoreFrom={}", image.display()))
        .arg(format!("-Dlemon.parent={}", std::process::id()))
        .arg(format!("-Dlemon.ipc={}", tmp.path().display()))
        .stdin(Stdio::piped())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?)
        .spawn()?;
    let start = Instant::now();
    while !ready.is_file() {
        if child.try_wait()?.is_some() || limit(&mut child, start, 15).is_err() {
            let _ = fs::remove_file(marker);
            anyhow::bail!("CRaC 恢复失败")
        }
    }
    // No fallback after handing over arguments: the game could be running.
    let mut send = || -> Result<()> {
        if let Some(mask) = mask {
            affinity::verify(child.id(), mask)?;
        }
        launch.check_session()?;
        let mut pipe = child.stdin.take().context("无法传递游戏参数")?;
        if probe {
            pipe.write_all(&(-1i32).to_be_bytes())?;
            return Ok(());
        }
        pipe.write_all(&((game.len() - 1) as u32).to_be_bytes())?;
        for arg in &game[1..] {
            pipe.write_all(&(arg.len() as u32).to_be_bytes())?;
            pipe.write_all(arg.as_bytes())?;
        }
        pipe.write_all(&[u8::from(launch.tuning.crac_trace), u8::from(warm.is_some())])?;
        Ok(())
    };
    if let Err(error) = send() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    progress(if cached {
        "CRaC · 已恢复检查点"
    } else {
        "CRaC · 已生成并恢复检查点"
    });
    Ok(Running {
        warm,
        child,
        ipc: tmp,
        _lock,
    })
}

#[cfg(test)]
mod tests {
    use super::Warm;
    #[test]
    fn early_reveal_wins_over_a_late_menu_signal() {
        let control = Warm::default();
        let observer = control.clone();
        control.reveal();
        assert!(!observer.menu());
        assert!(!observer.ready());
        assert!(!observer.pending());
    }
}
