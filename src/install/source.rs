//! A source is captured when a task is queued. Only the Minecraft installer
//! uses this router, never the authentication or third-party API clients.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Official,
    Bmclapi,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Official => "官方源",
            Self::Bmclapi => "BMCLAPI",
        }
    }
}

const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";

// BMCLAPI merges upstream namespaces. Match complete HTTPS origins and keep
// the canonical URL in the installed metadata so switching back always works.
fn mirror_url(url: &str) -> Option<String> {
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    if path.contains(['?', '#', '\\']) || path.split('/').any(|s| matches!(s, "." | "..")) {
        return None;
    }
    let prefix = match host {
        "piston-meta.mojang.com"
        | "launchermeta.mojang.com"
        | "piston-data.mojang.com"
        | "launcher.mojang.com" => "",
        "resources.download.minecraft.net" => "assets/",
        "libraries.minecraft.net" | "maven.fabricmc.net" | "maven.minecraftforge.net" => "maven/",
        "files.minecraftforge.net" if path == "net/minecraftforge/forge/maven-metadata.json" => {
            "maven/"
        }
        "meta.fabricmc.net" => "fabric-meta/",
        "maven.neoforged.net" => {
            let name = path.strip_prefix("releases/net/neoforged/")?;
            return Some(format!("{BMCLAPI}/maven/net/neoforged/{name}"));
        }
        _ => return None,
    };
    Some(format!("{BMCLAPI}/{prefix}{path}"))
}

pub(super) struct Downloads {
    pub(super) official: Agent,
    mirror: Option<Agent>,
    failures: AtomicUsize,
}

impl Downloads {
    pub(super) fn new(source: Source) -> Self {
        Self {
            official: client(),
            mirror: (source == Source::Bmclapi).then(|| make_client(true)),
            failures: AtomicUsize::new(0),
        }
    }

    pub(super) fn request<T>(
        &self,
        url: &str,
        read: impl FnMut(&Agent, &str) -> Result<T>,
    ) -> Result<T> {
        self.try_mirror(url, || mirror_url(url), read)
    }

    pub(super) fn neo_versions<T>(
        &self,
        url: &str,
        game: &str,
        parse: impl Fn(&Value) -> Result<T>,
    ) -> Result<T> {
        self.try_mirror(
            url,
            || Some(format!("{BMCLAPI}/neoforge/list/{game}")),
            |agent, endpoint| {
                let doc = manifest(agent, endpoint)?;
                if endpoint == url {
                    return parse(&doc);
                }
                // The mirror returns per-game records instead of a Maven version list.
                let key = if game == "1.20.1" {
                    "rawVersion"
                } else {
                    "version"
                };
                let versions: Vec<_> = doc
                    .as_array()
                    .context("NeoForge 镜像清单无效")?
                    .iter()
                    .filter(|v| v["mcversion"] == game)
                    .filter_map(|v| v[key].as_str())
                    .collect();
                parse(&json!({"versions": versions}))
            },
        )
    }

