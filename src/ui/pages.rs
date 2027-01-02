//! All subpages share the native artwork and header. No overlay or separate
//! window is needed for forms, the task list, or instance tools.
mod picker;
use super::*;
use crate::screens::{G, INK, K, L, P, Y, shorten};
pub(super) use picker::Picker;
use tasks::{LIMIT, Status, Task};

pub(super) const FOLDERS: [&str; 4] = ["saves", "mods", "resourcepacks", "shaderpacks"];
const PER_PAGE: usize = 5;
const FILE_ROWS: usize = 6;

impl App {
    pub(super) fn scene(&self) -> (i32, i32) {
        if self.queue.visible {
            return (
                if self.queue.selected.is_some() { 5 } else { 4 },
                self.queue.filter as i32,
            );
        }
        if self.picker.is_some() {
            return (3, 0);
        }
        match self.subpage.as_str() {
            "" => (
                0,
                match self.view.route {
                    // Native Slide uses 100..200 and 200..300 for horizontal panes.
                    Page::Settings if self.view.section == 3 => 100 + self.view.advanced as i32,
                    Page::Settings => self.view.section as i32,
                    Page::Resources => match self.view.hub.tab {
                        Tab::Local => 0,
                        Tab::Game => {
                            if self.view.hub.snapshot {
                                2
                            } else {
                                1
                            }
                        }
                        Tab::Horizon => 3,
                        Tab::Mods => 4,
                        Tab::Java => 5,
                    },
                    _ => 0,
                },
            ),
            "config" => (
                1,
                if self.config_advanced {
                    201 + self.config_group as i32
                } else {
                    200
                },
            ),
            "local-option" => (2, 0),
            "versions" if self.editor == "edit" => (3, 0),
            "versions" | "authorizing" | "identity" | "install-mod" | "remove" | "edit" => (2, 0),
            "files" | "add-resource" | "licences" => (1, self.tab as i32),
            _ => (1, 0),
        }
    }
    pub(super) fn load_files(&mut self) {
        let path = self
            .state
            .directory(&self.root, self.selected)
            .join(FOLDERS[self.tab]);
        self.files.clear();
        match fs::read_dir(path) {
            Ok(entries) => {
                self.files = entries
                    .flatten()
                    .map(|e| {
                        (
                            e.file_name().to_string_lossy().into_owned(),
                            e.file_type().is_ok_and(|k| k.is_dir()),
                        )
                    })
                    .collect();
                self.files
                    .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => self.error = e.to_string(),
        }
        self.page = self
            .page
            .min(self.files.len().saturating_sub(1) / FILE_ROWS);
        self.artwork_dirty = true;
    }
    fn leave_detail(&mut self) {
        self.picker = None;
        if matches!(self.subpage.as_str(), "authorizing" | "account") {
            self.account.play = false;
        }
        if self.subpage == "resolve" {
            self.queue.discard_waiting(self.online.take());
            self.view.hub.loading = false;
        }
        self.show("");
    }
    pub(super) fn page_action(&mut self, a: &str) -> Result<bool> {
        let top = matches!(
            a,
            "home" | "instances" | "resources" | "settings" | "account"
        );
        let onboarding =
            !self.state.setup_done && matches!(self.subpage.as_str(), "location" | "identity");
        if onboarding && (top || a == "tasks") {
            return Ok(true);
        }
        if top {
            self.queue.visible = false;
            self.queue.selected = None;
            if !self.subpage.is_empty() && !(a == "resources" && self.subpage == "more") {
                self.leave_detail();
            }
            self.artwork_dirty = true;
            return Ok(false);
        }
        if a == "tasks" {
            if self.queue.visible {
                self.queue.visible = false;
                self.queue.selected = None;
            } else {
                self.queue.open();
            }
            self.artwork_dirty = true;
            return Ok(true);
        }
        if self.queue.visible {
            self.artwork_dirty = true;
            let (key, arg) = a.split_once(':').unwrap_or((a, ""));
            match key {
                "escape" | "close" => {
                    if self.queue.selected.take().is_none() {
                        self.queue.visible = false;
                    }
                }
                "task-filter" => {
                    self.queue.filter = arg.parse()?;
                    self.queue.page = 0;
                }
                "task-detail" => self.queue.selected = Some(arg.parse()?),
                "task-cancel" => {
                    let id = arg.parse()?;
                    self.queue.cancel(id);
                    if self.account.ticket == Some(id)
                        && self
                            .queue
                            .get(id)
                            .is_some_and(|t| t.status == Status::Cancelled)
                    {
                        self.account.stop();
                        if self.subpage == "authorizing" {
                            self.show("account");
                        }
                    }
                }
                "task-clear" => {
                    self.queue.rows.retain(Task::active);
                    self.queue.page = 0;
                }
                "forward" | "wheel+" => {
                    self.queue.page = (self.queue.page + 1)
                        .min(self.queue.filtered().len().saturating_sub(1) / PER_PAGE)
                }
                "back" | "wheel-" => self.queue.page = self.queue.page.saturating_sub(1),
                "task-go" => {
                    let task = self.queue.get(arg.parse()?).context("任务已清除")?;
                    let profile = task.profile;
                    let work = task.work.clone();
                    self.queue.visible = false;
                    self.queue.selected = None;
                    self.leave_detail();
                    if let Some(id) = profile {
                        self.state.current = self
                            .state
                            .profiles
                            .iter()
                            .position(|p| p.id == id)
                            .context("实例已移除")?;
                        if matches!(work, Work::Resource(..)) {
                            self.hub_action("hub", "local")?;
                        } else {
                            self.view.route = Page::Home;
                        }
                    } else {
                        let tab = match work {
                            Work::Runtime(_) => "java",
                            Work::Horizon => "horizon",
                            Work::Login => return self.act("account").map(|_| true),
                            _ => "game",
                        };
                        self.hub_action("hub", tab)?;
                    }
                }
                "alerts" => {
                    self.queue.visible = false;
                    self.leave_detail();
                    return Ok(false);
                }
                _ => (),
            }
            return Ok(true);
        }
        if self.browse(a)? {
            return Ok(true);
        }
        if self.subpage == "files" {
            match a {
                "refresh" => self.load_files(),
                "forward" | "wheel+" => {
                    self.page = (self.page + 1).min(self.files.len().saturating_sub(1) / FILE_ROWS)
                }
                "back" | "wheel-" => self.page = self.page.saturating_sub(1),
                _ => return Ok(false),
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn detail_screen(&self, model: &Model<'_>, form: &Panel) -> Screen {
        let mut s = Screen {
            svg: r#"<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="900">"#.into(),
            targets: vec![],
        };
        s.fill(0, 90, 1440, 810, P);
        s.header(model, self.view.route);
        let wizard =
            !self.state.setup_done && matches!(self.subpage.as_str(), "identity" | "location");
        if wizard {
            s.targets.clear();
        }
        let origin = match self.view.route {
            Page::Home => "启动台",
            Page::Library => "实例库",
            Page::Resources => "资源中心",
            Page::Settings => "设置",
        };
        if self.queue.visible {
            s.tasks_page(&self.queue);
        } else {
            if let Some(picker) = &self.picker {
                s.picker_page(picker);
            } else {
                match self.subpage.as_str() {
                    "files" => s.directory_page(self),
                    "config" => s.launch_page(self),
                    _ => s.form_page(form, &self.subpage, wizard, origin),
                }
            }
            if !self.error.is_empty() {
                s.fill(56, 831, 1328, 60, P);
                s.line(56, 832, 1384, 832, K, 1.2);
                s.icon("info", 70, 863, 21, K, "none");
                s.text(96, 870, &shorten(&self.error, 124), "B16", K);
            }
        }
        s.svg.push_str("</svg>");
        s
    }
}

fn tail(value: &str, limit: usize) -> String {
    let mut used = 0;
    for (i, c) in value.char_indices().rev() {
        used += if c.is_ascii() { 1 } else { 2 };
        if used > limit {
            return format!("…{}", &value[i + c.len_utf8()..]);
        }
    }
    value.into()
}

pub(super) fn wrap(input: &str, limit: usize) -> Vec<String> {
    let mut out = vec![];
    for line in input.lines() {
        let mut buf = String::new();
        let mut units = 0;
        for c in line.chars() {
            let width = if c.is_ascii() { 1 } else { 2 };
            if units + width > limit {
                out.push(std::mem::take(&mut buf));
                units = 0;
            }
            buf.push(if c.is_control() { ' ' } else { c });
            units += width;
        }
        out.push(buf);
    }
    out
}

impl Screen {
    fn back_link(&mut self, label: &str) {
        self.icon("back", 71, 154, 24, K, "none");
        self.text(98, 161, label, "B17", K);
        self.hit(56, 127, 260, 54, "close");
    }
    fn heading(&mut self, title: &str, subtitle: &str) {
        let width = title
            .chars()
            .map(|c| if c.is_ascii() { 0.6 } else { 1. })
            .sum::<f32>();
        let size = (334. / width.max(1.)).min(60.) as i32;
        self.text(52, 278, title, &format!("B{size}"), K);
        self.text(55, 342, subtitle, "D50", K);
        self.fill(56, 380, 66, 7, Y);
    }
    fn page_button(&mut self, r: [i32; 4], label: &str, key: &str, on: bool) {
        let [x, y, w, h] = r;
        if on {
            self.fill(x, y, w, h, Y)
        } else {
            self.border(x, y, w, h, L, 1.4)
        }
        if matches!(key, "forward" | "back") {
            self.icon(
                if key == "forward" { "arrow" } else { "back" },
                x + w / 2,
                y + h / 2,
                22,
                K,
                "none",
            );
        } else {
            self.label(
                x + w / 2,
                y + h / 2 + 6,
                &shorten(label, ((w - 24) / 10).max(2) as usize),
                if on { "B18" } else { "C17" },
                if on { INK } else { K },
                "middle",
            );
        }
        if !key.is_empty() {
            self.hit(x, y, w, h, key);
        }
    }
    fn pager(&mut self, index: usize, total: usize) {
        if total <= 1 {
            return;
        }
        for (x, icon, key, enabled) in [
            (1154, "back", "back", index > 0),
            (1355, "arrow", "forward", index + 1 < total),
        ] {
            self.icon(icon, x, 862, 21, if enabled { K } else { L }, "none");
            if enabled {
                self.hit(x - 26, 839, 52, 46, key);
            }
        }
        self.label(
            1254,
            869,
            &format!("{:02} / {total:02}", index + 1),
            "M16",
            K,
            "middle",
        );
    }
    fn directory_page(&mut self, app: &App) {
        let profile = &app.state.profiles[app.selected];
        self.back_link(if app.view.route == Page::Library {
            "返回实例库"
        } else {
            "返回启动台"
        });
        self.heading("实例目录", "Directory");
        let path = app.state.directory(&app.root, app.selected);
        self.icon("cube", 442, 154, 26, K, "none");
        self.text(472, 162, &shorten(&profile.name, 28), "B23", K);
        self.page_button([1154, 127, 230, 55], "打开游戏目录  ↗", "open", true);
        self.line(426, 205, 1384, 205, K, 1.4);
        for (i, (label, icon)) in [
            ("存档", "folder"),
            ("模组", "mod"),
            ("资源包", "cube"),
            ("光影", "iris"),
        ]
        .iter()
        .enumerate()
        {
            let y = 428 + i as i32 * 82;
            if i == app.tab {
                self.fill(56, y, 300, 81, Y);
            }
            let ink = if i == app.tab { INK } else { K };
            self.icon(
                if *icon == "iris" { "sliders" } else { icon },
                84,
                y + 41,
                23,
                ink,
                "none",
            );
            self.text(113, y + 48, label, "B20", ink);
            self.end(
                334,
                y + 47,
                FOLDERS[i],
                "M14",
                if i == app.tab { INK } else { G },
            );
            self.hit(56, y, 300, 82, &format!("tab:{i}"));
            self.line(56, y + 82, 356, y + 82, L, 1.);
        }
        self.text(426, 265, FOLDERS[app.tab], "H36", K);
        self.end(1384, 264, &format!("{} 项", app.files.len()), "C18", G);
        self.text(
            426,
            307,
            &shorten(&path.join(FOLDERS[app.tab]).to_string_lossy(), 89),
            "M16",
            G,
        );
        self.line(426, 332, 1384, 332, K, 1.2);
        if app.files.is_empty() {
            self.icon("folder", 898, 486, 56, K, "none");
            self.label(898, 560, "这个目录还是空的", "B24", K, "middle");
            self.label(
                898,
                605,
                "打开目录后，可以在文件管理器中添加内容。",
                "C16",
                G,
                "middle",
            );
        }
        for (j, (name, folder)) in app
            .files
            .iter()
            .enumerate()
            .skip(app.page * FILE_ROWS)
            .take(FILE_ROWS)
        {
            let y = 333 + (j % FILE_ROWS) as i32 * 63;
            self.icon(
                if *folder { "folder" } else { "sheet" },
                442,
                y + 32,
                22,
                K,
                "none",
            );
            self.text(472, y + 39, &shorten(name, 75), "C18", K);
            if *folder {
                self.icon("ne", 1362, y + 32, 19, G, "none");
                self.hit(426, y, 958, 63, &format!("open-item:{j}"));
            } else {
                self.end(1368, y + 38, "文件", "C15", G);
            }
            self.line(426, y + 63, 1384, y + 63, L, 1.);
        }
        self.page_button([426, 749, 180, 54], "重新扫描", "refresh", false);
        self.page_button([1086, 749, 298, 54], "打开当前文件夹  ↗", "open-tab", false);
        self.line(56, 832, 1384, 832, K, 1.);
        self.text(56, 869, "按 Esc 返回    /    Ctrl + R 重新扫描", "C15", G);
        self.pager(app.page, app.files.len().div_ceil(FILE_ROWS));
    }

    fn launch_page(&mut self, app: &App) {
        let effective = app.draft.effective(&app.state.global);
        let p = &effective;
        self.back_link("返回启动台");
        self.heading("启动参数", "Launch");
        self.icon("cube", 73, 460, 27, K, "none");
        self.text(104, 469, &shorten(&p.name, 19), "B23", K);
        self.text(
            56,
            515,
            &format!("{}   /   {}", shorten(p.game_version(), 14), p.loader()),
            "M17",
            G,
        );
        self.line(56, 554, 353, 554, L, 1.);
        self.text(56, 604, "此处的更改只用于当前实例。", "C17", G);
        self.text(
            56,
            640,
            if app.config_advanced {
                "未覆盖的设置跟随全局。"
            } else {
                "更换目录不会移动已有存档。"
            },
            "C17",
            G,
        );
        for (index, label) in ["实例配置", "高级启动"].iter().enumerate() {
            let x = 426 + index as i32 * 180;
            let on = app.config_advanced == (index == 1);
            self.label(
                x + 80,
                164,
                label,
                if on { "B23" } else { "C21" },
                if on { K } else { G },
                "middle",
            );
            if on {
                self.fill(x, 193, 160, 7, Y);
            }
            self.hit(x, 120, 160, 81, &format!("config-tab:{index}"));
        }
        self.page_button([970, 127, 158, 55], "取消", "close", false);
        self.page_button([1142, 127, 242, 55], "保存更改", "save", true);
        self.line(426, 205, 1384, 205, K, 1.4);
        if app.config_advanced {
            self.advanced_panel(p.tuning, &p.options, app.config_group, Some(&app.draft));
            self.footer(
                if !p.options.can_restore() {
                    "当前参数会暂停快照和预热。点击行内重置图标可跟随全局。"
                } else if p.tuning.preheat && !p.options.can_warm() {
                    "直达目标、附加游戏参数或启动前后命令会暂停预热。"
                } else {
                    "带重置图标的设置已覆盖全局值。点击图标恢复继承，保存更改后生效。"
                },
                "info",
            );
            return;
        }
        self.text(426, 273, "游戏版本", "B19", K);
        self.end(1330, 273, &shorten(&p.version, 48), "M18", K);
        self.icon("right", 1360, 266, 20, K, "none");
        self.hit(426, 208, 958, 116, "versions");
        self.line(426, 325, 1384, 325, L, 1.);
        self.text(426, 392, "窗口大小", "B19", K);
        self.end(
            1330,
            392,
            &p.window_label(),
            if p.resolution == "全屏" {
                "C18"
            } else {
                "M18"
            },
            K,
        );
        self.icon("reset", 1360, 385, 21, K, "none");
        self.hit(426, 326, 958, 116, "resolution");
        self.line(426, 443, 1384, 443, L, 1.);
        self.text(426, 506, "分配内存", "B19", K);
        self.text(528, 506, "Memory", "D25", G);
        self.ruler(screens::Ruler::SETTINGS);
        for (x, key, label) in [(1276, "minus", "−"), (1335, "plus", "+")] {
            self.page_button([x, 473, 49, 49], label, key, false);
        }
        self.line(426, 647, 1384, 647, L, 1.);
        self.text(426, 725, "独立游戏目录", "B19", K);
        self.text(
            426,
            768,
            if p.isolated {
                "存档与模组将保存到实例目录。"
            } else {
                "存档与模组将与其他实例共享。"
            },
            "C16",
            G,
        );
        self.setting_toggle(1310, 714, p.isolated, "isolate");
        self.footer("按 Enter 保存    /    按 Esc 放弃更改", "info");
    }
    fn setting_toggle(&mut self, x: i32, y: i32, on: bool, action: &str) {
        if on {
            self.fill(x, y, 74, 36, Y)
        } else {
            self.border(x, y, 74, 36, K, 1.3)
        }
        self.fill(
            x + if on { 43 } else { 6 },
            y + 6,
            24,
            24,
            if on { INK } else { K },
        );
        self.hit(x - 12, y - 12, 88, 60, action);
    }

    fn form_page(&mut self, form: &Panel, key: &str, wizard: bool, origin: &str) {
        let title = form
            .fields
            .iter()
            .find(|f| f.kind == Kind::Heading)
            .map_or("", |f| f.label.as_str());
        let en = match key {
            "account" | "authorizing" => "Account",
            "location" | "identity" => "Setup",
            "new" | "edit" | "more" | "choose" => "Instance",
            "remove" | "discard" => "Remove",
            "versions" | "builds" => "Versions",
            "install-game" | "install-mod" | "resolve" => "Install",
            "add-resource" | "fileDetails" => "Resources",
            "import" => "Import",
            "alerts" => "Notices",
            "licences" => "Licences",
            "shortcuts" => "Shortcuts",
            "resetSettings" => "Reset",
            "conditions" | "loader" => "Filter",
            "sort" | "prefsort" => "Order",
            _ => "Settings",
        };
        if wizard && key == "location" {
            self.text(56, 161, "COCKTAIL LEMON    /    01", "M16", G);
        } else {
            self.back_link(if key == "identity" {
                "上一步"
            } else {
                "返回"
            });
        }
        self.heading(title, en);
        self.line(426, 154, 1384, 154, K, 1.4);
        self.fill(426, 149, 84, 6, Y);
        let context = match key {
            "location" | "identity" => "首次设置",
            "account" | "authorizing" => "Microsoft  /  Minecraft",
            "install-mod" | "resolve" => "Modrinth",
            "install-game" | "builds" => "Minecraft  /  Java Edition",
            _ => origin,
        };
        self.text(56, 447, context, "C18", G);
        if key == "account" || key == "authorizing" {
            self.icon("checkring", 78, 733, 43, K, "none");
            self.text(56, 797, "JAVA EDITION", "M15", G);
        }
        for field in &form.fields {
            let Field {
                rect: Rect(x, y, w, h),
                label,
                action,
                kind,
            } = field;
            if matches!(kind, Kind::Heading) {
                continue;
            }
            let x = 426 + ((*x - 24.) * 958. / 488.).round() as i32;
            let w = (*w * 958. / 488.).round() as i32;
            let y = 197 + ((*y - 84.) * 2.28).round() as i32;
            let h = (*h * 1.46).round() as i32;
            let middle = y + h / 2 + 7;
            let action = match kind {
                Kind::Browse => "browse-config",
                Kind::Archive => "browse-archive",
                Kind::Directory => "browse-directory",
                _ => action.as_str(),
            };
            match kind {
                Kind::Label | Kind::Note => {
                    let note = *kind == Kind::Note;
                    let size = if note { 17 } else { 20 };
                    let text = wrap(label, (w / (size / 2 + 1)) as usize);
                    let lines = (h / (size + 8)).max(1) as usize;
                    let initial =
                        middle - (text.len().min(lines).saturating_sub(1) as i32) * (size + 9) / 2;
                    for (idx, line) in text.iter().take(lines).enumerate() {
                        self.text(
                            x,
                            initial + idx as i32 * (size + 9),
                            line,
                            if note { "C17" } else { "C20" },
                            if note { G } else { K },
                        );
                    }
                }
                Kind::Number => self.label(x + w / 2, middle, label, "M21", K, "middle"),
                Kind::Value => self.end(x + w, middle, label, "M18", G),
                Kind::SwitchOn | Kind::SwitchOff => {
                    self.text(x, middle, label, "C19", K);
                    self.setting_toggle(
                        x + w - 74,
                        y + (h - 36) / 2,
                        *kind == Kind::SwitchOn,
                        action,
                    );
                    self.hit(x, y, w - 90, h, action);
                }
                Kind::Field => {
                    self.border(x, y, w, h, K, 1.4);
                    self.fill(x, y + h - 4, w, 4, Y);
                    let limit = ((w - 60) / 12).max(2) as usize;
                    let text = tail(label, limit);
                    self.text(x + 19, middle, &text, "C20", K);
                    self.hit(x, y, w, h, action);
                }
                _ => self.page_button([x, y, w, h], label, action, *kind == Kind::Primary),
            }
        }
        self.footer(
            if wizard {
                "按 Enter 继续"
            } else {
                "按 Esc 返回上一级"
            },
            "info",
        );
    }

    fn tasks_page(&mut self, q: &Queue) {
        self.back_link(if q.selected.is_some() {
            "返回任务列表"
        } else {
            "返回"
        });
        self.text(52, 254, "任务中心", "B62", K);
        self.text(330, 255, "Tasks", "D76", K);
        for (dx, dy) in [(0, 19), (19, 0), (13, 13), (13, -13)] {
            self.line(550 - dx, 214 - dy, 550 + dx, 214 + dy, Y, 7.);
        }
        let running = q.running();
        let waiting = q.active() - running;
        self.end(
            1220,
            164,
            &format!("并行  {running} / {LIMIT}       等待  {waiting}"),
            "C17",
            K,
        );
        for i in 0..LIMIT {
            self.fill(
                1243 + i as i32 * 37,
                144,
                30,
                24,
                if i < running { Y } else { L },
            );
        }
        if let Some(t) = q.selected.and_then(|id| q.get(id)) {
            self.line(56, 312, 1384, 312, K, 1.3);
            self.text(56, 374, &format!("TASK  /  {:03}", t.id), "M17", G);
            self.text(56, 440, &shorten(&t.title, 52), "B36", K);
            self.end(1384, 437, task_status(t), "B21", K);
            self.fill(56, 483, 1328, 6, L);
            if let Some(percent) = t.percent() {
                self.fill(56, 483, 1328 * percent as i32 / 100, 6, Y);
            }
            for (n, line) in wrap(&t.detail, 110).iter().take(6).enumerate() {
                self.text(56, 540 + n as i32 * 31, line, "C19", K);
            }
            if t.status == Status::Waiting {
                self.page_button(
                    [1084, 742, 300, 60],
                    "取消排队",
                    &format!("task-cancel:{}", t.id),
                    false,
                );
            } else if t.profile.is_some()
                || matches!(t.work, Work::Runtime(_) | Work::Horizon | Work::Login)
            {
                self.page_button(
                    [1084, 742, 300, 60],
                    match t.work {
                        Work::Resource(..) | Work::Runtime(_) | Work::Horizon => "前往资源中心",
                        Work::Login => "查看游戏账户",
                        _ => "查看实例",
                    },
                    &format!("task-go:{}", t.id),
                    true,
                );
            }
            self.footer("任务详情", "info");
            return;
        }
        for (i, name) in ["全部", "进行中", "已结束"].iter().enumerate() {
            self.action_box(
                830 + i as i32 * 132,
                210,
                122,
                name,
                &format!("task-filter:{i}"),
                i == q.filter,
            );
        }
        self.action_box(1226, 210, 158, "清除已结束", "task-clear", false);
        self.line(56, 305, 1384, 305, K, 1.4);
        let rows = q.filtered();
        let pages = rows.len().div_ceil(PER_PAGE).max(1);
        let page = q.page.min(pages - 1);
        if rows.is_empty() {
            self.icon("checkring", 720, 474, 54, K, "none");
            self.label(
                720,
                557,
                if q.filter == 2 {
                    "暂无已结束任务"
                } else {
                    "当前没有任务"
                },
                "B28",
                K,
                "middle",
            );
            self.label(
                720,
                604,
                "安装游戏、下载资源或启动实例后，可以在这里查看进度。",
                "C17",
                G,
                "middle",
            );
            self.page_button([597, 657, 246, 56], "前往资源中心", "resources", true);
        }
        for (j, t) in rows.iter().skip(page * PER_PAGE).take(PER_PAGE).enumerate() {
            let y = 306 + j as i32 * 101;
            if t.status == Status::Running {
                self.fill(56, y, 1328, 100, "#ECECE7");
                self.fill(56, y, 5, 100, Y);
            }
            self.text(81, y + 62, &format!("{:02}", t.id), "D35", G);
            self.text(176, y + 40, &shorten(&t.title, 49), "B22", K);
            self.text(
                176,
                y + 74,
                &shorten(&t.detail.replace('\n', " "), 80),
                "C15",
                G,
            );
            if let Some(pct) = t.percent() {
                self.fill(901, y + 48, 190, 6, L);
                self.fill(
                    901,
                    y + 48,
                    190 * pct as i32 / 100,
                    6,
                    if t.active() { Y } else { K },
                );
                self.end(1161, y + 57, &format!("{pct}%"), "M16", K);
            } else if t.status == Status::Running {
                self.icon("time", 1147, y + 49, 22, K, "none");
            }
            self.end(
                1310,
                y + 57,
                task_status(t),
                "B17",
                if t.status == Status::Failed {
                    "#D45023"
                } else {
                    K
                },
            );
            if !t.work.transient() {
                self.icon("right", 1352, y + 50, 20, G, "none");
                self.hit(56, y, 1328, 100, &format!("task-detail:{}", t.id));
            }
            self.line(56, y + 100, 1384, y + 100, L, 1.);
        }
        self.line(56, 832, 1384, 832, K, 1.);
        self.icon("bell", 69, 863, 20, K, "none");
        self.text(93, 870, "查看通知", "C16", K);
        self.hit(56, 838, 127, 49, "alerts");
        self.text(220, 870, "任务在后台执行，切换页面不会中断安装。", "C15", G);
        self.pager(page, pages);
    }
}
fn task_status(task: &Task) -> &'static str {
    match task.status {
        Status::Waiting => "等待中",
        Status::Running => "进行中",
        Status::Done => "已完成",
        Status::Failed => "失败",
        Status::Cancelled => "已取消",
    }
}
