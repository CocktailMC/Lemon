//! Local resources. Only inspect metadata in archives, never extract or execute them.
pub mod graph;
use crate::profiles::valid_id;
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde_json::Value;
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

pub const CATEGORIES: [&str; 3] = ["模组", "资源包", "光影"];
pub const DIRS: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];
pub const CONDITIONS: [&str; 3] = ["全部状态", "已启用", "已停用"];

pub struct Item {
    pub module: graph::Mod,
    pub file: String,
    pub name: String,
    pub version: String,
    pub group: &'static str,
    pub glyph: &'static str,
    pub description: String,
    pub enabled: bool,
}

pub(crate) fn metadata(path: &Path, category: usize) -> Option<Value> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    for key in if category == 0 {
        &["fabric.mod.json", "quilt.mod.json"][..]
    } else {
        &["pack.mcmeta"][..]
    } {
        if let Ok(file) = zip.by_name(key)
            && file.size() <= 131072
            && let Ok(v) = serde_json::from_reader(file.take(131073))
        {
            return Some(v);
        }
    }
    if category == 0 {
        for key in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            let Some(text) = archive_text(&mut zip, key) else {
                continue;
            };
            let Ok(doc) = toml::from_str::<Value>(&text) else {
                continue;
            };
            let info = &doc["mods"][0];
            let Some(id) = info["modId"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let version = match info["version"].as_str() {
                Some("${file.jarVersion}") => archive_text(&mut zip, "META-INF/MANIFEST.MF")
                    .and_then(|manifest| {
                        manifest.lines().find_map(|line| {
                            line.strip_prefix("Implementation-Version: ")
                                .map(String::from)
                        })
                    }),
                value => value.map(String::from),
            };
            return Some(
                serde_json::json!({"mods":doc["mods"],"dependencies":doc["dependencies"],"id":id,"name":info["displayName"],"description":info["description"],"version":version}),
            );
        }
    }
    None
}

fn archive_text(zip: &mut ZipArchive<File>, key: &str) -> Option<String> {
    let file = zip.by_name(key).ok()?;
    if file.size() > 131072 {
        return None;
    }
    let mut text = String::new();
    file.take(131073).read_to_string(&mut text).ok()?;
    (text.len() <= 131072).then_some(text)
}