    // The operation includes parsing or checksum verification. An HTTP 200
    // from a stale or broken mirror must not publish a corrupt file.
    fn try_mirror<T>(
        &self,
        url: &str,
        mirror_url: impl FnOnce() -> Option<String>,
        mut read: impl FnMut(&Agent, &str) -> Result<T>,
    ) -> Result<T> {
        if let Some(agent) = &self.mirror
            && self.failures.load(Ordering::Relaxed) < 4
            && let Some(candidate) = mirror_url()
        {
            match read(agent, &candidate) {
                Ok(value) => {
                    self.failures.store(0, Ordering::Relaxed);
                    return Ok(value);
                }
                Err(e) => {
                    // Stop paying a timeout for every asset during an outage.
                    self.failures.fetch_add(1, Ordering::Relaxed);
                    return read(&self.official, url)
                        .with_context(|| format!("BMCLAPI 失败（{e}），官方源也未能下载"));
                }
            }
        }
        read(&self.official, url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_is_limited_to_matching_download_origins() {
        for (url, path) in [
            (VERSIONS, "mc/game/version_manifest_v2.json"),
            (
                "https://piston-data.mojang.com/v1/objects/abc/client.jar",
                "v1/objects/abc/client.jar",
            ),
            (
                "https://resources.download.minecraft.net/01/0123",
                "assets/01/0123",
            ),
            (
                "https://libraries.minecraft.net/org/example.jar",
                "maven/org/example.jar",
            ),
            (
                "https://meta.fabricmc.net/v2/versions/loader/1.21",
                "fabric-meta/v2/versions/loader/1.21",
            ),
            (
                "https://maven.fabricmc.net/net/fabricmc/a.jar",
                "maven/net/fabricmc/a.jar",
            ),
            (
                "https://maven.minecraftforge.net/net/minecraftforge/a.jar",
                "maven/net/minecraftforge/a.jar",
            ),
            (
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/a.jar",
                "maven/net/neoforged/neoforge/a.jar",
            ),
        ] {
            assert_eq!(mirror_url(url), Some(format!("{BMCLAPI}/{path}")));
        }
        for url in [
            "https://login.microsoftonline.com/token",
            "https://api.minecraftservices.com/minecraft/profile",
            "https://api.modrinth.com/v2/search",
            "https://api.adoptium.net/v3/assets",
            "https://libraries.minecraft.net.evil.invalid/a",
            "https://libraries.minecraft.net@evil.invalid/a",
            "https://libraries.minecraft.net/a?token=private",
            "https://libraries.minecraft.net/../a",
            "http://libraries.minecraft.net/a",
        ] {
            assert_eq!(mirror_url(url), None);
        }
    }

    #[test]
    fn official_default_and_mirror_failover_are_task_local() -> Result<()> {
        let normal = Downloads::new(Source::default());
        let mirror = Downloads::new(Source::Bmclapi);
        let mut calls = vec![];
        let mut attempt = |_: &Agent, endpoint: &str| {
            calls.push(endpoint.to_string());
            ensure!(endpoint == VERSIONS, "checksum mismatch");
            Ok(())
        };
        normal.request(VERSIONS, &mut attempt)?;
        for _ in 0..5 {
            mirror.request(VERSIONS, &mut attempt)?;
        }
        assert_eq!(calls[0], VERSIONS);
        assert_eq!(calls[1], mirror_url(VERSIONS).unwrap());
        assert_eq!(calls[2], VERSIONS);
        assert_eq!(calls.len(), 1 + 4 * 2 + 1);
        assert_eq!(calls.last().unwrap(), VERSIONS);
        let other = Downloads::new(Source::Bmclapi);
        let first = other.request(VERSIONS, |_, url| Ok(url.to_string()))?;
        assert_eq!(Some(first), mirror_url(VERSIONS));
        Ok(())
    }

    #[test]
    fn manifests_reject_untrusted_or_inconsistent_urls() {
        let hash = "1".repeat(40);
        for url in [
            format!("https://other.example/v1/packages/{hash}/game.json"),
            format!(
                "https://piston-meta.mojang.com/v1/packages/{}0/game.json",
                &hash[1..]
            ),
        ] {
            let entry = json!({"sha1":hash, "url":url});
            assert!(validate_package(&entry).is_err());
        }
    }

    #[test]
    #[ignore = "contacts BMCLAPI and verifies a Minecraft version descriptor"]
    fn live_bmclapi() -> Result<()> {
        let d = Downloads::new(Source::Bmclapi);
        let mirror = d.mirror.as_ref().unwrap();
        let doc = manifest(mirror, &mirror_url(VERSIONS).unwrap())?;
        let entry = version_entry(&doc, "1.21.1")?;
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("1.21.1.json");
        fetch(&d, &entry, &path)?;
        assert_eq!(
            d.failures.load(Ordering::Relaxed),
            0,
            "mirror fell back to official"
        );
        let data: Value = serde_json::from_reader(File::open(&path)?)?;
        assert_eq!(data["id"], "1.21.1");
        for loader in [1, 3, 4] {
            let versions = catalog::builds(loader, "1.21.1", Source::Bmclapi)?;
            assert!(!versions.is_empty());
            println!("{} {}", catalog::LOADERS[loader], versions[0]);
        }
        Ok(())
    }
}
