//! Instance-local settings. Never deserialize executable overrides from a shared pack.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const GROUPS: [&str; 5] = ["常用", "Java", "游戏", "原生库", "进程"];
pub const ROWS: usize = 7;
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub toggle: bool,
}
const fn field(key: &'static str, label: &'static str, hint: &'static str) -> Field {
    Field {
        key,
        label,
        hint,
        toggle: false,
    }
}
const fn switch(key: &'static str, label: &'static str, hint: &'static str) -> Field {
    Field {
        toggle: true,
        ..field(key, label, hint)
    }
}
pub const FIELDS: [Field; ROWS * (GROUPS.len() - 1) + 1] = [
    field(
        "java",
        "自定义 Java",
        "Java 可执行文件的绝对路径，优先于实例 JDK",
    ),
    switch("auto", "自动分配内存", "使用物理内存的一半，最高 8 GiB"),
    field(
        "min",
        "初始堆大小",
        "单位 MiB，覆盖初始堆比例，不能超过最大堆",
    ),
    field(
        "meta",
        "元空间上限",
        "Java 8+ · 单位 MiB，过小可能导致模组加载失败",
    ),
    switch(
        "plain",
        "暂停 JVM 优化",
        "暂时忽略常用页的初始堆、G1、去重及并行引用处理",
    ),
    field(
        "jvm",
        "附加 JVM 参数",
        "例如 -Dfile.encoding=UTF-8，使用空格分隔",
    ),
    switch(
        "strict",
        "核对 Java 版本",
        "要求 JDK 的 release 文件与游戏所需主版本一致",
    ),
    field(
        "width",
        "窗口宽度",
        "320 至 16384 像素，窗口模式下覆盖预设宽度",
    ),
    field(
        "height",
        "窗口高度",
        "240 至 16384 像素，窗口模式下覆盖预设高度",
    ),
    switch(
        "original",
        "沿用游戏窗口",
        "保留游戏自己的窗口和全屏设置，忽略启动器预设",
    ),
    field(
        "world",
        "直达单人世界",
        "1.20+ · 输入 saves 中的世界目录名，三种直达互斥",
    ),
    field(
        "server",
        "直连服务器",
        "1.20+ · 输入域名或主机与端口，三种直达互斥",
    ),
    field(
        "realm",
        "直达 Realms",
        "1.20+ · 输入数字服务器 ID，三种直达互斥",
    ),
    field(
        "game",
        "附加游戏参数",
        "例如 --forceUnicode，含空格的值请加引号",
    ),
    field(
        "natives",
        "原生库目录",
        "自定义 java.library.path，填写目录绝对路径",
    ),
    switch(
        "glfw",
        "系统 GLFW",
        "LWJGL 3 · 使用系统 libglfw.so.3，SDL 客户端无效",
    ),
    switch("al", "系统 OpenAL", "LWJGL 3 · 使用系统 libopenal.so.1"),
    switch(
        "gpu",
        "优先独立显卡",
        "Linux · 启用 Mesa 或 NVIDIA PRIME 渲染卸载",
    ),
    field("gl", "OpenGL 驱动", "Mesa 驱动名，例如 iris 或 radeonsi"),
    field("vk", "Vulkan 设备", "Mesa 设备标识，例如 1002:73bf"),
    field(
        "env",
        "环境变量",
        "空格分隔 KEY=value，值可加引号，勿填写密钥",
    ),
    field(
        "wrapper",
        "启动包装器",
        "例如 gamemoderun，随后自动附加 Java 及其参数",
    ),
    field("before", "启动前命令", "游戏目录中执行，返回非零时取消启动"),
    field("after", "退出后命令", "游戏进程退出后执行，含异常退出"),
    field(
        "nice",
        "降低进程优先级",
        "Linux nice 增量 1 至 19，越大优先级越低",
    ),
    switch(
        "verify",
        "校验客户端",
        "启动前按版本清单核对客户端 JAR 的 SHA-1",
    ),
    switch(
        "debug",
        "调试日志",
        "启用 Log4j 2 内部诊断，输出到 lemon.log",
    ),
    switch("gc", "垃圾回收日志", "将 JVM 垃圾回收信息输出到 lemon.log"),
    field(
        "cpu",
        "CPU 亲和性",
        "指定逻辑 CPU 或物理核心，限制整个游戏 JVM",
    ),
];

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Options(BTreeMap<String, String>);
const QUICK: [(&str, &str); 3] = [
    ("world", "--quickPlaySingleplayer"),
    ("server", "--quickPlayMultiplayer"),
    ("realm", "--quickPlayRealms"),
];

