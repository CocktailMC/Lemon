//! The same version IDs are used by the picker, the install worker and Launch.
use super::*;
use crate::profiles::{installed, metadata};

#[derive(Clone, Debug)]
pub struct Game {
    pub id: String,
    pub date: String,
    pub snapshot: bool,
}

pub fn games(source: Source) -> Result<Vec<Game>> {
    Downloads::new(source).request(VERSIONS, |agent, url| {
        let doc = manifest(agent, url)?;
        version_entry(&doc, "latest")?;
        parse_games(&doc)
    })
}

fn parse_games(doc: &Value) -> Result<Vec<Game>> {
    let mut out = vec![];
    for item in doc["versions"].as_array().context("无法读取游戏列表")? {
        let snapshot = match field(item, "type")? {
            "release" => false,
            "snapshot" => true,
            _ => continue,
        };
        let id = field(item, "id")?;
        if valid_id(id) {
            out.push(Game {
                id: id.into(),
                snapshot,
                date: field(item, "releaseTime")?.chars().take(10).collect(),
            });
        }
    }
    ensure!(!out.is_empty(), "没有可安装的版本");
    Ok(out)
}

pub const LOADERS: [&str; 5] = ["原版", "Fabric", "Quilt", "Forge", "NeoForge"];

fn endpoint(loader: usize, game: &str) -> Result<String> {
    ensure!(token(game), "加载器不支持该版本");
    let api = match loader {
        1 => "https://meta.fabricmc.net/v2",
        2 => "https://meta.quiltmc.org/v3",
        _ => anyhow::bail!("未知加载器"),
    };
    Ok(format!("{api}/versions/loader/{game}"))
}
pub(super) fn token(s: &str) -> bool {
    valid_id(s)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
}
pub fn builds(loader: usize, game: &str, source: Source) -> Result<Vec<String>> {
    let downloads = Downloads::new(source);
    if let Some(kind) = forge::Kind::from_index(loader) {
        return kind.builds(&downloads, game);
    }
    downloads.request(&endpoint(loader, game)?, |agent, url| {
        parse_builds(&manifest(agent, url)?)
    })
}

fn parse_builds(response: &Value) -> Result<Vec<String>> {
    let mut list: Vec<String> = response
        .as_array()
        .context("加载器列表无效")?
        .iter()
        .filter_map(|row| {
            let entry = &row["loader"];
            let ver = entry["version"].as_str()?;
            (entry["stable"] != false && ver.split('.').all(|n| n.parse::<u32>().is_ok()))
                .then(|| ver.into())
        })
        .collect();
    list.sort_by_cached_key(|v| {
        std::cmp::Reverse(
            v.split('.')
                .filter_map(|n| n.parse::<u32>().ok())
                .collect::<Vec<_>>(),
        )
    });
    list.dedup();
    ensure!(!list.is_empty(), "该版本暂无稳定版加载器");
    Ok(list)
}

fn library(agent: &Agent, lib: &Value) -> Result<(Value, PathBuf)> {
    let base = field(lib, "url")?;
    ensure!(
        matches!(
            base,
            "https://maven.fabricmc.net/"
                | "https://maven.quiltmc.org/repository/release/"
                | "https://libraries.minecraft.net/"
                | "https://repo.maven.apache.org/maven2/"
        ),
        "加载器依赖来源未知"
    );
    let name = field(lib, "name")?;
    ensure!(name.split(':').all(token), "无效依赖名称");
    let path = crate::game::maven_path(name)?;
    let file = relative(&path)?.to_path_buf();
    let url = format!("{base}{path}");
    let sha = if let Some(hash) = lib["sha1"].as_str() {
        hash.to_owned()
    } else {
        let mut body = agent.get(format!("{url}.sha1")).call()?.into_body();
        body.with_config()
            .limit(4096)
            .read_to_string()?
            .split_whitespace()
            .next()
            .context("缺少依赖校验值")?
            .to_ascii_lowercase()
    };
    Ok((json!({"url":url,"sha1":sha}), file))
}

pub fn create(
    root: &Path,
    game: &str,
    loader: usize,
    build: &str,
    java: Option<&Path>,
    source: Source,
    progress: impl Fn(String) + Sync,
) -> Result<String> {
    let downloads = Downloads::new(source);
    let forge = forge::Kind::from_index(loader);
    let profile = if loader != 0 && forge.is_none() {
        ensure!(token(build), "请选择加载器版本");
        progress("读取加载器配置…".into());
        let data = manifest(
            &downloads.official,
            &format!("{}/{build}/profile/json", endpoint(loader, game)?),
        )?;
        ensure!(
            data["inheritsFrom"] == game
                && valid_id(field(&data, "id")?)
                && data["mainClass"].is_string(),
            "加载器版本不匹配"
        );
        Some(data)
    } else {
        None
    };
    if !installed(root)?.iter().any(|id| id == game) {
        install(root, game, source, &progress)?;
    }
    if let Some(kind) = forge {
        return kind.install(&downloads, root, game, build, java, &progress);
    }
    let Some(data) = profile else {
        return Ok(game.into());
    };
    let _lock = lock_target(root, &format!("loader-{}", field(&data, "id")?))?;
    let id = field(&data, "id")?;
    let dir = root.join("versions").join(id);
    if dir.exists() {
        ensure!(metadata(root, id)?["inheritsFrom"] == game, "已有同名版本");
        return Ok(id.into());
    }
    let libs = data["libraries"].as_array().context("无加载器依赖")?;
    for (i, lib) in libs.iter().enumerate() {
        progress(format!(
            "安装 {}    {} / {}",
            LOADERS[loader],
            i + 1,
            libs.len()
        ));
        let (info, path) = library(&downloads.official, lib)?;
        fetch(&downloads, &info, &root.join("libraries").join(path))?;
    }
    // Publish the profile only after every dependency passes verification.
    let temp = tempfile::tempdir_in(root.join("versions"))?;
    serde_json::to_writer_pretty(File::create(temp.path().join(format!("{id}.json")))?, &data)?;
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        temp.path(),
        rustix::fs::CWD,
        &dir,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    Ok(id.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "live loader repositories"]
    fn live_loaders() -> Result<()> {
        assert!(games(Source::Official)?.iter().any(|g| g.id == "1.20.1"));
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("versions/1.20.1");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("1.20.1.json"), br#"{"id":"1.20.1"}"#)?;
        File::create(dir.join("1.20.1.jar"))?;
        for loader in [1, 2] {
            let build = builds(loader, "1.20.1", Source::Official)?.remove(0);
            let id = create(
                temp.path(),
                "1.20.1",
                loader,
                &build,
                None,
                Source::Official,
                |s| println!("{s}"),
            )?;
            println!("{id}");
            assert!(installed(temp.path())?.contains(&id));
        }
        Ok(())
    }
}
