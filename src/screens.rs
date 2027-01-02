//! Data and hit regions for the Cocktail Lemon Studio desktop layouts.
mod hub;
mod ruler;
pub use hub::{Hub, Tab};
mod studio;
use crate::memory::Memory;
use crate::{
    art::Page,
    art::Target,
    icons,
    profiles::{Profile, Settings},
    resources::Browser,
    ui::Rect,
};
pub use ruler::Ruler;
use std::{
    fmt::Write,
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) const K: &str = "#141414";
pub(crate) const P: &str = "#F6F6F3";
pub(crate) const G: &str = "#595B5C";
pub(crate) const Y: &str = "#FFE41E";
pub(crate) const L: &str = "#C5C6C3";
// Ink on a yellow control stays dark in either theme.
pub(crate) const INK: &str = "rgb(20,20,20)";

pub const SORT: [&str; 4] = ["最近游玩", "游戏版本", "实例名称", "分配内存"];
pub const LOADERS: [&str; 6] = ["全部加载器", "原版", "Fabric", "Forge", "NeoForge", "Quilt"];

#[derive(Default, Clone)]
pub struct Library {
    pub stars: bool,
    pub grid: bool,
    pub sort: usize,
    pub loader: usize,
    pub page: usize,
    pub query: String,
    pub searching: bool,
}

#[derive(Default)]
pub struct Workspace {
    pub route: Page,
    pub library: Library,
    pub resources: Browser,
    pub hub: Hub,
    pub section: usize,
    pub advanced: usize,
}
impl Workspace {
    pub fn new(state: &Settings) -> Self {
        Self {
            library: Library {
                grid: state.default_grid,
                sort: state.default_sort,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}
fn version_key(s: &str) -> Vec<u32> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter_map(|s| s.parse().ok())
        .collect()
}
impl Library {
    pub fn indices(&self, state: &Settings) -> Vec<usize> {
        let items = &state.profiles;
        let query = self.query.to_lowercase();
        let mut rows: Vec<_> = (0..items.len())
            .filter(|&i| {
                let p = &items[i];
                if (self.stars && !p.favorite)
                    || (self.loader != 0 && p.loader() != LOADERS[self.loader])
                {
                    return false;
                }
                let fields = format!("{} {} {}", p.name, p.version, p.loader()).to_lowercase();
                query.split_whitespace().all(|word| fields.contains(word))
            })
            .collect();
        rows.sort_by(|&a, &b| {
            let (a, b) = (&items[a], &items[b]);
            match self.sort {
                1 => version_key(&b.version).cmp(&version_key(&a.version)),
                2 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                3 => b.heap().cmp(&a.heap()),
                _ => b.last_played.cmp(&a.last_played),
            }
        });
        rows
    }
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn played(p: &Profile) -> String {
    let mins = now().saturating_sub(p.last_played) / 60;
    match mins {
        _ if p.last_played == 0 => "从未游玩".into(),
        0 => "刚刚".into(),
        1..60 => format!("{mins} 分钟前"),
        60..1440 => format!("{} 小时前", mins / 60),
        1440..2880 => "昨天".into(),
        _ => format!("{} 天前", mins / 1440),
    }
}
pub(crate) fn shorten(s: &str, units: usize) -> String {
    let mut width = 0;
    let mut out = String::new();
    for c in s.chars() {
        width += if c.is_ascii() { 1 } else { 2 };
        if width > units {
            out.pop();
            out.push('…');
            break;
        }
        out.push(c)
    }
    out
}

pub struct Screen {
    pub svg: String,
    pub targets: Vec<Target>,
}

struct Info<'a> {
    p: &'a Profile,
    index: usize,
    on: bool,
    installed: bool,
    java: String,
    mods: usize,
    total: usize,
}
impl Info<'_> {
    fn serial(&self) -> String {
        format!("{:02}", self.index + 1)
    }
}
pub struct Model<'a> {
    pub java: Option<&'a Path>,
    pub state: &'a Settings,
    pub versions: &'a [String],
    pub player: &'a str,
    pub busy: bool,
    pub warm: Option<bool>,
    pub activity: (usize, usize, bool, bool),
    pub root: &'a Path,
}
impl Model<'_> {
    fn info(&self, i: usize) -> Info<'_> {
        let p = &self.state.profiles[i];
        let (mut mods, mut total) = (0, 0);
        for e in fs::read_dir(self.state.directory(self.root, i).join("mods"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.ends_with(".jar") {
                mods += 1;
                total += 1
            } else if name.ends_with(".jar.disabled") {
                total += 1
            }
        }
        let java = p
            .java(self.root)
            .map_or_else(|| "Java".to_owned(), |v| format!("Java {v}"));
        Info {
            p,
            index: i,
            on: self.state.current == i,
            installed: self.versions.contains(&p.version),
            java,
            mods,
            total,
        }
    }
}

