use crate::memory::Memory;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub const IDS: [&str; 3] = ["alpine", "sakura", "factory"];

pub const NAMES: [&str; 3] = ["高山生存", "樱庭物语", "机械工坊"];
pub const SIZES: [&str; 5] = [
    "1280 × 720",
    "1600 × 900",
    "1920 × 1080",
    "2560 × 1440",
    "全屏",
];
pub const VANILLA: [&str; 3] = ["1.21.4", "1.21.1", "1.20.1"];

fn default_size() -> String {
    SIZES[2].into()
}

#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct Tuning {
    pub initial_heap: bool,
    pub g1: bool,
    pub dedup: bool,
    pub parallel_refs: bool,
    pub backup_log: bool,
    pub check_mods: bool,
    pub snapshot: bool,
    pub crac: bool,
    pub crac_trace: bool,
    pub preheat: bool,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Global {
    pub tuning: Tuning,
    pub options: crate::game::options::Options,
}

const COMMON: [&str; 7] = ["heap", "g1", "dedup", "refs", "log", "check", "snapshot"];
impl Tuning {
    fn flag(&mut self, key: &str) -> &mut bool {
        match key {
            "heap" => &mut self.initial_heap,
            "g1" => &mut self.g1,
            "dedup" => &mut self.dedup,
            "refs" => &mut self.parallel_refs,
            "log" => &mut self.backup_log,
            "check" => &mut self.check_mods,
            "snapshot" => &mut self.snapshot,
            _ => unreachable!("not a common setting"),
        }
    }
    pub fn get(mut self, key: &str) -> bool {
        *self.flag(key)
    }
    pub fn change(&mut self, key: &str, value: bool) {
        *self.flag(key) = value;
        match key {
            "g1" if !value => self.dedup = false,
            "dedup" if value => self.g1 = true,
            "snapshot" if value => {
                self.crac = false;
                self.preheat = false;
            }
            _ => (),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Profile {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub jdk: Option<u64>,
    pub memory: Memory,
    #[serde(default)]
    pub tuning: Tuning,
    #[serde(default)]
    pub options: crate::game::options::Options,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub(crate) disabled: std::collections::BTreeSet<String>,
    pub isolated: bool,
    // Some launchers keep saves alongside the version metadata.
    #[serde(default)]
    pub version_dir: bool,
    #[serde(skip)]
    pub detected: Option<Detected>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_played: u64,
    #[serde(default = "default_size")]
    pub resolution: String,
    #[serde(default = "default_size")]
    pub windowed: String,
}

impl Profile {
    pub fn new(version: &str) -> Self {
        Self {
            id: 0,
            name: String::new(),
            version: version.into(),
            jdk: None,
            memory: Memory::preset(0),
            tuning: Default::default(),
            options: Default::default(),
            disabled: Default::default(),
            isolated: true,
            version_dir: false,
            detected: None,
            favorite: false,
            last_played: 0,
            resolution: default_size(),
            windowed: default_size(),
        }
    }
    pub fn overrides(&self, key: &str) -> bool {
        self.disabled.contains(key)
            || if COMMON.contains(&key) {
                self.tuning.get(key)
            } else {
                self.options.has(key)
            }
    }
    pub fn effective(&self, global: &Global) -> Self {
        let mut p = self.clone();
        for key in COMMON {
            if !self.overrides(key) {
                *p.tuning.flag(key) = global.tuning.get(key);
            }
        }
        if self.tuning.dedup && !self.disabled.contains("g1") {
            p.tuning.g1 = true;
        }
        if !p.tuning.g1 {
            p.tuning.dedup = false;
        }
        if p.tuning.crac {
            p.tuning.snapshot = false;
        }
        p.options.inherit(&global.options, &self.disabled);
        if (self.options.has("width") || self.options.has("height"))
            && !self.options.has("original")
        {
            p.options.reset_original();
        }
        p
    }
    pub fn change_option(&mut self, key: &str, value: &str) -> Result<()> {
        self.options.set(key, value)?;
        self.disabled.remove(key);
        if value.trim().is_empty() {
            self.disabled.insert(key.to_owned());
        }

        Ok(())
    }
    pub fn change_flag(&mut self, key: &str, on: bool) {
        self.tuning.change(key, on);
        self.disabled.remove(key);
        if !on {
            self.disabled.insert(key.into());
        }
        if key == "dedup" && on {
            self.disabled.remove("g1");
        }
        if key == "g1" && !on {
            self.disabled.remove("dedup");
        }
    }
    pub fn inherit_key(&mut self, key: &str) -> Result<()> {
        self.disabled.remove(key);
        if COMMON.contains(&key) {
            *self.tuning.flag(key) = false;
        } else {
            self.options.set(key, "")?;
        }
        Ok(())
    }
    pub fn inherit_all(&mut self) {
        self.disabled.clear();
        self.options = Default::default();
        for key in COMMON {
            *self.tuning.flag(key) = false;
        }
    }
    pub fn override_size(&mut self) {
        self.options.reset_window();
        self.disabled
            .extend(["width", "height", "original"].map(String::from));
    }
    pub fn heap(&self) -> Memory {
        self.options.heap(self.memory)
    }
    pub fn window_label(&self) -> String {
        if self.options.has("original") {
            return "游戏默认".into();
        }
        if let Some((w, h)) = self.resolution.split_once(" × ") {
            return format!(
                "{} × {}",
                self.options.get("width").unwrap_or(w),
                self.options.get("height").unwrap_or(h)
            );
        }
        self.resolution.clone()
    }
    pub fn key(&self) -> String {
        IDS.get(self.id as usize - 1)
            .map_or_else(|| format!("profile-{}", self.id), |key| key.to_string())
    }
    pub fn loader(&self) -> &'static str {
        if let Some(info) = &self.detected
            && info.id == self.version
            && let Some(name) = info.loader
        {
            return name;
        }
        let version = self.version.to_lowercase();
        ["NeoForge", "Forge", "Fabric", "Quilt"]
            .into_iter()
            .find(|s| version.contains(&s.to_lowercase()))
            .unwrap_or("原版")
    }
    pub fn game_version(&self) -> &str {
        if let Some(info) = &self.detected
            && info.id == self.version
            && let Some(parent) = &info.parent
        {
            return parent;
        }
        for prefix in ["fabric-loader-", "quilt-loader-"] {
            if let Some(rest) = self.version.strip_prefix(prefix)
                && let Some((_, game)) = rest.split_once('-')
            {
                return game;
            }
        }
        self.version
            .split(['-', '_'])
            .find(|s| s.starts_with("1."))
            .unwrap_or(&self.version)
    }
    pub fn base_version(&self, root: &Path) -> String {
        let mut version = self.version.clone();
        for _ in 0..12 {
            let Ok(data) = metadata(root, &version) else {
                return self.game_version().into();
            };
            let Some(parent) = data["inheritsFrom"].as_str() else {
                break;
            };
            version = parent.to_string();
        }
        version
    }
    pub fn java(&self, root: &Path) -> Option<u64> {
        let mut version = self.version.clone();
        for _ in 0..=8 {
            let data = metadata(root, &version).ok();
            if let Some(major) = data
                .as_ref()
                .and_then(|v| v["javaVersion"]["majorVersion"].as_u64())
            {
                return Some(major);
            }
            match version.as_str() {
                "1.21.4" | "1.21.1" => return Some(21),
                "1.20.1" => return Some(17),
                _ => version = data?["inheritsFrom"].as_str()?.to_owned(),
            }
        }
        None
    }
    pub fn valid(&self) -> Result<()> {
        ensure!(
            valid_id(&self.name) && !self.name.trim().is_empty() && self.name.chars().count() <= 24,
            "名称需为 1 至 24 个字符，不能包含路径符号"
        );
        ensure!(
            valid_id(&self.version) && self.version.len() <= 255,
            "无效版本号"
        );
        self.memory.validate()?;
        ensure!(
            SIZES.contains(&self.resolution.as_str())
                && SIZES[..4].contains(&self.windowed.as_str()),
            "无效窗口大小"
        );
        Ok(())
    }
    pub fn export(&self, root: &Path) -> Result<PathBuf> {
        let dir = root.join("exports");
        fs::create_dir_all(&dir)?;
        let mut file = tempfile::Builder::new()
            .prefix(&format!("{}-", self.key()))
            .suffix(".lemon.json")
            .tempfile_in(dir)?;
        serde_json::to_writer_pretty(
            &mut file,
            &serde_json::json!({
                "format":"cocktail-lemon-instance","schema":1,"instance":{
                    "name":self.name, "art":0, "version":self.version,"loader":self.loader(),
                    "java":self.java(root),"ram":self.memory,"tuning":self.tuning,"resolution":self.resolution,"mods":[],"disabled":[]
                }
            }),
        )?;
        let (_, path) = file.keep()?;
        Ok(path)
    }
    pub fn import(path: &Path, versions: &[String]) -> Result<Self> {
        use std::io::Read;
        ensure!(
            path.is_file() && fs::metadata(path)?.len() <= 1_048_576,
            "请选择 1 MB 以内的 JSON 配置文件"
        );
        let doc: Value = serde_json::from_reader(fs::File::open(path)?.take(1_048_577))
            .context("无法解析配置文件")?;
        ensure!(
            doc["format"] == "cocktail-lemon-instance" && doc["schema"] == 1,
            "请选择 Lemon 导出的配置"
        );
        let cfg = &doc["instance"];
        let mut p = Self::new(cfg["version"].as_str().context("缺少版本")?);
        p.name = cfg["name"].as_str().context("缺少实例名称")?.trim().into();
        if let Some(v) = cfg.get("tuning") {
            p.tuning = serde_json::from_value(v.clone())?;
            p.tuning.preheat = false; // Imported packs cannot opt into automatic execution.
        }
        p.memory = serde_json::from_value(cfg["ram"].clone()).context("无效内存配置")?;
        p.resolution = cfg["resolution"].as_str().context("缺少窗口大小")?.into();
        p.valid()?;
        if cfg["loader"] != p.loader() {
            p.version = versions
                .iter()
                .find(|v| v.contains(&p.version) && cfg["loader"] == Profile::new(v).loader())
                .context("未找到对应版本的本地加载器")?
                .clone();
        }
        ensure!(
            p.loader() == "原版" || versions.contains(&p.version),
            "请先安装对应版本的加载器"
        );
        Ok(p)
    }
}

fn yes() -> bool {
    true
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Settings {
    #[serde(default)]
    pub global: Global,
    pub current: usize,
    #[serde(default)]
    pub setup_done: bool,
    #[serde(default)]
    pub player: Option<String>,
    #[serde(default = "yes")]
    pub isolate_new: bool,
    #[serde(default)]
    pub hidden_versions: Vec<String>,
    pub dark: bool,
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub next_id: u32,
    #[serde(default = "yes")]
    pub remember: bool,
    #[serde(default = "yes")]
    pub unread: bool,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default)]
    pub default_grid: bool,
    #[serde(default)]
    pub default_sort: usize,
    #[serde(default)]
    pub download_source: crate::install::Source,
}

pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control)
}

