//! Build an isolated client instance in a private, empty staging tree.
use super::*;
use crate::profiles::Profile;
use tempfile::TempDir;
use zip::ZipArchive;

pub struct Prepared {
    pub profile: Profile,
    pub files: TempDir,
}

impl Prepared {
    pub fn publish(
        self,
        root: &Path,
        state: &mut crate::profiles::Settings,
    ) -> Result<Vec<String>> {
        let mut next = state.clone();
        next.insert(self.profile, true)?;
        let dest = next.directory(root, next.current);
        let parent = dest.parent().context("实例目录无效")?;
        let instances = root.join("instances");
        fs::create_dir_all(&instances)?;
        ensure!(
            instances.symlink_metadata()?.is_dir(),
            "实例根目录不能是链接"
        );
        fs::create_dir_all(parent)?;
        ensure!(parent.symlink_metadata()?.is_dir(), "实例目录不能是链接");
        let versions = next.refresh_metadata(root)?;
        next.current = state.current;
        rustix::fs::renameat_with(
            rustix::fs::CWD,
            self.files.path(),
            rustix::fs::CWD,
            &dest,
            rustix::fs::RenameFlags::NOREPLACE,
        )?;
        if let Err(e) = next.save(root) {
            let _ = fs::rename(&dest, self.files.path());
            return Err(e);
        }
        *state = next;
        Ok(versions)
    }
}

fn target(base: &Path, name: &str) -> Result<PathBuf> {
    ensure!(name.split('/').all(valid_id), "整合包路径无效");
    let path = base.join(relative(name)?);
    fs::create_dir_all(path.parent().context("无效路径")?)?;
    Ok(path)
}

fn unpack(
    zip: &mut ZipArchive<File>,
    base: &Path,
    game: &str,
    progress: impl Fn(String) + Sync,
) -> Result<(String, usize, String)> {
    ensure!(zip.len() <= 50000, "整合包文件过多");
    let index: Value = serde_json::from_reader(zip.by_name("modrinth.index.json")?.take(16 << 20))?;
    ensure!(
        index["formatVersion"] == 1 && index["game"] == "minecraft",
        "不支持的整合包格式"
    );
    let deps = index["dependencies"].as_object().context("缺少版本信息")?;
    ensure!(
        catalog::token(game) && deps.get("minecraft").and_then(Value::as_str) == Some(game),
        "整合包游戏版本不符"
    );
    let mut loader = 0;
    let mut build = String::new();
    for (id, v) in deps {
        if id == "minecraft" {
            continue;
        }
        ensure!(loader == 0, "整合包包含多个加载器");
        loader = match id.as_str() {
            "fabric-loader" => 1,
            "quilt-loader" => 2,
            "forge" => 3,
            "neoforge" => 4,
            _ => anyhow::bail!("不支持的加载器 {id}"),
        };
        build = v
            .as_str()
            .filter(|s| catalog::token(s))
            .context("加载器版本无效")?
            .into();
    }
    let mut budget = 8_u64 << 30;
    let mut jobs = vec![];
    let mut paths = HashSet::new();
    for f in index["files"].as_array().context("缺少整合包文件列表")? {
        match f["env"]["client"].as_str() {
            Some("unsupported" | "optional") => continue,
            None | Some("required") => (),
            _ => anyhow::bail!("无效客户端标记"),
        }
        let size = f["fileSize"]
            .as_u64()
            .filter(|n| *n <= 1 << 30)
            .context("文件过大")?;
        budget = budget.checked_sub(size).context("整合包超过 8 GiB")?;
        let path = target(base, field(f, "path")?)?;
        ensure!(
            paths.insert(path.clone()) && jobs.len() < 10000,
            "重复文件或文件过多"
        );
        let url = f["downloads"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|s| s.starts_with("https://cdn.modrinth.com/"))
            .context("仅支持 Modrinth CDN 文件")?;
        let hash = field(&f["hashes"], "sha512")?;
        ensure!(
            hash.len() == 128 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "SHA-512 无效"
        );
        jobs.push((url, path, size, hash));
    }
    let agent = client();
    let count = AtomicUsize::new(0);
    rayon::ThreadPoolBuilder::new()
        .num_threads(6)
        .build()?
        .install(|| {
            jobs.par_iter()
                .try_for_each(|(url, path, size, hash)| -> Result<()> {
                    let mut reader = agent
                        .get(*url)
                        .call()?
                        .into_body()
                        .into_reader()
                        .take(size + 1);
                    ensure!(
                        io::copy(&mut reader, &mut File::create_new(path)?)? == *size,
                        "整合包下载不完整"
                    );
                    let mut digest = Sha512::new();
                    io::copy(&mut File::open(path)?, &mut digest)?;
                    ensure!(
                        format!("{:x}", digest.finalize()) == *hash,
                        "整合包文件校验失败"
                    );
                    progress(format!(
                        "整合包文件    {} / {}",
                        count.fetch_add(1, Ordering::Relaxed) + 1,
                        jobs.len()
                    ));
                    Ok(())
                })
        })?;
    for prefix in ["overrides/", "client-overrides/"] {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let Some(name) = entry.name().strip_prefix(prefix) else {
                continue;
            };
            ensure!(!entry.is_symlink(), "不允许符号链接");
            let path = target(base, name)?;
            let size = entry.size();
            budget = budget.checked_sub(size).context("整合包超过 8 GiB")?;
            ensure!(
                io::copy(&mut entry.by_ref().take(size + 1), &mut File::create(path)?)? == size,
                "覆盖文件不完整"
            );
        }
    }
    let name = text(&index, "name")
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':'))
        .take(24)
        .collect::<String>();
    Ok((
        if valid_id(name.trim()) {
            name
        } else {
            "Modrinth".into()
        },
        loader,
        build,
    ))
}

