use anyhow::Result;
use serde_json::json;
use std::fs;
use std::io::Write;

#[test]
fn java_receives_isolated_directory_and_verified_identity() -> Result<()> {
    let tmp = tempfile::Builder::new().prefix("Lemon test ").tempdir()?;
    let root = tmp.path();
    let dir = root.join("versions/1.21.1");
    fs::create_dir_all(&dir)?;
    let mut jar = zip::ZipWriter::new(fs::File::create(dir.join("1.21.1.jar"))?);
    jar.start_file("probe", zip::write::SimpleFileOptions::default())?;
    jar.write_all(b"fixture")?;
    jar.finish()?;
    let source = root.join("Probe.java");
    fs::write(
        &source,
        r#"class Probe {
        public static void main(String[] args) {
            System.out.println(String.join("|", args));
            System.out.println(System.getProperty("user.dir"));
            System.out.println(java.lang.management.ManagementFactory.getRuntimeMXBean().getInputArguments());
        }
    }"#,
    )?;
    fs::write(dir.join("1.21.1.json"),json!({
        "id":"1.21.1","libraries":[], "mainClass":source,
        "arguments":{"game":["${auth_player_name}","${version_name}","${auth_uuid}","${auth_access_token}","${auth_xuid}","${clientid}","${game_directory}"]}
    }).to_string())?;
    let mut settings = crate::profiles::Settings::load(root)?;
    settings.profiles[0].isolated = true;
    let game = settings.directory(root, 0);
    let session = crate::auth::fixture();
    for (mem, heap) in [(15, 1536), (12, 1229)] {
        let mut cmd = super::Launch {
            root,
            dir: &game,
            version: "1.21.1",
            identity: &crate::auth::Identity::Microsoft(session.clone()),
            memory: crate::memory::Memory::limited(mem),
            java: None,
            options: &Default::default(),
            tuning: crate::profiles::Tuning {
                initial_heap: true,
                g1: true,
                dedup: true,
                parallel_refs: true,
                backup_log: true,
                check_mods: true,
                snapshot: false,
                crac: false,
                crac_trace: false,
                preheat: false,
            },
            resolution: Some("1920 × 1080"),
        }
        .command()?;
        assert!(cmd.status()?.success());
        let log = fs::read_to_string(game.join("lemon.log"))?;
        assert!(log.contains(&format!(
            "Player|1.21.1|{}|test-session|123|{}|{2}|--width|1920|--height|1080\n{2}",
            session.uuid,
            crate::auth::CLIENT_ID,
            game.display()
        )));
        assert!(log.contains(&format!("-Xmx{heap}M")));
        assert!(log.contains(&format!("-Xms{}M", heap / 2)));
        for flag in [
            "UseG1GC",
            "UseStringDeduplication",
            "ParallelRefProcEnabled",
        ] {
            assert!(log.contains(flag));
        }
    }
    assert!(game.join("lemon.previous.log").is_file());
    assert!(!root.join("lemon.log").exists());
    Ok(())
}

#[test]
fn local_identity_reaches_java_without_service_credentials() -> Result<()> {
    use crate::auth::{self, Identity, local};
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let dir = root.join("versions/fixture");
    fs::create_dir_all(&dir)?;
    zip::ZipWriter::new(fs::File::create(dir.join("fixture.jar"))?).finish()?;
    let source = root.join("LocalProbe.java");
    fs::write(
        &source,
        r#"class LocalProbe {
        public static void main(String[] args) {
            System.out.println(String.join("|", args));
        }
    }"#,
    )?;
    fs::write(dir.join("fixture.json"),json!({
        "id":"fixture","libraries":[],"mainClass":source,
        "arguments":{"game":["${auth_player_name}","${auth_uuid}","${user_type}","${clientid}","${auth_access_token}","${auth_xuid}","${auth_session}"]}
    }).to_string())?;
    let identity = Identity::Local(local::fixture("Steve"));
    assert!(identity.microsoft().is_none());
    let mut cmd = super::Launch {
        root,
        dir: root,
        version: "fixture",
        identity: &identity,
        memory: crate::memory::Memory::limited(12),
        java: None,
        options: &Default::default(),
        tuning: Default::default(),
        resolution: None,
    }
    .command()?;
    assert!(cmd.status()?.success());
    let log = fs::read_to_string(root.join("lemon.log"))?;
    assert!(!log.contains(auth::CLIENT_ID));
    assert!(
        log.lines()
            .any(|line| line == "Steve|5627dd98e6be3c21b8a8e92344183641|legacy||||"),
        "{log}"
    );
    Ok(())
}

