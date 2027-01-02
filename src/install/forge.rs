//! Forge and NeoForge publish executable client installers. Run them against a
//! disposable launcher directory and publish only completed game files.
use super::*;
use crate::profiles::metadata;
use std::{
    cmp::Reverse,
    collections::BTreeMap,
    process::{Command, Stdio},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Forge,
    Neo,
}

fn numbers(s: &str) -> Option<Vec<u32>> {
    s.split('.').map(|v| v.parse().ok()).collect()
}

fn neo_prefix(game: &str) -> Option<String> {
    let parts = numbers(game)?;
    let (major, minor, patch) = match parts.as_slice() {
        [a, b] => (*a, *b, 0),
        [a, b, c] => (*a, *b, *c),
        _ => return None,
    };
    match major {
        1 if (minor, patch) >= (20, 2) => Some(format!("{minor}.{patch}.")),
        26.. => Some(format!("{major}.{minor}.{patch}.")),
        _ => None,
    }
}

impl Kind {
    pub(super) fn from_index(index: usize) -> Option<Self> {
        match index {
            3 => Some(Self::Forge),
            4 => Some(Self::Neo),
            _ => None,
        }
    }
    fn parse(self, game: &str, data: &Value) -> Result<Vec<String>> {
        let full = self == Self::Forge || game == "1.20.1";
        let prefix = if full {
            format!("{game}-")
        } else {
            neo_prefix(game).context("此游戏版本暂无 NeoForge")?
        };
        let list = if self == Self::Forge {
            &data[game]
        } else {
            &data["versions"]
        };
        let mut items = Vec::new();
        for entry in list.as_array().context("此游戏版本暂无兼容构建")? {
            let Some(version) = entry.as_str() else {
                continue;
            };
            let Some(rest) = version.strip_prefix(&prefix) else {
                continue;
            };
            let (base, suffix) = rest.split_once('-').unwrap_or((rest, ""));
            let Some(key) = numbers(base) else { continue };
            if !matches!(suffix, "" | "beta" | "alpha") || (!full && key.len() != 1) {
                continue;
            }
            // Earlier Forge packages use a different (pre-processors) installer format.
            if self == Self::Forge && key.as_slice() < [14, 23, 5, 2851].as_slice() {
                continue;
            }
            items.push((
                match suffix {
                    "" => 0,
                    "beta" => 1,
                    _ => 2,
                },
                Reverse(key),
                if full { rest } else { version },
            ));
        }
        items.sort_unstable();
        items.dedup();
        ensure!(!items.is_empty(), "此游戏版本暂无兼容构建");
        Ok(items.into_iter().map(|(_, _, s)| s.to_string()).collect())
    }

    pub(super) fn builds(self, downloads: &Downloads, game: &str) -> Result<Vec<String>> {
        ensure!(catalog::token(game), "无效游戏版本");
        let url = match self {
            Self::Forge => {
                "https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json"
            }
            Self::Neo if game == "1.20.1" => {
                "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/forge"
            }
            Self::Neo => {
                "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge"
            }
        };
        if self == Self::Neo {
            return downloads.neo_versions(url, game, |data| self.parse(game, data));
        }
        downloads.request(url, |agent, url| self.parse(game, &manifest(agent, url)?))
    }

    fn url(self, game: &str, build: &str) -> Result<String> {
        ensure!(
            catalog::token(game) && catalog::token(build),
            "请选择兼容构建"
        );
        let (repo, artifact, version) = match self {
            Self::Forge => (
                "https://maven.minecraftforge.net/net/minecraftforge",
                "forge",
                format!("{game}-{build}"),
            ),
            Self::Neo if game == "1.20.1" => (
                "https://maven.neoforged.net/releases/net/neoforged",
                "forge",
                format!("{game}-{build}"),
            ),
            Self::Neo => (
                "https://maven.neoforged.net/releases/net/neoforged",
                "neoforge",
                build.to_string(),
            ),
        };
        Ok(format!(
            "{repo}/{artifact}/{version}/{artifact}-{version}-installer.jar"
        ))
    }

