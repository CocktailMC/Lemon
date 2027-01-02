//! Mojang manifests, content-addressed downloads and resumable vanilla installs.
pub mod catalog;
mod forge;
pub mod horizon;
pub mod jdk;
pub mod modrinth;
pub(crate) mod native;
mod source;
use crate::{game::allowed, profiles::valid_id};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use source::Downloads;
pub use source::Source;
use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig},
};

const VERSIONS: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const JAVA: &str = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";

fn client() -> Agent {
    make_client(false)
}

fn make_client(mirror: bool) -> Agent {
    let mut builder = Agent::config_builder()
        .user_agent(concat!("CocktailMC/Lemon/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(180)))
        .timeout_per_read(Some(Duration::from_secs(30)));
    if mirror {
        builder = builder
            .timeout_connect(Some(Duration::from_secs(6)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            .timeout_per_read(Some(Duration::from_secs(12)));
    }
    builder.build().into()
}

// Locks are scoped to files that can actually collide, including across processes.
fn lock_target(root: &Path, target: &str) -> Result<File> {
    let dir = root.join(".lemon-locks");
    fs::create_dir_all(&dir)?;
    let name = format!("{:x}", sha2::Sha256::digest(target.as_bytes()));
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))?;
    file.lock().context("无法锁定安装目标")?;
    Ok(file)
}

fn manifest(agent: &Agent, url: &str) -> Result<Value> {
    let body = agent.get(url).call()?.into_body();
    Ok(serde_json::from_reader(body.into_reader().take(32 << 20))?)
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().with_context(|| format!("清单缺少 {k}"))
}

fn relative(path: &str) -> Result<&Path> {
    let p = Path::new(path);
    ensure!(
        !path.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_))),
        "无效文件路径 {path}"
    );
    Ok(p)
}

fn download_verified(
    agent: &Agent,
    url: &str,
    hash: &str,
    size: Option<u64>,
    out: &mut File,
    label: &str,
    progress: &dyn Fn(String),
) -> Result<()> {
    use sha2::Sha256;
    use std::io::Write;
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "无效 SHA-256"
    );
    // A large JDK can take longer than the metadata deadline on mobile.
    // Keep the per-read timeout so stalled transfers still fail promptly.
    let mut input = agent
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .call()?
        .into_body()
        .into_reader();
    let mut digest = Sha256::new();
    let mut count = 0u64;
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let before = count >> 20;
        count += n as u64;
        ensure!(count <= size.unwrap_or(64 << 20), "安装包尺寸不符");
        digest.update(&buf[..n]);
        out.write_all(&buf[..n])?;
        if count >> 20 != before {
            let total = size.map(|n| format!(" / {}", n >> 20)).unwrap_or_default();
            progress(format!("下载 {label}    {}{total} MiB", count >> 20));
        }
    }
    ensure!(
        size.is_none_or(|n| n == count) && format!("{:x}", digest.finalize()) == hash,
        "{label} 安装包校验失败"
    );
    Ok(())
}

pub(crate) fn verify(p: &Path, expected: &str) -> Result<bool> {
    let mut sha = Sha1::new();
    io::copy(&mut File::open(p)?, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()) == expected)
}

fn fetch(downloads: &Downloads, info: &Value, to: &Path) -> Result<()> {
    let sha = field(info, "sha1")?;
    let url = field(info, "url")?;
    ensure!(
        sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "无效 SHA-1"
    );
    if to.is_file() && verify(to, sha)? {
        return Ok(());
    }
    let parent = to.parent().context("下载目录无效")?;
    fs::create_dir_all(parent)?;
    let download = |agent: &Agent, url: &str| -> Result<()> {
        let mut tmp = NamedTempFile::new_in(parent)?;
        let body = agent.get(url).call()?.into_body();
        let size = info["size"].as_u64().unwrap_or(512 << 20);
        io::copy(
            &mut body.into_reader().take(size.saturating_add(1)),
            &mut tmp,
        )?;
        ensure!(verify(tmp.path(), sha)?, "校验失败 {url}");
        tmp.persist(to)?;
        Ok(())
    };
    downloads
        .request(url, download)
        .or_else(|_| download(&downloads.official, url))
        .with_context(|| format!("无法下载 {}", to.display()))
}