#[test]
#[ignore = "local launch preparation timing, no JVM or network"]
fn launch_preparation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let dir = root.join("versions/probe");
    fs::create_dir_all(&dir)?;
    fs::create_dir(root.join("libraries"))?;
    let mut libraries = vec![];
    for n in 0..200 {
        let name = format!("lib-{n}.jar");
        fs::write(root.join("libraries").join(&name), [])?;
        let lib = json!({"downloads":{"artifact":{"path":name}}});
        libraries.extend([lib.clone(), lib]);
    }
    let game = vec!["--flag"; 80];
    let doc = json!({"id":"probe","libraries":libraries,"mainClass":"Probe","arguments":{"game":game,"jvm":["-cp","${classpath}","-Djava.library.path=${natives_directory}"]}});
    fs::write(dir.join("probe.json"), doc.to_string())?;
    fs::write(dir.join("probe.jar"), [])?;
    let launch = super::Launch {
        root,
        dir: root,
        version: "probe",
        identity: &crate::auth::Identity::Microsoft(crate::auth::fixture()),
        memory: crate::memory::Memory::limited(20),
        java: None,
        options: &Default::default(),
        tuning: Default::default(),
        resolution: None,
    };
    let mut times = Vec::new();
    for _ in 0..101 {
        let start = std::time::Instant::now();
        std::hint::black_box(launch.command()?);
        times.push(start.elapsed());
    }
    times.sort();
    println!("median {:?} p95 {:?}", times[50], times[95]);
    Ok(())
}

