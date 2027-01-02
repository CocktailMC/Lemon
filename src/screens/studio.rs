use super::*;
use crate::game::options::{FIELDS, GROUPS, ROWS};
use crate::resources::{CATEGORIES, CONDITIONS, Item};

impl Screen {
    pub(crate) fn footer(&mut self, name: &str, icon: &str) {
        self.line(56, 832, 1384, 832, K, 1.1);
        self.icon(icon, 66, 865, 18, G, "none");
        self.text(85, 871, name, "C14", G);
        self.end(
            1294,
            870,
            concat!("COCKTAIL LEMON  /  V", env!("CARGO_PKG_VERSION")),
            "M12",
            G,
        );
        for j in 0..12 {
            let x = 1310 + j * 6;
            self.line(
                x,
                872,
                x + 7,
                858,
                if j < 10 { K } else { Y },
                if j < 10 { 1.6 } else { 3. },
            );
        }
    }
    fn switch(&mut self, x: i32, y: i32, on: bool, key: &str) {
        if on {
            self.fill(x - 24, y - 12, 48, 24, Y)
        } else {
            self.border(x - 24, y - 12, 48, 24, "#858780", 1.2)
        }
        self.fill(
            x + if on { 4 } else { -20 },
            y - 8,
            16,
            16,
            if on { INK } else { "#747671" },
        );
        self.hit(x - 36, y - 23, 72, 46, key)
    }
    fn glyph(&mut self, name: &str, x: i32, y: i32, size: i32, color: &str) {
        let d = icons::glyph(name);
        let scale = size as f32 / 32.;
        write!(self.svg,r#"<path transform="translate({x} {y}) scale({scale}) translate(-16 -16)" d="{d}" fill="{color}" fill-rule="evenodd"/>"#).unwrap()
    }
    pub(super) fn resource_empty(&mut self, text: &str, button: &str, key: &str) {
        self.line(56, 313, 1384, 313, K, 1.);
        self.label(720, 535, text, "B25", K, "middle");
        if !key.is_empty() {
            self.fill(632, 577, 176, 50, Y);
            self.label(720, 608, button, "B16", INK, "middle");
            self.hit(632, 577, 176, 50, key)
        }
    }
    fn resource_toolbar(&mut self, p: &Profile, b: &Browser) {
        self.instance_choice(p, 398);
        self.action_box(696, 234, 143, "添加资源", "market", false);
        for (j, name) in CATEGORIES.iter().enumerate() {
            let x = [56, 164, 293][j];
            let w = [67, 85, 67][j];
            let active = b.category == j;
            let c = if active { K } else { G };
            self.text(x, 264, name, if active { "B17" } else { "C17" }, c);
            self.text(
                x + w - 20,
                264,
                &format!("{:02}", b.inventory[j].len()),
                "M15",
                c,
            );
            if active {
                self.fill(x, 277, w, 3, K)
            }
            self.hit(x, 235, w + 20, 46, &format!("category:{j}"));
        }
        self.border(
            858,
            235,
            345,
            45,
            if b.searching { K } else { "#989A94" },
            if b.searching { 2. } else { 1. },
        );
        self.icon("search", 883, 257, 22, G, "none");
        self.hit(858, 235, 295, 45, "search");
        if b.query.is_empty() {
            self.text(
                906,
                263,
                if b.searching {
                    "|"
                } else {
                    "搜索资源名称或类别"
                },
                "C15",
                G,
            );
            self.border(1163, 245, 24, 24, L, 1.);
            self.label(1175, 262, "/", "M14", G, "middle");
            self.hit(1153, 235, 50, 45, "search")
        } else {
            self.text(906, 263, &shorten(&b.query, 26), "C15", K);
            self.icon("close", 1175, 257, 17, K, "none");
            self.hit(1153, 235, 50, 45, "clear")
        }
        self.border(1217, 235, 167, 45, "#989A94", 1.);
        self.icon("funnel", 1240, 257, 19, K, "none");
        self.text(1261, 263, CONDITIONS[b.condition], "C15", K);
        self.icon("down", 1360, 257, 15, K, "none");
        self.hit(1217, 235, 167, 45, "conditions");
    }
    pub(super) fn resources(&mut self, model: &Model<'_>, b: &mut Browser) {
        self.hub_nav(Tab::Local);
        let Some(p) = model.state.profiles.get(model.state.current) else {
            self.resource_empty("先选择或创建一个实例", "安装 Minecraft", "hub:game");
            self.footer("暂无实例", "cube");
            return;
        };
        if b.graph {
            self.instance_choice(p, 56);
            self.action_box(931, 234, 184, "返回模组列表", "graph", false);
            if !b.loading && p.loader() != "原版" {
                self.action_box(1130, 234, 254, "从 Modrinth 补齐依赖", "repair-mod", true);
            }
            let graph = &b.dependencies;
            self.text(
                377,
                264,
                &format!(
                    "依赖拓扑    /    {} 条关系    ·    缺失 {}    ·    未识别 {}",
                    graph.edges.len(),
                    graph.missing.len(),
                    graph.unknown
                ),
                "B17",
                K,
            );
            let pages = graph.edges.len().div_ceil(7).max(1);
            b.page = b.page.min(pages - 1);
            if graph.edges.is_empty() {
                self.resource_empty(
                    if b.loading {
                        "正在读取模组…"
                    } else {
                        "未发现模组之间的必需依赖"
                    },
                    "",
                    "",
                )
            }
            let rows = &graph.edges[(b.page * 7)..graph.edges.len().min((b.page + 1) * 7)];
            // Share the source node across its outgoing edges on this page.

            for (i, e) in rows.iter().enumerate() {
                let y = 315 + i as i32 * 73;
                if i == 0 || rows[i - 1].from != e.from {
                    let count = rows[i..]
                        .iter()
                        .take_while(|edge| edge.from == e.from)
                        .count() as i32;
                    let center = y + 26 + (count - 1) * 73 / 2;
                    self.border(56, center - 26, 425, 51, L, 1.);
                    self.text(75, center + 6, &shorten(&e.from, 34), "B17", K);
                    self.line(481, center, 546, center, K, 1.3);
                    if count > 1 {
                        self.line(546, y + 26, 546, y + 26 + (count - 1) * 73, K, 1.3);
                    }
                }
                self.border(630, y, 425, 51, L, 1.);
                self.text(649, y + 32, &shorten(&e.to, 34), "B17", K);
                self.line(546, y + 26, 613, y + 26, K, 1.3);
                self.icon("arrow", 616, y + 26, 22, K, "none");
                self.text(1073, y + 32, &shorten(&e.range, 17), "M14", G);
                if e.status != "已安装" {
                    self.fill(1270, y, 114, 51, Y)
                }
                self.label(
                    1327,
                    y + 32,
                    e.status,
                    "B16",
                    if e.status == "已安装" { G } else { INK },
                    "middle",
                );
            }
            self.footer("模组 → 必需前置   /   按 ID 匹配，版本范围仅供参考", "mod");
            if pages > 1 {
                self.icon("back", 670, 865, 20, K, "none");
                self.hit(646, 841, 46, 46, "rprev");
                self.label(
                    762,
                    870,
                    &format!("{} / {pages}", b.page + 1),
                    "M15",
                    K,
                    "middle",
                );
                self.icon("arrow", 850, 865, 20, K, "none");
                self.hit(827, 841, 46, 46, "rnext");
            }
            return;
        }
        self.resource_toolbar(p, b);
        let (rows, pages) = b.visible();
        if rows.is_empty() {
            if b.loading {
                self.resource_empty("正在读取资源…", "", "")
            } else if !b.query.is_empty() || b.condition != 0 {
                self.resource_empty("没有匹配的资源", "清除筛选", "unfilter")
            } else if p.loader() == "原版" && b.category != 1 {
                self.resource_empty("原版实例不支持此类资源", "切换实例", "choose")
            } else {
                self.resource_empty(
                    &format!("尚未添加{}", CATEGORIES[b.category]),
                    "添加资源",
                    "market",
                )
            }
        } else {
            self.line(56, 313, 898, 313, K, 1.35);
            for (x, lab) in [
                (80, "资源名称"),
                (411, "类别"),
                (604, "版本"),
                (821, "启用"),
            ] {
                self.text(x, 342, lab, "C14", G)
            }
            self.line(56, 357, 898, 357, L, 1.);
            for (row, &i) in rows.iter().enumerate() {
                let item = &b.items()[i];
                let y = 358 + row as i32 * 74;
                let ink = if item.enabled { K } else { G };
                if i == b.pick {
                    self.fill(56, y, 842, 73, "#ECECE7");
                    self.fill(56, y, 5, 73, Y)
                }
                self.glyph(item.glyph, 97, y + 37, 34, ink);
                self.text(140, y + 44, &shorten(&item.name, 21), "H21", ink);
                self.text(411, y + 43, item.group, "C16", ink);
                self.text(
                    604,
                    y + 43,
                    &shorten(
                        if item.version.is_empty() {
                            "—"
                        } else {
                            &item.version
                        },
                        17,
                    ),
                    "M16",
                    ink,
                );
                self.hit(56, y, 726, 73, &format!("inspect:{i}"));
                self.switch(836, y + 37, item.enabled, &format!("enable:{i}"));
                if row < 5 {
                    self.line(56, y + 73, 898, y + 73, L, 1.)
                }
            }
            self.resource_detail(p, b, &b.items()[b.pick]);
        }
        let count = b.items().len();
        let enabled = b.items().iter().filter(|m| m.enabled).count();
        let note = if b.category == 0 {
            ""
        } else {
            " · 在游戏内选择使用"
        };
        self.footer(
            &format!(
                "已启用 {enabled} / {count} 个{}{note}",
                CATEGORIES[b.category]
            ),
            "mod",
        );
        if b.category == 0 && !b.loading {
            self.action_box(
                302,
                842,
                235,
                &format!("依赖拓扑   ·   缺失 {}", b.dependencies.missing.len()),
                "graph",
                !b.dependencies.missing.is_empty(),
            );
        }
        if pages > 1 {
            self.icon("back", 610, 864, 20, if b.page > 0 { K } else { L }, "none");
            self.hit(587, 841, 46, 46, "rprev");
            self.label(
                701,
                870,
                &format!("{:02} / {pages:02}", b.page + 1),
                "M15",
                K,
                "middle",
            );
            self.icon(
                "arrow",
                769,
                864,
                20,
                if b.page + 1 < pages { K } else { L },
                "none",
            );
            self.hit(746, 841, 46, 46, "rnext")
        }
    }
    fn resource_detail(&mut self, p: &Profile, b: &Browser, item: &Item) {
        self.fill(944, 312, 440, 159, Y);
        let label = ["MOD", "RESOURCE PACK", "SHADER"][b.category];
        self.text(969, 349, label, "M14", INK);
        let x = 982 + label.len() as i32 * 9;
        self.line(x, 344, x + 30, 344, INK, 1.);
        self.text(
            x + 44,
            349,
            &format!("{:02} / {:02}", b.pick + 1, b.items().len()),
            "M14",
            INK,
        );
        self.glyph(item.glyph, 1342, 349, 38, INK);
        let title = shorten(&item.name, 24);
        let units = title
            .chars()
            .map(|c| match c {
                'i' | 'l' | ' ' => 0.32,
                'W' | 'M' | 'w' | 'm' => 0.93,
                c if c.is_ascii() => 0.56,
                _ => 1.05,
            })
            .sum::<f32>();
        let size = (385. / units.max(1.)).min(84.) as i32;
        self.text(965, 443, &title, &format!("D{size}"), INK);
        let desc = &item.description;
        let (first, second) = desc.split_once('|').unwrap_or_else(|| {
            let mut units = 0;
            let end = desc
                .char_indices()
                .find(|(_, c)| {
                    units += if c.is_ascii() { 1 } else { 2 };
                    units > 48
                })
                .map_or(desc.len(), |(i, _)| i);
            desc.split_at(end)
        });
        self.text(944, 513, &shorten(first, 51), "C16", K);
        self.text(944, 540, &shorten(second, 51), "C16", K);
        for (y, label, value, style) in [
            (
                592,
                "资源版本",
                if item.version.is_empty() {
                    "—"
                } else {
                    item.version.as_str()
                },
                "M16",
            ),
            (642, "游戏版本", p.game_version(), "M16"),
            (692, "加载器", p.loader(), "C16"),
        ] {
            self.line(944, y - 25, 1384, y - 25, L, 1.);
            self.text(944, y + 6, label, "C15", G);
            self.end(1384, y + 6, &shorten(value, 32), style, K);
        }
        self.line(944, 717, 1384, 717, L, 1.);
        self.fill(944, 752, 302, 50, K);
        self.icon("folder", 1050, 777, 20, P, "none");
        self.text(1074, 783, "查看文件", "B16", P);
        self.hit(944, 752, 302, 50, "fileDetails");
        self.border(1258, 752, 126, 50, K, 1.2);
        self.icon("delete", 1295, 777, 19, K, "none");
        self.text(1316, 783, "移除", "B16", K);
        self.hit(1258, 752, 126, 50, "discard");
    }
    pub(super) fn settings(&mut self, model: &Model<'_>, section: usize, advanced: usize) {
        let state = model.state;
        let current = state.profiles.get(state.current);
        self.line(56, 252, 353, 252, K, 1.3);
        for (j, name) in ["实例参数", "启动器偏好", "关于", "高级启动", "实验功能"]
            .iter()
            .enumerate()
        {
            let y = 253 + j as i32 * 74;
            let on = j == section;
            if on {
                self.fill(56, y, 297, 73, Y);
                self.icon("arrow", 322, y + 37, 22, INK, "none");
            }
            self.text(
                74,
                y + 51,
                &format!("0{}", j + 1),
                "D39",
                if on { INK } else { G },
            );
            self.text(
                143,
                y + 45,
                name,
                if on { "B19" } else { "C19" },
                if on { INK } else { K },
            );
            self.hit(56, y, 297, 73, &format!("section:{j}"));
            self.line(56, y + 73, 353, y + 73, L, 1.);
        }
        self.action_box(56, 678, 297, "游戏目录与首次设置", "setup", false);
        if current.is_some() {
            self.border(56, 748, 297, 54, K, 1.2);
            self.icon("export", 84, 775, 20, K, "none");
            self.text(107, 781, "导出实例配置", "B16", K);
            self.end(330, 780, "JSON", "M13", G);
            self.hit(56, 748, 297, 54, "studio-export");
        }
        if matches!(section, 1 | 3) || (matches!(section, 0 | 4) && current.is_some()) {
            self.icon("checkring", 1067, 170, 20, G, "none");
            self.text(1087, 176, "自动保存", "C15", G);
            self.border(1212, 142, 172, 55, K, 1.4);
            self.icon("reset", 1248, 169, 21, K, "none");
            self.text(1272, 176, "恢复默认", "B17", K);
            self.hit(1212, 142, 172, 55, "resetSettings");
        }
        self.line(426, 252, 1384, 252, K, 1.3);
        match section {
            1 => self.preferences(state),
            2 => self.about(),
            4 if current.is_some() => {
                let p = current.unwrap();
                self.text(426, 299, &shorten(&p.name, 18), "B22", K);
                self.icon("down", 760, 292, 18, K, "none");
                self.hit(426, 263, 360, 58, "choose");
                self.end(1384, 299, "实验功能    /    仅对当前实例生效", "C15", G);
                self.line(426, 333, 1384, 333, L, 1.);
                self.text(426, 389, "CRaC 进程快照", "B22", K);
                self.text(
                    426,
                    427,
                    "加载器启动前创建 C1 检查点，与 JVM 类快照互斥。",
                    "C16",
                    G,
                );
                self.switch(1348, 384, p.tuning.crac, "tune:crac");
                self.line(426, 470, 1384, 470, L, 1.);
                self.text(426, 525, "Zulu CRaC JDK", "B19", K);
                match p.java(model.root) {
                    Some(m @ (21 | 25)) if matches!(p.loader(), "Fabric" | "NeoForge") => {
                        let ready = crate::game::crac::runtime(model.root, m, model.java).is_some();
                        self.text(
                            426,
                            563,
                            &format!("Java {m}   /   Linux Warp   ·   与常规 Java 分开使用"),
                            "C16",
                            G,
                        );
                        if ready {
                            self.icon("checkring", 1284, 530, 20, K, "none");
                            self.end(1384, 536, "已就绪", "B17", K);
                        } else {
                            self.action_box(
                                1160,
                                508,
                                224,
                                &format!("下载 JDK {m}"),
                                "crac-install",
                                true,
                            );
                        }
                    }
                    _ => self.text(
                        426,
                        563,
                        "请切换至 Java 21 或 25 的 Fabric 或 NeoForge 实例。",
                        "C16",
                        G,
                    ),
                }
                self.line(426, 613, 1384, 613, L, 1.);
                self.text(426, 664, "C2 / C3 时序诊断", "B19", K);
                self.switch(1348, 657, p.tuning.crac_trace, "tune:trace");
                self.text(
                    426,
                    703,
                    "记录模组初始化、原生库和主菜单时序到 lemon.log，不创建 C2 / C3 快照。",
                    "C16",
                    G,
                );
                self.line(426, 739, 1384, 739, L, 1.);
                self.text(426, 779, "后台预热主菜单", "B19", K);
                self.switch(1348, 774, p.tuning.preheat, "tune:preheat");
                self.text(
                    426,
                    813,
                    "登录后回到首页自动启动一次，持续占用内存和显存。15 分钟后自动显示窗口。",
                    "C16",
                    G,
                );
            }
            3 => {
                self.advanced_panel(state.global.tuning, &state.global.options, advanced, None);
            }
            _ => {
                if let Some(p) = current {
                    self.parameters(p, model.root)
                } else {
                    self.text(427, 318, "前往实例库创建实例", "B22", K);
                    self.icon("arrow", 700, 309, 22, K, "none");
                    self.hit(427, 278, 360, 64, "instances")
                }
            }
        }
        if section == 3 {
            self.footer(
                if !state.global.options.can_restore() {
                    "全局参数已暂停快照和预热，实例可单独覆盖。"
                } else {
                    "全局设置自动保存。前往启动台 → 启动参数 → 高级启动，可为单个实例单独配置。"
                },
                "info",
            )
        } else if let Some(p) = current
            && section == 4
            && (p.tuning.crac || p.tuning.snapshot)
            && !p.options.can_restore()
        {
            self.footer(
                "自定义 Java、JVM 参数、环境变量、包装器或优先级已启用，快照和预热暂停。",
                "info",
            )
        } else if let Some(p) = current
            && matches!(section, 3 | 4)
            && p.tuning.preheat
            && !p.options.can_warm()
        {
            self.footer(
                "配置了直达目标、额外游戏参数或启动前后命令，后台预热暂停。",
                "info",
            )
        } else if section == 2 {
            self.footer("Minecraft Java 版启动器", "info")
        } else {
            self.footer("配置保存在本机游戏目录的 lemon.json 中", "folder")
        }
    }
    pub(crate) fn advanced_panel(
        &mut self,
        t: crate::profiles::Tuning,
        options: &crate::game::options::Options,
        advanced: usize,
        local: Option<&Profile>,
    ) {
        self.text(
            426,
            299,
            if local.is_some() {
                "当前实例"
            } else {
                "全局默认"
            },
            "B22",
            K,
        );
        if local.is_some() {
            self.icon("reset", 585, 292, 18, G, "none");
            self.text(605, 298, "全部跟随全局", "C15", K);
            self.hit(565, 265, 205, 51, "inherit-all");
        } else {
            self.text(552, 298, "应用到未单独设置的实例", "C15", G);
        }
        for (index, name) in GROUPS.iter().enumerate() {
            let x = 794 + index as i32 * 118;
            let selected = advanced == index;
            if selected {
                self.fill(x, 267, 118, 48, Y);
            }
            self.label(
                x + 59,
                298,
                name,
                "B17",
                if selected { INK } else { K },
                "middle",
            );
            self.hit(x, 267, 118, 48, &format!("advanced:{index}"));
        }
        if advanced > 0 {
            let offset = (advanced - 1) * ROWS;
            let end = if advanced == GROUPS.len() - 1 {
                FIELDS.len()
            } else {
                offset + ROWS
            };
            let pitch = 483 / (end - offset) as i32;
            for (i, f) in FIELDS[offset..end].iter().enumerate() {
                let y = 333 + i as i32 * pitch;
                let action = format!("option:{}", offset + i);
                self.line(426, y, 1384, y, L, 1.);
                self.text(426, y + pitch / 2 + 7, f.label, "B18", K);
                self.text(630, y + pitch / 2 + 7, f.hint, "C15", G);
                let overridden = local.is_some_and(|p| p.overrides(f.key));
                if overridden {
                    self.icon("reset", 1176, y + pitch / 2, 18, K, "none");
                    self.hit(1154, y + 1, 44, pitch - 2, &format!("inherit:{}", f.key));
                }
                if f.toggle {
                    self.switch(1348, y + pitch / 2, options.has(f.key), &action);
                } else {
                    let value = match options.get(f.key) {
                        None => "设置".to_string(),
                        Some(_)
                            if matches!(
                                f.key,
                                "env" | "before" | "after" | "wrapper" | "game" | "jvm"
                            ) =>
                        {
                            "已配置".to_string()
                        }
                        Some(v) => shorten(v, 8),
                    };
                    self.end(1346, y + pitch / 2 + 7, &value, "B16", K);
                    self.icon("arrow", 1374, y + pitch / 2, 18, K, "none");
                }
                if overridden {
                    self.hit(426, y + 1, 728, pitch - 2, &action);
                    self.hit(1198, y + 1, 186, pitch - 2, &action);
                } else {
                    self.hit(426, y + 1, 958, pitch - 2, &action);
                }
            }
        } else {
            for (i, (label, note, on, key)) in [
                (
                    "JVM 类快照",
                    "Java 17+ · 正常退出后生成，下次启动复用已加载的类。",
                    t.snapshot,
                    "snapshot",
                ),
                (
                    "初始堆内存",
                    "启动时预留最大堆的 50%，会增加初始内存占用。",
                    t.initial_heap,
                    "heap",
                ),
                (
                    "G1 垃圾收集器",
                    "显式选择 G1，关闭后沿用 Java 默认值。",
                    t.g1,
                    "g1",
                ),
                (
                    "字符串去重",
                    "减少重复字符串占用，同时启用 G1。",
                    t.dedup,
                    "dedup",
                ),
                (
                    "并行引用处理",
                    "让多个 GC 工作线程共同处理引用。",
                    t.parallel_refs,
                    "refs",
                ),
                (
                    "保留上次日志",
                    "启动前将日志轮换为 lemon.previous.log。",
                    t.backup_log,
                    "log",
                ),
                (
                    "启动前检查模组",
                    "缺失或停用必需前置时阻止启动，可能增加耗时。",
                    t.check_mods,
                    "check",
                ),
            ]
            .iter()
            .enumerate()
            {
                let y = 333 + i as i32 * 69;
                self.line(426, y, 1384, y, L, 1.);
                self.text(426, y + 41, label, "B18", K);
                self.text(640, y + 41, note, "C15", G);
                if local.is_some_and(|p| p.overrides(key)) {
                    self.icon("reset", 1176, y + 35, 18, K, "none");
                    self.hit(1154, y + 1, 44, 67, &format!("inherit:{key}"));
                }
                self.switch(1348, y + 35, *on, &format!("tune:{key}"));
            }
        }
    }
    fn parameters(&mut self, p: &Profile, root: &Path) {
        self.icon("cube", 440, 292, 30, K, "none");
        let name = shorten(&p.name, 14);
        self.text(470, 302, &name, "B28", K);
        let dx = 487
            + name
                .chars()
                .map(|c| if c.is_ascii() { 18 } else { 27 })
                .sum::<i32>()
                .min(225);
        self.icon("down", dx, 292, 18, K, "none");
        self.line(dx + 28, 281, dx + 28, 303, L, 1.);
        self.text(dx + 51, 298, &shorten(p.game_version(), 8), "M16", G);
        self.text(dx + 130, 298, "/", "M16", G);
        self.text(dx + 154, 298, p.loader(), "C16", G);
        self.hit(426, 263, 555, 58, "choose");
        self.end(1383, 299, "仅对当前实例生效", "C15", G);
        for y in [333, 443, 647, 734] {
            self.line(426, y, 1384, y, L, 1.)
        }
        self.text(426, 397, "Java 运行环境", "B18", K);
        self.text(
            616,
            396,
            if p.options.has("java") {
                "使用自定义 Java 路径"
            } else if p.jdk.is_some() {
                "使用指定的 JDK"
            } else {
                "根据游戏版本自动匹配"
            },
            "C15",
            G,
        );
        let java = p
            .java(root)
            .map_or_else(|| "Java".into(), |v| format!("Java {v}"));
        self.end(1322, 397, &java, "M19", K);
        self.icon("info", 1371, 390, 20, G, "none");
        self.hit(426, 354, 958, 72, "hub:java");
        self.text(426, 506, "分配内存", "B18", K);
        self.text(522, 506, "Memory", "D25", G);
        if p.options.has("auto") {
            self.text(635, 505, "自动 · 调整后改为手动", "C15", G);
        }
        for (x, key, disabled) in [
            (1276, "minus", p.heap() <= Memory::MIN),
            (1335, "plus", p.heap() >= Memory::maximum()),
        ] {
            let c = if disabled { L } else { K };
            self.border(x, 473, 49, 49, c, 1.2);
            self.line(x + 15, 498, x + 34, 498, c, 1.8);
            if key == "plus" {
                self.line(x + 24, 488, x + 24, 507, c, 1.8)
            }
            if !disabled {
                self.hit(x, 473, 49, 49, key)
            }
        }
        self.ruler(Ruler::SETTINGS);
        self.text(426, 697, "窗口大小", "B18", K);
        let full = p.resolution == "全屏" && !p.options.has("original");
        let label = p.window_label();
        self.border(1140, 667, 244, 48, if full { L } else { "#93958F" }, 1.2);
        self.text(
            1163,
            697,
            if full { &p.windowed } else { &label },
            "M16",
            if full { G } else { K },
        );
        self.icon("down", 1357, 691, 17, if full { L } else { K }, "none");
        if !full {
            self.hit(1140, 667, 244, 48, "chooseSize")
        }
        self.text(426, 789, "全屏启动", "B18", K);
        self.switch(1348, 782, full, "fullscreen");
    }
    fn preferences(&mut self, state: &Settings) {
        self.text(426, 302, "启动器偏好", "B28", K);
        self.end(1384, 299, "对所有实例生效", "C15", G);
        self.text(74, 656, "深色模式", "B17", K);
        self.switch(317, 650, state.dark, "theme");
        self.line(426, 333, 1384, 333, L, 1.);
        for (i, (name, note)) in [
            (
                "Minecraft 下载源",
                "BMCLAPI 镜像由 bangbang93 提供。镜像不可用时自动回退到官方源。",
            ),
            (
                "记住上次选择的实例",
                "再次打开启动器时，自动选中上次使用的实例。",
            ),
            ("减少动态效果", "关闭窗口和页面切换动画，减少悬停效果。"),
            ("实例库默认视图", "设置下次打开实例库时使用的布局。"),
            (
                "实例库默认排序",
                "按最近游玩、名称、游戏版本或内存排列实例。",
            ),
        ]
        .iter()
        .enumerate()
        {
            let y = 333 + 96 * i as i32;
            self.text(426, y + 40, name, "B19", K);
            self.text(426, y + 70, note, "C15", G);
            if i < 4 {
                self.line(426, y + 96, 1384, y + 96, L, 1.)
            }
        }
        let mirror = state.download_source == crate::install::Source::Bmclapi;
        self.action_box(1160, 358, 112, "官方源", "source:official", !mirror);
        self.action_box(1272, 358, 112, "BMCLAPI", "source:bmclapi", mirror);
        self.switch(1348, 477, state.remember, "remember");
        self.switch(1348, 573, state.reduce_motion, "reduce");
        for (x, key, label, on) in [
            (1160, "grid", "卡片", state.default_grid),
            (1272, "list", "列表", !state.default_grid),
        ] {
            if on {
                self.fill(x, 645, 112, 48, K)
            } else {
                self.border(x, 645, 112, 48, "#90928E", 1.)
            }
            let ink = if on { P } else { K };
            self.icon(key, x + 30, 669, 18, ink, "none");
            self.text(x + 49, 675, label, "B15", ink);
            self.hit(x, 645, 112, 48, &format!("layout:{key}"))
        }
        self.border(1160, 741, 224, 48, "#999B93", 1.2);
        self.text(1181, 771, SORT[state.default_sort], "C16", K);
        self.icon("down", 1356, 765, 17, K, "none");
        self.hit(1160, 741, 224, 48, "prefsort");
    }
    fn about(&mut self) {
        self.text(422, 380, "Cocktail", "H110", K);
        self.text(831, 380, "Lemon", "D112", K);
        for (x, y) in [(25, 0), (18, 18), (0, 25), (-18, 18)] {
            self.line(1181 - x, 311 - y, 1181 + x, 311 + y, Y, 8.)
        }
        self.text(428, 452, "Minecraft Java 版启动器", "B23", K);
        self.end(1384, 452, concat!("V", env!("CARGO_PKG_VERSION")), "M18", K);
        self.line(426, 495, 1384, 495, K, 1.2);
        self.text(
            426,
            548,
            "Lemon 是 CocktailMC 旗下的 Minecraft Java 版启动器，使用 Rust 和 Cocktail Tessel 构建。",
            "C17",
            K,
        );
        self.text(
            426,
            581,
            concat!(
                "github.com/CocktailMC/Lemon     /     ",
                env!("CARGO_PKG_LICENSE")
            ),
            "C17",
            G,
        );
        for (y, name, key) in [
            (640, "键盘快捷键", "shortcuts"),
            (725, "开源许可", "licences"),
        ] {
            self.line(426, y, 1384, y, L, 1.);
            self.text(426, y + 49, name, "B18", K);
            self.icon("ne", 1362, y + 43, 21, K, "none");
            self.hit(426, y, 958, 85, key);
        }
    }
}