fn words(value: &str) -> Result<Vec<String>> {
    let parts = shlex::split(value).context("引号或转义符不完整")?;
    ensure!(
        parts.first().is_some_and(|s| !s.is_empty()),
        "请输入有效参数"
    );
    Ok(parts)
}

fn validate(key: &str, value: &str) -> Result<()> {
    ensure!(
        value.len() <= 16384 && !value.chars().any(char::is_control),
        "参数过长或含有控制字符"
    );
    let range = |min, max| -> Result<()> {
        ensure!(
            value.parse::<u32>().is_ok_and(|n| (min..=max).contains(&n)),
            "请输入 {min} 至 {max} 的整数"
        );
        Ok(())
    };
    match key {
        "java" | "natives" => ensure!(Path::new(value).is_absolute(), "请输入绝对路径"),
        "min" | "meta" => range(16, 1048576)?,
        "width" => range(320, 16384)?,
        "height" => range(240, 16384)?,
        "nice" => range(1, 19)?,
        "cpu" => {
            affinity::resolve(value)?;
        }
        "realm" => ensure!(value.parse::<u64>().is_ok_and(|v| v > 0), "请输入正整数 ID"),
        "world" => ensure!(valid_id(value), "请输入单个世界目录名"),
        "server" => ensure!(
            !value.contains(char::is_whitespace) && !value.contains('/') && !value.starts_with('-'),
            "请输入服务器地址"
        ),
        "vk" => ensure!(
            Regex::new("^[a-fA-F0-9]{4}:[a-fA-F0-9]{4}!?$")?.is_match(value),
            "设备标识格式应为 1002:73bf"
        ),
        "gl" => ensure!(
            value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_'),
            "请输入 Mesa 驱动名"
        ),
        "env" => {
            let var = Regex::new("^[A-Za-z_][A-Za-z0-9_]*=")?;
            for item in words(value)? {
                ensure!(var.is_match(&item), "环境变量格式应为 KEY=value");
            }
        }
        "before" | "after" | "wrapper" => {
            words(value)?;
        }
        "jvm" => {
            for a in words(value)? {
                ensure!(
                    a.starts_with('-')
                        && !matches!(
                            a.as_str(),
                            "-cp" | "-classpath" | "--class-path" | "-jar" | "-m" | "--module"
                        )
                        && !a.contains("CRaC"),
                    "仅支持独立 JVM 选项，不可替换入口或类路径"
                );
            }
        }
        "game" => {
            for a in words(value)? {
                ensure!(
                    !matches!(
                        a.split('=').next(),
                        Some(
                            "--username"
                                | "--uuid"
                                | "--clientId"
                                | "--xuid"
                                | "--accessToken"
                                | "--userType"
                                | "--gameDir"
                                | "--session"
                                | "--userProperties"
                        )
                    ),
                    "不能覆盖账户或游戏目录参数"
                );
            }
        }
        _ => ensure!(
            FIELDS.iter().any(|f| f.key == key && f.toggle) && value == "1",
            "设置项无效"
        ),
    }
    Ok(())
}