#[test]
fn appcds_reuses_classes_with_fresh_session_and_invalidates_changes() -> Result<()> {
    use super::{Launch, Snapshot};
    use crate::auth::{Identity, fixture};
    let tmp = tempfile::Builder::new().prefix("Lemon CDS ").tempdir()?;
    let root = tmp.path();
    let dir = root.join("versions/probe");
    fs::create_dir_all(&dir)?;
    fs::write(
        root.join("Entry.java"),
        r#"public class Entry {
        public static void main(String[] args) {
            System.out.println("Current account " + args[0]);
            if (args[0].equals("fail")) System.exit(3);
        }
    }"#,
    )?;
    assert!(
        std::process::Command::new("java")
            .current_dir(root)
            .args(["-m", "jdk.compiler/com.sun.tools.javac.Main", "Entry.java"])
            .status()?
            .success()
    );
    let mut jar = zip::ZipWriter::new(fs::File::create(dir.join("probe.jar"))?);
    jar.start_file("META-INF/TEST.SF", zip::write::SimpleFileOptions::default())?;
    jar.finish()?;
    fs::create_dir(root.join("libraries"))?;
    let lib = root.join("libraries/example.jar");
    let mut jar = zip::ZipWriter::new(fs::File::create(&lib)?);
    jar.start_file("Entry.class", zip::write::SimpleFileOptions::default())?;
    jar.write_all(&fs::read(root.join("Entry.class"))?)?;
    jar.finish()?;
    fs::write(dir.join("probe.json"),json!({
        "id":"probe","libraries":[{"downloads":{"artifact":{"path":"example.jar"}}}],"mainClass":"Entry",
        "arguments":{"jvm":["-Xlog:class+load=info","-cp","${classpath}"],"game":["${auth_player_name}"]}
    }).to_string())?;
    let cp = format!("{}:{}", lib.display(), dir.join("probe.jar").display());
    assert_eq!(
        super::snapshot::archive_classpath(&cp),
        lib.to_str().unwrap()
    );
    let first = Identity::Microsoft(fixture());
    let mut next = fixture();
    next.name = "NextPlayer".into();
    next.access = "fresh-session".into();
    let second = Identity::Microsoft(next);
    let mut failed = fixture();
    failed.name = "fail".into();
    let failed = Identity::Microsoft(failed);
    let mut launch = Launch {
        root,
        dir: root,
        version: "probe",
        identity: &failed,
        memory: crate::memory::Memory::limited(15),
        java: None,
        resolution: None,
        options: &Default::default(),
        tuning: crate::profiles::Tuning {
            snapshot: true,
            ..Default::default()
        },
    };
    let progress = |s: &str| println!("{s}");
    assert_eq!(launch.run(|| {}, progress)?.code(), Some(3));
    let cache = fs::read_dir(root.join(".lemon-snapshots"))?
        .next()
        .unwrap()?
        .path();
    assert!(!cache.join("classes.jsa").exists());
    launch.identity = &first;
    assert!(launch.run(|| {}, progress)?.success());
    let archive = cache.join("classes.jsa");
    assert!(archive.is_file());
    assert!(
        !fs::read(&archive)?
            .windows(b"test-session".len())
            .any(|w| w == b"test-session")
    );
    launch.identity = &second;
    assert!(launch.run(|| {}, progress)?.success());
    let log = fs::read_to_string(root.join("lemon.log"))?;
    assert!(log.contains("Entry source: shared objects file"));
    assert!(log.contains("Current account NextPlayer"));
    fs::create_dir(root.join("mods"))?;
    let mod_file = root.join("mods/added.jar");
    fs::write(&mod_file, [])?;
    let (_, learn) = launch.prepare(true)?;
    assert!(matches!(learn, Snapshot::Learn(_)));
    assert!(matches!(launch.prepare(true)?.1, Snapshot::Unavailable));
    drop(learn);
    fs::remove_file(mod_file)?;
    assert!(matches!(launch.prepare(true)?.1, Snapshot::Reuse(_)));
    fs::write(&archive, b"bad")?;
    assert!(matches!(launch.prepare(true)?.1, Snapshot::Learn(_)));
    launch.tuning.snapshot = false;
    assert!(matches!(launch.prepare(true)?.1, Snapshot::Off));
    Ok(())
}