    pub(super) fn install(
        self,
        downloads: &Downloads,
        root: &Path,
        game: &str,
        build: &str,
        java: Option<&Path>,
        progress: &(dyn Fn(String) + Sync),
    ) -> Result<String> {
        let url = self.url(game, build)?;
        let _lock = lock_target(root, &format!("forge-{game}-{build}-{url}"))?;
        let root = root.canonicalize()?;
        let temp = tempfile::Builder::new()
            .prefix(".lemon-loader-")
            .tempdir_in(&root)?;
        let stage = temp.path();
        let label = if self == Self::Forge {
            "Forge"
        } else {
            "NeoForge"
        };
        progress(format!("校验 {label} {build} 安装器…"));
        let jar = stage.join("installer.jar");
        let checksum = downloads
            .official
            .get(format!("{url}.sha256"))
            .call()?
            .into_body()
            .with_config()
            .limit(4096)
            .read_to_string()?;
        let hash = checksum
            .split_whitespace()
            .next()
            .context("缺少安装器校验值")?
            .to_ascii_lowercase();
        downloads.request(&url, |agent, endpoint| {
            download_verified(
                agent,
                endpoint,
                &hash,
                None,
                &mut File::create(&jar)?,
                label,
                progress,
            )
        })?;
        let spec = installer_info(&jar, "install_profile.json")?;
        let profile = installer_info(&jar, "version.json")?;
        let raw_id = field(&profile, "id")?;
        ensure!(
            spec["minecraft"] == game
                && profile["inheritsFrom"] == game
                && catalog::token(raw_id)
                && raw_id != game,
            "安装器与游戏版本不匹配"
        );
        // The first NeoForge line shipped with Forge's profile id.
        let id = if self == Self::Neo && game == "1.20.1" {
            format!("{game}-neoforge-{build}")
        } else {
            raw_id.to_string()
        };
        let dest = root.join("versions").join(&id);
        if dest.try_exists()? {
            let old = metadata(&root, &id)?;
            ensure!(
                old["inheritsFrom"] == game
                    && old["mainClass"] == profile["mainClass"]
                    && old["libraries"] == profile["libraries"],
                "已有不同的同名版本"
            );
            return Ok(id);
        }
        let base = metadata(&root, game)?;
        let runtime = crate::game::java_path(&root, &base, java);
        let runtime = if runtime.is_file() {
            runtime.canonicalize()?
        } else {
            runtime
        };
        let vanilla = Path::new("versions").join(game);
        fs::create_dir_all(stage.join(&vanilla))?;
        for ext in ["json", "jar"] {
            let path = vanilla.join(format!("{game}.{ext}"));
            fs::copy(root.join(&path), stage.join(&path))?;
        }
        fs::write(
            stage.join("launcher_profiles.json"),
            br#"{"profiles":{},"settings":{}}"#,
        )?;
        let libs = stage.join("libraries");
        prefetch(
            downloads,
            &root.join("libraries"),
            &libs,
            [&spec, &profile],
            progress,
        )?;
        progress(format!("运行 {label} 官方安装器，正在处理客户端…"));
        let log = File::create(stage.join("install.log"))?;
        let mut installer = Command::new(runtime);
        if spec["data"].get("MC_SLIM_SHA").is_some() {
            // Keep the installer's private zlib out of the launcher and game.
            // AppImages and Snaps can be mounted at a different path on every run.
            #[cfg(feature = "static-ui")]
            let zlib = {
                // This library is loaded by the separate installer JVM. Only
                // materialize it in this install's private staging directory.
                let dir = stage.join("installer");
                fs::create_dir(&dir)?;
                fs::write(
                    dir.join("libz.so.1"),
                    include_bytes!(concat!(env!("TESSEL_LIB_DIR"), "/installer/libz.so.1")),
                )?;
                dir
            };
            #[cfg(not(feature = "static-ui"))]
            let zlib = {
                let exe = std::env::current_exe()?;
                option_env!("LEMON_DEV_LIB_DIR")
                    .map(Path::new)
                    .or_else(|| exe.parent())
                    .context("无法定位安装器运行库")?
                    .join("installer")
            };
            ensure!(
                zlib.join("libz.so.1").is_file(),
                "缺少 Forge 安装器的 libz.so.1"
            );
            installer.env("LD_LIBRARY_PATH", std::env::join_paths([zlib])?);
        }
        let status = installer
            .current_dir(stage)
            .args(["-Djava.awt.headless=true", "-jar"])
            .arg(&jar)
            .arg("--installClient")
            .arg(stage)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .status()
            .context("无法运行 Java，请检查运行环境")?;
        if !status.success() {
            let log = fs::read_to_string(stage.join("install.log")).unwrap_or_default();
            let reason = log
                .lines()
                .rev()
                .find(|l| l.contains("Exception") || l.contains("Failed") || l.contains("Error"))
                .or_else(|| log.lines().next_back())
                .unwrap_or("请检查网络和 Java 版本");
            anyhow::bail!(
                "{label} 安装失败 ({status}) · {}",
                reason.chars().take(160).collect::<String>()
            );
        }
        let mut result = metadata(stage, raw_id)?;
        ensure!(
            result["inheritsFrom"] == game
                && result["mainClass"].is_string()
                && result["mainClass"] == profile["mainClass"],
            "安装结果无效"
        );
        progress(format!("验证并保存 {label} 客户端…"));
        check_libraries(&libs, &result)?;
        let _publish = lock_target(&root, "publish-loader-libraries")?;
        publish_libraries(&libs, &root.join("libraries"))?;
        result["id"] = json!(id);
        let out = stage.join("completed");
        fs::create_dir(&out)?;
        serde_json::to_writer_pretty(File::create(out.join(format!("{id}.json")))?, &result)?;
        rustix::fs::renameat_with(
            rustix::fs::CWD,
            &out,
            rustix::fs::CWD,
            &dest,
            rustix::fs::RenameFlags::NOREPLACE,
        )?;
        Ok(id)
    }
}