// Shared by the page artwork, hit regions and the native animated indicator.
const NAV: [(Page, &str, &str, i32, i32); 4] = [
    (Page::Home, "home", "启动台", 454, 52),
    (Page::Library, "instances", "实例库", 575, 52),
    (Page::Resources, "resources", "资源中心", 702, 68),
    (Page::Settings, "settings", "设置", 816, 38),
];

pub fn indicator(page: Page) -> Rect {
    let &(_, _, _, x, width) = NAV.iter().find(|item| item.0 == page).unwrap();
    Rect((x - width / 2) as f32, 81., width as f32, 5.)
}

impl Screen {
    pub fn build(model: &Model<'_>, view: &mut Workspace, targets: Vec<Target>) -> Self {
        let mut s = Self {
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1440\" height=\"900\">".into(),
            targets,
        };
        s.header(model, view.route);
        match view.route {
            Page::Home => s.launcher(model),
            Page::Library => s.library(model, &mut view.library),
            Page::Resources if view.hub.tab != Tab::Local => s.hub(model, &view.hub),
            Page::Resources => s.resources(model, &mut view.resources),
            Page::Settings => s.settings(model, view.section, view.advanced),
        }
        s.svg.push_str("</svg>");
        s
    }
    pub(crate) fn header(&mut self, model: &Model<'_>, route: Page) {
        for (page, key, label, x, _) in NAV {
            let on = page == route;
            self.label(
                x,
                51,
                label,
                if on { "B16" } else { "C16" },
                if on { K } else { "#383937" },
                "middle",
            );
            self.hit(x - 48, 14, 96, 62, key);
        }
        let (active, running, unread, open) = model.activity;
        if open || active > 0 {
            self.fill(878, 24, 111, 39, Y);
        }
        let color = if open || active > 0 { INK } else { K };
        self.text(891, 50, "任务", "B16", color);
        self.text(932, 50, &format!("{active:02}"), "M15", color);
        for i in 0..4 {
            let y = 32 + i * 6;
            self.fill(
                961,
                y,
                15,
                3,
                if i < running as i32 {
                    INK
                } else if active > 0 || open {
                    "#C3A900"
                } else {
                    L
                },
            );
        }
        if unread && !open {
            self.circle(985, 26, 5, if active > 0 { K } else { Y });
        }
        self.hit(878, 15, 116, 58, "tasks");
        self.line(1006, 28, 1006, 60, L, 1.);
        let name = model.player;
        let badge = if name.len() < 2 {
            "MC"
        } else if name.ends_with(|c: char| c.is_ascii_digit()) {
            &name[name.len() - 2..]
        } else {
            &name[..2]
        };
        let (tile, letter) = if model.state.dark { (Y, INK) } else { (INK, Y) };
        self.fill(1032, 25, 36, 36, tile);
        self.label(1050, 49, &badge.to_uppercase(), "H17", letter, "middle");
        self.text(
            1082,
            50,
            &if name.is_empty() {
                "登录".into()
            } else {
                shorten(name, 10)
            },
            if name.is_empty() {
                "B17"
            } else if name.len() > 9 {
                "H13"
            } else {
                "H17"
            },
            K,
        );
        self.icon("down", 1192, 44, 16, K, "none");
        self.hit(1019, 14, 186, 60, "account");
    }
    pub(crate) fn hit(&mut self, x: i32, y: i32, w: i32, h: i32, action: &str) {
        self.targets
            .push((action.into(), Rect(x as f32, y as f32, w as f32, h as f32)))
    }
    pub(crate) fn label(
        &mut self,
        x: i32,
        y: i32,
        txt: &str,
        style: &str,
        color: &str,
        anchor: &str,
    ) {
        let (face, size) = style.split_at(1);
        let family = match face {
            "H" | "I" => "Inter",
            "D" => "Bodoni Moda",
            "M" => "DM Mono",
            _ => "Noto Sans CJK SC",
        };
        let weight = if matches!(face, "H" | "B") { 700 } else { 400 };
        let italic = if face == "D" { "italic" } else { "normal" };
        let spacing = match style {
            "D84" => -4.95,
            "D39" => -2.25,
            "D25" => -0.9,
            "D35" => -1.9,
            "H76" => -5.,
            "H110" => -7.5,
            "D112" => -5.6,
            "B28" | "H21" => -0.8,
            "D76" => -4.94,
            "D87" => -6.5,
            "D50" => -3.,
            "D52" => -2.5,
            "D23" => -1.,
            "H108" => -7.,
            "B41" => -1.75,
            "B27" => -0.85,
            "M23" => -0.7,
            "M22" | "H22" | "H17" | "B19" => -0.5,
            "M17" => -0.25,
            "M12" => 0.6,
            _ => 0.,
        };
        let txt = txt
            .replace(['\u{fffe}', '\u{ffff}'], " ")
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        write!(self.svg,r#"<text x="{x}" y="{y}" font-family="{family}" font-size="{size}" font-weight="{weight}" font-style="{italic}" letter-spacing="{spacing}" xml:space="preserve" fill="{color}" text-anchor="{anchor}">{txt}</text>"#).unwrap()
    }
    pub(crate) fn text(&mut self, x: i32, y: i32, txt: &str, style: &str, color: &str) {
        self.label(x, y, txt, style, color, "start")
    }
    pub(crate) fn end(&mut self, x: i32, y: i32, txt: &str, style: &str, color: &str) {
        self.label(x, y, txt, style, color, "end")
    }
    pub(crate) fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: &str) {
        write!(
            self.svg,
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{color}"/>"#
        )
        .unwrap()
    }
    pub(crate) fn border(&mut self, x: i32, y: i32, w: i32, h: i32, color: &str, sw: f32) {
        let (x, y, w, h) = (
            x as f32 + sw / 2.,
            y as f32 + sw / 2.,
            w as f32 - sw,
            h as f32 - sw,
        );
        write!(self.svg,r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="none" stroke="{color}" stroke-width="{sw}"/>"#).unwrap()
    }
    pub(crate) fn line(&mut self, x: i32, y: i32, x2: i32, y2: i32, color: &str, sw: f32) {
        write!(
            self.svg,
            r#"<path d="M{x} {y}L{x2} {y2}" stroke="{color}" stroke-width="{sw}"/>"#
        )
        .unwrap()
    }
    pub(crate) fn circle(&mut self, x: i32, y: i32, r: i32, color: &str) {
        write!(
            self.svg,
            r#"<circle cx="{x}" cy="{y}" r="{r}" fill="{color}"/>"#
        )
        .unwrap()
    }
    pub(crate) fn icon(&mut self, name: &str, x: i32, y: i32, size: i32, color: &str, fill: &str) {
        let (path, scale) = (icons::path(name), size as f32 / 24.);
        write!(self.svg,r#"<path d="{path}" transform="translate({x} {y}) scale({scale}) translate(-12 -12)" stroke-linejoin="round" stroke-linecap="round" stroke-width="1.8" stroke="{color}" fill="{fill}"/>"#).unwrap()
    }
    fn library(&mut self, model: &Model<'_>, v: &mut Library) {
        let all = &model.state.profiles;
        let count = all.len();
        let horizon = crate::install::horizon::location()
            .is_ok_and(|dir| dir.join("launcher.json").is_file());
        if horizon {
            self.action_box(735, 146, 132, "Horizon", "hub:horizon", false);
        }
        self.action_box(881, 146, 132, "安装游戏", "hub:game", false);
        self.icon("reset", 326, 257, 20, K, "none");
        self.text(347, 264, "扫描本地", "C16", G);
        self.hit(307, 233, 124, 48, "refresh");
        let stars = all.iter().filter(|p| p.favorite).count();
        for (on, x, title, n, action) in [
            (!v.stars, 56, "全部", count, "all"),
            (v.stars, 195, "收藏", stars, "stars"),
        ] {
            let c = if on { K } else { G };
            self.text(x, 264, title, if on { "B17" } else { "C17" }, c);
            self.text(x + 45, 264, &format!("{n:02}"), "M15", c);
            let left = if x == 56 { x } else { x - 30 };
            if on {
                self.fill(left, 277, x + 66 - left, 3, K)
            }
            self.hit(left, 235, 98, 46, action)
        }
        self.icon(
            "favorite",
            176,
            258,
            20,
            if v.stars { K } else { G },
            if v.stars { Y } else { "none" },
        );
        self.border(
            568,
            235,
            343,
            45,
            if v.searching { K } else { "#989A94" },
            if v.searching { 2. } else { 1. },
        );
        self.hit(568, 235, 292, 45, "search");
        self.icon("search", 594, 257, 22, G, "none");
        if v.query.is_empty() {
            self.text(617, 263, "搜索实例名称或版本", "C15", G);
            self.border(871, 245, 24, 24, L, 1.);
            self.text(879, 262, "/", "M14", G);
            self.hit(860, 235, 51, 45, "search")
        } else {
            self.text(617, 263, &shorten(&v.query, 27), "C15", K);
            self.icon("close", 883, 257, 15, G, "none");
            self.hit(860, 235, 51, 45, "clear")
        }
        if v.searching {
            self.fill(569, 277, 340, 3, Y)
        }
        for (x, w, icon, desc, action) in [
            (925, 168, "funnel", LOADERS[v.loader], "loader"),
            (1107, 163, "sort", SORT[v.sort], "sort"),
        ] {
            self.hit(x, 235, w, 45, action);
            self.border(x, 235, w, 45, "#989A94", 1.);
            self.icon(icon, x + 23, 257, 18, K, "none");
            self.text(x + 44, 263, desc, "C15", K);
            self.icon("down", x + w - 21, 257, 15, K, "none")
        }
        for (x, active, key) in [(1284, v.grid, "grid"), (1334, !v.grid, "list")] {
            self.hit(x, 235, 50, 45, key);
            if active {
                self.fill(x, 235, 50, 45, K)
            } else {
                self.border(x, 235, 50, 45, "#989A94", 1.)
            }
            self.icon(key, x + 25, 257, 20, if active { P } else { K }, "none")
        }
        let rows = v.indices(model.state);
        let pages = rows.len().div_ceil(3).max(1);
        v.page = v.page.min(pages - 1);
        if rows.is_empty() {
            let (msg, btn, key) = if all.is_empty() {
                (
                    if horizon {
                        "还没有 Java 版实例"
                    } else {
                        "还没有实例"
                    },
                    "安装 Minecraft",
                    "hub:game",
                )
            } else if v.stars && stars == 0 {
                ("还没有收藏", "显示全部", "reset")
            } else {
                ("没有匹配的实例", "清除筛选", "reset")
            };
            self.icon("search", 720, 463, 42, K, "none");
            self.label(720, 534, msg, "B27", K, "middle");
            self.fill(636, 574, 168, 50, Y);
            self.label(720, 605, btn, "B16", INK, "middle");
            self.hit(636, 574, 168, 50, key)
        } else if !v.grid {
            self.line(56, 313, 1384, 313, K, 1.35);
            for (name, x) in [
                ("编号", 25),
                ("实例名称", 151),
                ("游戏版本", 492),
                ("加载器", 666),
                ("分配内存", 841),
                ("操作", 1064),
            ] {
                self.text(56 + x, 343, name, "C14", G);
            }
            self.line(56, 361, 1384, 361, L, 1.);
        }
        let visible = &rows[(3 * v.page)..rows.len().min(3 * v.page + 3)];
        for (slot, i) in visible.iter().enumerate() {
            let row = model.info(*i);
            if v.grid {
                self.tile(&row, 56 + 450 * slot as i32)
            } else {
                self.row(&row, 362 + 142 * slot as i32, slot + 1 == visible.len())
            }
        }
        let offset = if v.grid { 20 } else { 0 };
        write!(self.svg, r#"<g transform="translate(0 {offset})">"#).unwrap();
        self.line(56, 812, 1384, 812, K, 1.);
        self.icon("cube", 66, 845, 18, G, "none");
        self.text(
            85,
            851,
            &if rows.len() == count {
                format!("共 {count} 个实例")
            } else {
                format!("显示 {} / {count} 个实例", rows.len())
            },
            "C14",
            G,
        );
        self.line(222, 838, 222, 853, L, 1.);
        self.icon("favorite", 250, 845, 17, G, "none");
        self.text(268, 851, &format!("已收藏 {stars} 个"), "C14", G);
        if pages > 1 {
            self.label(
                720,
                851,
                &format!("{:02} / {pages:02}", v.page + 1),
                "M16",
                K,
                "middle",
            );
            for (x, key, enabled) in [
                (638, "back", v.page > 0),
                (802, "arrow", v.page + 1 < pages),
            ] {
                self.icon(key, x, 845, 22, if enabled { K } else { L }, "none");
                if enabled {
                    self.hit(
                        x - 24,
                        823 + offset,
                        48,
                        44,
                        if key == "back" { "page-" } else { "page+" },
                    )
                }
            }
        }
        self.end(
            1294,
            850,
            concat!("COCKTAIL LEMON  /  V", env!("CARGO_PKG_VERSION")),
            "M12",
            G,
        );
        for j in 0..12 {
            self.line(
                1310 + j * 6,
                852,
                1317 + j * 6,
                838,
                if j < 10 { K } else { Y },
                if j < 10 { 1.6 } else { 3. },
            )
        }
        self.svg.push_str("</g>");
    }
    fn favorite(&mut self, r: &Info<'_>, x: i32, y: i32) {
        self.icon(
            "favorite",
            x,
            y,
            23,
            K,
            if r.p.favorite { Y } else { "none" },
        );
        self.hit(x - 22, y - 22, 44, 44, &format!("fav:{}", r.index))
    }
    fn tag(&mut self, x: i32, y: i32) {
        self.fill(x, y, 48, 24, Y);
        self.text(x + 11, y + 17, "当前", "B13", INK)
    }
    fn meter(&mut self, x: i32, y: i32, w: i32, memory: Memory) {
        let filled = ((memory.tenths() as f64 * 24. / Memory::maximum().tenths() as f64).round()
            as i32)
            .max(1);
        for i in 0..24 {
            let left = x + i * (w + 2) / 24;
            let right = x + (i + 1) * (w + 2) / 24;
            self.fill(
                left,
                y,
                right - left - 2,
                13,
                if i < filled { K } else { "#D3D4CE" },
            )
        }
    }
    fn row(&mut self, r: &Info<'_>, y: i32, last: bool) {
        let p = r.p;
        if r.on {
            self.fill(56, y, 1328, 141, "#EEEEE9");
            self.fill(56, y, 5, 141, Y)
        }
        self.label(123, y + 96, &r.serial(), "D76", K, "middle");
        let name = shorten(&p.name, if r.on { 13 } else { 16 });
        self.text(206, y + 65, &name, "B27", K);
        self.icon("time", 215, y + 93, 17, G, "none");
        self.text(232, y + 99, &played(p), "C15", G);
        if r.on {
            let w: i32 = name
                .chars()
                .map(|c| if c.is_ascii() { 18 } else { 26 })
                .sum();
            self.tag(220 + w.min(196), y + 42);
        }
        self.line(512, y + 41, 512, y + 100, L, 1.);
        self.text(
            548,
            y + 64,
            &shorten(p.game_version(), 12),
            if p.game_version().len() > 10 {
                "M17"
            } else {
                "M23"
            },
            K,
        );
        self.text(548, y + 99, &r.java, "M15", G);
        self.text(
            722,
            y + 64,
            p.loader(),
            if p.loader() == "原版" { "B20" } else { "H22" },
            K,
        );
        self.text(722, y + 99, &format!("{} 个模组", r.mods), "C15", G);
        self.text(897, y + 64, &format!("{} GB", p.heap()), "M22", K);
        self.meter(898, y + 86, 150, p.heap());
        self.favorite(r, 478, y + 70);
        self.commands(r, 1120, y + 46, 140);
        // Hit test nested controls before the full-width row beneath them.
        self.hit(56, y, 1328, 141, &format!("pick:{}", r.index));
        if !last {
            self.line(56, y + 142, 1384, y + 142, L, 1.)
        }
    }
    fn tile(&mut self, r: &Info<'_>, x: i32) {
        let p = r.p;
        self.border(
            x,
            312,
            428,
            496,
            if r.on { K } else { "#A9ABA4" },
            if r.on { 1.65 } else { 1. },
        );
        if r.on {
            self.fill(x + 2, 314, 424, 7, Y);
            self.tag(x + 135, 354)
        }
        self.text(x + 19, 410, &r.serial(), "D87", K);
        self.text(x + 23, 479, &shorten(&p.name, 16), "B41", K);
        self.icon("time", x + 32, 510, 17, G, "none");
        self.text(x + 49, 515, &played(p), "C15", G);
        for (y, t) in [(540, "游戏版本"), (599, "加载器"), (655, "分配内存")] {
            self.line(x + 24, y, x + 404, y, if y == 540 { K } else { L }, 1.);
            self.text(x + 24, y + 37, t, "C14", G)
        }
        self.end(
            x + 404,
            579,
            &format!("{}  /  {}", shorten(p.game_version(), 16), r.java),
            "M17",
            K,
        );
        self.end(
            x + 294,
            634,
            p.loader(),
            if p.loader() == "原版" { "B16" } else { "H16" },
            K,
        );
        self.text(x + 314, 634, "/", "M15", G);
        self.end(x + 404, 634, &format!("{} 个模组", r.mods), "C15", K);
        self.meter(x + 140, 680, 174, p.heap());
        self.end(x + 404, 694, &format!("{} GB", p.heap()), "M17", K);
        self.favorite(r, x + 388, 358);
        self.hit(x + 9, 322, 410, 399, &format!("pick:{}", r.index));
        self.commands(r, x + 24, 734, 256)
    }
    fn commands(&mut self, r: &Info<'_>, x: i32, y: i32, w: i32) {
        let c = if r.on {
            self.fill(x, y, w, 50, Y);
            INK
        } else {
            self.border(x, y, w, 50, K, 1.5);
            K
        };
        let (icon, fill, title) = match (r.installed, w > 200) {
            (true, true) => ("play", c, "启动游戏"),
            (true, false) => ("play", c, "启动"),
            (false, true) => ("import", "none", "安装游戏"),
            (false, false) => ("import", "none", "安装"),
        };
        let tx = x + w / 2 - if w > 200 { 16 } else { 0 };
        self.icon(icon, tx - 22, y + 25, 18, c, fill);
        self.text(tx, y + 31, title, "B16", c);
        self.hit(x, y, w, 50, &format!("launch:{}", r.index));
        for (off, action) in [(12, "folder"), (74, "more")] {
            let left = x + w + off;
            self.border(left, y, 50, 50, if w > 200 { K } else { "#92948C" }, 1.);
            if action == "folder" {
                self.icon("folder", left + 25, y + 25, 21, K, "none")
            } else {
                for i in [18, 25, 32] {
                    self.circle(left + i, y + 25, 2, K)
                }
            }
            self.hit(left, y, 50, 50, &format!("{action}:{}", r.index))
        }
    }
    fn launcher(&mut self, model: &Model<'_>) {
        let state = model.state;
        let i = state.current;
        let row = model.info(i);
        let p = row.p;
        let (color, status, en, button, icon) = if let Some(ready) = model.warm {
            if ready {
                ("#319764", "主菜单已就绪", "MENU READY", "进入游戏", "play")
            } else {
                (Y, "主菜单预热中", "WARMING UP", "显示游戏", "play")
            }
        } else if model.busy {
            (Y, "进行中", "IN PROGRESS", "查看任务", "time")
        } else if row.installed {
            ("#319764", "准备就绪", "READY TO PLAY", "启动游戏", "play")
        } else {
            (G, "未安装", "READY TO INSTALL", "安装游戏", "import")
        };
        self.fill(57, 147, 10, 10, color);
        self.text(79, 158, status, "B15", K);
        self.text(211, 157, en, "M14", G);
        self.text(95, 478, &shorten(&p.name, 8), "B21", K);
        self.text(254, 477, &shorten(p.game_version(), 8), "M18", K);
        self.text(378, 477, p.loader(), "I18", K);
        self.icon(
            icon,
            98,
            553,
            25,
            INK,
            if icon == "play" { INK } else { "none" },
        );
        self.text(129, 562, button, "B23", INK);
        if !model.busy {
            self.icon("return", 359, 553, 22, INK, "none")
        }
        self.line(687, 142, 687, 590, L, 1.);
        self.text(746, 159, "当前实例", "C15", G);
        self.text(828, 159, &shorten(&p.name, 30), "B19", K);
        for (name, act, x) in [("back", "prev", 1218), ("arrow", "next", 1361)] {
            self.icon(name, x, 152, 22, K, "none");
            self.hit(x - 23, 129, 46, 46, act)
        }
        self.label(1267, 158, &format!("{:02}", i + 1), "M16", K, "middle");
        self.text(1286, 158, "/", "M14", G);
        self.label(
            1313,
            158,
            &format!("{:02}", state.profiles.len()),
            "M16",
            G,
            "middle",
        );
        self.line(746, 187, 1384, 187, K, 1.2);
        self.text(746, 232, "分配内存", "B16", K);
        self.text(829, 232, "Memory", "D23", G);
        if p.options.has("auto") {
            self.text(941, 231, "自动 · 调整后改为手动", "C15", G);
        }
        for (x, key, enabled) in [
            (1262, "minus", p.heap() > Memory::MIN),
            (1328, "plus", p.heap() < Memory::maximum()),
        ] {
            let c = if enabled { K } else { L };
            self.border(x, 278, 56, 56, c, 1.2);
            self.line(x + 18, 306, x + 38, 306, c, 2.);
            if key == "plus" {
                self.line(x + 28, 296, x + 28, 316, c, 2.)
            }
            if enabled {
                self.hit(x, 278, 56, 56, key)
            }
        }
        self.ruler(Ruler::HOME);
        self.line(746, 451, 1384, 451, K, 1.15);
        self.line(746, 519, 1384, 519, L, 1.);
        self.line(746, 590, 1384, 590, K, 1.15);
        for (y, key, title, action, val) in [
            (485, "expand", "启动参数", "config", p.window_label()),
            (
                554,
                "mod",
                "已启用模组",
                "resources",
                format!("{} / {}", row.mods, row.total),
            ),
        ] {
            self.hit(746, y - 32, 638, 66, action);
            self.icon(key, 757, y, 22, K, "none");
            self.text(784, y + 6, title, "C16", K);
            self.end(
                1336,
                y + 6,
                &val,
                if val == "全屏" { "C17" } else { "M17" },
                K,
            );
            self.icon("ne", 1372, y, 18, K, "none")
        }
        let mut recent = Library::default().indices(state);
        recent.truncate(3);
        if !recent.contains(&i) {
            recent[2] = i
        }
        for (n, index) in recent.into_iter().enumerate() {
            let item = &state.profiles[index];
            let x = 56 + n as i32 * 448;
            let active = i == index;
            self.hit(x, 727, 432, 100, &format!("pick:{index}"));
            self.border(
                x,
                727,
                432,
                100,
                if active { K } else { "#B6B7B0" },
                if active { 1.65 } else { 1. },
            );
            self.label(
                x + 49,
                795,
                &format!("{:02}", index + 1),
                "D50",
                K,
                "middle",
            );
            self.line(x + 89, 749, x + 89, 805, L, 1.);
            self.text(x + 104, 771, &shorten(&item.name, 16), "B19", K);
            self.text(
                x + 104,
                799,
                &format!("{}  /  {}", shorten(item.game_version(), 14), item.loader()),
                "M14",
                G,
            );
            self.end(x + 403, 784, &played(item), "C14", G);
            if active {
                write!(
                    self.svg,
                    r#"<path d="M{} 729h33v33Z" fill="{Y}"/>"#,
                    x + 397
                )
                .unwrap();
                self.icon("tick", x + 420, 738, 14, INK, "none")
            }
        }
        self.text(84, 871, &row.java, "M14", G);
        self.text(
            222,
            871,
            &format!("本机 {} GB", Memory::maximum()),
            "M14",
            G,
        );
        self.text(374, 871, &format!("{} 个模组", row.mods), "C14", G);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::Art;
    use anyhow::Result;
    use resvg::tiny_skia::IntRect;

    #[test]
    fn filters_and_sorting_are_applied_before_paging() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut state = crate::profiles::fixture(tmp.path())?;
        state.profiles[0].version = "1.21.4-Fabric".into();
        state.profiles[1].last_played = 99;
        let mut view = Library::default();
        assert_eq!(view.indices(&state), vec![1, 0, 2]);
        view.sort = 3;
        assert_eq!(view.indices(&state), vec![2, 0, 1]);
        view.query = "FABRIC 高山".into();
        assert_eq!(view.indices(&state), vec![0]);
        view.loader = 1;
        assert!(view.indices(&state).is_empty());
        view.query.clear();
        view.stars = true;
        assert!(view.indices(&state).is_empty());
        view.loader = 0;
        assert_eq!(view.indices(&state), vec![0]);
        Ok(())
    }

    #[test]
    fn native_layouts_render_and_cache_live_values() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let mut state = crate::profiles::fixture(root)?;
        let mut art = Art::new(Path::new("teakber/fonts/inter-400.ttf"))?;
        let mut view = Workspace {
            route: Page::Library,
            ..Default::default()
        };
        let screen = |state: &Settings, view: &mut Workspace, art: &Art| {
            let model = Model {
                java: None,
                state,
                versions: &[],
                player: "Steve",
                root,
                busy: false,
                warm: None,
                activity: Default::default(),
            };
            Screen::build(&model, view, art.targets(view.route))
        };
        let list = screen(&state, &mut view, &art);
        for target in [
            "new", "import", "home", "pick:0", "launch:1", "more:2", "fav:1",
        ] {
            assert!(list.targets.iter().any(|(name, _)| name == target));
        }
        let light = art.render(Page::Library, false, list.svg.clone())?;
        let first = light.clone();
        let paper = light.pixel(0, 0);
        let dark = art.render(Page::Library, true, list.svg.clone())?;
        assert_ne!(dark.pixel(0, 0), paper);
        assert!(art.render(Page::Library, false, list.svg)? == &first);
        view.library.grid = true;
        view.library.query = "<test&>".into();
        let filtered = screen(&state, &mut view, &art);
        assert!(filtered.svg.contains("没有匹配"));
        art.render(Page::Library, false, filtered.svg)?;
        view.route = Page::Home;
        let launch = screen(&state, &mut view, &art);
        assert!(launch.targets.iter().any(|(name, _)| name == "scale"));
        let ruler = IntRect::from_xywh(1260, 274, 62, 64).unwrap();
        let old = art
            .render(Page::Home, false, launch.svg)?
            .clone_rect(ruler)
            .unwrap();
        state.profiles[0].memory = Memory::MIN;
        let launch = screen(&state, &mut view, &art);
        assert!(
            art.render(Page::Home, false, launch.svg)?
                .clone_rect(ruler)
                .unwrap()
                != old
        );
        view.route = Page::Resources;
        let empty = screen(&state, &mut view, &art);
        assert!(empty.svg.contains("原版实例不支持"));
        art.render(view.route, false, empty.svg)?;
        fs::create_dir_all(root.join("mods"))?;
        fs::write(root.join("mods/A&B-2.1.jar"), [])?;
        view.resources.inventory = crate::resources::scan(root)?;
        let resources = screen(&state, &mut view, &art);
        assert!(resources.svg.contains("A&amp;B"));
        assert!(resources.targets.iter().any(|(name, _)| name == "enable:0"));
        art.render(view.route, true, resources.svg)?;
        view.resources.graph = true;
        let graph = screen(&state, &mut view, &art);
        assert!(graph.targets.iter().any(|(name, _)| name == "graph"));
        art.render(view.route, false, graph.svg)?;
        view.hub.tab = Tab::Mods;
        let mods = screen(&state, &mut view, &art);
        for key in ["remote-kind:3", "remote-kind:4"] {
            assert!(mods.targets.iter().any(|(name, _)| name == key));
        }
        art.render(view.route, true, mods.svg)?;
        view.hub.tab = Tab::Game;
        view.hub.games.push(crate::install::catalog::Game {
            id: "1.20.1".into(),
            snapshot: false,
            date: String::new(),
        });
        let game = screen(&state, &mut view, &art);
        for key in [
            "engine:1",
            "engine:2",
            "engine:3",
            "engine:4",
            "hub:horizon",
        ] {
            assert!(game.targets.iter().any(|(name, _)| name == key));
        }
        art.render(view.route, false, game.svg)?;
        view.hub.tab = Tab::Horizon;
        let horizon = screen(&state, &mut view, &art);
        assert_eq!(
            horizon
                .targets
                .iter()
                .any(|(name, _)| name == "get-horizon"),
            cfg!(target_arch = "x86_64")
        );
        art.render(view.route, false, horizon.svg)?;
        view.hub.horizon.game = Some("nightly-2026-12-31-b7fad5b".into());
        view.hub.horizon.launcher = "0.2.179".into();
        let horizon = screen(&state, &mut view, &art);
        assert_eq!(
            horizon
                .targets
                .iter()
                .any(|(name, _)| name == "open-horizon"),
            cfg!(target_arch = "x86_64")
        );
        art.render(view.route, true, horizon.svg)?;
        view.route = Page::Settings;
        for (section, key) in [
            "fullscreen",
            "prefsort",
            "licences",
            "tune:check",
            "tune:crac",
        ]
        .iter()
        .enumerate()
        {
            view.section = section;
            let settings = screen(&state, &mut view, &art);
            assert!(settings.targets.iter().any(|(name, _)| name == key));
            if section == 3 {
                assert!(
                    settings
                        .targets
                        .iter()
                        .any(|(name, _)| name == "tune:snapshot")
                );
            }
            art.render(view.route, section == 1, settings.svg)?;
        }
        view.section = 3;
        for group in 1..crate::game::options::GROUPS.len() {
            view.advanced = group;
            let settings = screen(&state, &mut view, &art);
            for row in 0..if group == 4 { 8 } else { 7 } {
                let key = format!("option:{}", (group - 1) * 7 + row);
                assert!(settings.targets.iter().any(|(name, _)| name == &key));
            }
            art.render(view.route, group % 2 == 0, settings.svg)?;
        }
        Ok(())
    }
}
