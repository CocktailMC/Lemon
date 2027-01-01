use anyhow::Result;
use serde_json::json;

use std::{fs, process::Command};

#[test]
fn command_line_name_cannot_replace_authentication() -> Result<()> {
    let tmp = tempfile::Builder::new().prefix("Lemon test ").tempdir()?;
    let root = tmp.path();
    let dir = root.join("versions/1.21.1");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("1.21.1.jar"), [])?;
    fs::write(
        dir.join("1.21.1.json"),
        br#"{"id":"1.21.1","libraries":[],"mainClass":"Probe","minecraftArguments":""}"#,
    )?;
    let mut state = Command::new(env!("CARGO_BIN_EXE_lemon"))
        .arg("--dir")
        .arg(root)
        .arg("--profiles")
        .output()?;
    assert!(state.status.success());
    let mut config: serde_json::Value = serde_json::from_slice(&state.stdout)?;
    config["profiles"][0]["isolated"] = json!(true);
    config["profiles"][0]["memory"] = json!(1.5);
    fs::write(root.join("lemon.json"), config.to_string())?;
    state = Command::new(env!("CARGO_BIN_EXE_lemon"))
        .env("PATH", root)
        .arg("--dir")
        .arg(root)
        .args([
            "--name",
            "Steve",
            "--instance",
            "profile-4",
            "--play",
            "1.21.1",
        ])
        .output()?;
    assert!(!state.status.success());
    assert!(String::from_utf8_lossy(&state.stderr).contains("系统浏览器"));
    assert!(
        !root
            .join("instances/profile-4/.minecraft/lemon.log")
            .exists()
    );
    Ok(())
}

#[test]
fn local_account_is_explicit_and_separate_from_verified_offline_sessions() -> Result<()> {
    for args in [
        vec!["--local"],
        vec!["--play", "1.21.1", "--local", "--offline"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_lemon"))
            .args(args)
            .output()?;
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("--local"));
    }
    Ok(())
}
