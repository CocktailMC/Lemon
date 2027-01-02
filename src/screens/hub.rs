use super::*;
use crate::install::{catalog, horizon, jdk, modrinth};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Local,
    Game,
    Horizon,
    Mods,
    Java,
}

#[derive(Default)]
pub struct Hub {
    pub tab: Tab,
    pub horizon: horizon::Status,
    pub games: Vec<catalog::Game>,
    pub snapshot: bool,
    pub loader: usize,
    pub builds: Vec<String>,
    pub build: usize,
    pub category: usize,
    pub worlds: Vec<String>,
    pub projects: Vec<modrinth::Project>,
    pub total: usize,
    pub page: usize,
    pub pick: usize,
    pub query: String,
    pub searching: bool,
    pub loading: bool,
    pub error: String,
}
impl Hub {
    pub fn rows(&self) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        self.games
            .iter()
            .enumerate()
            .filter(|(_, g)| g.snapshot == self.snapshot && g.id.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect()
    }
    pub fn game(&self) -> Option<&catalog::Game> {
        self.games.get(*self.rows().get(self.page * 6 + self.pick)?)
    }
    pub fn pages(&self) -> usize {
        match self.tab {
            Tab::Game => self.rows().len().div_ceil(6),
            Tab::Mods => self.total.div_ceil(modrinth::PAGE),
            _ => 1,
        }
        .max(1)
    }
}

