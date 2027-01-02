//! Search by the instance's actual parent version. Resolve required projects
//! before confirmation, and stage the whole download before publishing files.
use super::*;
pub mod pack;
use crate::resources::{self, DIRS};
use sha2::Sha512;
use std::collections::{HashMap, HashSet};

const API: &str = "https://api.modrinth.com/v2";
pub const DATA: usize = 3;
pub const PACK: usize = 4;
pub const PAGE: usize = 6;
#[derive(Debug, Clone)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub downloads: u64,
}
#[derive(Clone, Debug)]
pub struct Filter {
    pub game: String,
    pub loader: String,
    pub category: usize,
}
#[derive(Clone, Debug)]
pub struct Download {
    pub file: String,
    pub version: String,
    info: Value,
}

fn text(item: &Value, key: &str) -> String {
    item[key]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}
fn identity(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn read(body: ureq::Body) -> Result<Value> {
    Ok(serde_json::from_reader(body.into_reader().take(32 << 20))?)
}

impl Filter {
    pub fn search(&self, query: &str, page: usize) -> Result<(Vec<Project>, usize)> {
        let kind = ["mod", "resourcepack", "shader", "datapack", "modpack"]
            .get(self.category)
            .context("资源类别无效")?;
        let mut facets = vec![
            vec![format!("project_type:{kind}")],
            vec![format!("versions:{}", self.game)],
        ];
        if self.category == DATA {
            facets.push(vec!["categories:datapack".into()]);
        }
        if self.category == 0 {
            ensure!(self.loader != "原版", "请先选择带加载器的实例");
            facets.push(vec![format!("categories:{}", self.loader)]);
            facets.push(vec![
                "client_side:required".into(),
                "client_side:optional".into(),
            ]);
        }
        let results = read(
            client()
                .get(format!("{API}/search"))
                .query("query", query)
                .query("facets", serde_json::to_string(&facets)?)
                .query("limit", PAGE.to_string())
                .query("offset", (page * PAGE).to_string())
                .call()?
                .into_body(),
        )?;
        let mut projects = vec![];
        for p in results["hits"].as_array().context("搜索结果无效")? {
            let id = field(p, "project_id")?;
            if identity(id) {
                projects.push(Project {
                    id: id.into(),
                    title: text(p, "title"),
                    author: text(p, "author"),
                    description: text(p, "description"),
                    downloads: p["downloads"].as_u64().unwrap_or(0),
                });
            }
        }
        Ok((
            projects,
            results["total_hits"].as_u64().unwrap_or(0) as usize,
        ))
    }
    fn compatible(&self, v: &Value) -> bool {
        let has = |key: &str, value: &str| {
            v[key]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|s| s == value))
        };
        has("game_versions", &self.game)
            && match self.category {
                0 => has("loaders", &self.loader),
                DATA => has("loaders", "datapack"),
                _ => true,
            }
    }
    fn latest(&self, agent: &Agent, project: &str) -> Result<Value> {
        let mut req = agent
            .get(format!("{API}/project/{project}/version"))
            .query("game_versions", json!([self.game]).to_string())
            .query("include_changelog", "false");
        if matches!(self.category, 0 | DATA) {
            let loader = if self.category == DATA {
                "datapack"
            } else {
                &self.loader
            };
            req = req.query("loaders", json!([loader]).to_string())
        }
        let list = read(req.call()?.into_body())?;
        let versions = list.as_array().context("模组版本列表无效")?;
        versions
            .iter()
            .filter(|v| self.compatible(v))
            .max_by_key(|v| (v["version_type"] == "release", v["date_published"].as_str()))
            .cloned()
            .with_context(|| format!("{} 没有兼容的版本", project))
    }
    pub fn resolve(&self, project: &str) -> Result<Vec<Download>> {
        self.walk(&client(), vec![(project.to_string(), None)], HashMap::new())
    }

    // Resolve exact installed versions by content, never assume a mod ID is a project slug.
    pub fn repair(&self, root: &Path) -> Result<Vec<Download>> {
        let agent = client();
        let mut hashes = vec![];
        for e in fs::read_dir(root.join("mods"))? {
            let e = e?;
            if e.file_type()?.is_file() && e.path().extension().is_some_and(|x| x == "jar") {
                let mut sha = Sha1::new();
                io::copy(&mut File::open(e.path())?, &mut sha)?;
                hashes.push(format!("{:x}", sha.finalize()));
            }
        }
        let mut seen = HashMap::new();
        let mut queue = vec![];
        for chunk in hashes.chunks(100) {
            let body = json!({"hashes":chunk,"algorithm":"sha1"}).to_string();
            let result = read(
                agent
                    .post(format!("{API}/version_files"))
                    .header("Content-Type", "application/json")
                    .send(body.as_bytes())?
                    .into_body(),
            )?;
            for hash in chunk {
                let v = &result[hash];
                if !self.compatible(v) {
                    continue;
                }
                seen.insert(
                    field(v, "project_id")?.to_owned(),
                    field(v, "id")?.to_owned(),
                );
                queue.extend(required(v)?);
            }
        }
        let plan = self.walk(&agent, queue, seen)?;
        ensure!(
            !plan.is_empty(),
            "Modrinth 未返回可补齐的必要依赖，请检查停用项和未收录的模组"
        );
        Ok(plan)
    }

    fn walk(
        &self,
        agent: &Agent,
        mut queue: Vec<(String, Option<String>)>,
        mut seen: HashMap<String, String>,
    ) -> Result<Vec<Download>> {
        let installed = seen.len();
        let mut files = vec![];
        while let Some((id, pin)) = queue.pop() {
            ensure!(identity(&id), "无效的项目 ID");
            if let Some(old) = seen.get(&id) {
                ensure!(
                    pin.as_ref().is_none_or(|v| v == old),
                    "依赖版本冲突，请手动安装"
                );
                continue;
            }
            ensure!(seen.len() - installed < 128, "依赖数量超出限制");
            let ver = if let Some(v) = pin {
                ensure!(identity(&v), "无效的版本 ID");
                manifest(agent, &format!("{API}/version/{v}"))?
            } else {
                self.latest(agent, &id)?
            };
            ensure!(
                ver["project_id"] == id && self.compatible(&ver),
                "依赖不匹配当前实例"
            );
            seen.insert(id, field(&ver, "id")?.into());
            let options = ver["files"].as_array().context("缺少下载文件")?;
            let ext = match self.category {
                0 => ".jar",
                PACK => ".mrpack",
                _ => ".zip",
            };
            let info = options
                .iter()
                .filter(|v| v["filename"].as_str().is_some_and(|s| s.ends_with(ext)))
                .max_by_key(|v| v["primary"] == true)
                .context("没有可用的下载文件")?;
            let file = field(info, "filename")?;
            ensure!(
                valid_id(file)
                    && field(info, "url")?.starts_with("https://cdn.modrinth.com/")
                    && field(&info["hashes"], "sha512")?.len() == 128,
                "资源文件信息无效"
            );
            files.push(Download {
                file: file.into(),
                version: text(&ver, "version_number"),
                info: info.clone(),
            });
            if self.category != PACK {
                queue.extend(required(&ver)?);
            }
        }
        Ok(files)
    }
}