pub fn metadata(root: &Path, id: &str) -> Result<Value> {
    ensure!(valid_id(id), "无效版本号");
    let dir = root.join("versions").join(id);
    ensure!(
        !dir.join(".lemon-incomplete").exists(),
        "版本 {id} 未安装完整"
    );
    let data: Value = serde_json::from_slice(&fs::read(dir.join(format!("{id}.json")))?)?;
    ensure!(data["id"] == id, "版本目录与 JSON 不匹配");
    ensure!(
        dir.join(format!("{id}.jar")).is_file()
            || data["inheritsFrom"].as_str().is_some_and(valid_id),
        "缺少客户端 JAR"
    );
    Ok(data)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    id: String,
    parent: Option<String>,
    loader: Option<&'static str>,
    date: String,
}
fn detect_loader(data: &Value) -> Option<&'static str> {
    let main = data["mainClass"].as_str().unwrap_or("");
    let libs: Vec<_> = data["libraries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["name"].as_str())
        .collect();
    for (name, group, artifact) in [
        ("Quilt", "org.quiltmc.", "org.quiltmc:quilt-loader:"),
        ("Fabric", "net.fabricmc.", "net.fabricmc:fabric-loader:"),
        ("NeoForge", "net.neoforged.", "net.neoforged:neoforge:"),
        (
            "NeoForge",
            "net.neoforged.",
            "net.neoforged.fancymodloader:loader:",
        ),
        ("Forge", "net.minecraftforge.", "net.minecraftforge:forge:"),
    ] {
        if main.starts_with(group) || libs.iter().any(|lib| lib.starts_with(artifact)) {
            return Some(name);
        }
    }
    None
}
fn scan_versions(root: &Path) -> Result<Vec<Detected>> {
    let entries = match fs::read_dir(root.join("versions")) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        other => other?,
    };
    let mut entries_by_id = std::collections::HashMap::new();
    for entry in entries {
        let Ok(id) = entry?.file_name().into_string() else {
            continue;
        };
        if id.trim().is_empty() {
            continue;
        }
        if let Ok(v) = metadata(root, &id) {
            entries_by_id.insert(
                id.clone(),
                Detected {
                    id,
                    parent: v["inheritsFrom"].as_str().map(String::from),
                    loader: detect_loader(&v),
                    date: v["releaseTime"].as_str().unwrap_or("").into(),
                },
            );
        }
    }
    // Check ancestry from memory, including cycles and incomplete parents.
    let mut out = vec![];
    for item in entries_by_id.values() {
        let mut current = item;
        for _ in 0..12 {
            let Some(id) = current.parent.as_ref() else {
                out.push(item.clone());
                break;
            };
            let Some(next) = entries_by_id.get(id) else {
                break;
            };
            current = next;
        }
    }
    out.sort_unstable_by(|a, b| (&b.date, &b.id).cmp(&(&a.date, &a.id)));
    Ok(out)
}
pub fn installed(root: &Path) -> Result<Vec<String>> {
    Ok(scan_versions(root)?.into_iter().map(|v| v.id).collect())
}