fn installer_info(jar: &Path, name: &str) -> Result<Value> {
    let mut archive = zip::ZipArchive::new(File::open(jar)?)?;
    let input = archive.by_name(name).context("不支持此旧版安装器")?;
    Ok(serde_json::from_reader(input.take(8 << 20))?)
}

// Seed the official installer's cache from its own manifests. Only verified
// artifacts are placed there. Generated and embedded files are its responsibility.
fn prefetch(
    downloads: &Downloads,
    cache: &Path,
    libs: &Path,
    docs: [&Value; 2],
    progress: &(dyn Fn(String) + Sync),
) -> Result<()> {
    let mut files = BTreeMap::new();
    for doc in docs {
        for item in doc["libraries"].as_array().context("安装器依赖清单无效")? {
            let info = &item["downloads"]["artifact"];
            let Some(url) = info["url"].as_str() else {
                continue;
            };
            if [
                "https://libraries.minecraft.net/",
                "https://maven.neoforged.net/",
                "https://maven.minecraftforge.net/",
            ]
            .iter()
            .any(|prefix| url.starts_with(prefix))
                && info["sha1"].is_string()
            {
                let path = relative(field(info, "path")?)?;
                files.insert(path.to_owned(), info.clone());
            }
        }
    }
    progress("检查已安装的加载器依赖…".into());
    let mut batch = Batch {
        downloads,
        progress,
        files: Vec::new(),
    };
    for (path, info) in files {
        let existing = cache.join(&path);
        let staged = libs.join(path);
        if existing.try_exists()? {
            ensure!(
                existing.symlink_metadata()?.is_file() && verify(&existing, field(&info, "sha1")?)?,
                "已有不同的同名依赖 {}",
                existing.display()
            );
            // Never give a third-party installer a writable link into the live tree.
            fs::create_dir_all(staged.parent().unwrap())?;
            fs::copy(existing, staged)?;
        } else {
            batch.files.push((info, staged));
        }
    }
    rayon::ThreadPoolBuilder::new()
        .num_threads(6)
        .build()?
        .install(|| batch.run("下载加载器依赖"))
}

fn check_libraries(libs: &Path, profile: &Value) -> Result<()> {
    for lib in profile["libraries"]
        .as_array()
        .context("缺少客户端依赖清单")?
    {
        if !allowed(lib)? {
            continue;
        }
        let item = &lib["downloads"]["artifact"];
        let path = field(item, "path")?;
        let file = libs.join(relative(path)?);
        ensure!(file.is_file(), "缺少客户端依赖 {path}");
        if let Some(hash) = item["sha1"].as_str().filter(|s| !s.is_empty()) {
            ensure!(verify(&file, hash)?, "客户端依赖校验失败 {path}");
        }
    }
    Ok(())
}