fn plain(text: &str) -> String {
    text.chars()
        .take(512)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

// Studio's labels and pictograms are presentation hints, never an inventory.
fn presentation(name: &str, category: usize) -> (&'static str, &'static str, &'static str) {
    match name {
        "Sodium" => (
            "渲染优化",
            "layers",
            "优化区块渲染，减少加载新区域时的卡顿，|让复杂场景中的帧率更稳定。",
        ),
        "Iris" => (
            "光影支持",
            "iris",
            "为游戏添加光影包支持，在资源中心的光影|标签下管理当前实例的光影包。",
        ),
        "Lithium" => (
            "性能优化",
            "bolt",
            "优化实体更新、方块刻与碰撞检测，减少|游戏逻辑对处理器的占用。",
        ),
        "Fabric API" => (
            "前置依赖",
            "stack",
            "为 Fabric 模组提供常用接口。停用前请|确认其他模组是否依赖它。",
        ),
        "Mod Menu" => (
            "界面工具",
            "grid",
            "在游戏中浏览已安装的模组，查看说明，|并进入支持配置的模组设置。",
        ),
        "Jade" => (
            "信息显示",
            "crystal",
            "显示准星指向的方块、实体及其所属模组，|便于识别物品和查看状态。",
        ),
        "Create" => (
            "机械建造",
            "cog",
            "用齿轮、传动轴和动力装置搭建自动化机械。",
        ),
        "Flywheel" => ("渲染支持", "iris", "为机械结构和动态方块提供渲染支持。"),
        "JEI" => ("配方查询", "grid", "在物品栏旁查看物品的合成方式和用途。"),
        "Embeddium" => ("渲染优化", "layers", "改善区块和复杂场景的渲染效率。"),
        "FerriteCore" => ("内存优化", "bolt", "减少重复数据带来的内存占用。"),
        "Waystones" => (
            "世界探索",
            "crystal",
            "在世界各地设置传送石，往返于已激活的|地点。",
        ),
        "FramedBlocks" => ("建筑装饰", "stack", "为不同形状的框架方块填充自选材质。"),
        "Lemon UI" => (
            "界面主题",
            "grid",
            "以纸白、墨黑和柠檬黄重新组织游戏菜单|与物品栏的视觉层级。",
        ),
        "Clear Glass" => (
            "方块材质",
            "layers",
            "减少玻璃边缘的纹理干扰，改善大面积|玻璃窗的通透感。",
        ),
        "Soft Light" => (
            "自然光照",
            "iris",
            "用柔和的环境光与细腻的阴影表现昼夜变化。",
        ),
        "Daybreak" => (
            "日出光照",
            "bolt",
            "在日出和日落时加入偏暖的光照与柔和薄雾。",
        ),
        "AppleSkin" => (
            "信息显示",
            "crystal",
            "在食物提示和饥饿条中显示饱和度信息。",
        ),
        "Mouse Tweaks" => ("界面工具", "grid", "通过鼠标拖动和滚轮快速整理物品。"),
        "Cloth Config" => ("前置依赖", "stack", "为模组提供统一的图形化配置界面。"),
        "Paper White" => ("界面主题", "layers", "以浅色底板和清晰的文字简化游戏界面。"),
        "Warm Stone" => ("方块材质", "stack", "为石材增加暖色调和细颗粒纹理。"),
        "Sunroom" => ("室内光照", "iris", "增强日光进入室内时的漫反射效果。"),
        "Mist" => ("大气效果", "crystal", "为远处的山谷添加柔和的空气透视。"),
        _ => (
            CATEGORIES[category],
            ["stack", "layers", "iris"][category],
            "",
        ),
    }
}
fn extension(category: usize) -> &'static str {
    if category == 0 { ".jar" } else { ".zip" }
}
impl Item {
    fn read(dir: &Path, file: String, category: usize) -> Self {
        let data = metadata(&dir.join(&file), category).unwrap_or_default();
        let quilt = &data["quilt_loader"];
        let info = if quilt.is_object() {
            &quilt["metadata"]
        } else {
            &data
        };
        let stem = file
            .strip_suffix(".disabled")
            .unwrap_or(&file)
            .trim_end_matches(extension(category));
        let (base, number) = stem
            .char_indices()
            .find(|(i, c)| *c == '-' && stem[i + 1..].starts_with(|c: char| c.is_ascii_digit()))
            .map_or((stem, ""), |(i, _)| (&stem[..i], &stem[i + 1..]));
        let name = plain(
            info["name"]
                .as_str()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(base),
        );
        let version = plain(
            data["version"]
                .as_str()
                .or_else(|| quilt["version"].as_str())
                .unwrap_or(number),
        );
        let (group, glyph, caption) = presentation(&name, category);
        let description = if caption.is_empty() {
            plain(
                info["description"]
                    .as_str()
                    .or_else(|| data["pack"]["description"].as_str())
                    .or_else(|| data["pack"]["description"]["text"].as_str())
                    .unwrap_or(&file),
            )
        } else {
            caption.into()
        };
        let enabled = !file.ends_with(".disabled");
        Self {
            module: if category == 0 {
                graph::Mod::read(&data, &dir.join(&file))
            } else {
                Default::default()
            },
            file,
            name,
            version,
            group,
            glyph,
            description,
            enabled,
        }
    }
}

