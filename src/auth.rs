//! Microsoft personal accounts. Desktop authorization code flow with PKCE.
//! Only the system browser handles credentials. No client secret or token file.
pub mod local;
pub mod offline;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig},
};

pub const CLIENT_ID: &str = "90efa4e9-17f8-4ca9-ae33-6b19bc4b48cc";
const MICROSOFT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";
const MC: &str = "https://api.minecraftservices.com";

/// Only Microsoft sessions can be refreshed or stored in the keyring.
#[derive(Clone)]
pub enum Identity {
    Microsoft(Session),
    Local(local::Player),
}

impl Identity {
    pub fn name(&self) -> &str {
        match self {
            Self::Microsoft(s) => &s.name,
            Self::Local(p) => p.name(),
        }
    }
    pub fn microsoft(&self) -> Option<&Session> {
        match self {
            Self::Microsoft(s) => Some(s),
            Self::Local(_) => None,
        }
    }
}

#[derive(Clone)]
pub struct Session {
    pub name: String,
    pub offline: bool,
    pub uuid: String,
    pub xuid: String,
    pub access: String,
    refresh: String,
    expires: Instant,
}

fn validate_identity(uuid: &str, name: &str) -> Result<()> {
    ensure!(
        uuid.len() == 32
            && uuid.bytes().all(|b| b.is_ascii_hexdigit())
            && (1..=16).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "玩家资料格式无效"
    );
    Ok(())
}

fn nonce() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("无法创建登录会话"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn authorize_url(redirect: &str, state: &str, verifier: &str) -> String {
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("client_id", CLIENT_ID),
            ("response_type", "code"),
            ("redirect_uri", redirect),
            ("scope", SCOPE),
            ("state", state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ])
        .finish();
    format!("{MICROSOFT}/authorize?{query}")
}

