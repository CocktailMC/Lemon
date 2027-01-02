pub(crate) mod affinity;
pub(crate) mod crac;
pub(crate) mod options;
mod snapshot;
use crate::profiles::{metadata, valid_id};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::Value;
use snapshot::Snapshot;
use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Component, Path, PathBuf},
    process::Command,
};

pub fn validate_alias(name: &str) -> Result<()> {
    ensure!(
        (3..=16).contains(&name.len())
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
        "无效玩家名"
    );
    Ok(())
}

// Mojang's last matching rule wins. This launcher uses no optional game features.
pub fn allowed(item: &Value) -> Result<bool> {
    let Some(rules) = item.get("rules").or_else(|| item.get("compatibilityRules")) else {
        return Ok(true);
    };
    let mut allow = false;
    for rule in rules.as_array().context("无效版本规则")? {
        let os = &rule["os"];
        if os["name"].as_str().is_some_and(|s| s != "linux") {
            continue;
        }
        if let Some(pattern) = os["arch"].as_str() {
            let arch = match std::env::consts::ARCH {
                "x86_64" => "amd64",
                other => other,
            };
            if !Regex::new(pattern)?.is_match(arch) {
                continue;
            }
        }
        if let Some(pattern) = os["version"].as_str()
            && !Regex::new(pattern)?
                .is_match(fs::read_to_string("/proc/sys/kernel/osrelease")?.trim())
        {
            continue;
        }
        if rule["features"]
            .as_object()
            .is_some_and(|m| m.values().any(|v| v != false))
        {
            continue;
        }
        allow = rule["action"] == "allow";
    }
    Ok(allow)
}

fn arguments(items: &Value) -> Result<Vec<String>> {
    let mut args = vec![];
    for item in items.as_array().context("缺少启动参数")? {
        if !allowed(item)? {
            continue;
        }
        let v = item.get("value").unwrap_or(item);
        let values = v
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(v));
        for text in values {
            args.push(text.as_str().context("参数格式无效")?.to_owned())
        }
    }
    Ok(args)
}

fn resolve(root: &Path, id: &str, depth: usize) -> Result<Value> {
    ensure!(depth < 12, "版本继承链过长");
    let mut child = metadata(root, id)?;
    let Some(parent) = child["inheritsFrom"].as_str() else {
        return Ok(child);
    };
    let mut base = resolve(root, parent, depth + 1)?;
    if base.get("jar").is_none() {
        base["jar"] = Value::String(parent.into())
    }
    for (key, value) in child.as_object_mut().context("无效版本元数据")? {
        match key.as_str() {
            "libraries" => {
                let libs = value.as_array_mut().context("无效库清单")?;
                if let Some(old) = base["libraries"].as_array_mut() {
                    libs.append(old)
                }
                base[key] = value.take();
            }
            "arguments" => {
                for kind in ["game", "jvm"] {
                    if let Some(extra) = value[kind].as_array_mut() {
                        if let Some(args) = base["arguments"][kind].as_array_mut() {
                            args.append(extra)
                        } else {
                            base["arguments"][kind] = value[kind].take()
                        }
                    }
                }
            }
            "inheritsFrom" => (),
            _ => base[key] = value.take(),
        }
    }
    Ok(base)
}

pub(crate) fn maven_path(name: &str) -> Result<String> {
    let (coords, ext) = name.split_once('@').unwrap_or((name, "jar"));
    let fields: Vec<_> = coords.split(':').collect();
    ensure!((3..=4).contains(&fields.len()), "无效 Maven 坐标");
    let classifier = fields.get(3).map(|s| format!("-{s}")).unwrap_or_default();
    Ok(format!(
        "{}/{}/{}/{}-{}{classifier}.{ext}",
        fields[0].replace('.', "/"),
        fields[1],
        fields[2],
        fields[1],
        fields[2]
    ))
}