impl Screen {
    pub(crate) fn action_box(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        label: &str,
        action: &str,
        active: bool,
    ) {
        if active {
            self.fill(x, y, w, 46, Y)
        } else {
            self.border(x, y, w, 46, L, 1.2)
        }
        self.label(
            x + w / 2,
            y + 29,
            label,
            if active { "B16" } else { "C16" },
            if active { INK } else { K },
            "middle",
        );
        self.hit(x, y, w, 46, action)
    }
    pub(super) fn hub_nav(&mut self, tab: Tab) {
        let mut x = 742;
        for (kind, label, key, w) in [
            (Tab::Local, "本地资源", "local", 146),
            (Tab::Game, "Minecraft", "game", 176),
            (Tab::Mods, "Modrinth", "mods", 158),
            (Tab::Java, "Java / JDK", "java", 162),
        ] {
            let active = kind == tab || (kind == Tab::Game && tab == Tab::Horizon);
            if active {
                self.fill(x, 142, w, 55, Y)
            }
            if x > 742 {
                self.line(x, 142, x, 197, K, 1.)
            }
            self.label(
                x + w / 2,
                176,
                label,
                if kind == Tab::Local { "B17" } else { "H17" },
                if active { INK } else { K },
                "middle",
            );
            self.hit(x, 142, w, 55, &format!("hub:{key}"));
            x += w;
        }
        self.border(742, 142, 642, 55, K, 1.2)
    }
    pub(super) fn instance_choice(&mut self, p: &Profile, x: i32) {
        self.icon("cube", x + 13, 258, 21, K, "none");
        self.text(x + 32, 264, &shorten(&p.name, 10), "B16", K);
        self.end(
            x + 244,
            264,
            &format!("{}  {}", shorten(p.game_version(), 8), p.loader()),
            "C14",
            G,
        );
        self.icon("down", x + 266, 257, 16, K, "none");
        self.hit(x, 234, 280, 47, "choose");
    }
    fn online_search(&mut self, h: &Hub) {
        let game = h.tab == Tab::Game;
        let x = if game { 858 } else { 800 };
        self.border(x, 234, 1268 - x, 46, if h.searching { K } else { L }, 1.3);
        self.icon("search", x + 24, 257, 21, K, "none");
        let label = if !h.query.is_empty() {
            shorten(&h.query, 34)
        } else if h.searching {
            "|".into()
        } else if game {
            "搜索游戏版本".into()
        } else {
            "在 Modrinth 搜索，按回车确认".into()
        };
        self.text(
            x + 48,
            264,
            &label,
            "C16",
            if h.query.is_empty() { G } else { K },
        );
        self.hit(x, 234, 1216 - x, 46, "hub-search");
        if !h.query.is_empty() {
            self.icon("close", 1242, 257, 17, G, "none");
            self.hit(1216, 234, 52, 46, "hub-clear")
        }
        self.action_box(
            1278,
            234,
            106,
            if game { "刷新" } else { "搜索" },
            "hub-find",
            false,
        );
    }
    fn highlight(&mut self, top: &str, name: &str, symbol: &str) {
        self.fill(944, 312, 440, 159, Y);
        self.text(969, 350, top, "M15", INK);
        self.icon(symbol, 1340, 348, 30, INK, "none");
        let name = shorten(name, 26);
        let units: f32 = name
            .chars()
            .map(|c| if c.is_ascii() { 0.63 } else { 1.05 })
            .sum();
        let size = (385. / units.max(1.)).min(76.) as i32;
        self.text(966, 438, &name, &format!("B{size}"), INK)
    }
    fn main_action(&mut self, label: &str, key: &str) {
        self.fill(944, 748, 440, 54, if key.is_empty() { L } else { K });
        self.label(1164, 782, label, "B18", P, "middle");
        if !key.is_empty() {
            self.icon("arrow", 1352, 775, 21, P, "none");
            self.hit(944, 748, 440, 54, key)
        }
    }
    fn online_row(&mut self, i: usize, on: bool, title: &str, note: &str, extra: &str) {
        let y = 313 + 82 * i as i32;
        if on {
            self.fill(56, y, 843, 81, "#ECECE7");
            self.fill(56, y, 5, 81, Y)
        }
        self.text(
            81,
            y + 52,
            &format!("{:02}", i + 1),
            "D35",
            if on { K } else { G },
        );
        self.text(152, y + 36, &shorten(title, 42), "B21", K);
        self.text(152, y + 62, &shorten(note, 54), "C14", G);
        self.end(
            833,
            y + 47,
            &shorten(extra, 18),
            "C15",
            if on { K } else { G },
        );
        self.icon("arrow", 865, y + 41, 21, if on { K } else { L }, "none");
        self.line(56, y + 81, 899, y + 81, L, 1.);
        self.hit(56, y, 843, 81, &format!("hub-pick:{i}"));
    }
    fn horizon_page(&mut self, h: &Hub) -> String {
        let info = &h.horizon;
        let installed = info.game.is_some();
        self.action_box(1278, 234, 106, "刷新", "hub:horizon", false);
        self.text(56, 359, "HORIZON   /   RUST EDITION", "M15", G);
        self.text(56, 428, "独立客户端", "B48", K);
        self.text(
            56,
            469,
            "使用 Horizon 自己的实例、存档与模组。Java 版的加载器和内存设置不会在这里生效。",
            "C17",
            G,
        );
        for (i, (title, desc)) in [
            (
                "安装客户端",
                "Lemon 下载并校验 Horizon 启动器，再由它安装最新游戏版本。",
            ),
            (
                "登录 Microsoft",
                "打开 Horizon，用拥有 Minecraft Java 版的账户完成验证。",
            ),
            (
                "准备资源并开始游戏",
                "按 Horizon 提示选择本机 Minecraft 目录，或在线准备游戏资源。",
            ),
        ]
        .iter()
        .enumerate()
        {
            let top = 505 + i as i32 * 99;
            self.line(56, top, 899, top, L, 1.);
            self.text(
                78,
                top + 61,
                &format!("{:02}", i + 1),
                "D35",
                if i == 0 && installed { K } else { G },
            );
            self.text(153, top + 41, title, "B21", K);
            self.text(153, top + 70, desc, "C16", G);
            if i == 0 && installed {
                self.icon("tick", 863, top + 49, 24, K, "none");
            }
        }
        self.highlight("HORIZON   /   RUST EDITION", "Horizon", "chip");
        self.text(944, 523, "客户端版本", "B19", K);
        self.text(
            944,
            563,
            if h.loading {
                "正在读取…"
            } else {
                info.game.as_deref().unwrap_or("最新可用版本")
            },
            "M17",
            K,
        );
        self.text(944, 609, "平台", "C16", G);
        self.end(1384, 609, "Linux  /  x86_64", "H16", K);
        self.text(944, 645, "Horizon 启动器", "C16", G);
        self.end(
            1384,
            645,
            if info.launcher.is_empty() {
                "随客户端安装"
            } else {
                &info.launcher
            },
            "C16",
            K,
        );
        if !cfg!(target_arch = "x86_64") {
            self.main_action("仅适用于 Linux x86_64", "");
        } else if h.loading {
            self.main_action("正在读取…", "");
        } else if !info.launcher.is_empty() {
            self.action_box(
                944,
                680,
                440,
                if installed {
                    "安装最新版本"
                } else {
                    "继续安装客户端"
                },
                "get-horizon",
                false,
            );
            self.main_action("打开 Horizon", "open-horizon");
        } else {
            self.text(944, 710, "首次运行需要单独登录 Horizon。", "C15", G);
            self.main_action("下载并安装 Horizon", "get-horizon");
        }
        "Horizon   /   horizon-rust · GitHub".into()
    }