pub fn prepare(
    root: &Path,
    item: &Download,
    game: &str,
    java: Option<&Path>,
    source: Source,
    progress: impl Fn(String) + Sync,
) -> Result<Prepared> {
    let temp = tempfile::tempdir_in(root)?;
    let path = temp.path().join("pack.mrpack");
    progress("下载整合包…".into());
    fetch_resource(&client(), item, &path)?;
    let files = tempfile::tempdir_in(root)?;
    let (name, loader, build) = unpack(
        &mut ZipArchive::new(File::open(path)?)?,
        files.path(),
        game,
        &progress,
    )?;
    let version = catalog::create(root, game, loader, &build, java, source, progress)?;
    let mut profile = Profile::new(&version);
    profile.name = name;
    Ok(Prepared { profile, files })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Settings;
    use std::io::Write;

    #[test]
    #[ignore = "downloads a complete Fabric modpack with a fixture base game"]
    fn live_pack_install() -> Result<()> {
        let root = tempfile::tempdir()?;
        let game = "1.20.1";
        let base = root.path().join("versions").join(game);
        fs::create_dir_all(&base)?;
        fs::write(base.join("1.20.1.json"), br#"{"id":"1.20.1"}"#)?;
        fs::write(base.join("1.20.1.jar"), [])?;
        let mut state = Settings::load(root.path())?;
        let f = Filter {
            game: game.into(),
            loader: String::new(),
            category: PACK,
        };
        let p = f.resolve("1KVo5zza")?;
        let prepared = prepare(root.path(), &p[0], game, None, Source::Official, |s| {
            println!("{s}")
        })?;
        prepared.publish(root.path(), &mut state)?;
        let profile = state.profiles.last().unwrap();
        assert!(profile.isolated && profile.loader() == "Fabric");
        let mods = resources::scan_mods(&state.directory(root.path(), state.profiles.len() - 1))?;
        assert!(mods.len() > 10);
        println!(
            "{} mods, missing {:?}",
            mods.len(),
            resources::graph::Graph::build(&mods).missing
        );
        Ok(())
    }

    #[test]
    fn publication_preserves_existing_directory_and_selection() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut state = Settings::load(root)?;
        let mut profile = Profile::new("1.20.1");
        profile.name = "Base".into();
        state.insert(profile.clone(), true)?;
        let initial = state.clone();
        let mut expected = initial.clone();
        expected.insert(profile.clone(), true)?;
        let dest = expected.directory(root, expected.current);
        fs::create_dir_all(&dest)?;
        fs::write(dest.join("keep"), "old")?;
        let stage = || -> Result<Prepared> {
            let files = tempfile::tempdir_in(root)?;
            fs::write(files.path().join("keep"), "new")?;
            Ok(Prepared {
                files,
                profile: profile.clone(),
            })
        };
        assert!(stage()?.publish(root, &mut state).is_err());
        assert_eq!(state, initial);
        assert_eq!(fs::read_to_string(dest.join("keep"))?, "old");
        fs::rename(&dest, root.join("backup"))?;
        stage()?.publish(root, &mut state)?;
        assert_eq!(state.current, initial.current);
        assert_eq!(state.profiles.len(), 2);
        assert_eq!(Settings::load(root)?, state);
        assert_eq!(fs::read_to_string(dest.join("keep"))?, "new");
        Ok(())
    }
    #[test]
    fn overrides_are_confined_and_client_wins() -> Result<()> {
        let root = tempfile::tempdir()?;
        let base = root.path().join("out");
        for bad in [
            "../bad",
            "mods/../../bad",
            "/absolute",
            "C:/evil",
            "a\\b",
            "./x",
            "a//b",
        ] {
            assert!(target(&base, bad).is_err())
        }
        let path = root.path().join("pack");
        let mut z = zip::ZipWriter::new(File::create(&path)?);
        let index=json!({"name":"test","game":"minecraft","formatVersion":1,"files":[{"env":{"client":"unsupported"}}],"dependencies":{"minecraft":"1.20.1","fabric-loader":"0.16.1"}}).to_string();
        for (name, data) in [
            ("modrinth.index.json", index.as_str()),
            ("client-overrides/config/a", "client"),
            ("overrides/config/a", "generic"),
            ("server-overrides/test", "server"),
        ] {
            z.start_file(name, zip::write::SimpleFileOptions::default())?;
            z.write_all(data.as_bytes())?;
        }
        z.finish()?;
        let mut z = ZipArchive::new(File::open(path)?)?;
        assert!(unpack(&mut z, &base, "1.20.2", |_| {}).is_err());
        assert_eq!(
            unpack(&mut z, &base, "1.20.1", |_| {})?,
            ("test".into(), 1, "0.16.1".into())
        );
        assert_eq!(fs::read_to_string(base.join("config/a"))?, "client");
        assert!(!base.join("test").exists());
        Ok(())
    }
}