fn classpath(root: &Path, id: &str, data: &Value) -> Result<String> {
    let mut paths = vec![];
    let libraries = root.join("libraries");
    // A loader may repeat a dependency from its parent. NeoForge's union
    // filesystem rejects a second occurrence of the same JAR. Retain the
    // first entry in loader-first order, including distinct native classifiers.
    let mut seen = HashSet::new();
    for lib in data["libraries"].as_array().context("缺少依赖清单")? {
        if !allowed(lib)? {
            continue;
        }
        let native = crate::install::native::artifact(lib, std::env::consts::ARCH)?;
        let artifact = native.as_ref().unwrap_or(&lib["downloads"]["artifact"]);
        let path = match artifact["path"].as_str() {
            Some(p) => p.to_owned(),
            None if lib.get("natives").is_some() => continue,
            None => maven_path(lib["name"].as_str().context("缺少库名称")?)?,
        };
        ensure!(
            Path::new(&path)
                .components()
                .all(|c| matches!(c, Component::Normal(_))),
            "无效库路径"
        );
        let file = libraries.join(&path);
        if seen.insert(file.clone()) {
            ensure!(file.is_file(), "缺少游戏依赖 {path}");
            paths.push(file);
        }
    }
    paths.push(root.join("versions").join(id).join(format!("{id}.jar")));
    std::env::join_paths(paths)?
        .into_string()
        .map_err(|_| anyhow::anyhow!("无效类路径"))
}

pub(crate) fn java_path(root: &Path, data: &Value, override_java: Option<&Path>) -> PathBuf {
    let component = data["javaVersion"]["component"]
        .as_str()
        .filter(|s| valid_id(s));
    override_java
        .map(PathBuf::from)
        .or_else(|| {
            crate::install::jdk::matching(root, data["javaVersion"]["majorVersion"].as_u64()?)
        })
        .or_else(|| {
            if cfg!(target_arch = "aarch64") {
                return None;
            }
            let c = component?;
            let bin = root
                .join("runtime")
                .join(c)
                .join("linux")
                .join(c)
                .join("bin/java");
            bin.is_file().then_some(bin)
        })
        .unwrap_or_else(|| PathBuf::from("java"))
}

pub struct Launch<'a> {
    pub root: &'a Path,
    pub dir: &'a Path,
    pub version: &'a str,
    pub identity: &'a crate::auth::Identity,
    pub memory: crate::memory::Memory,
    pub java: Option<&'a Path>,
    pub options: &'a options::Options,
    pub tuning: crate::profiles::Tuning,
    pub resolution: Option<&'a str>,
}