pub type Inventory = [Vec<Item>; 3];
pub fn scan_mods(root: &Path) -> Result<Vec<Item>> {
    Ok(scan_dirs(root, 1)?.into_iter().next().unwrap())
}
pub fn scan(root: &Path) -> Result<Inventory> {
    scan_dirs(root, DIRS.len())
}
fn scan_dirs(root: &Path, count: usize) -> Result<Inventory> {
    let mut inventory = Inventory::default();
    for (i, items) in inventory.iter_mut().take(count).enumerate() {
        let dir = root.join(DIRS[i]);
        let entries = match fs::read_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            other => other.with_context(|| format!("无法读取 {}", dir.display()))?,
        };
        let mut files = vec![];
        for entry in entries {
            let entry = entry?;
            let Ok(file) = entry.file_name().into_string() else {
                continue;
            };
            let base = file.strip_suffix(".disabled").unwrap_or(&file);
            if valid_id(&file) && base.ends_with(extension(i)) && entry.file_type()?.is_file() {
                files.push(file);
            }
        }
        *items = files
            .into_par_iter()
            .map(|file| Item::read(&dir, file, i))
            .collect();
        items.sort_by_cached_key(|m| (m.name.to_lowercase(), m.file.clone()));
    }
    Ok(inventory)
}

#[derive(Default)]
pub struct Browser {
    pub graph: bool,
    pub dependencies: graph::Graph,
    pub root: Option<PathBuf>,
    pub inventory: Inventory,
    pub category: usize,
    pub condition: usize,
    pub page: usize,
    pub query: String,
    pub pick: usize,
    pub searching: bool,
    pub loading: bool,
    pub focus_file: Option<String>,
}

impl Browser {
    pub fn analyze(&mut self) {
        self.dependencies = graph::Graph::build(&self.inventory[0]);
    }
    pub fn items(&self) -> &[Item] {
        &self.inventory[self.category]
    }
    pub fn selected(&self) -> Result<&Item> {
        self.items().get(self.pick).context("请重新选择资源")
    }
    pub fn reset(&mut self) {
        self.graph = false;
        self.condition = 0;
        self.query.clear();
        self.page = 0;
        self.pick = 0;
    }
    pub fn visible(&mut self) -> (Vec<usize>, usize) {
        if self.loading {
            return (vec![], 0);
        }
        let q = self.query.trim().to_lowercase();
        let rows: Vec<_> = self
            .items()
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                (self.condition == 0 || m.enabled == (self.condition == 1))
                    && (q.is_empty()
                        || m.name.to_lowercase().contains(&q)
                        || m.group.contains(&q)
                        || m.file.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        let pages = rows.len().div_ceil(6);
        self.page = self.page.min(pages.saturating_sub(1));
        let slice = &rows[self.page * 6..rows.len().min(self.page * 6 + 6)];
        if !slice.contains(&self.pick) {
            self.pick = slice.first().copied().unwrap_or(0)
        }
        (slice.to_vec(), pages)
    }
}

pub fn add(root: &Path, category: usize, path: &Path) -> Result<String> {
    let file = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| valid_id(s))
        .context("无效文件名")?;
    ensure!(
        file.ends_with(extension(category))
            && path.symlink_metadata().context("找不到来源文件")?.is_file(),
        "请选择 {} 文件",
        extension(category)
    );
    let mut input = File::open(path).context("无法读取来源文件")?;
    let dir = root.join(DIRS[category]);
    fs::create_dir_all(&dir).context("无法创建资源目录")?;
    let destination = dir.join(file);
    ensure!(!destination.try_exists()?, "已存在同名资源");
    ensure!(
        !dir.join(format!("{file}.disabled")).try_exists()?,
        "已存在同名停用资源"
    );
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).context("无法写入资源目录")?;
    std::io::copy(&mut input, &mut tmp).context("复制失败，请检查磁盘空间")?;
    let archive = ZipArchive::new(tmp.as_file()).context("文件不是有效的 JAR 或 ZIP")?;
    ensure!(!archive.is_empty(), "文件内容为空");
    drop(archive);
    ensure!(
        !dir.join(format!("{file}.disabled")).try_exists()?,
        "已存在同名停用资源"
    );
    tmp.persist_noclobber(destination)
        .context("无法添加，请检查同名文件或权限")?;
    Ok(file.into())
}