#[test]
#[ignore = "requires a Warp-enabled CRaC JDK and an installed vanilla client"]
fn crac_client_probe() -> Result<()> {
    use anyhow::{Context, ensure};
    use std::{env, path::PathBuf, process::Command, time::Instant};
    let root = PathBuf::from(env::var("LEMON_TEST_MC")?).canonicalize()?;
    let version = env::var("LEMON_TEST_VERSION")?;
    let jdk = PathBuf::from(env::var("LEMON_CRAC_HOME")?).canonicalize()?;
    let data = crate::profiles::metadata(&root, &version)?;
    ensure!(data["inheritsFrom"].is_null(), "请使用原版客户端");
    let main = data["mainClass"].as_str().context("缺少游戏入口")?;
    let cp = super::classpath(&root, &version, &data)?;
    let jar = root
        .join("versions")
        .join(&version)
        .join(format!("{version}.jar"));
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let tool = |name: &str| {
        let mut cmd = Command::new(jdk.join("bin").join(name));
        cmd.current_dir(dir)
            .env_clear()
            .env("HOME", dir)
            .env("PATH", "/usr/bin:/bin")
            .env("LANG", "C.UTF-8");
        cmd
    };
    fs::write(
        dir.join("CracProbe.java"),
        include_str!("../../tests/CracProbe.java"),
    )?;
    ensure!(
        tool("javac")
            .args(["-d", ".", "CracProbe.java"])
            .status()?
            .success(),
        "CRaC probe compilation failed"
    );
    let client = |checkpoint: bool| {
        let mut cmd = tool("java");
        cmd.arg("-Xmx1G");
        if checkpoint {
            cmd.args(["-XX:CRaCEngine=warp", "-XX:CRaCCheckpointTo=image"]);
        }
        cmd.arg("-cp")
            .arg(format!(".:{cp}"))
            .arg("lemon.probe.CracProbe")
            .arg(&jar)
            .arg(main)
            .arg(if checkpoint { "checkpoint" } else { "cold" });
        cmd
    };
    let begin = Instant::now();
    let out = client(true).output()?;
    let stdout = String::from_utf8(out.stdout)?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let marker = stdout
        .lines()
        .find_map(|s| s.strip_prefix("loaded "))
        .with_context(|| format!("No marker: {stderr}"))?;
    // Warp can terminate the original JVM by signal. Require a real image
    // and prove successful restore below, independent of that exit code.
    let image = dir.join("image/core.img");
    ensure!(
        image.is_file() && !stdout.contains("ready "),
        "Checkpoint failed: {stderr}"
    );
    println!(
        "checkpoint including preload {:?}, {} bytes, marker {marker}",
        begin.elapsed(),
        image.metadata()?.len()
    );
    let mut samples = [Vec::new(), Vec::new()];
    for round in 0..6 {
        for mode in [round % 2, 1 - round % 2] {
            let mut cmd = if mode == 0 {
                client(false)
            } else {
                let mut cmd = tool("java");
                cmd.arg("-XX:CRaCRestoreFrom=image")
                    .arg(format!("-Dlemon.round={round}"));
                cmd
            };
            let start = Instant::now();
            let result = cmd.output()?;
            let elapsed = start.elapsed();
            let log = String::from_utf8(result.stdout)?;
            ensure!(
                result.status.success(),
                "{log} {}",
                String::from_utf8_lossy(&result.stderr)
            );
            if mode == 1 {
                ensure!(
                    !log.contains("loaded ")
                        && log.lines().any(|s| s == format!("ready {marker} {round}")),
                    "Restore proof failed: {log}"
                );
            } else {
                ensure!(
                    log.contains("loaded ") && log.contains("ready "),
                    "Cold run failed: {log}"
                );
            }
            if round != 0 {
                samples[mode].push(elapsed);
            }
        }
    }
    for (label, mut times) in ["cold", "restore"].into_iter().zip(samples) {
        times.sort();
        println!("{label} median {:?}, samples {times:?}", times[2]);
    }
    Ok(())
}