fn publish_libraries(src: &Path, dst: &Path) -> Result<()> {
    if !dst.try_exists()? {
        fs::create_dir(dst)?;
    }
    ensure!(dst.symlink_metadata()?.is_dir(), "依赖目录无效");
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            publish_libraries(&path, &to)?;
        } else {
            ensure!(entry.file_type()?.is_file(), "安装器生成了异常文件");
            if to.try_exists()? {
                ensure!(
                    to.symlink_metadata()?.is_file() && sha256(&to)? == sha256(&path)?,
                    "已有不同的同名依赖 {}",
                    to.display()
                );
            } else {
                fs::hard_link(&path, &to)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_game_compatibility_and_numeric_sort() -> Result<()> {
        let data = json!({"versions":["21.1.9", "21.10.1", "21.1.20-beta", "21.1.10","21.1.10","21.0.1","26.4.1.9-beta","26.4.1.2-beta","26.4.0.4","26.4.1.3-alpha.1+pre-1"]});
        assert_eq!(
            Kind::Neo.parse("1.21.1", &data)?,
            ["21.1.10", "21.1.9", "21.1.20-beta"]
        );
        assert_eq!(Kind::Neo.parse("1.21", &data)?, ["21.0.1"]);
        assert_eq!(
            Kind::Neo.parse("26.4.1", &data)?,
            ["26.4.1.9-beta", "26.4.1.2-beta"]
        );
        assert_eq!(Kind::Neo.parse("26.4", &data)?, ["26.4.0.4"]);
        assert!(Kind::Neo.parse("26.4-snapshot-1", &data).is_err());
        let data = json!({"1.20.1":["1.20.1-47.4.9","1.20.1-47.4.32","1.20.11-48.1.2","1.20.1-../escape"]});
        assert_eq!(Kind::Forge.parse("1.20.1", &data)?, ["47.4.32", "47.4.9"]);
        assert!(Kind::Forge.url("1.20.1", "../file").is_err());
        Ok(())
    }

    #[test]
    fn staged_dependencies_are_private_copies() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let cache = tmp.path().join("cache");
        let stage = tmp.path().join("stage");
        fs::create_dir(&cache)?;
        fs::write(cache.join("item.jar"), b"abc")?;
        let spec = json!({"libraries":[{"downloads":{"artifact":{
            "path":"item.jar","url":"https://maven.minecraftforge.net/item.jar",
            "sha1":"a9993e364706816aba3e25717850c26c9cd0d89d"
        }}}]});
        prefetch(
            &Downloads::new(Source::Official),
            &cache,
            &stage,
            [&spec, &spec],
            &|_| {},
        )?;
        fs::write(stage.join("item.jar"), b"changed")?;
        assert_eq!(fs::read(cache.join("item.jar"))?, b"abc");
        Ok(())
    }

    #[test]
    fn existing_libraries_are_never_overwritten() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let src = temp.path().join("staged");
        let dst = temp.path().join("installed");
        fs::create_dir(&src)?;
        fs::create_dir(&dst)?;
        fs::write(src.join("file"), "new")?;
        fs::write(dst.join("file"), "old")?;
        assert!(publish_libraries(&src, &dst).is_err());
        assert_eq!(fs::read(dst.join("file"))?, b"old");
        Ok(())
    }

    #[test]
    #[ignore = "downloads and runs official installers on a temporary copy of LEMON_TEST_MC"]
    fn live_forge() -> Result<()> {
        let Some(src) = std::env::var_os("LEMON_TEST_MC").map(PathBuf::from) else {
            return Ok(());
        };
        let game = std::env::var("LEMON_TEST_VERSION")?;
        let temp = tempfile::Builder::new().prefix("Lemon forge ").tempdir()?;
        let root = temp.path();
        let path = Path::new("versions").join(&game);
        fs::create_dir_all(root.join(&path))?;
        for ext in ["jar", "json"] {
            let file = path.join(format!("{game}.{ext}"));
            fs::copy(src.join(&file), root.join(&file))?;
        }
        let vanilla = metadata(root, &game)?;
        for lib in vanilla["libraries"].as_array().unwrap() {
            if allowed(lib)?
                && let Some(file) = lib["downloads"]["artifact"]["path"].as_str()
            {
                let path = Path::new("libraries").join(relative(file)?);
                fs::create_dir_all(root.join(&path).parent().unwrap())?;
                fs::copy(src.join(&path), root.join(&path))?;
            }
        }
        let java = crate::game::java_path(&src, &vanilla, None);
        for loader in [3, 4] {
            let build = catalog::builds(loader, &game, Source::Official)?.remove(0);
            let id = catalog::create(
                root,
                &game,
                loader,
                &build,
                Some(&java),
                Source::Official,
                |s| println!("{s}"),
            )?;
            let cmd = crate::game::Launch {
                root,
                dir: root,
                version: &id,
                identity: &crate::auth::Identity::Microsoft(crate::auth::fixture()),
                memory: crate::memory::Memory::limited(25),
                java: Some(&java),
                options: &Default::default(),
                tuning: Default::default(),
                resolution: None,
            }
            .command()?;
            assert!(cmd.get_args().all(|s| !s.to_string_lossy().contains("${")));
            let state = crate::profiles::Settings::load(root)?;
            let p = state.profiles.iter().find(|p| p.version == id).unwrap();
            assert_eq!(p.loader(), catalog::LOADERS[loader]);
            assert_eq!(p.game_version(), game);
            println!("Validated {id}");
        }
        Ok(())
    }
}
