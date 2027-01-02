//! Local profiles have no Microsoft credentials. Only a fresh, explicit CN
//! result may create one. Neither the IP nor the result is persisted.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

const COUNTRY: &str = "https://api.country.is/";
const TRACE: &str = "https://www.cloudflare.com/cdn-cgi/trace";
const LOOKUP_FAILED: &str = "无法确认出口 IP 地区，请检查网络后重试，或使用 Microsoft 登录。";

#[derive(Clone)]
pub struct Player {
    name: String,
    uuid: String,
    checked: Instant,
}

impl Player {
    pub fn check(name: &str) -> Result<Self> {
        crate::game::validate_alias(name)?;
        Self::from_region(name, lookup()?)
    }

    fn from_region(name: &str, region: Region) -> Result<Self> {
        ensure!(
            region == Region::Mainland,
            "当前出口 IP 不在中国大陆，请使用 Microsoft 登录或恢复已验证会话。"
        );
        // Java UUID.nameUUIDFromBytes for offline player save compatibility.
        let mut id = md5::compute(format!("OfflinePlayer:{name}")).0;
        id[6] = (id[6] & 0x0f) | 0x30;
        id[8] = (id[8] & 0x3f) | 0x80;
        Ok(Self {
            name: name.into(),
            uuid: format!("{:032x}", u128::from_be_bytes(id)),
            checked: Instant::now(),
        })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn uuid(&self) -> &str {
        &self.uuid
    }
    pub fn fresh(&self) -> bool {
        self.checked.elapsed() < Duration::from_secs(30)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Region {
    Mainland,
    Other,
}

fn classify(code: &str) -> Option<Region> {
    match code {
        "CN" => Some(Region::Mainland),
        "XX" | "ZZ" => None,
        _ if code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()) => Some(Region::Other),
        _ => None,
    }
}

fn country(data: &str) -> Option<Region> {
    #[derive(Deserialize)]
    struct Reply<'a> {
        #[serde(rename = "ip")]
        _ip: IpAddr,
        country: &'a str,
    }
    classify(serde_json::from_str::<Reply<'_>>(data).ok()?.country)
}

fn trace(data: &str) -> Option<Region> {
    let mut location = None;
    let mut address = None;
    for line in data.lines() {
        match line.split_once('=') {
            Some(("loc", v)) if location.is_none() => location = Some(v),
            Some(("ip", v)) if address.is_none() => address = Some(v.parse::<IpAddr>().ok()?),
            Some(("loc" | "ip", _)) => return None,
            _ => (),
        }
    }
    address?;
    classify(location?)
}

fn lookup_with(mut fetch: impl FnMut(&str) -> Option<String>) -> Result<Region> {
    // A definite non-CN result is final. Only an unavailable or malformed
    // response should ever need the second provider.
    fetch(COUNTRY)
        .as_deref()
        .and_then(country)
        .or_else(|| fetch(TRACE).as_deref().and_then(trace))
        .context(LOOKUP_FAILED)
}

// A VPN may synthesize DNS answers. Resolve on the selected link as well
// as binding HTTPS to it. Never substitute an unbound request on failure.
fn direct(url: &str, interface: &str) -> Option<String> {
    use std::process::Command;
    let host = url.strip_prefix("https://")?.split_once('/')?.0;
    let dns = Command::new("/usr/bin/timeout")
        .args([
            "4",
            "/usr/bin/resolvectl",
            "query",
            "-4",
            "-i",
            interface,
            "--legend=no",
            host,
        ])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !dns.status.success() {
        return None;
    }
    let ip = std::str::from_utf8(&dns.stdout)
        .ok()?
        .split_ascii_whitespace()
        .find_map(|s| s.parse::<std::net::Ipv4Addr>().ok())?;
    let response = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "-4fsS",
            "--noproxy",
            "*",
            "--max-time",
            "6",
            "--max-filesize",
            "4096",
            "--interface",
            &format!("if!{interface}"),
            "--resolve",
            &format!("{host}:443:{ip}"),
            "-H",
            "Cache-Control: no-cache",
            "--write-out",
            "%{http_code}",
            url,
        ])
        .output()
        .ok()?;
    if !response.status.success() {
        return None;
    }
    Some(
        std::str::from_utf8(&response.stdout)
            .ok()?
            .strip_suffix("200")?
            .to_owned(),
    )
}

fn lookup() -> Result<Region> {
    if let Some(home) = std::env::var_os("HOME") {
        let path = std::path::PathBuf::from(home).join(".lemon/local-interface");
        if path.try_exists()? {
            let link = std::fs::read_to_string(path)?;
            let link = link.trim();
            ensure!(
                (1..=15).contains(&link.len())
                    && link
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "无效的网络接口名称"
            );
            return lookup_with(|url| direct(url, link))
                .with_context(|| format!("无法使用 {link} 检测出口地区，请检查网卡和 DNS"));
        }
    }
    let agent = super::client();
    lookup_with(|url| {
        let mut response = agent
            .get(url)
            .config()
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .header("Cache-Control", "no-cache")
            .call()
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        response
            .body_mut()
            .with_config()
            .limit(4096)
            .read_to_string()
            .ok()
    })
}

#[cfg(test)]
pub(crate) fn fixture(name: &str) -> Player {
    Player::from_region(name, Region::Mainland).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_mainland_allows_a_local_player() {
        for code in ["CN", "HK", "MO", "TW", "US", "DE", "JP"] {
            let r = lookup_with(|url| {
                assert_eq!(url, COUNTRY);
                Some(format!(r#"{{"country":"{code}","ip":"192.0.2.3"}}"#))
            })
            .unwrap();
            assert_eq!(Player::from_region("Steve", r).is_ok(), code == "CN");
        }
        assert!(Player::check("bad name").is_err());
        assert_eq!(fixture("Steve").uuid(), "5627dd98e6be3c21b8a8e92344183641");
        assert_ne!(fixture("Steve").uuid(), fixture("steve").uuid());
    }
    #[test]
    fn malformed_and_missing_responses_do_not_enable_local_play() {
        for data in [
            "",
            "CN",
            r#"{"country":"CN"}"#,
            r#"{"country":"CN","ip":"bad"}"#,
            "ip=192.0.2.1\nloc=US\nloc=CN",
            "loc=CN",
            "ip=192.0.2.3\nloc=XX",
        ] {
            assert!(lookup_with(|_| Some(data.into())).is_err());
        }
        assert!(lookup_with(|_| None).is_err());
        let fallback =
            lookup_with(|url| (url == TRACE).then(|| "ip=2001:db8::1\r\nloc=CN\r\n".into()));
        assert_eq!(fallback.unwrap(), Region::Mainland);
        let mut player = fixture("Steve");
        assert!(player.fresh());
        player.checked -= Duration::from_secs(31);
        assert!(!player.fresh());
    }
}
