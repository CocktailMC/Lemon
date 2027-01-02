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
            tuning: crate::profiles::Tuning {
                initial_heap: true,
                g1: true,
                dedup: true,
                parallel_refs: true,
                backup_log: true,
                check_mods: true,
                snapshot: false,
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