// Ignore unrelated requests, including browser probes and stale callbacks.
fn parse_callback(line: &str, state: &str) -> Option<Result<String>> {
    let query = line.strip_prefix("GET /?")?.split_once(" HTTP/")?.0;
    let params: Vec<_> = form_urlencoded::parse(query.as_bytes()).collect();
    let value = |key| {
        let mut hits = params.iter().filter(|(k, _)| k == key);
        let (_, v) = hits.next()?;
        hits.next().is_none().then_some(v.as_ref())
    };
    if value("state")? != state {
        return None;
    }
    Some(
        value("code")
            .filter(|v| !v.is_empty() && value("error").is_none())
            .map(String::from)
            .context("已取消登录或 Microsoft 未授权"),
    )
}
fn receive(listener: TcpListener, state: &str, cancel: &AtomicBool) -> Result<String> {
    listener.set_nonblocking(true)?;
    let end = Instant::now() + Duration::from_secs(300);
    while Instant::now() < end {
        ensure!(!cancel.load(Ordering::Relaxed), "登录已取消");
        let (mut peer, _) = match listener.accept() {
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(70));
                continue;
            }
            other => other?,
        };
        peer.set_read_timeout(Some(Duration::from_secs(2)))?;
        peer.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut line = String::new();
        if BufReader::new((&mut peer).take(16384))
            .read_line(&mut line)
            .is_err()
        {
            continue;
        }
        let result = parse_callback(&line, state);
        let (status, msg) = if result.is_some() {
            (
                "200 OK",
                "请返回 Cocktail Lemon 查看登录结果。可以关闭此页。",
            )
        } else {
            ("400 Bad Request", "无效的登录请求。")
        };
        let _ = write!(
            peer,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{msg}",
            msg.len()
        );
        if let Some(outcome) = result {
            return outcome;
        }
    }
    bail!("登录超时，请重试")
}
fn client() -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent(concat!("CocktailMC/Lemon/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(45)))
        .build()
        .into()
}
fn check(stage: &str, response: ureq::http::Response<ureq::Body>) -> Result<Value> {
    let code = response.status().as_u16();
    let data: Value = serde_json::from_reader(response.into_body().into_reader().take(2 << 20))
        .unwrap_or(Value::Null);
    if !(200..300).contains(&code) {
        match data["XErr"].as_u64() {
            Some(2148916233) => bail!("请先在 Xbox 官网创建玩家档案"),
            Some(2148916238) => bail!("Xbox 家庭账户需要监护人授权"),
            _ => (),
        }
        match (stage, code) {
            ("Minecraft", 403) => bail!("Minecraft 拒绝了应用登录（403），请检查应用 ID 审核状态"),
            ("玩家资料", 404) => bail!("未找到 Java 版玩家资料，请先在官网创建"),
            ("Microsoft", 400 | 401) => bail!("Microsoft 授权无效或已过期，请重新登录"),
            _ => bail!("{stage} 验证失败（HTTP {code}）"),
        }
    }
    ensure!(data.is_object(), "{stage} 返回数据无效");
    Ok(data)
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .with_context(|| format!("登录响应缺少 {key}"))
}
fn post(agent: &Agent, url: &str, stage: &str, data: Value) -> Result<Value> {
    let mut req = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json");
    if stage != "Minecraft" {
        req = req.header("x-xbl-contract-version", "1")
    }
    let response = req
        .send(data.to_string())
        .with_context(|| format!("无法连接 {stage}"))?;
    check(stage, response)
}
fn owned(entitlements: &Value) -> Result<()> {
    ensure!(
        entitlements["items"]
            .as_array()
            .is_some_and(|list| list.iter().any(|item| matches!(
                item["name"].as_str(),
                Some("product_minecraft" | "game_minecraft")
            ))),
        "此账号未返回有效的 Minecraft Java 版授权"
    );
    Ok(())
}
fn exchange(agent: &Agent, oauth: Value, progress: impl Fn(&str)) -> Result<Session> {
    progress("正在验证 Xbox 玩家身份…");
    let user = post(
        agent,
        "https://user.auth.xboxlive.com/user/authenticate",
        "Xbox",
        json!({
            "Properties":{"AuthMethod":"RPS","SiteName":"user.auth.xboxlive.com","RpsTicket":format!("d={}",field(&oauth,"access_token")?)},
            "RelyingParty":"http://auth.xboxlive.com","TokenType":"JWT"
        }),
    )?;
    let xsts = post(
        agent,
        "https://xsts.auth.xboxlive.com/xsts/authorize",
        "XSTS",
        json!({
            "Properties":{"SandboxId":"RETAIL","UserTokens":[field(&user,"Token")?]},
            "RelyingParty":"rp://api.minecraftservices.com/","TokenType":"JWT"
        }),
    )?;
    let claims = &xsts["DisplayClaims"]["xui"][0];
    let hash = field(claims, "uhs")?;
    let ticket = field(&xsts, "Token")?;
    progress("正在登录 Minecraft 服务…");
    let token = post(
        agent,
        &format!("{MC}/authentication/login_with_xbox"),
        "Minecraft",
        json!({"identityToken":format!("XBL3.0 x={hash};{ticket}")}),
    )?;
    let access = field(&token, "access_token")?;
    let get = |path: &str, stage: &str| {
        check(
            stage,
            agent
                .get(format!("{MC}/{path}"))
                .header("Authorization", format!("Bearer {access}"))
                .call()
                .with_context(|| format!("无法读取{stage}"))?,
        )
    };
    progress("正在检查 Java 版授权和玩家资料…");
    owned(&get("entitlements/mcstore", "游戏授权")?)?;
    let profile = get("minecraft/profile", "玩家资料")?;
    let uuid = field(&profile, "id")?;
    let name = field(&profile, "name")?;
    validate_identity(uuid, name)?;
    Ok(Session {
        offline: false,
        name: name.into(),
        uuid: uuid.into(),
        xuid: claims["xid"].as_str().unwrap_or("").into(),
        access: access.into(),
        refresh: oauth["refresh_token"].as_str().unwrap_or_default().into(),
        expires: Instant::now()
            + Duration::from_secs(token["expires_in"].as_u64().unwrap_or(3600).min(86400)),
    })
}

pub fn login(cancel: &AtomicBool, progress: impl Fn(&str)) -> Result<Session> {
    let socket = TcpListener::bind(("127.0.0.1", 0)).context("无法开启本机登录回调")?;
    let redirect = format!("http://localhost:{}", socket.local_addr()?.port());
    let state = nonce()?;
    let verifier = nonce()?;
    let url = authorize_url(&redirect, &state, &verifier);
    progress("请在系统浏览器中选择 Microsoft 个人账户。");
    let mut browser = Command::new("xdg-open")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("无法打开系统浏览器")?;
    thread::spawn(move || {
        let _ = browser.wait();
    });
    let code = receive(socket, &state, cancel)?;
    ensure!(!cancel.load(Ordering::Relaxed), "登录已取消");
    progress("正在验证 Microsoft 授权…");
    let agent = client();
    let response = agent.post(format!("{MICROSOFT}/token")).send_form([
        ("client_id", CLIENT_ID),
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("scope", SCOPE),
        ("code_verifier", verifier.as_str()),
        ("redirect_uri", redirect.as_str()),
    ])?;
    exchange(&agent, check("Microsoft", response)?, progress)
}
impl Session {
    pub fn valid(&self) -> bool {
        self.expires > Instant::now() + Duration::from_secs(120)
    }
    pub fn renew(&self) -> Result<Session> {
        ensure!(!self.refresh.is_empty(), "请重新登录 Microsoft");
        let agent = client();
        let response = agent.post(format!("{MICROSOFT}/token")).send_form([
            ("client_id", CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", self.refresh.as_str()),
            ("scope", SCOPE),
        ])?;
        let mut updated = exchange(&agent, check("Microsoft", response)?, |_| {})?;
        ensure!(self.uuid == updated.uuid, "玩家身份已变化，请重新登录");
        if updated.refresh.is_empty() {
            updated.refresh.clone_from(&self.refresh);
        }
        Ok(updated)
    }
}

#[cfg(test)]
pub(crate) fn fixture() -> Session {
    Session {
        offline: false,
        name: "Player".into(),
        uuid: "1234567890abcdef1234567890abcdef".into(),
        xuid: "123".into(),
        access: "test-session".into(),
        refresh: String::new(),
        expires: Instant::now() + Duration::from_secs(300),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_requires_unique_matching_state() {
        assert!(parse_callback("GET /?code=A&state=wrong HTTP/1.1", "abc").is_none());
        assert!(parse_callback("GET /?state=abc&state=abc&code=A HTTP/1.1", "abc").is_none());
        assert!(
            parse_callback("GET /?error=access_denied&state=abc HTTP/1.1", "abc")
                .unwrap()
                .is_err()
        );
        assert_eq!(
            parse_callback("GET /?state=abc&code=a%2Bb HTTP/1.1", "abc")
                .unwrap()
                .unwrap(),
            "a+b"
        );
    }
    #[test]
    fn identity_requires_game_entitlement() {
        assert!(owned(&json!({"items":[]})).is_err());
        assert!(owned(&json!({"items":[{"name":"unrelated"}]})).is_err());
        assert!(owned(&json!({"items":[{"name":"game_minecraft"}]})).is_ok());
    }
    #[test]
    fn authorization_has_challenge_and_no_verifier() {
        let v = nonce().unwrap();
        let url = authorize_url("http://localhost:12345", "test", &v);
        assert!(url.contains("code_challenge_method=S256") && !url.contains(&v));
    }

    #[test]
    fn loopback_rejects_unrelated_requests_then_accepts_callback() -> Result<()> {
        use std::net::TcpStream;
        let socket = TcpListener::bind(("127.0.0.1", 0))?;
        let address = socket.local_addr()?;
        let worker = thread::spawn(move || receive(socket, "expected", &AtomicBool::new(false)));
        for (state, status) in [("wrong", "400"), ("expected", "200")] {
            let mut peer = TcpStream::connect(address)?;
            peer.set_read_timeout(Some(Duration::from_secs(3)))?;
            write!(
                peer,
                "GET /?state={state}&code=testValue HTTP/1.1\r\nHost: localhost\r\n\r\n"
            )?;
            let mut body = String::new();
            peer.read_to_string(&mut body)?;
            assert!(body.starts_with(&format!("HTTP/1.1 {status}")));
            assert!(!body.contains("testValue"));
        }
        assert_eq!(worker.join().unwrap()?, "testValue");
        Ok(())
    }

    #[test]
    fn cancelled_login_stops_listening() -> Result<()> {
        let socket = TcpListener::bind(("127.0.0.1", 0))?;
        assert!(receive(socket, "cancel", &AtomicBool::new(true)).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "live Microsoft authorization endpoint, no credentials"]
    fn live_microsoft_authorize() -> Result<()> {
        let url = authorize_url("http://localhost:39573", &nonce()?, &nonce()?);
        let response = client().get(url).call()?;
        let status = response.status();
        assert!(status.is_success() || status.is_redirection());
        if let Some(location) = response.headers().get("Location") {
            let location = location.to_str()?;
            ensure!(
                location.starts_with("https://login.live.com/")
                    || location.starts_with("https://login.microsoftonline.com/"),
                "授权未跳转至 Microsoft 登录页"
            );
        } else {
            let body = response
                .into_body()
                .with_config()
                .limit(2 << 20)
                .read_to_string()?;
            ensure!(
                !body.contains("AADSTS") && body.contains("login"),
                "Microsoft 授权入口返回错误"
            );
        }
        println!("Microsoft sign-in endpoint: {status}");
        Ok(())
    }
}