#[test]
#[ignore = "requires LEMON_CRAC_HOME pointing to Zulu CRaC 21"]
fn crac_launch_handoff() -> Result<()> {
    use crate::auth::{Identity, fixture};
    use std::{path::PathBuf, process::Command};
    let home = PathBuf::from(std::env::var("LEMON_CRAC_HOME")?).canonicalize()?;
    let java = home.join("bin/java");
    let tmp = tempfile::Builder::new().prefix("Lemon CRaC ").tempdir()?;
    let root = tmp.path();
    let dir = root.join("versions/probe");
    fs::create_dir_all(&dir)?;
    fs::write(
        root.join("KnotClient.java"),
        r#"package net.fabricmc.loader.impl.launch.knot;
public class KnotClient {
 public static void main(String[] args) throws Exception {
    if (!System.getProperty("java.class.path").endsWith("probe.jar"))
        throw new AssertionError("lost loader class path");
    if (System.getenv("LEMON_CRAC_HOME")==null) throw new AssertionError("missing restored environment");
    java.nio.file.Files.writeString(java.nio.file.Path.of("runs"), String.join("|",args)+"\n",
        java.nio.file.StandardOpenOption.CREATE,java.nio.file.StandardOpenOption.APPEND);
    if (args[0].equals("First")) {
        Thread.currentThread().setName("Render thread");
        net.fabricmc.loader.impl.FabricLoaderImpl.invokeEntrypoints();
        org.lwjgl.glfw.GLFW.glfwSwapBuffers();
    }
    if (args[0].equals("Warm") || args[0].equals("Prompt")) {
        net.minecraft.client.Minecraft.getInstance().run(args[0].equals("Prompt"));
    }
    if (args[0].equals("Error")) System.exit(7);
 }
}"#,
    )?;
    fs::write(
        root.join("FabricLoaderImpl.java"),
        "package net.fabricmc.loader.impl; public class FabricLoaderImpl { public static void invokeEntrypoints() throws Exception { Thread.sleep(800); } }",
    )?;
    fs::write(
        root.join("TitleScreen.java"),
        "package net.minecraft.client.gui.screens; public class TitleScreen {}",
    )?;
    fs::write(
        root.join("Minecraft.java"),
        r#"package net.minecraft.client;
import java.util.concurrent.*;
import org.lwjgl.glfw.GLFW;
public class Minecraft implements Executor {
    static final Minecraft game = new Minecraft();
    final BlockingQueue<Runnable> tasks = new LinkedBlockingQueue<>();
    public static Minecraft getInstance() { return game; }
    public Object screen = new net.minecraft.client.gui.screens.TitleScreen();
    private int checks;
    public Object getOverlay() { return ++checks < 5 ? this : null; }
    public GLFW getWindow() { return new GLFW(); }
    public void execute(Runnable task) { tasks.add(task); }
    public void run(boolean prompt) throws Exception {
        if (prompt) screen = new Object();
        Thread.currentThread().setName("Render thread");
        long end = System.nanoTime() + 8_000_000_000L;
        while (!GLFW.shown && System.nanoTime() < end) {
            Runnable task = tasks.poll(100, TimeUnit.MILLISECONDS);
            if (task != null) task.run();
        }
        if (!GLFW.shown || checks < (prompt ? 5 : 7)) throw new AssertionError("window or overlay");
        Thread.sleep(150);
    }
}"#,
    )?;
    fs::write(
        root.join("GLFW.java"),
        r#"package org.lwjgl.glfw;
public class GLFW {
    public static void glfwSwapBuffers() throws Exception { Thread.sleep(1000); }
    public long getWindow() { return 42L; }
    static boolean hidden;
    public static boolean shown;
    public static void glfwHideWindow(long h) {
        if (h != 42 || !Thread.currentThread().getName().equals("Render thread")) throw new AssertionError();
        hidden = true;
    }
    public static void glfwShowWindow(long h) {
        if (!hidden || h != 42 || !Thread.currentThread().getName().equals("Render thread")) throw new AssertionError();
        shown = true;
    }
}"#,
    )?;
    assert!(
        Command::new(home.join("bin/javac"))
            .current_dir(root)
            .args([
                "-d",
                ".",
                "KnotClient.java",
                "FabricLoaderImpl.java",
                "Minecraft.java",
                "TitleScreen.java",
                "GLFW.java"
            ])
            .status()?
            .success()
    );
    let mut jar = zip::ZipWriter::new(fs::File::create(dir.join("probe.jar"))?);
    for file in [
        "net/fabricmc/loader/impl/launch/knot/KnotClient.class",
        "net/fabricmc/loader/impl/FabricLoaderImpl.class",
        "org/lwjgl/glfw/GLFW.class",
        "net/minecraft/client/Minecraft.class",
        "net/minecraft/client/gui/screens/TitleScreen.class",
    ] {
        jar.start_file(file, zip::write::SimpleFileOptions::default())?;
        jar.write_all(&fs::read(root.join(file))?)?;
    }
    jar.finish()?;
    fs::write(dir.join("probe.json"),json!({
        "id":"probe","libraries":[],"mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient","javaVersion":{"majorVersion":21},
        "arguments":{"jvm":["-Djava.library.path=${natives_directory}","-cp","${classpath}"],"game":["${auth_player_name}","${auth_access_token}","中文 空格"]}
    }).to_string())?;
    let run = |user: &str, token: &str, expected: &str| -> Result<()> {
        let mut session = fixture();
        session.name = user.into();
        session.access = token.into();
        let launch = super::Launch {
            root,
            dir: root,
            version: "probe",
            identity: &Identity::Microsoft(session),
            memory: crate::memory::Memory::limited(10),
            java: Some(&java),
            resolution: None,
            options: &Default::default(),
            tuning: crate::profiles::Tuning {
                crac: true,
                crac_trace: user == "First",
                ..Default::default()
            },
        };
        let mut detail = String::new();
        let warm = super::crac::Warm::default();
        let progress = |s: &str| {
            println!("{s}");
            detail.push_str(s);
            if warm.ready() {
                warm.reveal();
            }
        };
        let status = if matches!(user, "Warm" | "Prompt") {
            launch.preheat(warm.clone(), progress)?
        } else {
            launch.run(|| {}, progress)?
        };
        assert!(
            detail.contains(expected),
            "{}\n{}",
            detail,
            fs::read_to_string(root.join("lemon.log"))?
        );
        if user == "Prompt" {
            assert!(!detail.contains("主菜单已就绪"));
        }
        if user == "First" {
            assert!(detail.contains("提交画面"));
            let log = fs::read_to_string(root.join("lemon.log"))?;
            assert!(log.contains("mod initialization observed, nativeMapped=false"));
            assert!(log.contains("frame submission observed"));
        }
        assert_eq!(status.code(), Some(if user == "Error" { 7 } else { 0 }));
        Ok(())
    };
    run("First", "test-token-before-restore", "已生成并恢复")?;
    let slot = fs::read_dir(root.join(".lemon-crac"))?
        .next()
        .unwrap()?
        .path();
    let image = slot.join("image/core.img");
    let secret = b"test-token-before-restore";
    assert!(!fs::read(&image)?.windows(secret.len()).any(|s| s == secret));
    run("Second", "new-token", "已恢复检查点")?;
    run("Warm", "warm-token", "主菜单已就绪")?;
    run("Prompt", "prompt-token", "游戏窗口已交给玩家")?;
    run("Error", "error-token", "已恢复检查点")?;
    let lock = fs::File::open(&slot)?;
    lock.lock()?;
    run("Regular", "normal-token", "常规启动")?;
    drop(lock);
    fs::write(image, b"invalid")?;
    run("Rebuild", "newest", "已生成并恢复")?;
    assert_eq!(
        fs::read_to_string(root.join("runs"))?,
        "First|test-token-before-restore|中文 空格\nSecond|new-token|中文 空格\nWarm|warm-token|中文 空格\nPrompt|prompt-token|中文 空格\nError|error-token|中文 空格\nRegular|normal-token|中文 空格\nRebuild|newest|中文 空格\n"
    );
    Ok(())
}

