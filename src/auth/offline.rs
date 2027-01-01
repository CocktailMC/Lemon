//! Opt-in, short-lived access to a previously verified Minecraft session.
//! Only the kernel user keyring sees the payload. No OAuth refresh tokens,
//! game-directory caches, or credentials on the keyctl command line.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

const KEY: &str = "cocktail-lemon:minecraft:verified:v1";
const MISSING: &str = "无有效离线会话，请先联网登录";

fn keyctl(args: &[&str], payload: Option<&[u8]>) -> Result<std::process::Output> {
    let mut child = Command::new("/usr/bin/keyctl")
        .args(args)
        .stdin(if payload.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("离线登录需要安装 Linux keyutils")?;
    if let Some(bytes) = payload {
        let res = child
            .stdin
            .take()
            .context("无法连接系统密钥环")?
            .write_all(bytes);
        if res.is_err() {
            let _ = child.wait();
            res?;
        }
    }
    Ok(child.wait_with_output()?)
}

fn key_id(bytes: &[u8]) -> Result<String> {
    Ok(std::str::from_utf8(bytes)?
        .trim()
        .parse::<u32>()?
        .to_string())
}
fn find(key: &str) -> Result<Option<String>> {
    let out = keyctl(&["search", "@u", "user", key], None)?;
    if out.status.success() {
        Ok(Some(key_id(&out.stdout)?))
    } else {
        Ok(None)
    }
}
fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn store(key: &str, session: &Session) -> Result<()> {
    ensure!(session.valid() && !session.offline, "请先联网验证游戏授权");
    let seconds = session
        .expires
        .saturating_duration_since(Instant::now())
        .as_secs()
        .min(86400);
    ensure!(seconds > 120, "会话即将过期，请重新登录");
    let data = serde_json::to_vec(&json!({
        "uuid":session.uuid,"name":session.name,"xuid":session.xuid,"access":session.access,
        "expires":now()? + seconds
    }))?;
    let result = keyctl(&["padd", "user", key, "@u"], Some(&data))?;
    ensure!(result.status.success(), "无法保存会话，请检查系统密钥环");
    let id = key_id(&result.stdout)?;
    if !keyctl(&["timeout", &id, &seconds.to_string()], None).is_ok_and(|o| o.status.success()) {
        let _ = keyctl(&["revoke", &id], None);
        bail!("无法设置会话有效期");
    }
    Ok(())
}

fn decode(bytes: &[u8], time: u64) -> Result<Session> {
    let data: Value = serde_json::from_slice(bytes).context(MISSING)?;
    let seconds = data["expires"]
        .as_u64()
        .context(MISSING)?
        .saturating_sub(time);
    ensure!((121..=86400).contains(&seconds), MISSING);
    let uuid = field(&data, "uuid")?;
    let name = field(&data, "name")?;
    validate_identity(uuid, name)?;
    Ok(Session {
        name: name.into(),
        uuid: uuid.into(),
        access: field(&data, "access")?.into(),
        xuid: data["xuid"].as_str().context(MISSING)?.into(),
        expires: Instant::now() + Duration::from_secs(seconds),
        refresh: String::new(),
        offline: true,
    })
}

fn read(key: &str) -> Result<Session> {
    let id = find(key)?.context(MISSING)?;
    let out = keyctl(&["pipe", &id], None)?;
    ensure!(out.status.success(), MISSING);
    decode(&out.stdout, now()?)
}
fn clear(key: &str) -> Result<()> {
    if let Some(id) = find(key)? {
        ensure!(
            keyctl(&["revoke", &id], None)?.status.success(),
            "无法清除离线会话"
        );
    }
    Ok(())
}

pub fn login() -> Result<Session> {
    read(KEY)
}
pub fn remember(session: &Session) -> Result<()> {
    store(KEY, session)
}
pub fn forget() -> Result<()> {
    clear(KEY)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_sessions_are_bounded_and_cannot_be_extended() -> Result<()> {
        let mut value = json!({"uuid":fixture().uuid,"name":"Player","access":"session","xuid":"123","expires":1000});
        let session = decode(&serde_json::to_vec(&value)?, 500)?;
        assert!(session.valid() && session.offline && session.refresh.is_empty());
        assert!(store("unused", &session).is_err());
        assert!(decode(&serde_json::to_vec(&value)?, 1001).is_err());
        assert!(decode(&serde_json::to_vec(&value)?, 880).is_err());
        value["expires"] = json!(u64::MAX);
        assert!(decode(&serde_json::to_vec(&value)?, 500).is_err());
        value["expires"] = json!(1000);
        value["uuid"] = json!("invalid");
        assert!(decode(&serde_json::to_vec(&value)?, 500).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires Linux keyutils and an available kernel keyring"]
    fn keyring_roundtrip() -> Result<()> {
        let key = format!("cocktail-lemon:test:{}", nonce()?);
        let mut session = fixture();
        session.refresh = "private-refresh".into();
        store(&key, &session)?;
        let restored = read(&key)?;
        clear(&key)?;
        assert!(read(&key).is_err());
        assert_eq!(restored.uuid, session.uuid);
        assert!(restored.offline && restored.valid() && restored.refresh.is_empty());
        Ok(())
    }
}