impl Launch<'_> {
    pub fn command(&self) -> Result<Command> {
        let (cmd, _) = self.prepare(false)?;
        Ok(cmd)
    }

    pub fn preheat(
        &self,
        warm: crac::Warm,
        mut progress: impl FnMut(&str),
    ) -> Result<std::process::ExitStatus> {
        ensure!(self.options.can_warm(), "当前高级参数不支持预热");
        let cmd = self.command()?;
        let running = crac::start(self, &cmd, &mut progress, false, Some(warm))?;
        progress("正在预热主菜单…");
        running.wait(&mut progress)
    }

    pub fn run(
        &self,
        started: impl FnOnce(),
        mut progress: impl FnMut(&str),
    ) -> Result<std::process::ExitStatus> {
        self.check_session()?;
        self.options.validate()?;
        if self.options.hooks() {
            fs::create_dir_all(self.dir)?;
            self.options.hook("before", self.dir)?;
        }
        let status = self.run_client(started, &mut progress)?;
        self.options.hook("after", self.dir)?;
        Ok(status)
    }
    fn run_client(
        &self,
        started: impl FnOnce(),
        mut progress: impl FnMut(&str),
    ) -> Result<std::process::ExitStatus> {
        let (mut cmd, snapshot) = self.prepare(!self.tuning.crac)?;
        if self.tuning.crac {
            match crac::start(self, &cmd, &mut progress, false, None) {
                Ok(running) => {
                    started();
                    return running.wait(&mut progress);
                }
                Err(e) => {
                    self.check_session()?;
                    progress(&format!("CRaC 不可用，常规启动 · {e}"));
                }
            }
        }
        let mut child = cmd.spawn().context("无法启动 Java")?;
        started();
        if let Some(msg) = snapshot.message() {
            progress(msg)
        }
        let status = child.wait()?;
        if status.success() {
            let result = snapshot.finish(&mut progress);
            if !result.is_empty() {
                progress(result)
            }
        }
        Ok(status)
    }

    fn check_session(&self) -> Result<()> {
        match self.identity {
            crate::auth::Identity::Microsoft(s) => ensure!(s.valid(), "登录已过期"),
            crate::auth::Identity::Local(p) => ensure!(p.fresh(), "请重新检测本地账户的网络地区"),
        }
        Ok(())
    }

    fn prepare(&self, allow_snapshot: bool) -> Result<(Command, Snapshot)> {
        let id = self.version;
        let root = self.root;
        let data = resolve(root, id, 0)?;
        self.check_session()?;
        let (uuid, user_type, access, xuid, client_id, legacy) = match self.identity {
            crate::auth::Identity::Microsoft(s) => (
                s.uuid.as_str(),
                "msa",
                s.access.as_str(),
                s.xuid.as_str(),
                crate::auth::CLIENT_ID,
                format!("token:{}:{}", s.access, s.uuid),
            ),
            crate::auth::Identity::Local(p) => (p.uuid(), "legacy", "", "", "", String::new()),
        };
        self.memory.validate()?;
        let jar = data["jar"].as_str().unwrap_or(id);
        ensure!(valid_id(jar), "无效 JAR 标识");
        if self.tuning.check_mods {
            let mods = crate::resources::scan_mods(self.dir)?;
            let graph = crate::resources::graph::Graph::build(&mods);
            ensure!(
                graph.missing.is_empty() && graph.disabled.is_empty(),
                "存在缺失或停用的前置，请查看资源中心的依赖拓扑"
            );
        }
        let opts = self.options;
        opts.validate()?;
        if opts.has("verify") {
            let sha = data["downloads"]["client"]["sha1"]
                .as_str()
                .context("清单缺少客户端 SHA-1")?;
            ensure!(
                crate::install::verify(
                    &root.join("versions").join(jar).join(format!("{jar}.jar")),
                    sha
                )?,
                "客户端 JAR 校验失败，请重新安装"
            );
        }
        let cp = classpath(root, jar, &data)?;
        let java = java_path(root, &data, self.java);
        let mut cmd = opts.command(&java, data["javaVersion"]["majorVersion"].as_u64())?;
        cmd.arg(format!("-Xmx{}M", self.memory.mib()));
        opts.jvm(&mut cmd, self.memory.mib())?;
        let tuning = self.tuning;
        if !opts.has("plain") {
            if tuning.initial_heap && !opts.has("min") {
                cmd.arg(format!("-Xms{}M", self.memory.mib() / 2));
            }
            if tuning.g1 || tuning.dedup {
                cmd.arg("-XX:+UseG1GC");
            }
            if tuning.dedup {
                cmd.arg("-XX:+UseStringDeduplication");
            }
            if tuning.parallel_refs {
                cmd.arg("-XX:+ParallelRefProcEnabled");
            }
        }
        let libs = root.join("libraries");
        let assets = root.join("assets");
        let mut natives = root.join("versions").join(id).join("natives");
        if !natives.is_dir() {
            natives = root.join("versions").join(jar).join("natives");
        }
        if let Some(custom) = opts.get("natives") {
            natives = PathBuf::from(custom);
            ensure!(natives.is_dir(), "原生库目录不存在");
        }
        let legacy_assets = assets.join("virtual/legacy");
        let vars = [
            ("auth_session", legacy.as_str()),
            ("game_assets", &*legacy_assets.to_string_lossy()),
            ("auth_player_name", self.identity.name()),
            ("auth_uuid", uuid),
            ("auth_access_token", access),
            ("user_type", user_type),
            ("user_properties", "{}"),
            ("version_name", id),
            ("version_type", data["type"].as_str().unwrap_or("release")),
            ("assets_index_name", data["assets"].as_str().unwrap_or(id)),
            ("game_directory", &self.dir.to_string_lossy()),
            ("assets_root", &assets.to_string_lossy()),
            ("library_directory", &libs.to_string_lossy()),
            ("natives_directory", &natives.to_string_lossy()),
            ("classpath", &cp),
            ("classpath_separator", ":"),
            ("launcher_name", "Lemon"),
            ("launcher_version", env!("CARGO_PKG_VERSION")),
            ("clientid", client_id),
            ("auth_xuid", xuid),
        ];
        let args = &data["arguments"];
        let mut params = if args["jvm"].is_null() {
            vec![
                "-Djava.library.path=${natives_directory}".into(),
                "-cp".into(),
                "${classpath}".into(),
            ]
        } else {
            arguments(&args["jvm"])?
        };
        // BootstrapLauncher compares the ignore list to the actual JAR
        // filename. For an inherited client that filename belongs to the
        // parent, while the game's --version must still identify the loader.
        if jar != id {
            for arg in &mut params {
                if arg.starts_with("-DignoreList=") {
                    *arg = arg.replace("${version_name}.jar", &format!("{jar}.jar"));
                }
            }
        }
        fs::create_dir_all(self.dir)?;
        let snapshot = if allow_snapshot && self.tuning.snapshot && !opts.can_restore() {
            Snapshot::Unavailable
        } else if allow_snapshot {
            Snapshot::plan(self, &mut cmd, &cp, &params)
        } else {
            Snapshot::Off
        };
        params.push(
            data["mainClass"]
                .as_str()
                .context("缺少 Java 主类")?
                .to_owned(),
        );
        if let Some(line) = data["minecraftArguments"].as_str() {
            params.extend(line.split_whitespace().map(str::to_owned));
        } else {
            params.extend(arguments(&args["game"])?);
        }
        if let Some(size) = self.resolution.filter(|_| !opts.has("original")) {
            if size == "全屏" {
                if !params.iter().any(|arg| arg == "--fullscreen") {
                    params.push("--fullscreen".into())
                }
            } else {
                let (width, height) = size.split_once(" × ").context("无效窗口大小")?;
                for (key, value) in [
                    ("--width", opts.get("width").unwrap_or(width)),
                    ("--height", opts.get("height").unwrap_or(height)),
                ] {
                    if let Some(i) = params.iter().position(|arg| arg == key) {
                        *params.get_mut(i + 1).context("无效窗口参数")? = value.into();
                    } else {
                        params.extend([key.into(), value.into()]);
                    }
                }
            }
        }
        for arg in params {
            // Expand only placeholders in the manifest, never re-scan long
            // classpaths or substitute tokens inside user-supplied values.
            let mut rest = arg.as_str();
            if !rest.contains("${") {
                cmd.arg(arg);
                continue;
            }
            let mut expanded = String::with_capacity(arg.len());
            while let Some((prefix, tail)) = rest.split_once("${") {
                expanded.push_str(prefix);
                let (key, after) = tail.split_once('}').context("无法解析启动参数")?;
                let (_, value) = vars
                    .iter()
                    .find(|(name, _)| *name == key)
                    .context("无法解析启动参数")?;
                expanded.push_str(value);
                rest = after;
            }
            expanded.push_str(rest);
            cmd.arg(expanded);
        }
        opts.game(&mut cmd)?;
        let path = self.dir.join("lemon.log");
        if tuning.backup_log && path.is_file() {
            fs::rename(&path, self.dir.join("lemon.previous.log"))?;
        }
        let log = File::create(path)?;
        cmd.current_dir(self.dir)
            .stdout(log.try_clone()?)
            .stderr(log);
        Ok((cmd, snapshot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn identity_and_rules() -> Result<()> {
        validate_alias("Steve")?;
        assert!(validate_alias("bad name").is_err());
        let args = arguments(
            &json!(["a",{"rules":[{"action":"allow"},{"action":"disallow","os":{"name":"linux"}}],"value":"b"},
          {"rules":[{"action":"allow","os":{"name":"linux"}}],"value":["c","d"]},
          {"rules":[{"action":"allow","features":{"is_demo_user":true}}],"value":"--demo"}]),
        )?;
        assert_eq!(args, ["a", "c", "d"]);
        Ok(())
    }
}

#[cfg(test)]
mod compatibility {
    use super::*;
    use serde_json::json;

    #[test]
    fn inherited_classpath_keeps_only_first_copy_of_each_jar() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let shared = "org.apache.commons:commons-lang3:3.14.0";
        let common_path = maven_path(shared)?;
        let expected = [
            "test:loader:1",
            shared,
            "test:base:2",
            "test:base:2:natives-linux",
        ]
        .into_iter()
        .map(|id| Ok(root.join("libraries").join(maven_path(id)?)))
        .collect::<Result<Vec<_>>>()?;
        for path in &expected {
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, [])?;
        }
        let base = json!({"id":"vanilla","mainClass":"Base",
            "arguments":{"game":["--version", "${version_name}"], "jvm":["-cp","${classpath}"]},
            "libraries":[
            {"name":shared}, {"name":"test:base:2"}, {"name":"test:base:2:natives-linux"}
        ]});
        let child = json!({"id":"loader","inheritsFrom":"vanilla","mainClass":"BootstrapLauncher",
            "arguments":{"jvm":["-DignoreList=client-extra,${version_name}.jar"]},
            "libraries":[
            {"name":"test:loader:1"},
            {"name":shared,"downloads":{"artifact":{"path":common_path}}},
            {"name":"test:base:2","rules":[{"action":"allow","os":{"name":"windows"}}]}
        ]});
        for (id, doc) in [("vanilla", base), ("loader", child)] {
            let folder = root.join("versions").join(id);
            fs::create_dir_all(&folder)?;
            fs::write(folder.join(format!("{id}.json")), doc.to_string())?;
        }
        let jar = root.join("versions/vanilla/vanilla.jar");
        fs::write(&jar, [])?;
        let data = resolve(root, "loader", 0)?;
        let cp = classpath(root, "vanilla", &data)?;
        let paths = std::env::split_paths(&cp).collect::<Vec<_>>();
        assert_eq!(paths, [expected, vec![jar]].concat());
        let cmd = Launch {
            root,
            dir: root,
            version: "loader",
            identity: &crate::auth::Identity::Microsoft(crate::auth::fixture()),
            memory: crate::memory::Memory::limited(25),
            java: None,
            options: &Default::default(),
            tuning: Default::default(),
            resolution: None,
        }
        .command()?;
        let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
        assert!(args.ends_with(&[
            "-DignoreList=client-extra,vanilla.jar",
            "BootstrapLauncher",
            "--version",
            "loader"
        ]));
        Ok(())
    }

    #[test]
    fn resolve_inherited_legacy_version() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        for (id, metadata) in [
            (
                "base",
                json!({"id":"base","libraries":[],"minecraftArguments":"--username ${auth_player_name}","mainClass":"Original"}),
            ),
            (
                "child",
                json!({"id":"child","inheritsFrom":"base","mainClass":"Child","libraries":[]}),
            ),
        ] {
            let dir = root.join("versions").join(id);
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(format!("{id}.json")), metadata.to_string())?;
        }
        fs::write(root.join("versions/base/base.jar"), [])?;
        let cmd = Launch {
            root,
            dir: root,
            version: "child",
            identity: &crate::auth::Identity::Microsoft(crate::auth::fixture()),
            memory: crate::memory::Memory::limited(25),
            java: None,
            options: &Default::default(),
            tuning: Default::default(),
            resolution: None,
        }
        .command()?;
        let args = cmd
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(args.ends_with(&["Child".into(), "--username".into(), "Player".into()]));
        assert!(args.iter().any(|s| s.ends_with("versions/base/base.jar")));
        Ok(())
    }
}

#[cfg(test)]
mod probe;