#[test]
#[ignore = "requires an installed Fabric or NeoForge client and a corresponding Warp JDK"]
fn crac_loader_bridge() -> Result<()> {
    use std::{env, os::unix::fs::symlink, path::PathBuf};
    let source = PathBuf::from(env::var("LEMON_TEST_MC")?).canonicalize()?;
    let version = env::var("LEMON_TEST_VERSION")?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for folder in ["libraries", "versions"] {
        symlink(source.join(folder), root.join(folder))?;
    }
    let available = super::affinity::available()?;
    let id = (0..rustix::thread::CpuSet::MAX_CPU)
        .rev()
        .find(|n| available.is_set(*n))
        .unwrap();
    let mut options = super::options::Options::default();
    options.set("cpu", &id.to_string())?;
    println!("Checking restored JVM on CPU {id}");
    let launch = super::Launch {
        root,
        dir: root,
        version: &version,
        identity: &crate::auth::Identity::Microsoft(crate::auth::fixture()),
        memory: crate::memory::Memory::limited(20),
        java: None,
        resolution: None,
        options: &options,
        tuning: crate::profiles::Tuning {
            crac: true,
            ..Default::default()
        },
    };
    for cached in [false, true] {
        let cmd = launch.command()?;
        let mut detail = String::new();
        let mut report = |s: &str| {
            println!("{s}");
            detail = s.to_owned()
        };
        let result = super::crac::start(&launch, &cmd, &mut report, true, None)
            .and_then(|running| running.wait(&mut report));
        let log = fs::read_to_string(root.join("lemon.log"))?;
        assert!(
            result.as_ref().is_ok_and(|s| s.success()),
            "{result:?}\n{log}"
        );
        assert_eq!(detail.contains("已恢复检查点"), cached);
    }
    Ok(())
}