impl Settings {
    pub fn load(root: &Path) -> Result<Self> {
        Ok(Self::load_with_versions(root)?.0)
    }
    pub fn load_with_versions(root: &Path) -> Result<(Self, Vec<String>)> {
        match fs::read(root.join("lemon.json")) {
            Ok(bytes) => {
                let mut state: Self =
                    serde_json::from_slice(&bytes).context("无法解析 lemon.json")?;
                // Legacy three-slot settings used the array index as the directory key.
                if state.next_id == 0 {
                    ensure!(state.profiles.len() == 3, "无效旧版实例库");
                    for (i, p) in state.profiles.iter_mut().enumerate() {
                        p.id = (i + 1) as u32;
                        p.name = NAMES[i].into();
                        p.favorite = i == 0;
                    }
                    state.next_id = 4;
                }
                // Older profiles could request 32 GiB even on smaller machines.
                for profile in &mut state.profiles {
                    profile.memory = profile.memory.min(Memory::maximum());
                }
                state.validate()?;
                let versions = state.discover(root)?;
                Ok((state, versions))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let mut state = Self {
                    global: Default::default(),
                    current: 0,
                    setup_done: false,
                    player: None,
                    isolate_new: true,
                    hidden_versions: vec![],
                    dark: false,
                    profiles: vec![],
                    next_id: 4,
                    remember: true,
                    unread: true,
                    reduce_motion: false,
                    default_grid: false,
                    default_sort: 0,
                    download_source: Default::default(),
                };
                let versions = state.discover(root)?;
                Ok((state, versions))
            }
            Err(e) => Err(e.into()),
        }
    }
    // Do not recreate a removed card, or turn a loader's base JAR into a second instance.
    pub fn refresh_metadata(&mut self, root: &Path) -> Result<Vec<String>> {
        let versions = scan_versions(root)?;
        for profile in &mut self.profiles {
            profile.detected = versions.iter().find(|v| v.id == profile.version).cloned();
        }
        Ok(versions.into_iter().map(|v| v.id).collect())
    }