fn required(ver: &Value) -> Result<Vec<(String, Option<String>)>> {
    ver["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["dependency_type"] == "required")
        .map(|d| {
            Ok((
                field(d, "project_id")?.into(),
                d["version_id"].as_str().map(String::from),
            ))
        })
        .collect()
}

fn mod_id(path: &Path) -> Option<String> {
    let doc = resources::metadata(path, 0)?;
    doc["id"]
        .as_str()
        .or_else(|| doc["quilt_loader"]["id"].as_str())
        .map(String::from)
}
fn check_file(path: &Path, info: &Value) -> Result<()> {
    let mut digest = Sha512::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    ensure!(
        format!("{:x}", digest.finalize()) == info["hashes"]["sha512"],
        "文件校验失败或本地有同名文件"
    );
    ensure!(
        !zip::ZipArchive::new(File::open(path)?)?.is_empty(),
        "资源包内容为空"
    );
    Ok(())
}

fn fetch_resource(agent: &Agent, item: &Download, path: &Path) -> Result<()> {
    let size = item.info["size"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= 1024 << 20)
        .context("文件大小无效")?;
    let mut temp = File::create_new(path)?;
    let mut input = agent
        .get(field(&item.info, "url")?)
        .call()?
        .into_body()
        .into_reader()
        .take(size + 1);
    ensure!(io::copy(&mut input, &mut temp)? == size, "下载不完整");
    check_file(path, &item.info)
}

fn validate_data(path: &Path) -> Result<()> {
    let zip = zip::ZipArchive::new(File::open(path)?)?;
    ensure!(
        zip.file_names().any(|f| f.starts_with("data/"))
            && resources::metadata(path, 1).is_some_and(|v| v["pack"].is_object()),
        "不是有效的数据包"
    );
    Ok(())
}

pub fn worlds(root: &Path) -> Result<Vec<String>> {
    let saves = root.join("saves");
    ensure!(
        saves.symlink_metadata().is_ok_and(|m| m.is_dir()),
        "请先创建游戏存档"
    );
    let mut list = vec![];
    for e in fs::read_dir(saves)? {
        let e = e?;
        if e.file_type()?.is_dir()
            && e.path().join("level.dat").is_file()
            && let Ok(name) = e.file_name().into_string()
            && valid_id(&name)
        {
            list.push(name)
        }
    }
    list.sort();
    ensure!(!list.is_empty(), "请先创建游戏存档");
    Ok(list)
}

pub fn download(
    root: &Path,
    category: usize,
    plan: &[Download],
    progress: impl Fn(String),
) -> Result<String> {
    let first = plan.first().context("没有资源")?;
    let agent = client();
    let _lock = lock_target(root, "resources")?;
    let dir = root.join(if category == DATA {
        "datapacks"
    } else {
        DIRS.get(category).context("未知资源类型")?
    });
    fs::create_dir_all(&dir)?;
    ensure!(dir.symlink_metadata()?.is_dir(), "请检查资源目录是否为链接");
    let staging = tempfile::tempdir_in(&dir)?;
    let mut ready = vec![];
    let mut ids = HashSet::new();
    if category == 0 {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_file()
                && let Some(id) = mod_id(&path)
            {
                ids.insert(id);
            }
        }
    }
    for (i, item) in plan.iter().enumerate() {
        let file = &item.file;
        progress(format!(
            "下载资源    {} / {}    {}",
            i + 1,
            plan.len(),
            file
        ));
        let to = dir.join(file);
        ensure!(
            !dir.join(format!("{file}.disabled")).try_exists()?,
            "存在已停用的 {file}"
        );
        if to.try_exists()? {
            ensure!(to.symlink_metadata()?.is_file(), "资源路径冲突");
            check_file(&to, &item.info)?;
            continue;
        }
        let path = staging.path().join(file);
        fetch_resource(&agent, item, &path)?;
        if category == DATA {
            validate_data(&path)?;
        }
        if category == 0
            && let Some(id) = mod_id(&path)
        {
            ensure!(ids.insert(id.clone()), "已有其他版本的 {id}，请先移除");
        }
        ready.push((path, to));
    }
    // Hard links publish without replacing existing resources. Remove only
    // files from this transaction if a later destination races with us.
    for (i, (path, to)) in ready.iter().enumerate() {
        if let Err(e) = fs::hard_link(path, to) {
            use std::os::unix::fs::MetadataExt;
            for (src, dst) in &ready[..i] {
                if let (Ok(a), Ok(b)) = (src.metadata(), dst.symlink_metadata())
                    && (a.dev(), a.ino()) == (b.dev(), b.ino())
                {
                    let _ = fs::remove_file(dst);
                }
            }
            return Err(e.into());
        }
    }
    Ok(first.file.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_real_saves_and_data_archives_are_accepted() -> Result<()> {
        use std::io::Write;
        let root = tempfile::tempdir()?;
        let saves = root.path().join("saves");
        fs::create_dir_all(saves.join("world"))?;
        fs::create_dir_all(saves.join("empty"))?;
        fs::write(saves.join("world/level.dat"), [])?;
        std::os::unix::fs::symlink(saves.join("world"), saves.join("link"))?;
        assert_eq!(worlds(root.path())?, ["world"]);
        let path = root.path().join("example.zip");
        for folder in ["assets", "data"] {
            let mut z = zip::ZipWriter::new(File::create(&path)?);
            z.start_file("pack.mcmeta", zip::write::SimpleFileOptions::default())?;
            z.write_all(br#"{"pack":{"pack_format":15}}"#)?;
            z.start_file(
                format!("{folder}/demo/file.json"),
                zip::write::SimpleFileOptions::default(),
            )?;
            z.finish()?;
            assert_eq!(validate_data(&path).is_ok(), folder == "data");
        }
        Ok(())
    }
    #[test]
    fn checks_loader_and_game_together() {
        let f = Filter {
            game: "1.20.1".into(),
            loader: "fabric".into(),
            category: 0,
        };
        assert!(!f.compatible(&json!({"game_versions":["1.20.1"],"loaders":["forge"]})));
        assert!(!f.compatible(&json!({"game_versions":["1.19"],"loaders":["fabric"]})));
        assert!(f.compatible(&json!({"game_versions":["1.20.1"],"loaders":["fabric"]})));
    }

    #[test]
    fn changed_or_disabled_local_files_are_preserved() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("mods");
        fs::create_dir_all(&dir)?;
        let plan = vec![Download {
            file: "example.jar".into(),
            version: "v1".into(),
            info: json!({"hashes":{"sha512":"bad"}}),
        }];
        for name in ["example.jar", "example.jar.disabled"] {
            let existing = dir.join(name);
            fs::write(&existing, b"local")?;
            assert!(download(root.path(), 0, &plan, |_| {}).is_err());
            assert_eq!(fs::read(&existing)?, b"local");
            fs::remove_file(existing)?;
        }
        Ok(())
    }
    #[test]
    #[ignore = "live Modrinth API and CDN"]
    fn live_modrinth() -> Result<()> {
        let f = Filter {
            game: "1.20.1".into(),
            loader: "fabric".into(),
            category: 0,
        };
        let (hits, _) = f.search("mod menu", 0)?;
        let plan = f.resolve(&hits.first().context("no hits")?.id)?;
        let root = tempfile::tempdir()?;
        let file = download(root.path(), 0, &plan, |s| println!("{s}"))?;
        assert!(root.path().join("mods").join(file).is_file());
        Ok(())
    }
}

#[cfg(test)]
mod integration {
    use super::*;

    #[test]
    #[ignore = "live Modrinth API and CDN"]
    fn live_modrinth_packs() -> Result<()> {
        for (category, query) in [(DATA, "terralith"), (PACK, "fabulously optimized")] {
            let f = Filter {
                game: "1.20.1".into(),
                loader: "fabric".into(),
                category,
            };
            let (projects, _) = f.search(query, 0)?;
            let project = projects
                .first()
                .with_context(|| format!("no results for {query}"))?;
            let plan = f.resolve(&project.id)?;
            let tmp = tempfile::tempdir()?;
            if category == DATA {
                let file = download(tmp.path(), DATA, &plan, |s| println!("{s}"))?;
                assert!(tmp.path().join("datapacks").join(file).is_file());
            } else {
                let path = tmp.path().join("test.mrpack");
                fetch_resource(&client(), &plan[0], &path)?;
                let mut zip = zip::ZipArchive::new(File::open(path)?)?;
                let index: Value = serde_json::from_reader(zip.by_name("modrinth.index.json")?)?;
                assert_eq!(index["dependencies"]["minecraft"], "1.20.1");
                println!("{} files", index["files"].as_array().unwrap().len());
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "live Modrinth API and CDN"]
    fn live_modrinth_repair() -> Result<()> {
        let f = Filter {
            game: "1.20.1".into(),
            loader: "fabric".into(),
            category: 0,
        };
        let plan = f.resolve("YL57xq9U")?;
        assert!(plan.len() > 1);
        let tmp = tempfile::tempdir()?;
        download(tmp.path(), 0, &plan[..1], |s| println!("{s}"))?;
        let repair = f.repair(tmp.path())?;
        assert_eq!(repair.len(), plan.len() - 1);
        download(tmp.path(), 0, &repair, |s| println!("{s}"))?;
        Ok(())
    }
}