struct Batch<'a> {
    downloads: &'a Downloads,
    progress: &'a (dyn Fn(String) + Sync),
    files: Vec<(Value, PathBuf)>,
}
impl Batch<'_> {
    fn run(&mut self, label: &str) -> Result<()> {
        let total = self.files.len();
        let count = AtomicUsize::new(0);
        (self.progress)(format!("{label}  0 / {total}"));
        self.files
            .par_iter()
            .try_for_each(|(info, path)| -> Result<()> {
                fetch(self.downloads, info, path)?;
                let n = count.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(20) || n == total {
                    (self.progress)(format!("{label}  {n} / {total}"))
                }
                Ok(())
            })?;
        self.files.clear();
        Ok(())
    }

    fn runtime(&mut self, root: &Path, component: &str) -> Result<()> {
        ensure!(valid_id(component), "无效 Java 组件名");
        let _lock = lock_target(root, component)?;
        let base = root
            .join("runtime")
            .join(component)
            .join("linux")
            .join(component);
        let runtime_info = self.downloads.request(JAVA, |agent, url| {
            let runtimes = manifest(agent, url)?;
            let info = &runtimes["linux"][component][0]["manifest"];
            validate_package(info)?;
            Ok(info.clone())
        })?;
        let file = base.join("manifest.json");
        fetch(self.downloads, &runtime_info, &file)?;
        let runtime: Value = serde_json::from_reader(File::open(file)?)?;
        let entries = runtime["files"].as_object().context("Java 文件清单无效")?;
        let mut executables = vec![];
        let mut links = vec![];
        for (name, item) in entries {
            let path = base.join(relative(name)?);
            match field(item, "type")? {
                "directory" => fs::create_dir_all(path)?,
                "file" => {
                    if item["executable"] == true {
                        executables.push(path.clone())
                    }
                    self.files.push((item["downloads"]["raw"].clone(), path));
                }
                "link" => links.push((path, field(item, "target")?)),
                other => anyhow::bail!("未知 Java 文件类型 {other}"),
            }
        }
        self.run("安装 Java")?;
        for path in executables {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
        }
        let base = base.canonicalize()?;
        for (path, target) in links {
            let src = path.parent().unwrap().join(target).canonicalize()?;
            ensure!(src.starts_with(&base), "Java 链接越界");
            if !path.try_exists()? {
                std::os::unix::fs::symlink(target, path)?;
            }
        }
        Ok(())
    }

    fn assets(&mut self, root: &Path, info: &Value) -> Result<()> {
        let id = field(info, "id")?;
        ensure!(valid_id(id), "无效资源 ID");
        let _lock = lock_target(root, &format!("assets-{id}"))?;
        let base = root.join("assets");
        let path = base.join("indexes").join(format!("{id}.json"));
        fetch(self.downloads, info, &path)?;
        let data: Value = serde_json::from_reader(File::open(path)?)?;
        let mut seen = std::collections::HashSet::new();
        let mut copies = vec![];
        for (name, object) in data["objects"].as_object().context("缺少资源清单")? {
            let hash = field(object, "hash")?;
            ensure!(
                hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "资源哈希无效"
            );
            let key = format!("{}/{hash}", &hash[..2]);
            let path = base.join("objects").join(&key);
            if data["virtual"] == true {
                copies.push((
                    path.clone(),
                    base.join("virtual").join(id).join(relative(name)?),
                ))
            }
            if data["map_to_resources"] == true {
                copies.push((path.clone(), root.join("resources").join(relative(name)?)))
            }
            if seen.insert(hash) {
                self.files.push((json!({"sha1":hash,"size":object["size"],"url":format!("https://resources.download.minecraft.net/{key}")}),path));
            }
        }
        self.run("下载游戏资源")?;
        for (from, to) in copies {
            fs::create_dir_all(to.parent().unwrap())?;
            if !to.exists() {
                fs::copy(from, to)?;
            }
        }
        Ok(())
    }
}

fn extract(path: &Path, folder: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if f.is_dir() || f.name().starts_with("META-INF/") {
            continue;
        }
        let dest = folder.join(relative(f.name())?);
        fs::create_dir_all(dest.parent().unwrap())?;
        io::copy(&mut f, &mut File::create(dest)?)?;
    }
    Ok(())
}

fn validate_package(info: &Value) -> Result<()> {
    let uri = field(info, "url")?;
    let sha = field(info, "sha1")?;
    ensure!(
        sha.len() == 40
            && sha.bytes().all(|c| c.is_ascii_hexdigit())
            && [
                "https://piston-meta.mojang.com/v1/packages/",
                "https://launchermeta.mojang.com/v1/packages/"
            ]
            .iter()
            .any(|prefix| uri
                .strip_prefix(prefix)
                .and_then(|s| s.split_once('/'))
                .is_some_and(|(hash, _)| hash == sha)),
        "无效的 Mojang 清单地址或哈希值"
    );
    Ok(())
}