    pub fn discover(&mut self, root: &Path) -> Result<Vec<String>> {
        let versions = scan_versions(root)?;
        let parents: std::collections::HashSet<_> =
            versions.iter().filter_map(|v| v.parent.as_ref()).collect();
        let selected = self.current;
        for profile in &mut self.profiles {
            profile.detected = versions.iter().find(|v| v.id == profile.version).cloned();
        }
        for info in &versions {
            let id = &info.id;
            if parents.contains(id)
                || self.hidden_versions.contains(id)
                || self.profiles.iter().any(|p| p.version == *id)
            {
                continue;
            }
            let mut p = Profile::new(id);
            p.detected = Some(info.clone());
            p.name = if p.loader() == "原版" {
                id.clone()
            } else {
                format!("{} {}", p.loader(), p.game_version())
            };
            p.name = p.name.chars().take(24).collect();
            let folder = root.join("versions").join(id);
            p.version_dir = ["mods", "saves", "options.txt"]
                .iter()
                .any(|file| folder.join(file).exists());
            p.isolated = p.version_dir;
            self.insert(p, true)?;
        }
        self.current = selected;
        Ok(versions.into_iter().map(|v| v.id).collect())
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.default_sort < 4 && self.current < self.profiles.len().max(1),
            "无效实例"
        );
        for (i, p) in self.profiles.iter().enumerate() {
            p.valid()?;
            ensure!(
                p.id > 0
                    && p.id < self.next_id
                    && !self.profiles[..i]
                        .iter()
                        .any(|q| q.id == p.id || q.name.to_lowercase() == p.name.to_lowercase()),
                "实例名称或编号重复"
            );
        }
        Ok(())
    }
    pub fn index(&self, key: &str) -> Result<usize> {
        self.profiles
            .iter()
            .position(|p| p.key() == key)
            .context("找不到指定实例")
    }
    pub fn insert(&mut self, mut p: Profile, auto: bool) -> Result<()> {
        let base = p.name.trim().to_string();
        p.name = base.clone();
        p.valid()?;
        let mut n = 1;
        while self
            .profiles
            .iter()
            .any(|q| q.name.to_lowercase() == p.name.to_lowercase())
        {
            ensure!(auto, "已有同名实例");
            let tag = if n == 1 {
                " 副本".to_string()
            } else {
                format!(" 副本 {n}")
            };
            p.name = base
                .chars()
                .take(24 - tag.chars().count())
                .collect::<String>()
                + &tag;
            n += 1;
        }
        p.id = self.next_id;
        self.next_id = self.next_id.checked_add(1).context("实例编号超限")?;
        p.last_played = 0;
        p.favorite = false;
        self.current = self.profiles.len();
        self.profiles.push(p);
        Ok(())
    }
    pub fn remove(&mut self, i: usize) {
        let removed = self.profiles.remove(i);
        if !self.hidden_versions.contains(&removed.version) {
            self.hidden_versions.push(removed.version);
        }
        if i < self.current {
            self.current -= 1
        }
        self.current = self.current.min(self.profiles.len().saturating_sub(1));
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        self.validate()?;
        fs::create_dir_all(root)?;
        let mut tmp = NamedTempFile::new_in(root)?;
        serde_json::to_writer_pretty(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(root.join("lemon.json"))?;
        Ok(())
    }

    pub fn directory(&self, root: &Path, index: usize) -> PathBuf {
        let p = &self.profiles[index];
        if p.isolated && p.version_dir {
            root.join("versions").join(&p.version)
        } else if p.isolated {
            root.join("instances")
                .join(self.profiles[index].key())
                .join(".minecraft")
        } else {
            root.to_owned()
        }
    }
}