    pub(super) fn hub(&mut self, model: &Model<'_>, h: &Hub) {
        self.hub_nav(h.tab);
        let current = model.state.profiles.get(model.state.current);
        self.line(56, 312, 899, 312, K, 1.3);
        if matches!(h.tab, Tab::Game | Tab::Horizon) {
            self.action_box(
                56,
                234,
                141,
                "正式版",
                "channel:0",
                h.tab == Tab::Game && !h.snapshot,
            );
            self.action_box(
                206,
                234,
                141,
                "快照版",
                "channel:1",
                h.tab == Tab::Game && h.snapshot,
            );
            self.action_box(
                356,
                234,
                205,
                "Horizon  /  Rust",
                "hub:horizon",
                h.tab == Tab::Horizon,
            );
        }
        let hint = match h.tab {
            Tab::Horizon => self.horizon_page(h),
            Tab::Local => unreachable!(),
            Tab::Game => {
                self.online_search(h);
                let rows = h.rows();
                for (i, idx) in rows.iter().skip(h.page * 6).take(6).enumerate() {
                    let g = &h.games[*idx];
                    self.online_row(
                        i,
                        i == h.pick,
                        &format!("Minecraft  {}", g.id),
                        &g.date,
                        if model.versions.contains(&g.id) {
                            "已安装"
                        } else if g.snapshot {
                            "快照版"
                        } else {
                            "正式版"
                        },
                    );
                }
                if let Some(g) = h.game() {
                    self.highlight("MINECRAFT  /  JAVA EDITION", &g.id, "cube");
                    self.text(944, 509, "模组加载器", "B19", K);
                    for (i, label) in catalog::LOADERS.iter().enumerate() {
                        self.action_box(
                            944 + if i < 3 {
                                i as i32 * 150
                            } else {
                                (i as i32 - 3) * 225
                            },
                            if i < 3 { 527 } else { 582 },
                            if i < 3 { 140 } else { 215 },
                            label,
                            &format!("engine:{i}"),
                            i == h.loader,
                        )
                    }
                    if h.loader == 0 {
                        self.text(944, 671, "使用原版游戏，不安装模组加载器。", "C16", G);
                    } else {
                        let detail = if h.loading {
                            "正在获取兼容版本…"
                        } else {
                            h.builds.get(h.build).map_or("重试获取版本", String::as_str)
                        };
                        self.action_box(
                            944,
                            645,
                            440,
                            &format!("{}   /   {detail}   ›", catalog::LOADERS[h.loader]),
                            "builds",
                            false,
                        );
                    }
                    self.text(
                        944,
                        723,
                        if h.loader >= 3 {
                            "由官方安装器处理客户端，自动匹配 Java。"
                        } else {
                            "自动匹配 Java，复用已安装的游戏文件。"
                        },
                        "C15",
                        G,
                    );
                    if h.loader != 0 && h.builds.is_empty() {
                        self.main_action(
                            if h.loading {
                                "读取中…"
                            } else {
                                "重试获取加载器"
                            },
                            if h.loading { "" } else { "builds" },
                        )
                    } else {
                        self.main_action("创建并安装实例", "create-game")
                    }
                } else {
                    self.resource_empty(
                        if h.loading {
                            "正在读取版本清单…"
                        } else {
                            "没有匹配的版本"
                        },
                        "重新加载",
                        "hub-find",
                    )
                }
                format!(
                    "Minecraft   /   {} 个版本   /   下载源 · {}",
                    rows.len(),
                    model.state.download_source.label()
                )
            }
            Tab::Mods => {
                let Some(profile) = current else {
                    self.resource_empty("安装资源前，请先创建实例", "安装 Minecraft", "hub:game");
                    self.footer("Modrinth", "mod");
                    return;
                };
                self.instance_choice(profile, 56);
                for (i, label) in ["模组", "资源包", "光影", "数据包", "整合包"]
                    .iter()
                    .enumerate()
                {
                    self.action_box(
                        352 + i as i32 * 89,
                        234,
                        83,
                        label,
                        &format!("remote-kind:{i}"),
                        i == h.category,
                    )
                }
                self.online_search(h);
                if h.category == 0 && profile.loader() == "原版" {
                    self.resource_empty("原版实例不能加载模组", "安装加载器", "hub:game")
                } else if h.loading {
                    self.resource_empty("正在查询 Modrinth…", "", "");
                } else if let Some(project) = h.projects.get(h.pick) {
                    for (i, proj) in h.projects.iter().enumerate() {
                        self.online_row(
                            i,
                            i == h.pick,
                            &proj.title,
                            &proj.author,
                            &format!("{} 次下载", proj.downloads),
                        );
                    }
                    self.highlight("MODRINTH", &project.title, "mod");
                    let mut desc = project.description.as_str();
                    for line in 0..4 {
                        if desc.is_empty() {
                            break;
                        }
                        let mut units = 0;
                        let n = desc
                            .char_indices()
                            .find(|(_, c)| {
                                units += if c.is_ascii() { 1 } else { 2 };
                                units > 45
                            })
                            .map_or(desc.len(), |(i, _)| i);
                        let (a, b) = desc.split_at(n);
                        self.text(944, 516 + line * 28, a, "C16", K);
                        desc = b;
                    }
                    self.line(944, 637, 1384, 637, L, 1.);
                    self.text(944, 676, "安装到", "C15", G);
                    self.end(
                        1384,
                        676,
                        &match h.category {
                            modrinth::PACK => {
                                format!("新建独立实例   /   {}", profile.game_version())
                            }
                            modrinth::DATA => {
                                format!("{}   /   选择存档", shorten(&profile.name, 18))
                            }
                            _ => {
                                format!("{}   /   {}", shorten(&profile.name, 23), profile.loader())
                            }
                        },
                        "B16",
                        K,
                    );
                    self.text(944, 714, "安装前检查游戏版本和必要依赖。", "C15", G);
                    self.main_action("查看安装清单", "resolve-mod");
                } else {
                    self.resource_empty("没有找到兼容的资源", "重新搜索", "hub-find")
                }
                format!("Modrinth   /   {} 项结果", h.total)
            }
            Tab::Java => {
                self.text(56, 266, "Eclipse Temurin", "H22", K);
                self.text(
                    273,
                    265,
                    &format!("Linux   /   {}   /   HotSpot", std::env::consts::ARCH),
                    "M15",
                    G,
                );
                if let Some(p) = current {
                    self.instance_choice(p, 1103)
                }
                let major = jdk::MAJORS[h.pick];
                let required = current.and_then(|p| p.java(model.root));
                for (i, &m) in jdk::MAJORS.iter().enumerate() {
                    let title = format!(
                        "JDK {m}{}",
                        if required == Some(m) {
                            "    ·    当前游戏推荐"
                        } else {
                            ""
                        }
                    );
                    let status = if current.and_then(|p| p.jdk) == Some(m) {
                        "已选用"
                    } else if jdk::installed(model.root, m) {
                        "已安装"
                    } else {
                        "未安装"
                    };
                    self.online_row(
                        i,
                        i == h.pick,
                        &title,
                        &jdk::version(model.root, m).unwrap_or_else(|| "Eclipse Temurin".into()),
                        status,
                    )
                }
                self.highlight("ECLIPSE TEMURIN", &format!("JDK {major}"), "coffee");
                self.text(944, 521, "完整开发工具包", "B21", K);
                self.text(944, 558, "包含 Java 运行环境和 javac 编译器。", "C16", G);
                self.text(944, 587, "安装在游戏目录内，不更改系统 Java。", "C16", G);
                if let Some(p) = current {
                    let selected = p
                        .jdk
                        .map_or_else(|| "自动匹配".to_string(), |v| format!("JDK {v}"));
                    self.text(944, 640, &format!("当前实例   /   {selected}"), "B16", K);
                    self.action_box(944, 670, 440, "恢复自动匹配", "java-auto", false);
                }
                if !jdk::installed(model.root, major) {
                    self.main_action("下载并安装 JDK", "get-java")
                } else if current.is_none() {
                    self.main_action("已安装", "")
                } else if required.is_some_and(|v| v != major) {
                    self.main_action("与当前游戏所需版本不同", "")
                } else {
                    self.main_action("用于当前实例", "java-select")
                }
                format!(
                    "安装位置    {}",
                    shorten(&model.root.join("runtime").to_string_lossy(), 54)
                )
            }
        };
        self.footer(if h.error.is_empty() { &hint } else { &h.error }, "info");
        if h.pages() > 1 {
            self.icon("back", 820, 864, 20, if h.page > 0 { K } else { L }, "none");
            self.hit(796, 841, 46, 46, "hub-prev");
            self.label(
                908,
                870,
                &format!("{:02} / {:02}", h.page + 1, h.pages()),
                "M15",
                K,
                "middle",
            );
            self.icon(
                "arrow",
                992,
                864,
                20,
                if h.page + 1 < h.pages() { K } else { L },
                "none",
            );
            self.hit(968, 841, 46, 46, "hub-next")
        }
    }
}