fn version_entry(catalog: &Value, version: &str) -> Result<Value> {
    let id = if version == "latest" {
        field(&catalog["latest"], "release")?
    } else {
        version
    };
    ensure!(valid_id(id), "无效版本号");
    let entry = catalog["versions"]
        .as_array()
        .context("版本清单无效")?
        .iter()
        .find(|v| v["id"] == id)
        .context("找不到指定版本")?;
    validate_package(entry)?;
    Ok(entry.clone())
}

pub fn install(
    root: &Path,
    version: &str,
    source: Source,
    progress: impl Fn(String) + Sync,
) -> Result<String> {
    let downloads = Downloads::new(source);
    progress(format!("读取版本清单 · {}…", source.label()));
    let entry = downloads.request(VERSIONS, |agent, url| {
        version_entry(&manifest(agent, url)?, version)
    })?;
    let id = field(&entry, "id")?;
    let dir = root.join("versions").join(id);
    let marker = dir.join(".lemon-incomplete");
    fs::create_dir_all(root.join("versions"))?;
    let _lock = lock_target(root, &format!("version-{id}"))?;
    if crate::profiles::metadata(root, id).is_ok() {
        return Ok(id.to_owned());
    }
    ensure!(!dir.exists() || marker.is_file(), "版本目录已存在，未覆盖");
    fs::create_dir_all(&dir)?;
    File::create(&marker)?;
    let meta = dir.join(format!("{id}.json"));
    fetch(&downloads, &entry, &meta)?;
    let data: Value = serde_json::from_reader(File::open(meta)?)?;
    ensure!(data["id"] == id, "版本号不匹配");
    let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build()?;
    pool.install(|| -> Result<()> {
        let mut batch = Batch {
            downloads: &downloads,
            progress: &progress,
            files: vec![],
        };
        let mut natives = vec![];
        for lib in data["libraries"].as_array().context("缺少库清单")? {
            if !allowed(lib)? {
                continue;
            }
            let native = native::artifact(lib, std::env::consts::ARCH)?;
            let artifact = native.as_ref().unwrap_or(&lib["downloads"]["artifact"]);
            if !artifact.is_null() {
                batch.files.push((
                    artifact.clone(),
                    root.join("libraries")
                        .join(relative(field(artifact, "path")?)?),
                ));
            }
            if let Some(key) = lib["natives"]["linux"].as_str() {
                ensure!(
                    !cfg!(target_arch = "aarch64") || key.contains("arm64"),
                    "此旧版游戏未提供 Linux ARM64 原生库"
                );
                let info = &lib["downloads"]["classifiers"][key.replace("${arch}", "64")];
                let path = root.join("libraries").join(relative(field(info, "path")?)?);
                natives.push(path.clone());
                batch.files.push((info.clone(), path));
            }
        }
        batch.files.push((
            data["downloads"]["client"].clone(),
            dir.join(format!("{id}.jar")),
        ));
        batch.run("下载客户端与依赖")?;
        for path in natives {
            extract(&path, &dir.join("natives"))?;
        }
        if let Some(component) = data["javaVersion"]["component"].as_str() {
            let managed = data["javaVersion"]["majorVersion"]
                .as_u64()
                .is_some_and(|v| jdk::installed(root, v));
            if !managed && cfg!(target_arch = "aarch64") {
                let major = data["javaVersion"]["majorVersion"]
                    .as_u64()
                    .context("缺少 Java 版本")?;
                jdk::download(root, major, &progress)?;
            } else if !managed {
                batch.runtime(root, component)?;
            }
        }
        batch.assets(root, &data["assetIndex"])?;
        Ok(())
    })?;
    fs::remove_file(marker)?;
    Ok(id.into())
}

fn sha256(path: &Path) -> Result<String> {
    let mut hash = sha2::Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_traversal_and_reuses_verified_files() -> Result<()> {
        assert!(relative("../escape").is_err());
        assert!(relative("/etc/file").is_err());
        let root = tempfile::tempdir()?;
        let file = root.path().join("test");
        fs::write(&file, b"abc")?;
        let entry = json!({"url":"https://invalid.invalid","sha1":"a9993e364706816aba3e25717850c26c9cd0d89d"});
        fetch(&Downloads::new(Source::Official), &entry, &file)?;
        assert!(!verify(&file, "0000000000000000000000000000000000000000")?);
        Ok(())
    }
}