impl Options {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
    pub fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    pub fn set(&mut self, key: &str, value: &str) -> Result<()> {
        let value = value.trim();
        if value.is_empty() {
            self.0.remove(key);
            return Ok(());
        }
        validate(key, value)?;
        if matches!(key, "width" | "height") {
            self.0.remove("original");
        }
        if QUICK.iter().any(|(k, _)| *k == key) {
            for (k, _) in QUICK {
                self.0.remove(k);
            }
        }
        self.0.insert(key.to_owned(), value.to_owned());
        Ok(())
    }
    pub fn inherit(&mut self, global: &Self, disabled: &std::collections::BTreeSet<String>) {
        let quick = QUICK.iter().any(|(k, _)| self.has(k));
        for (key, value) in &global.0 {
            if disabled.contains(key) || (quick && QUICK.iter().any(|(k, _)| *k == key)) {
                continue;
            }
            self.0.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    pub fn reset_original(&mut self) {
        self.0.remove("original");
    }
    pub fn reset_window(&mut self) {
        for key in ["width", "height", "original"] {
            self.0.remove(key);
        }
    }
    pub fn validate(&self) -> Result<()> {
        for (k, v) in &self.0 {
            validate(k, v)?;
        }
        ensure!(
            QUICK.iter().filter(|(k, _)| self.has(k)).count() <= 1,
            "仅可指定一个直达目标"
        );
        Ok(())
    }
    pub fn hooks(&self) -> bool {
        self.has("before") || self.has("after")
    }
    pub fn can_warm(&self) -> bool {
        self.can_restore()
            && !self.hooks()
            && !self.has("game")
            && !QUICK.iter().any(|(k, _)| self.has(k))
    }
    pub fn can_restore(&self) -> bool {
        !["wrapper", "nice", "env", "java", "jvm"]
            .iter()
            .any(|k| self.has(k))
    }
    pub fn java(&self) -> Option<PathBuf> {
        self.get("java").map(PathBuf::from)
    }
    pub fn heap(&self, manual: crate::memory::Memory) -> crate::memory::Memory {
        if self.has("auto") {
            crate::memory::Memory::limited((crate::memory::Memory::maximum().tenths() / 2).min(80))
        } else {
            manual
        }
    }
    pub fn hook(&self, key: &str, dir: &Path) -> Result<()> {
        if let Some(value) = self.get(key) {
            let args = words(value)?;
            let status = Command::new(&args[0])
                .args(&args[1..])
                .current_dir(dir)
                .status()
                .context("无法执行实例命令")?;
            ensure!(status.success(), "实例命令 {key} 执行失败 ({status})");
        }
        Ok(())
    }
    pub fn command(&self, java: &Path, required: Option<u64>) -> Result<Command> {
        if self.has("strict") {
            let java = snapshot::java_binary(java).context("找不到指定的 Java")?;
            let home = java
                .parent()
                .and_then(Path::parent)
                .context("无 Java 目录")?;
            let release =
                fs::read_to_string(home.join("release")).context("无法读取 Java release 文件")?;
            let version = release
                .lines()
                .find_map(|s| s.strip_prefix("JAVA_VERSION=\""))
                .context("无 Java 版本信息")?;
            let major = version
                .strip_prefix("1.")
                .unwrap_or(version)
                .split(['.', '-', '"', '_'])
                .next()
                .unwrap_or("")
                .parse::<u64>()?;
            let expected = required.context("版本清单未指定 Java 版本")?;
            ensure!(
                major == expected,
                "实例需要 Java {expected}，当前为 Java {major}"
            );
        }
        let mut prefix = Vec::<String>::new();
        if let Some(v) = self.get("nice") {
            prefix.extend(["nice".into(), "-n".into(), v.into()]);
        }
        if let Some(v) = self.get("wrapper") {
            prefix.extend(words(v)?);
        }
        let mut cmd = if prefix.is_empty() {
            Command::new(java)
        } else {
            let mut cmd = Command::new(&prefix[0]);
            cmd.args(&prefix[1..]).arg(java);
            cmd
        };
        if let Some(cpu) = self.get("cpu") {
            affinity::bind(&mut cmd, affinity::resolve(cpu)?);
        }
        self.environment(&mut cmd)?;
        Ok(cmd)
    }
    pub fn environment(&self, cmd: &mut Command) -> Result<()> {
        if self.has("gpu") {
            cmd.env("DRI_PRIME", "1")
                .env("__NV_PRIME_RENDER_OFFLOAD", "1")
                .env("__GLX_VENDOR_LIBRARY_NAME", "nvidia");
        }
        for (key, name) in [
            ("gl", "MESA_LOADER_DRIVER_OVERRIDE"),
            ("vk", "MESA_VK_DEVICE_SELECT"),
        ] {
            if let Some(v) = self.get(key) {
                cmd.env(name, v);
            }
        }
        if let Some(v) = self.get("env") {
            for s in words(v)? {
                let (k, v) = s.split_once('=').context("缺少环境变量值")?;
                cmd.env(k, v);
            }
        }
        Ok(())
    }
    pub fn jvm(&self, cmd: &mut Command, heap: u64) -> Result<()> {
        if let Some(v) = self.get("min") {
            ensure!(v.parse::<u64>()? <= heap, "初始堆不能高于最大堆 {heap} MiB");
            cmd.arg(format!("-Xms{v}M"));
        }
        if let Some(v) = self.get("meta") {
            cmd.arg(format!("-XX:MaxMetaspaceSize={v}M"));
        }
        for (k, v) in [
            ("glfw", "-Dorg.lwjgl.glfw.libname=libglfw.so.3"),
            ("al", "-Dorg.lwjgl.openal.libname=libopenal.so.1"),
            ("debug", "-Dlog4j2.debug=true"),
            ("gc", "-verbose:gc"),
        ] {
            if self.has(k) {
                cmd.arg(v);
            }
        }
        if let Some(v) = self.get("jvm") {
            cmd.args(words(v)?);
        }
        Ok(())
    }
    pub fn game(&self, cmd: &mut Command) -> Result<()> {
        for (k, flag) in QUICK {
            if let Some(v) = self.get(k) {
                cmd.args([flag, v]);
            }
        }
        if let Some(v) = self.get("game") {
            cmd.args(words(v)?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Profile;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn options_are_local_and_quick_play_is_exclusive() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut p = Profile::new("1.21.1");
        p.id = 1;
        p.name = "test".into();
        p.tuning.preheat = true;
        p.options.set("before", "touch private-marker")?;
        p.options.set("env", "MY_NAME='中文 空格'")?;
        p.options.set("world", "My World")?;
        p.options.set("server", "localhost:25565")?;
        p.options.set("realm", "42")?;
        assert!(!p.options.has("world") && !p.options.has("server"));
        let mut cmd = Command::new("java");
        p.options.game(&mut cmd)?;
        assert!(cmd.get_args().eq(["--quickPlayRealms", "42"]));
        assert_eq!(
            serde_json::from_str::<Profile>(&serde_json::to_string(&p)?)?,
            p
        );
        let path = p.export(tmp.path())?;
        let text = fs::read_to_string(&path)?;
        assert!(!text.contains("private-marker") && !text.contains("MY_NAME"));
        let imported = Profile::import(&path, &[])?;
        assert!(!imported.tuning.preheat && imported.options == Options::default());
        Ok(())
    }
    #[test]
    fn validation_and_window_reset() -> Result<()> {
        let mut p = Profile::new("1.21.1");
        for (k, v) in [
            ("width", "-1"),
            ("height", "2"),
            ("world", "../bad"),
            ("nice", "20"),
            ("realm", "0"),
            ("env", "invalid"),
            ("before", "'"),
            ("jvm", "-jar"),
            ("game", "--accessToken=foo"),
            ("java", "relative"),
            ("vk", "bad"),
        ] {
            assert!(p.options.set(k, v).is_err(), "{k}");
        }
        p.options.set("width", "1440")?;
        assert_eq!(p.window_label(), "1440 × 1080");
        p.options.set("original", "1")?;
        assert_eq!(p.window_label(), "游戏默认");
        p.options.reset_window();
        assert_eq!(p.window_label(), p.resolution);
        p.options.set("min", "8192")?;
        assert!(p.options.jvm(&mut Command::new("java"), 2048).is_err());
        Ok(())
    }
    #[test]
    fn launch_options_reach_the_child_and_hooks_run_in_order() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let dir = root.join("versions/test");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("test.jar"), [])?;
        fs::write(
            dir.join("test.json"),
            serde_json::json!({
                "id":"test","mainClass":"Example","javaVersion":{"majorVersion":21},
                "downloads":{"client":{"sha1":"da39a3ee5e6b4b0d3255bfef95601890afd80709"}},
                "libraries":[],"arguments":{"game":[]}
            })
            .to_string(),
        )?;
        let java = root.join("bin/java");
        fs::create_dir_all(java.parent().unwrap())?;
        fs::write(root.join("release"), "JAVA_VERSION=\"21.0.4\"\n")?;
        fs::write(
            &java,
            r#"#!/bin/sh
set -eu
test -e before
printf '%s\n' "$@" "$TEST_NAME" "$MESA_LOADER_DRIVER_OVERRIDE" "$MESA_VK_DEVICE_SELECT" "$DRI_PRIME" > received
exit 7
"#,
        )?;
        fs::set_permissions(&java, fs::Permissions::from_mode(0o700))?;
        let mut o = Options::default();
        for (k, v) in [
            ("java", java.to_str().unwrap()),
            ("auto", "1"),
            ("min", "256"),
            ("meta", "512"),
            ("plain", "1"),
            ("jvm", "-Dtest='hello world'"),
            ("strict", "1"),
            ("width", "1440"),
            ("height", "900"),
            ("world", "测试 世界"),
            ("game", "--custom 'a b'"),
            ("natives", root.to_str().unwrap()),
            ("glfw", "1"),
            ("al", "1"),
            ("gpu", "1"),
            ("gl", "iris"),
            ("vk", "1002:73bf"),
            ("env", "TEST_NAME='hello lemon'"),
            ("before", "touch before"),
            ("after", "touch after"),
            ("nice", "1"),
            ("wrapper", "env"),
            ("verify", "1"),
            ("debug", "1"),
            ("gc", "1"),
        ] {
            o.set(k, v)?;
        }
        assert!(!o.can_warm() && !o.can_restore());
        assert!(o.command(&java, Some(25)).is_err());
        let custom = o.java().unwrap();
        let launch = Launch {
            root,
            dir: root,
            version: "test",
            identity: &crate::auth::Identity::Microsoft(crate::auth::fixture()),
            java: Some(&custom),
            memory: o.heap(crate::memory::Memory::MIN),
            options: &o,
            tuning: crate::profiles::Tuning {
                g1: true,
                initial_heap: true,
                ..Default::default()
            },
            resolution: Some("1920 × 1080"),
        };
        let status = launch.run(|| {}, |_| {})?;
        assert_eq!(status.code(), Some(7));
        assert!(root.join("after").is_file());
        let args = fs::read_to_string(root.join("received"))?;
        for value in [
            "-Xms256M",
            "-XX:MaxMetaspaceSize=512M",
            "-Dtest=hello world",
            "-Dorg.lwjgl.glfw.libname=libglfw.so.3",
            "-Dorg.lwjgl.openal.libname=libopenal.so.1",
            "-Dlog4j2.debug=true",
            "-verbose:gc",
            "--width",
            "1440",
            "--height",
            "900",
            "--quickPlaySingleplayer",
            "测试 世界",
            "a b",
            "hello lemon",
            "iris",
            "1002:73bf",
            "1",
        ] {
            assert!(args.lines().any(|s| s == value), "{value}");
        }
        assert!(!args.contains("UseG1GC"));
        assert!(args.contains(&format!("-Djava.library.path={}", root.display())));
        fs::write(dir.join("test.jar"), "corrupt")?;
        assert!(launch.command().is_err());
        Ok(())
    }
}
