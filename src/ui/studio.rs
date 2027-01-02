use super::*;
use crate::game::options::{FIELDS, GROUPS};
use crate::{
    profiles::toggle_resource,
    resources::{self, CATEGORIES, CONDITIONS, DIRS},
};

impl App {
    fn set_source(&mut self, source: install::Source) {
        if self.state.download_source == source {
            return;
        }
        self.state.download_source = source;
        let hub = &mut self.view.hub;
        hub.games.clear();
        hub.builds.clear();
        if hub.tab == Tab::Game {
            self.queue.discard_waiting(self.online.take());
            hub.loading = false;
            hub.error.clear();
            hub.loader = 0;
            hub.page = 0;
            hub.pick = 0;
        }
    }

    pub(super) fn sync_resources(&mut self) -> Result<()> {
        if self.subpage != "resolve"
            && (self.view.route != Page::Resources || self.view.hub.tab == Tab::Local)
        {
            self.queue.discard_waiting(self.online.take());
            self.view.hub.loading = false;
        }
        if self.view.route != Page::Resources
            || self.view.hub.tab != Tab::Local
            || self.state.profiles.is_empty()
        {
            self.queue.discard_waiting(self.scanner.take());
            self.view.resources.root = None;
            self.view.resources.loading = false;
            return Ok(());
        }
        // Keep the exact item shown on a confirmation page until the user leaves it.
        if matches!(self.subpage.as_str(), "discard" | "fileDetails") {
            return Ok(());
        }
        let root = self.game_dir();
        let b = &mut self.view.resources;
        if std::mem::take(&mut self.refresh_pending) || b.root.as_ref() != Some(&root) {
            self.queue.discard_waiting(self.scanner.take());
            b.root = Some(root.clone());
            b.inventory = Default::default();
            b.analyze();
            b.loading = true;
            self.scanner = Some(self.queue.submit("扫描本地资源", Work::Scan, move |_| {
                Ok(Effect::Inventory(resources::scan(&root)?))
            }));
            self.artwork_dirty = true;
        }
        Ok(())
    }
    pub(super) fn studio_action(&mut self, key: &str, arg: &str) -> Result<()> {
        let index = || -> Result<usize> { Ok(arg.parse()?) };
        let i = self.state.current;
        let b = &mut self.view.resources;
        match key {
            "resources" => {
                self.view.hub.tab = Tab::Local;
                if self.subpage == "more" {
                    self.state.current = self.selected;
                }
                b.root = None;
                self.view.route = Page::Resources;
                self.show("");
            }
            "settings" => self.view.route = Page::Settings,
            "go-library" => {
                self.show("");
                self.view.route = Page::Library
            }
            "refresh" => b.root = None,
            "use" => {
                self.state.current = index()?;
                b.root = None;
                b.reset();
                self.show("");
                if self.view.route == Page::Resources && self.view.hub.tab == Tab::Mods {
                    self.view.hub.page = 0;
                    self.load_projects()?;
                }
            }
            "section" => self.view.section = index()?,
            "config-tab" => {
                self.config_advanced = arg == "1";
            }
            "inherit-all" => self.draft.inherit_all(),
            "inherit" => self.draft.inherit_key(arg)?,
            "advanced" => {
                let group = index()?;
                ensure!(group < GROUPS.len(), "无效分组");
                if self.subpage == "config" {
                    self.config_group = group;
                } else {
                    self.view.advanced = group;
                }
            }
            "option" => {
                let row = index()?;
                let spec = FIELDS.get(row).context("无效选项")?;
                let local = self.subpage == "config";
                let effective;
                let opts = if local {
                    effective = self.draft.effective(&self.state.global);
                    &effective.options
                } else {
                    &self.state.global.options
                };
                if spec.toggle {
                    let value = if opts.has(spec.key) { "" } else { "1" };
                    if local {
                        self.draft.change_option(spec.key, value)?;
                    } else {
                        self.state.global.options.set(spec.key, value)?;
                    }
                } else {
                    self.option_value = opts.get(spec.key).unwrap_or_default().to_string();
                    self.show(if local { "local-option" } else { "option-edit" });
                    self.tab = row;
                    self.select_all = true;
                }
            }
            "option-save" | "option-clear" => {
                let spec = FIELDS.get(self.tab).context("无效选项")?;
                let value = if key == "option-clear" {
                    ""
                } else {
                    &self.option_value
                };
                if self.subpage == "local-option" {
                    if key == "option-clear" {
                        self.draft.inherit_key(spec.key)?;
                    } else {
                        self.draft.change_option(spec.key, value)?;
                    }
                    self.show("config");
                } else {
                    ensure!(self.subpage == "option-edit", "请先选择设置项");
                    self.state.global.options.set(spec.key, value)?;
                    self.show("");
                }
                self.option_value.clear();
            }
            "category" => {
                b.category = index()?;
                b.reset();
            }
            "graph" => {
                b.graph = !b.graph;
                b.page = 0;
            }
            "rnext" => b.page += 1,
            "rprev" => b.page = b.page.saturating_sub(1),
            "unfilter" => b.reset(),
            "condition" => {
                b.condition = index()?;
                b.page = 0;
                self.show("");
            }
            "inspect" => b.pick = index()?,
            "enable" => {
                let picked = index()?;
                let dir = b
                    .root
                    .as_ref()
                    .context("请刷新资源")?
                    .join(DIRS[b.category]);
                let item = &mut b.inventory[b.category][picked];
                toggle_resource(&dir, &item.file)?;
                if item.enabled {
                    item.file.push_str(".disabled")
                } else {
                    item.file.truncate(item.file.len() - ".disabled".len())
                }
                item.enabled = !item.enabled;
                b.pick = picked;
                b.analyze();
            }
            "market" => {
                let category = b.category;
                self.import_path.clear();
                self.show("add-resource");
                self.tab = category;
                return Ok(());
            }
            "copy-resource" => {
                let path = PathBuf::from(self.import_path.trim());
                ensure!(!path.as_os_str().is_empty(), "请选择文件");
                let category = self.tab;
                ensure!(
                    category == 1 || self.state.profiles[i].loader() != "原版",
                    "请切换实例"
                );
                let dir = self.game_dir();
                let name = self.state.profiles[i].name.clone();
                self.queue.submit(
                    format!("添加本地资源 · {name}"),
                    Work::Resource(self.state.profiles[self.state.current].id, dir.clone()),
                    move |r| {
                        r.progress("正在检查和复制文件…".into());
                        let file = resources::add(&dir, category, &path)?;
                        Ok(Effect::Resource(dir, category, file))
                    },
                );
                self.show("");
                return Ok(());
            }
            "remove-resource" => {
                let file = &b.selected()?.file;
                resources::remove(b.root.as_ref().context("请刷新资源")?, b.category, file)?;
                b.inventory[b.category].remove(b.pick);
                b.analyze();
                self.show("");
            }
            "resource-folder" => {
                Command::new("xdg-open")
                    .arg(self.game_dir().join(DIRS[self.view.resources.category]))
                    .spawn()?;
                self.show("");
                return Ok(());
            }
            "studio-export" => {
                self.selected = i;
                return self.act("export");
            }
            "size" => {
                let p = &mut self.state.profiles[i];
                p.override_size();
                p.resolution = SIZES[index()?].into();
                p.windowed = p.resolution.clone();
                self.show("");
            }
            "fullscreen" => {
                let p = &mut self.state.profiles[i];
                let original = p.effective(&self.state.global).options.has("original");
                p.change_option("original", "")?;
                if original && p.resolution == "全屏" {
                    return Ok(());
                }
                if p.resolution == "全屏" {
                    p.resolution = p.windowed.clone()
                } else {
                    p.windowed = std::mem::replace(&mut p.resolution, "全屏".into());
                }
            }
            "crac-install" => {
                let root = self.root.clone();
                let major = self.state.profiles[i]
                    .java(&root)
                    .context("无法识别 Java 版本")?;
                if self
                    .queue
                    .rows
                    .iter()
                    .any(|t| t.active() && t.work == Work::Crac(major))
                {
                    self.queue.open();
                } else {
                    self.queue.submit(
                        format!("安装 Zulu CRaC JDK {major}"),
                        Work::Crac(major),
                        move |r| {
                            install::jdk::crac_download(&root, major, |s| r.progress(s))?;
                            Ok(Effect::Crac)
                        },
                    );
                }
            }
            "tune" if !matches!(arg, "crac" | "preheat" | "trace") => {
                if self.subpage == "config" {
                    let on = self.draft.effective(&self.state.global).tuning.get(arg);
                    self.draft.change_flag(arg, !on);
                } else {
                    let t = &mut self.state.global.tuning;
                    t.change(arg, !t.get(arg));
                }
            }
            "tune" => {
                let t = &mut self.state.profiles[i].tuning;
                match arg {
                    "crac" => {
                        t.crac = !t.crac;
                        t.preheat &= t.crac;
                        if t.crac {
                            t.snapshot = false
                        }
                    }
                    "preheat" => {
                        t.preheat = !t.preheat;
                        if t.preheat {
                            self.preheated = false;
                            t.crac = true;
                            t.snapshot = false;
                        }
                    }
                    "trace" => t.crac_trace = !t.crac_trace,

                    _ => anyhow::bail!("未知选项"),
                }
            }
            "reduce" => self.state.reduce_motion = !self.state.reduce_motion,
            "source" => self.set_source(match arg {
                "official" => install::Source::Official,
                "bmclapi" => install::Source::Bmclapi,
                _ => anyhow::bail!("未知下载源"),
            }),
            "layout" => {
                self.state.default_grid = arg == "grid";
                self.view.library.grid = self.state.default_grid;
                self.view.library.page = 0;
            }
            "preforder" => {
                self.state.default_sort = index()?;
                self.view.library.sort = self.state.default_sort;
                self.view.library.page = 0;
                self.show("");
            }
            "resetNow" => {
                if self.view.section == 4 {
                    self.state.profiles[i].tuning.crac = false;
                    self.state.profiles[i].tuning.crac_trace = false;
                    self.state.profiles[i].tuning.preheat = false;
                } else if self.view.section == 3 {
                    self.state.global = Default::default();
                } else if self.view.section == 1 {
                    self.state.default_sort = 0;
                    self.state.default_grid = false;
                    self.state.remember = true;
                    self.state.reduce_motion = false;
                    self.set_source(install::Source::Official);
                    self.view.library = Library::default();
                } else {
                    let p = &mut self.state.profiles[i];
                    p.override_size();
                    p.change_option("auto", "")?;
                    p.memory = Memory::preset(p.id);
                    p.resolution = SIZES[2].into();
                    p.windowed = p.resolution.clone();
                }
                self.show("");
            }
            "choose" | "chooseSize" | "conditions" | "prefsort" | "fileDetails" | "discard"
            | "jvmInfo" | "resetSettings" | "shortcuts" | "licences" => {
                self.show(key);
                if key == "choose" {
                    self.page = i / 4
                }
                return Ok(());
            }
            _ => return Ok(()),
        }
        self.artwork_dirty = true;
        Ok(())
    }