/// Toggle only regular resource files. Never overwrite a second copy or a symlink.
pub fn toggle_resource(directory: &Path, name: &str) -> Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    ensure!(valid_id(name), "无效文件名");
    let target = if let Some(base) = name.strip_suffix(".disabled") {
        ensure!(
            base.ends_with(".jar") || base.ends_with(".zip"),
            "请选择 JAR 或 ZIP 文件"
        );
        base.to_owned()
    } else {
        ensure!(
            name.ends_with(".jar") || name.ends_with(".zip"),
            "请选择 JAR 或 ZIP 文件"
        );
        format!("{name}.disabled")
    };
    ensure!(
        directory.join(name).symlink_metadata()?.is_file(),
        "只能切换普通资源文件"
    );
    let dir = fs::File::open(directory)?;
    renameat_with(&dir, name, &dir, target, RenameFlags::NOREPLACE)
        .context("无法切换资源，请检查同名文件或权限")?;
    Ok(())
}

#[cfg(test)]
pub fn fixture(root: &Path) -> Result<Settings> {
    let mut state = Settings::load(root)?;
    state.profiles = VANILLA
        .iter()
        .enumerate()
        .map(|(i, v)| Profile {
            id: (i + 1) as u32,
            name: NAMES[i].into(),
            memory: Memory::preset((i + 1) as u32),
            favorite: i == 0,
            isolated: false,
            ..Profile::new(v)
        })
        .collect();
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn global_and_local_launch_settings_survive_restart() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut state = fixture(tmp.path())?;
        state.global.options.set("auto", "1")?;
        state.global.options.set("width", "1024")?;
        state.global.options.set("server", "example.org")?;
        state.global.tuning.change("snapshot", true);
        state.global.tuning.change("dedup", true);
        state.profiles[0].tuning.backup_log = true;
        let p = &mut state.profiles[0];
        p.change_option("width", "1440")?;
        p.change_option("auto", "")?;
        p.change_option("world", "My World")?;
        p.change_flag("g1", false);
        p.tuning.crac = true;
        state.save(tmp.path())?;
        let mut state = Settings::load(tmp.path())?;
        let g = &mut state.global;
        let other = state.profiles[1].effective(g);
        assert!(other.options.has("auto") && other.tuning.snapshot && other.tuning.dedup);
        assert_eq!(other.options.get("width"), Some("1024"));
        let p = &mut state.profiles[0];
        let local = p.effective(g);
        assert!(local.tuning.backup_log && !local.tuning.g1 && !local.tuning.dedup);
        assert!(
            !local.options.has("auto") && !local.tuning.snapshot && !local.options.has("server")
        );
        assert_eq!(local.options.get("world"), Some("My World"));
        g.options.set("width", "1600")?;
        assert_eq!(p.effective(g).options.get("width"), Some("1440"));
        p.inherit_key("width")?;
        assert_eq!(p.effective(g).options.get("width"), Some("1600"));
        p.inherit_all();
        let restored = p.effective(g);
        assert!(restored.tuning.crac && restored.tuning.dedup && !restored.tuning.backup_log);
        assert_eq!(restored.options, g.options);
        Ok(())
    }

    #[test]
    fn round_trip_and_reject_invalid_update() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut state = fixture(root)?;
        state.profiles[1].isolated = true;
        state.profiles[1].memory = Memory::limited(73);
        state.profiles[1].windowed = SIZES[0].into();
        state.profiles[1].resolution = "全屏".into();
        state.reduce_motion = true;
        state.default_grid = true;
        state.default_sort = 2;
        state.download_source = crate::install::Source::Bmclapi;
        state.current = 1;
        state.save(root)?;
        assert_eq!(Settings::load(root)?, state);
        assert_eq!(
            state.directory(root, 1),
            root.join("instances/sakura/.minecraft")
        );
        assert_eq!(state.directory(root, 0), root);
        state.profiles[1].version = "../bad".into();
        assert!(state.save(root).is_err());
        assert_eq!(Settings::load(root)?.profiles[1].version, "1.21.1");
        Ok(())
    }
    #[test]
    fn real_instances_only_and_no_resurrection() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        assert!(Settings::load(root)?.profiles.is_empty());
        for (id, parent) in [
            ("base", None),
            ("custom", Some("base")),
            ("bad", Some("absent")),
            ("cycle", Some("cycle")),
        ] {
            let dir = root.join("versions").join(id);
            fs::create_dir_all(&dir)?;
            if parent.is_none() {
                fs::write(dir.join("base.jar"), [])?;
            } else {
                fs::create_dir_all(dir.join("saves"))?;
            }
            fs::write(dir.join(format!("{id}.json")),serde_json::json!({
                "id":id,"inheritsFrom":parent,"mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient"
            }).to_string())?;
        }
        let mut state = Settings::load(root)?;
        assert_eq!(state.profiles.len(), 1);
        assert_eq!(state.profiles[0].loader(), "Fabric");
        assert_eq!(state.profiles[0].game_version(), "base");
        assert_eq!(state.directory(root, 0), root.join("versions/custom"));
        state.remove(0);
        state.save(root)?;
        assert!(Settings::load(root)?.profiles.is_empty());
        assert!(root.join("versions/custom/saves").is_dir());
        Ok(())
    }
    #[test]
    fn skip_partial_and_broken_versions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for id in ["ok", "partial", "broken"] {
            let dir = tmp.path().join("versions").join(id);
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(format!("{id}.jar")), [])?;
            fs::write(
                dir.join(format!("{id}.json")),
                format!(r#"{{"id":"{id}"}}"#),
            )?;
            if id == "partial" {
                fs::write(dir.join(".lemon-incomplete"), [])?;
            }
            if id == "broken" {
                fs::write(dir.join("broken.json"), "{")?;
            }
        }
        assert_eq!(installed(tmp.path())?, ["ok"]);
        Ok(())
    }
}