pub fn remove(root: &Path, category: usize, file: &str) -> Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    let dir = root.join(DIRS[category]);
    let trash = root.join(".lemon-removed").join(DIRS[category]);
    ensure!(
        valid_id(file) && dir.join(file).symlink_metadata()?.is_file(),
        "请选择普通文件"
    );
    fs::create_dir_all(&trash)?;
    renameat_with(
        File::open(dir)?,
        file,
        File::open(trash)?,
        file,
        RenameFlags::NOREPLACE,
    )
    .context("无法移除，请检查备份目录或权限")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::toggle_resource;
    use std::{io::Write, os::unix::fs::symlink};

    fn archive(path: &Path, entry: &str, data: &str) -> Result<()> {
        let mut zip = zip::ZipWriter::new(File::create(path)?);
        zip.start_file(entry, zip::write::SimpleFileOptions::default())?;
        zip.write_all(data.as_bytes())?;
        zip.finish()?;
        Ok(())
    }

    #[test]
    fn bundled_fabric_modules_provide_dependencies_without_extraction() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("mods");
        fs::create_dir(&dir)?;
        let inner = root.path().join("inner.jar");
        archive(&inner, "fabric.mod.json", r#"{"id":"api-part"}"#)?;
        let mut z = zip::ZipWriter::new(File::create(dir.join("provider.jar"))?);
        z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())?;
        z.write_all(br#"{"id":"api","jars":[{"file":"nested/inner.jar"}]}"#)?;
        z.start_file("nested/inner.jar", zip::write::SimpleFileOptions::default())?;
        z.write_all(&fs::read(inner)?)?;
        z.finish()?;
        archive(
            &dir.join("client.jar"),
            "fabric.mod.json",
            r#"{"id":"client","depends":{"api-part":"*"}}"#,
        )?;
        let g = graph::Graph::build(&scan_mods(root.path())?);
        assert_eq!(g.edges.len(), 1);
        assert!(g.missing.is_empty());
        assert!(!dir.join("nested").exists());
        Ok(())
    }
    #[test]
    fn required_edges_are_ordered_and_recomputed_after_toggle() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("mods");
        fs::create_dir(&dir)?;
        archive(
            &dir.join("a.jar"),
            "fabric.mod.json",
            r#"{"id":"a","depends":{"alias":"*","minecraft":"1","java":"17","off":"*"},"suggests":{"optional":"*"} }"#,
        )?;
        archive(
            &dir.join("off.jar.disabled"),
            "fabric.mod.json",
            r#"{"id":"off"}"#,
        )?;
        archive(
            &dir.join("b.jar"),
            "quilt.mod.json",
            r#"{"quilt_loader":{"id":"b","provides":["alias"],"depends":[{"id":"c","versions":">=2"},{"id":"unused","optional":true}]}}"#,
        )?;
        archive(
            &dir.join("c.jar"),
            "META-INF/neoforge.mods.toml",
            r#"
[[mods]]
modId="c"
[[dependencies.c]]
modId="missing"
type="required"
versionRange="[3,)"
[[dependencies.c]]
modId="other"
type="optional"
[[dependencies.c]]
modId="server"
side="SERVER"
mandatory=true
"#,
        )?;
        let analyze = || -> Result<_> { Ok(graph::Graph::build(&scan_mods(root.path())?)) };
        let g = analyze()?;
        assert_eq!(g.edges.len(), 4);
        assert_eq!(g.edges[0].range, "[3,)");
        assert_eq!(g.edges[1].to, "c");
        assert!(g.disabled.contains("off"));
        assert_eq!(g.missing.into_iter().collect::<Vec<_>>(), ["missing"]);
        toggle_resource(&dir, "off.jar.disabled")?;
        archive(
            &dir.join("missing.jar"),
            "fabric.mod.json",
            r#"{"id":"missing","depends":{"a":"*"}}"#,
        )?;
        let g = analyze()?;
        assert!(g.missing.is_empty() && g.disabled.is_empty());
        assert!(g.edges.iter().any(|e| e.status == "循环"));
        Ok(())
    }
    #[test]
    fn forge_manifests_identify_downloaded_mods() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for entry in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
            let file = tmp.path().join("demo-1.1.jar");
            archive(
                &file,
                entry,
                r#"modLoader = "javafml"
[[mods]]
modId="demo"
description="Fixture"
displayName="Test Mod"
version="${file.jarVersion}"
"#,
            )?;
            assert_eq!(metadata(&file, 0).unwrap()["id"], "demo");
            let item = Item::read(tmp.path(), "demo-1.1.jar".into(), 0);
            assert_eq!(item.name, "Test Mod");
            assert_eq!(item.version, "1.1");
            assert_eq!(item.description, "Fixture");
        }
        Ok(())
    }

    #[test]
    fn local_files_are_never_overwritten_or_extracted() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let file = root.join("demo.jar");
        archive(
            &file,
            "fabric.mod.json",
            r#"{"name":"Test & <Mod>","version":"1.2","description":"hi\u0000!"}"#,
        )?;
        add(root, 0, &file)?;
        assert!(add(root, 0, &file).is_err());
        assert!(add(root, 1, &file).is_err());
        let dir = root.join("mods");
        symlink(&file, dir.join("linked.jar"))?;
        assert!(toggle_resource(&dir, "linked.jar").is_err());
        assert!(remove(root, 0, "linked.jar").is_err());
        toggle_resource(&dir, "demo.jar")?;
        assert!(add(root, 0, &file).is_err());
        let files = scan(root)?;
        assert_eq!(files[0].len(), 1);
        let item = &files[0][0];
        assert_eq!(item.name, "Test & <Mod>");
        assert_eq!(item.version, "1.2");
        assert_eq!(item.description, "hi !");
        assert!(!item.enabled);
        remove(root, 0, &item.file)?;
        assert!(scan(root)?[0].is_empty());
        let backup = root.join(".lemon-removed/mods/demo.jar.disabled");
        assert_eq!(fs::read(backup)?, fs::read(&file)?);
        add(root, 0, &file)?;
        toggle_resource(&dir, "demo.jar")?;
        assert!(remove(root, 0, &item.file).is_err());
        assert_eq!(fs::read(dir.join(&item.file))?, fs::read(&file)?);
        fs::write(root.join("bad.zip"), b"not a zip")?;
        assert!(add(root, 1, &root.join("bad.zip")).is_err());
        assert!(!root.join("resourcepacks/bad.zip").exists());
        Ok(())
    }

    #[test]
    fn filter_paged_archives_and_switch_categories() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let packs = root.join("resourcepacks");
        fs::create_dir_all(&packs)?;
        for i in 1..=7 {
            archive(
                &packs.join(format!("pack{i}-1.5.zip")),
                "pack.mcmeta",
                r#"{"pack":{"description":{"text":"Test pack"}}}"#,
            )?;
        }
        toggle_resource(&packs, "pack7-1.5.zip")?;
        let mut browser = Browser {
            inventory: scan(root)?,
            category: 1,
            page: 1,
            ..Default::default()
        };
        assert_eq!(browser.visible(), (vec![6], 2));
        assert_eq!(browser.selected()?.version, "1.5");
        assert_eq!(browser.selected()?.description, "Test pack");
        browser.condition = 2;
        assert_eq!(browser.visible(), (vec![6], 1));
        assert_eq!(browser.page, 0);
        browser.query = "PACK3".into();
        assert_eq!(browser.visible(), (vec![], 0));
        browser.condition = 0;
        assert_eq!(browser.visible(), (vec![2], 1));
        browser.category = 2;
        browser.reset();
        assert_eq!(browser.visible(), (vec![], 0));
        assert!(browser.selected().is_err());
        Ok(())
    }
}