    pub(super) fn studio_panel(&mut self) -> Result<Option<Panel>> {
        let title = match self.subpage.as_str() {
            "local-option" | "option-edit" => FIELDS[self.tab].label,
            "choose" => "切换实例",
            "chooseSize" => "窗口大小",
            "conditions" => "筛选状态",
            "prefsort" => "默认排序",
            "add-resource" => "添加资源",
            "fileDetails" => "查看文件",
            "discard" => "移除资源",
            "jvmInfo" => "Java 运行环境",
            "resetSettings" => "恢复默认",
            "shortcuts" => "键盘快捷键",
            "licences" => "开源许可",
            _ => return Ok(None),
        };
        let mut panel = Panel::default();
        panel.add(Rect(24., 22., 400., 42.), title, Kind::Heading, "");
        let b = &self.view.resources;
        let current = || {
            self.state
                .profiles
                .get(self.state.current)
                .context("未选择实例")
        };
        match self.subpage.as_str() {
            "local-option" | "option-edit" => {
                let spec = &FIELDS[self.tab];
                panel.add(Rect(24., 90., 488., 54.), spec.hint, Kind::Label, "");
                panel.add(
                    Rect(24., 150., 488., 48.),
                    &self.option_value,
                    Kind::Field,
                    "field",
                );
                let cpu_help;
                let help = match spec.key {
                    "cpu" => {
                        use crate::game::affinity::{available, format_list, resolve};
                        let preview = if self.option_value.trim().is_empty() {
                            "不限".into()
                        } else {
                            resolve(self.option_value.trim())
                                .map(format_list)
                                .unwrap_or_else(|_| "编号无效".into())
                        };
                        cpu_help = format!(
                            "可用编号 {}    /    实际绑定 {}\n输入 2 只用逻辑 CPU 2，core:2 使用它所在核心的可用线程。也可输入 0,2-3。单线程可能降低帧率。",
                            available()
                                .map(format_list)
                                .unwrap_or_else(|_| "未知".into()),
                            preview
                        );
                        cpu_help.as_str()
                    }
                    "before" | "after" | "wrapper" => {
                        "仅运行你信任的程序。用空格分隔参数，路径含空格时请加引号。不会自动调用 Shell。"
                    }
                    "server" | "world" | "realm" => {
                        "保存此目标会清除另外两种直达目标，并暂停主菜单预热。"
                    }
                    "env" | "jvm" | "java" | "nice" => {
                        "配置此项后将使用常规启动，暂停快照与后台预热。仅使用可信配置。"
                    }
                    "game" => "不能覆盖账户及游戏目录。配置此项后暂停主菜单预热。",
                    _ => "清空后保存可停用此项。",
                };
                panel.add(Rect(24., 213., 488., 80.), help, Kind::Note, "");
                panel.button(
                    24.,
                    316.,
                    145.,
                    if self.subpage == "local-option" {
                        "跟随全局"
                    } else {
                        "恢复默认"
                    },
                    "option-clear",
                    false,
                );
                panel.button(182., 316., 145., "取消", "close", false);
                panel.button(340., 316., 172., "保存", "option-save", true);
            }
            "choose" => {
                self.page = self
                    .page
                    .min(self.state.profiles.len().saturating_sub(1) / 4);
                for (j, p) in self
                    .state
                    .profiles
                    .iter()
                    .enumerate()
                    .skip(self.page * 4)
                    .take(4)
                {
                    panel.button(
                        24.,
                        90. + (j % 4) as f32 * 54.,
                        488.,
                        &format!(
                            "{:02}    {}   /   {}   /   {}",
                            j + 1,
                            p.name,
                            p.game_version().chars().take(15).collect::<String>(),
                            p.loader()
                        ),
                        &format!("use:{j}"),
                        j == self.state.current,
                    );
                }
                if self.state.profiles.len() > 4 {
                    panel.page()
                }
                panel.button(176., 316., 336., "前往实例库", "go-library", false);
            }
            "conditions" | "chooseSize" | "prefsort" => {
                let (choices, action, selected) = match self.subpage.as_str() {
                    "conditions" => (&CONDITIONS[..], "condition", b.condition),
                    "chooseSize" => {
                        let p = current()?;
                        (
                            &SIZES[..4],
                            "size",
                            SIZES.iter().position(|s| *s == p.resolution).unwrap_or(2),
                        )
                    }
                    _ => (&SORT[..], "preforder", self.state.default_sort),
                };
                for (j, choice) in choices.iter().enumerate() {
                    panel.button(
                        24.,
                        94. + j as f32 * 54.,
                        488.,
                        choice,
                        &format!("{action}:{j}"),
                        j == selected,
                    );
                }
                panel.button(24., 316., 488., "返回", "close", false)
            }
            "add-resource" => {
                for (j, name) in CATEGORIES.iter().enumerate() {
                    panel.button(
                        24. + 166. * j as f32,
                        90.,
                        156.,
                        name,
                        &format!("tab:{j}"),
                        j == self.tab,
                    )
                }
                panel.add(
                    Rect(24., 154., 360., 44.),
                    &self.import_path,
                    Kind::Field,
                    "field",
                );
                panel.add(Rect(396., 154., 116., 44.), "选择文件", Kind::Archive, "");
                let p = current()?;
                let note = if p.loader() == "原版" && self.tab != 1 {
                    "原版无法加载此类资源，请先选择兼容的加载器。"
                } else if p.isolated {
                    "复制到当前实例。请只添加来源可信的文件。"
                } else {
                    "此目录由多个实例共享。请只添加来源可信的文件。"
                };
                panel.add(
                    Rect(24., 212., 488., 82.),
                    &format!(
                        "{}   /   {}   /   {}\n{note}",
                        p.name,
                        DIRS[self.tab],
                        if self.tab == 0 { "JAR" } else { "ZIP" }
                    ),
                    Kind::Note,
                    "",
                );
                if p.loader() == "原版" && self.tab != 1 {
                    panel.button(24., 316., 488., "切换实例", "choose", true)
                } else {
                    panel.button(24., 316., 488., "复制到实例", "copy-resource", true)
                }
            }
            "fileDetails" | "discard" => {
                let item = b.selected()?;
                let dir = DIRS[b.category];
                panel.add(Rect(24., 96., 488., 72.), &item.file, Kind::Label, "");
                if self.subpage == "discard" {
                    panel.add(Rect(24.,180.,488.,115.),&format!("文件将移至当前游戏目录的 .lemon-removed/{dir} 文件夹。可手动移回原目录。使用同一目录的实例也会受到影响。"),Kind::Label,"");
                    panel.button(24., 316., 236., "取消", "close", false);
                    panel.button(276., 316., 236., "确认移除", "remove-resource", true)
                } else {
                    let path = self.game_dir().join(dir);
                    panel.add(
                        Rect(24., 178., 488., 112.),
                        &path.display().to_string(),
                        Kind::Note,
                        "",
                    );
                    panel.button(24., 316., 488., "打开所在目录", "resource-folder", true)
                }
            }
            "resetSettings" => {
                let msg = if self.view.section == 4 {
                    "关闭当前实例的 CRaC、主菜单预热和时序诊断，保留已下载的 JDK 和检查点。".into()
                } else if self.view.section == 3 {
                    "重置五组全局高级启动设置。各实例单独覆盖的选项和实验功能保持不变。".into()
                } else if self.view.section == 0 {
                    let p = current()?;
                    format!(
                        "将「{}」的内存恢复为 {} GB，窗口恢复为 1920 × 1080 并关闭全屏。其他实例不受影响。",
                        p.name,
                        Memory::preset(p.id)
                    )
                } else {
                    "恢复官方下载源、记忆选项、动态效果、默认视图和排序。保留当前主题和各实例的设置。".into()
                };
                panel.add(Rect(24., 124., 488., 144.), &msg, Kind::Label, "");
                panel.button(24., 316., 236., "取消", "close", false);
                panel.button(276., 316., 236., "确认恢复", "resetNow", true)
            }
            "jvmInfo" => {
                panel.add(Rect(24.,102.,488.,185.),"启动器按游戏版本读取所需的 Java 版本。优先使用 --java 指定的路径，其次使用游戏目录中的运行环境，最后尝试系统的 java 命令。",Kind::Label,"");
                panel.button(24., 316., 488., "知道了", "close", true)
            }
            "shortcuts" => {
                for (j, (label, key)) in [
                    ("搜索资源或实例", "/"),
                    ("刷新资源列表", "Ctrl + R"),
                    ("在启动台切换实例", "←  →"),
                    ("调整标尺数值", "←  →  Home  End"),
                    ("启动或安装当前版本", "Enter"),
                    ("返回上一级", "Esc"),
                ]
                .iter()
                .enumerate()
                {
                    let y = 94. + j as f32 * 44.;
                    panel.text(y, label);
                    panel.add(Rect(280., y, 232., 32.), key, Kind::Value, "");
                }
            }
            "licences" => {
                let documents = [
                    ("Apache 2.0", include_str!("../../LICENSE")),
                    ("项目署名", include_str!("../../NOTICE")),
                    ("字体 OFL 1.1", include_str!("../../teakber/fonts/OFL.txt")),
                ];
                for (i, (label, _)) in documents.iter().enumerate() {
                    panel.button(
                        24. + 166. * i as f32,
                        84.,
                        156.,
                        label,
                        &format!("tab:{i}"),
                        self.tab == i,
                    );
                }
                let lines = pages::wrap(documents[self.tab].1.trim(), 88);
                let count = lines.len().div_ceil(12);
                self.page = self.page.min(count - 1);
                for (j, line) in lines.iter().skip(self.page * 12).take(12).enumerate() {
                    panel.add(
                        Rect(24., 126. + j as f32 * 15., 488., 18.),
                        line,
                        Kind::Note,
                        "",
                    );
                }
                panel.page();
                panel.add(
                    Rect(196., 316., 316., 44.),
                    &format!("{} / {count}", self.page + 1),
                    Kind::Value,
                    "",
                )
            }
            _ => unreachable!(),
        }
        Ok(Some(panel))
    }
}
