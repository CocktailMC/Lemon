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
    }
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