#[cfg(test)]
mod library_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn migration_preserves_paths_and_removal_never_reuses_ids() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let legacy = json!({"current":1,"dark":true,"profiles":VANILLA.map(|version|json!({"version":version,"memory":7,"isolated":true}))});
        fs::write(root.join("lemon.json"), legacy.to_string())?;
        let mut state = Settings::load(root)?;
        let dir = state.directory(root, 1);
        assert_eq!(dir, root.join("instances/sakura/.minecraft"));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("save"), "keep")?;
        state.remove(0);
        assert_eq!(state.index("sakura")?, 0);
        assert_eq!(state.directory(root, 0), dir);
        assert_eq!(state.profiles[state.current].memory, Memory::limited(70));
        let copy = state.profiles[0].clone();
        state.remove(0);
        state.remove(0);
        state.save(root)?;
        assert!(Settings::load(root)?.profiles.is_empty());
        state.insert(copy, false)?;
        assert_eq!(state.index("profile-4")?, 0);
        assert_ne!(state.directory(root, 0), dir);
        assert_eq!(fs::read_to_string(dir.join("save"))?, "keep");
        Ok(())
    }

    #[test]
    fn portable_config_round_trip_and_unique_copy() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut state = fixture(tmp.path())?;
        state.profiles[0].memory = Memory::limited(27);
        let file = state.profiles[0].export(tmp.path())?;
        let imported = Profile::import(&file, &[])?;
        assert!(imported.isolated);
        assert_eq!(imported.memory, state.profiles[0].memory);
        assert_eq!(imported.version, state.profiles[0].version);
        assert!(state.insert(imported.clone(), false).is_err());
        state.insert(imported, true)?;
        assert_eq!(state.profiles[3].name, "高山生存 副本");
        let mut invalid: Value = serde_json::from_slice(&fs::read(&file)?)?;
        invalid["instance"]["version"] = json!("../bad");
        fs::write(&file, invalid.to_string())?;
        assert!(Profile::import(&file, &[]).is_err());
        Ok(())
    }

    #[test]
    fn mod_toggle_preserves_contents_and_refuses_collisions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let path = root.join("demo.jar");
        fs::write(&path, "on")?;
        toggle_resource(root, "demo.jar")?;
        let disabled = root.join("demo.jar.disabled");
        assert!(!path.exists());
        assert_eq!(fs::read_to_string(&disabled)?, "on");
        fs::write(&path, "other")?;
        assert!(toggle_resource(root, "demo.jar.disabled").is_err());
        assert_eq!(fs::read_to_string(&path)?, "other");
        assert_eq!(fs::read_to_string(&disabled)?, "on");
        assert!(toggle_resource(root, "../demo.jar").is_err());
        Ok(())
    }
}
