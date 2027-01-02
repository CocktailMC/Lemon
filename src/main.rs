mod art;
mod auth;
mod desktop;
mod game;
mod icons;
mod install;
mod memory;
mod profiles;
mod resources;
mod screens;
mod ui;

use anyhow::{Context, Result};
use clap::Parser;
use profiles::{Settings, installed};
use std::{os::unix::process::CommandExt, path::PathBuf};

#[derive(Parser)]
#[command(
    about = "Cocktail Lemon · CocktailMC 旗下的 Minecraft Java 版启动器",
    version
)]
struct Args {
    /// 窗口后端，默认按桌面环境选择
    #[arg(long, value_enum, default_value = "auto")]
    backend: desktop::Backend,
    /// 为当前用户安装应用菜单入口与任务栏图标
    #[arg(long, group = "action")]
    install_desktop: bool,
    #[arg(long)]
    dir: Option<PathBuf>,
    #[arg(long)]
    /// 本地账户昵称，不能更改 Microsoft 玩家名
    name: Option<String>,
    /// 最大堆内存，单位 GB，支持一位小数（如 4.5）
    #[arg(long)]
    memory: Option<memory::Memory>,
    #[arg(long)]
    java: Option<PathBuf>,
    #[arg(long)]
    instance: Option<String>,
    #[arg(long, group = "action")]
    list: bool,
    #[arg(long, group = "action")]
    play: Option<String>,
    /// 在正常退出后创建 JVM 类快照，后续启动自动复用
    #[arg(long, requires = "play")]
    snapshot: bool,
    /// 限制游戏逻辑 CPU（示例 2、0,2-3 或 core:2）
    #[arg(long, requires = "play")]
    cpu: Option<String>,
    /// 实验性 CRaC 启动检查点（Fabric / NeoForge）
    #[arg(long, requires = "play", conflicts_with = "snapshot")]
    crac: bool,
    /// 使用系统密钥环中仍有效的已验证会话，不发起在线登录
    #[arg(long, requires = "play")]
    offline: bool,
    /// 联网确认出口 IP 属于中国大陆后，以本机昵称启动，不登录 Microsoft
    #[arg(long, requires = "play", conflicts_with = "offline")]
    local: bool,
    #[arg(long, group = "action")]
    install: Option<String>,
    /// 本次游戏安装的下载源，省略时沿用启动器偏好
    #[arg(long, value_enum, requires = "install")]
    source: Option<install::Source>,
    #[arg(long, group = "action")]
    profiles: bool,
    #[arg(long)]
    dark: bool,
    #[arg(long)]
    font: Option<PathBuf>,
}

fn main() -> Result<()> {
    let opts = Args::parse();
    if opts.install_desktop {
        return desktop::install();
    }
    let anchor = match opts.dir.clone() {
        Some(dir) => std::path::absolute(dir)?,
        None => PathBuf::from(std::env::var_os("HOME").context("请指定 --dir")?)
            .join(".lemon/minecraft"),
    };
    let root: PathBuf = match std::fs::read(anchor.join(".lemon-location.json")) {
        Ok(data) => serde_json::from_slice(&data).context("无法读取游戏目录设置")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => anchor.clone(),
        Err(e) => return Err(e.into()),
    };
    anyhow::ensure!(root.is_absolute(), "需要绝对路径");
    if opts.list {
        for v in installed(&root)? {
            println!("{v}")
        }
        return Ok(());
    }
    if opts.profiles {
        println!("{}", serde_json::to_string(&Settings::load(&root)?)?);
        return Ok(());
    }
    if let Some(id) = opts.install {
        let source = match opts.source {
            Some(source) => source,
            None => Settings::load(&root)?.download_source,
        };
        println!(
            "{}",
            install::install(&root, &id, source, |s| println!("{s}"))?
        );
        return Ok(());
    }
    if let Some(version) = opts.play {
        let state = Settings::load(&root)?;
        let i = opts
            .instance
            .as_deref()
            .map(|key| state.index(key))
            .transpose()?;
        let dir = i
            .map(|idx| state.directory(&root, idx))
            .unwrap_or_else(|| root.clone());
        let profile = i.map(|idx| state.profiles[idx].effective(&state.global));
        let mut options = profile
            .as_ref()
            .map_or_else(|| state.global.options.clone(), |p| p.options.clone());
        if let Some(cpu) = opts.cpu {
            options.set("cpu", &cpu)?;
        }
        let java = opts
            .java
            .or_else(|| options.java())
            .or_else(|| install::jdk::matching(&root, state.profiles.get(i?)?.jdk?));
        profiles::metadata(&root, &version)?;
        let identity = if opts.local {
            let alias = opts
                .name
                .as_deref()
                .or(state.player.as_deref())
                .unwrap_or("Player");
            eprintln!("正在检测公网出口 IP 地区…");
            auth::Identity::Local(auth::local::Player::check(alias)?)
        } else if opts.offline {
            auth::Identity::Microsoft(auth::offline::login()?)
        } else {
            auth::Identity::Microsoft(auth::login(
                &std::sync::atomic::AtomicBool::new(false),
                |s| eprintln!("{s}"),
            )?)
        };
        let mut tuning = profile.as_ref().map_or(state.global.tuning, |p| p.tuning);
        if opts.crac || opts.snapshot {
            tuning.crac = opts.crac;
            tuning.snapshot = opts.snapshot;
        }
        let launch = game::Launch {
            root: &root,
            dir: &dir,
            version: &version,
            identity: &identity,
            options: &options,
            memory: opts.memory.unwrap_or_else(|| {
                options.heap(
                    profile
                        .as_ref()
                        .map_or_else(|| memory::Memory::limited(40), |p| p.memory),
                )
            }),
            java: java.as_deref(),
            tuning,
            resolution: profile.as_ref().map(|p| p.resolution.as_str()).or_else(|| {
                (options.has("width") || options.has("height")).then_some("1920 × 1080")
            }),
        };
        if tuning.snapshot || tuning.crac || options.hooks() {
            use std::os::unix::process::ExitStatusExt;
            let status = launch.run(|| {}, |s| eprintln!("{s}"))?;
            std::process::exit(
                status
                    .code()
                    .unwrap_or_else(|| 128 + status.signal().unwrap_or(1)),
            )
        }
        return Err(launch.command()?.exec()).context("无法启动 Java");
    }
    ui::run(root, anchor, opts)
}
