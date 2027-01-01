//! Search by the instance's actual parent version. Resolve required projects
//! before confirmation, and stage the whole download before publishing files.
use super::*;
use crate::resources::{self, DIRS};
use sha2::Sha512;
use std::collections::{HashMap, HashSet};

const API: &str = "https://api.modrinth.com/v2";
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
        let kind = ["mod", "resourcepack", "shader"][self.category];
        let mut facets = vec![
            vec![format!("project_type:{kind}")],
            vec![format!("versions:{}", self.game)],
        ];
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
        has("game_versions", &self.game) && (self.category != 0 || has("loaders", &self.loader))
    }
    fn latest(&self, agent: &Agent, project: &str) -> Result<Value> {
        let mut req = agent
            .get(format!("{API}/project/{project}/version"))
            .query("game_versions", json!([self.game]).to_string())
            .query("include_changelog", "false");
        if self.category == 0 {
            req = req.query("loaders", json!([self.loader]).to_string())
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
        let agent = client();
        let mut queue = vec![(project.to_string(), None::<String>)];
        let mut seen = HashMap::<String, String>::new();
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
            ensure!(seen.len() < 48, "依赖数量超出限制");
            let ver = if let Some(v) = pin {
                ensure!(identity(&v), "无效的版本 ID");
                manifest(&agent, &format!("{API}/version/{v}"))?
            } else {
                self.latest(&agent, &id)?
            };
            ensure!(
                ver["project_id"] == id && self.compatible(&ver),
                "依赖不匹配当前实例"
            );
            seen.insert(id, field(&ver, "id")?.into());
            let options = ver["files"].as_array().context("缺少下载文件")?;
            let ext = if self.category == 0 { ".jar" } else { ".zip" };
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
            for dep in ver["dependencies"].as_array().into_iter().flatten() {
                if dep["dependency_type"] == "required" {
                    queue.push((
                        field(dep, "project_id")?.into(),
                        dep["version_id"].as_str().map(String::from),
                    ));
                }
            }
        }
        Ok(files)
    }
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

pub fn download(
    root: &Path,
    category: usize,
    plan: &[Download],
    progress: impl Fn(String),
) -> Result<String> {
    let first = plan.first().context("没有资源")?;
    let agent = client();
    let _lock = lock_target(root, "resources")?;
    let dir = root.join(DIRS[category]);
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
        let size = item.info["size"]
            .as_u64()
            .filter(|n| *n > 0 && *n <= 1024 << 20)
            .context("文件大小无效")?;
        let mut temp = File::create_new(&path)?;
        let mut input = agent
            .get(field(&item.info, "url")?)
            .call()?
            .into_body()
            .into_reader()
            .take(size + 1);
        ensure!(io::copy(&mut input, &mut temp)? == size, "下载不完整");
        check_file(&path, &item.info)?;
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
