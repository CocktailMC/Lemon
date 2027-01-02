//! Rust owns application state. The native view stays valid until the next update.
mod account;
mod hub;
mod pages;
mod setup;
mod studio;
mod tasks;
use crate::{
    Args,
    art::Page,
    art::{Art, Target},
    auth::Identity,
    game::{Launch, validate_alias},
    install,
    memory::Memory,
    profiles::{Profile, SIZES, Settings, VANILLA},
    screens::Workspace,
    screens::{self, LOADERS, Library, Model, SORT, Screen},
};
use anyhow::{Context, Result, ensure};
use screens::Tab;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    fs,
    path::PathBuf,
    process::Command,
    sync::mpsc,
    thread,
};
use tasks::{Effect, Queue, Ticket, Work};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Label,
    Outline,
    Primary,
    Heading,
    Note,
    Value,
    Number,
    SwitchOff,
    SwitchOn,
    Field,
    Browse,
    Archive,
    Directory,
}
#[repr(C)]
struct Control {
    rect: Rect,
    kind: i32,
}
struct Field {
    rect: Rect,
    label: String,
    kind: Kind,
    action: String,
}
#[repr(C)]
struct MemoryView {
    sheet: *const u8,
    value: u32,
    min: u32,
    max: u32,
    track: screens::Ruler,
}
#[repr(C)]
struct View {
    // Only supply a new 1440 × 900 RGBA image when the launcher artwork changed.
    rgba: *const u8,
    controls: *const Control,
    count: usize,
    depth: i32,
    section: i32,
    indicator: Rect,
    memory: MemoryView,
    dark: bool,
    editing: bool,
    reduce_motion: bool,
    settings: bool,
}
unsafe extern "C" {
    fn lemon_run_desktop(
        font: *const c_char,
        app_id: *const c_char,
        driver: *const c_char,
        icon: *mut u8,
        icon_size: u32,
        context: *mut c_void,
        update: extern "C" fn(*mut c_void, i32, *const c_char, *mut View) -> bool,
    ) -> i32;
    fn lemon_redraw();
}

#[derive(Default)]
struct Panel {
    fields: Vec<Field>,
}
impl Panel {
    fn add(&mut self, rect: Rect, label: &str, kind: Kind, action: &str) {
        self.fields.push(Field {
            rect,
            label: label.into(),
            kind,
            action: action.into(),
        });
    }
    fn text(&mut self, y: f32, s: &str) {
        self.add(Rect(24., y, 488., 32.), s, Kind::Label, "")
    }
    fn button(&mut self, x: f32, y: f32, w: f32, label: &str, action: &str, primary: bool) {
        self.add(
            Rect(x, y, w, 44.),
            label,
            if primary {
                Kind::Primary
            } else {
                Kind::Outline
            },
            action,
        )
    }
    fn toggle(&mut self, y: f32, label: &str, action: &str, enabled: bool) {
        self.add(
            Rect(24., y, 488., 44.),
            label,
            if enabled {
                Kind::SwitchOn
            } else {
                Kind::SwitchOff
            },
            action,
        )
    }
    fn page(&mut self) {
        self.button(24., 316., 64., "<", "back", false);
        self.button(96., 316., 64., ">", "forward", false);
    }
}

struct App {
    setup: setup::Setup,
    account: account::Account,
    online: Option<Ticket>,
    plan: Vec<install::modrinth::Download>,
    root: PathBuf,
    player: String,
    java: Option<PathBuf>,
    state: Settings,
    versions: Vec<String>,
    art: Art,
    artwork_dirty: bool,
    controls: Vec<Control>,
    subpage: String,
    view: Workspace,
    targets: Vec<Target>,
    selected: usize,
    draft: Profile,
    editor: String,
    import_path: String,
    option_value: String,
    config_advanced: bool,
    config_group: usize,
    select_all: bool,
    error: String,
    page: usize,
    tab: usize,
    files: Vec<(String, bool)>,
    picker: Option<pages::Picker>,
    message: String,
    queue: Queue,
    warm: Option<(Ticket, crate::game::crac::Warm)>,
    preheated: bool,
    failure: Option<anyhow::Error>,
    scanner: Option<Ticket>,
    refresh_pending: bool,
}

impl App {
    fn game_dir(&self) -> PathBuf {
        self.state.directory(&self.root, self.state.current)
    }
    fn pending_warm(&self) -> Option<&crate::game::crac::Warm> {
        let (ticket, warm) = self.warm.as_ref()?;
        let task = self.queue.get(*ticket)?;
        (task.active()
            && task.profile == Some(self.state.profiles.get(self.state.current)?.id)
            && warm.pending())
        .then_some(warm)
    }

    fn auto_preheat(&mut self) -> Result<()> {
        if let Some((ticket, warm)) = &self.warm
            && self.queue.get(*ticket).is_some_and(|t| t.active())
        {
            if self.account.identity.is_none()
                || self.account.ticket.is_some()
                || self
                    .queue
                    .get(*ticket)
                    .and_then(|t| t.profile)
                    .is_some_and(|id| {
                        !self
                            .state
                            .profiles
                            .iter()
                            .any(|p| p.id == id && p.tuning.preheat)
                    })
            {
                warm.reveal();
            }
            return Ok(());
        }
        let Some(p) = self.state.profiles.get(self.state.current) else {
            return Ok(());
        };
        if self.preheated
            || !p.tuning.preheat
            || !p.tuning.crac
            || !p.effective(&self.state.global).options.can_warm()
            || self.view.route != Page::Home
            || !self.subpage.is_empty()
            || self.queue.visible
            || self.queue.busy(p.id)
            || !self.versions.contains(&p.version)
            || !matches!(p.loader(), "Fabric" | "NeoForge")
            || !p.java(&self.root).is_some_and(|major| {
                matches!(major, 21 | 25)
                    && crate::game::crac::runtime(&self.root, major, self.java.as_deref()).is_some()
            })
        {
            return Ok(());
        }
        match &self.account.identity {
            Some(Identity::Microsoft(s)) if s.valid() => (),
            Some(Identity::Local(p)) if p.fresh() => (),
            _ => return Ok(()),
        }
        self.launch(false, true)
    }

    fn start(&mut self, latest: bool) -> Result<()> {
        if !latest && let Some(warm) = self.pending_warm() {
            warm.reveal();
            self.state.profiles[self.state.current].last_played = screens::now();
            self.state.save(&self.root)?;
            self.artwork_dirty = true;
            return Ok(());
        }
        self.launch(latest, false)
    }

    fn launch(&mut self, latest: bool, preheat: bool) -> Result<()> {
        let Some(current) = self.state.profiles.get(self.state.current) else {
            return Ok(());
        };
        if self.queue.busy(current.id) {
            self.queue.open();
            self.artwork_dirty = true;
            return Ok(());
        }
        self.state.save(&self.root)?;
        self.view.route = Page::Home;
        let profile = self.state.profiles[self.state.current].effective(&self.state.global);
        let root = self.root.clone();
        let dir = self.game_dir();

        let java = self
            .java
            .clone()
            .or_else(|| profile.options.java())
            .or_else(|| install::jdk::matching(&root, profile.jdk?));
        let download = latest || !self.versions.contains(&profile.version);
        let identity = self.account.identity.clone();
        if !download {
            match &identity {
                Some(Identity::Microsoft(s)) if s.valid() => (),
                Some(Identity::Local(p)) if p.fresh() => (),
                _ if self.account.ticket.is_some() => {
                    self.account.play = true;
                    self.show("authorizing");
                    return Ok(());
                }
                Some(Identity::Local(p)) => {
                    self.account.alias = p.name().into();
                    self.account.play = true;
                    return self.local_login();
                }
                Some(Identity::Microsoft(s)) if !s.offline => {
                    self.sign_in(true, true);
                    return Ok(());
                }
                _ => {
                    self.account.play = true;
                    self.show("account");
                    return Ok(());
                }
            }
        }
        self.show("");
        self.artwork_dirty = true;
        if download {
            let source = self.state.download_source;
            self.queue.submit(
                format!("安装游戏 · {} · {}", profile.name, source.label()),
                Work::Version(profile.id),
                move |report| {
                    let version = if latest { "latest" } else { &profile.version };
                    Ok(Effect::Installed(install::install(
                        &root,
                        version,
                        source,
                        |s| report.progress(s),
                    )?))
                },
            );
        } else {
            self.preheated = true;
            let warm = preheat.then(crate::game::crac::Warm::default);
            let control = warm.clone();
            let ticket = self.queue.submit(
                format!(
                    "{} · {}",
                    if preheat {
                        "预热主菜单"
                    } else {
                        "运行游戏"
                    },
                    profile.name
                ),
                Work::Launch(profile.id, dir.clone()),
                move |report| {
                    let mut identity = identity.context("请先选择游戏账户")?;
                    // A queue delay can outlast the short-lived region check.
                    if let Identity::Local(p) = &mut identity
                        && !p.fresh()
                    {
                        report.progress("重新检测公网出口 IP 地区…".into());
                        *p = crate::auth::local::Player::check(p.name())?;
                    }
                    let launch = Launch {
                        root: &root,
                        dir: &dir,
                        version: &profile.version,
                        identity: &identity,
                        options: &profile.options,
                        memory: profile.heap(),
                        java: java.as_deref(),
                        tuning: profile.tuning,
                        resolution: Some(&profile.resolution),
                    };
                    let mut detail = String::new();
                    let progress = |s: &str| {
                        detail = s.into();
                        report.progress(s.into());
                    };
                    let status = if let Some(control) = control {
                        launch.preheat(control, progress)?
                    } else {
                        launch.run(|| report.started(), progress)?
                    };
                    ensure!(
                        status.success(),
                        "游戏异常退出 ({status})，请查看 {}",
                        dir.join("lemon.log").display()
                    );
                    Ok(Effect::Exited(detail))
                },
            );
            if let Some(warm) = warm {
                self.warm = Some((ticket, warm));
            }
        }
        Ok(())
    }

    fn searching(&self) -> bool {
        self.view.library.searching || self.view.resources.searching || self.view.hub.searching
    }
    fn focus_search(&mut self, focus: bool) {
        self.view.library.searching = focus && self.view.route == Page::Library;
        let resources = focus && self.view.route == Page::Resources;
        self.view.resources.searching = resources && self.view.hub.tab == Tab::Local;
        self.view.hub.searching = resources && matches!(self.view.hub.tab, Tab::Mods | Tab::Game);
        self.select_all = focus;
        self.artwork_dirty = true;
    }
    fn clear_search(&mut self) {
        if self.view.route == Page::Resources && self.view.hub.tab != Tab::Local {
            self.view.hub.query.clear();
            self.view.hub.page = 0;
            self.view.hub.pick = 0;
        } else if self.view.route == Page::Resources {
            self.view.resources.query.clear();
            self.view.resources.page = 0;
        } else {
            self.view.library.query.clear();
            self.view.library.page = 0;
        }
    }
    fn editing(&self) -> bool {
        matches!(
            self.subpage.as_str(),
            "local-option"
                | "option-edit"
                | "edit"
                | "new"
                | "import"
                | "add-resource"
                | "location"
                | "identity"
                | "install-game"
        ) || (self.subpage == "account" && self.account.identity.is_none())
            || (self.subpage.is_empty() && self.searching())
    }

    fn input(&mut self, key: &str) {
        if key == "select-all" {
            self.select_all = true;
            return;
        }
        let search = self.subpage.is_empty();
        let (field, limit) = if matches!(self.subpage.as_str(), "local-option" | "option-edit") {
            (&mut self.option_value, 4096)
        } else if self.subpage == "location" {
            (&mut self.setup.path, 4096)
        } else if self.subpage == "account" {
            (&mut self.account.alias, 16)
        } else if self.subpage == "identity" {
            (&mut self.setup.name, 16)
        } else if search && self.view.hub.searching {
            let h = &mut self.view.hub;
            h.page = 0;
            h.pick = 0;
            h.loader = 0;
            h.builds.clear();
            if h.tab == Tab::Mods {
                h.projects.clear();
                h.total = 0;
            }
            if !h.games.is_empty() || h.tab == Tab::Mods {
                self.queue.discard_waiting(self.online.take());
                h.loading = false;
            }
            (&mut h.query, 80)
        } else if search {
            if self.view.route == Page::Resources {
                self.view.resources.page = 0;
                (&mut self.view.resources.query, 80)
            } else {
                self.view.library.page = 0;
                (&mut self.view.library.query, 80)
            }
        } else if matches!(self.subpage.as_str(), "import" | "add-resource") {
            (&mut self.import_path, 4096)
        } else {
            (&mut self.draft.name, 24)
        };

        if self.select_all {
            field.clear();
            self.select_all = false
        }
        if key == "backspace" {
            field.pop();
        }
        if let Some(text) = key.strip_prefix("text:") {
            let room = (limit as usize).saturating_sub(field.chars().count());
            field.extend(text.chars().filter(|c| !c.is_control()).take(room));
        }
        if search {
            self.artwork_dirty = true
        }
    }
    fn show(&mut self, name: &str) {
        self.artwork_dirty = true;
        self.subpage = name.into();
        self.page = 0;
        self.tab = 0;
        self.select_all = name == "account" && self.account.identity.is_none();
        if self.select_all {
            self.account.alias.clone_from(&self.player);
        }
    }
    fn reveal(&mut self) {
        self.view = Workspace::new(&self.state);
        self.view.route = Page::Library;
        self.view.library.page = self
            .view
            .library
            .indices(&self.state)
            .iter()
            .position(|&i| i == self.state.current)
            .unwrap_or(0)
            / 3;
        self.show("");
    }
    fn act(&mut self, action: &str) -> Result<()> {
        if self.page_action(action)? {
            return Ok(());
        }
        let home = self.view.route == Page::Home;
        let i = self.state.current;
        let n = self.state.profiles.len();
        if action == "escape" {
            if !self.subpage.is_empty() {
                return self.act("close");
            }
            if self.searching() {
                self.focus_search(false);
                self.clear_search()
            }
            return Ok(());
        }
        if self.editing()
            && (action.starts_with("text:") || matches!(action, "backspace" | "select-all"))
        {
            self.input(action);
            return Ok(());
        }
        if action == "enter" {
            match self.subpage.as_str() {
                "local-option" | "option-edit" => return self.act("option-save"),
                "install-game" => return self.act("confirm-game"),
                "" if self.view.hub.searching => {
                    self.focus_search(false);
                    if self.view.hub.tab == Tab::Mods {
                        return self.act("hub-find");
                    }
                }
                "location" => return self.act("identity"),
                "identity" => return self.act("finish"),
                "new" | "edit" | "config" => return self.act("save"),
                "import" => return self.act("import-file"),
                "" if home => return self.act("play"),
                "add-resource" => return self.act("copy-resource"),
                "" if self.searching() => self.focus_search(false),
                _ => (),
            }
            return Ok(());
        }
        if let Some(path) = action.strip_prefix("drop:") {
            if self.subpage == "location" {
                self.setup.path = path.into();
                self.select_all = true;
                return Ok(());
            }
            if matches!(self.subpage.as_str(), "" | "import" | "add-resource") {
                self.focus_search(false);
                if self.subpage == "add-resource"
                    || (self.subpage.is_empty()
                        && self.view.route == Page::Resources
                        && self.view.hub.tab == Tab::Local
                        && n > 0
                        && !path.ends_with(".json"))
                {
                    if self.subpage.is_empty() {
                        self.act("market")?
                    }
                    if path.ends_with(".jar") {
                        self.tab = 0
                    }
                    if path.ends_with(".zip") && self.tab == 0 {
                        self.tab = 1
                    }
                } else {
                    self.show("import")
                }
                self.import_path = path.to_string();
                self.select_all = true;
            }
            return Ok(());
        }
        if action.starts_with("text:") || matches!(action, "backspace" | "select-all") {
            return Ok(());
        }
        if action == "slash" {
            if matches!(self.view.route, Page::Library | Page::Resources) && self.subpage.is_empty()
            {
                return self.act("search");
            }
            return Ok(());
        }
        if action == "wheel+" || action == "wheel-" {
            if self.subpage == "licences" {
                return self.act(if action == "wheel+" {
                    "forward"
                } else {
                    "back"
                });
            }
            if self.subpage.is_empty() {
                let next = action == "wheel+";
                return match self.view.route {
                    Page::Resources if self.view.hub.tab != Tab::Local => {
                        self.act(if next { "hub-next" } else { "hub-prev" })
                    }
                    Page::Resources => self.act(if next { "rnext" } else { "rprev" }),
                    Page::Library => self.act(if next { "page+" } else { "page-" }),
                    _ => Ok(()),
                };
            }
            return Ok(());
        }
        if action == "left" || action == "right" {
            let right = action == "right";
            let step = |group: usize| {
                if right {
                    (group + 1).min(crate::game::options::GROUPS.len() - 1)
                } else {
                    group.saturating_sub(1)
                }
            };
            if self.subpage == "config" {
                if !self.config_advanced || (!right && self.config_group == 0) {
                    return self.act(if right {
                        "config-tab:1"
                    } else {
                        "config-tab:0"
                    });
                }
                return self.act(&format!("advanced:{}", step(self.config_group)));
            }
            if self.subpage.is_empty()
                && self.view.route == Page::Settings
                && self.view.section == 3
            {
                return self.act(&format!("advanced:{}", step(self.view.advanced)));
            }
            if home && self.subpage.is_empty() && n > 0 {
                return self.act(if action == "left" { "prev" } else { "next" });
            }
            return Ok(());
        }
        if action == "refresh"
            && self.view.route == Page::Resources
            && self.view.hub.tab != Tab::Local
        {
            if self.subpage.is_empty()
                && self.view.hub.tab == Tab::Horizon
                && !self.view.hub.loading
            {
                return self.act("hub:horizon");
            }
            if self.subpage.is_empty()
                && matches!(self.view.hub.tab, Tab::Game | Tab::Mods)
                && !self.view.hub.loading
                && !self.searching()
            {
                return self.act("hub-find");
            }
            return Ok(());
        }
        if action == "refresh" && self.view.route == Page::Library && self.subpage.is_empty() {
            self.scan_versions()?;
            self.artwork_dirty = true;
            return Ok(());
        }
        if action == "refresh"
            && (self.view.route != Page::Resources
                || !self.subpage.is_empty()
                || self.view.resources.loading)
        {
            return Ok(());
        }
        if self.searching() && !matches!(action, "search" | "clear" | "refresh") {
            self.focus_search(false)
        }
        let (key, arg) = action.split_once(':').unwrap_or((action, ""));
        let index = || -> Result<usize> { Ok(arg.parse()?) };
        match key {
            "setup" | "location" | "identity" | "default-location" | "finish" | "setup-isolate" => {
                return self.setup_action(key);
            }
            "home" => {
                if n == 0 {
                    return self.hub_action("hub", "game");
                }
                self.view.route = Page::Home;
            }
            "instances" => {
                self.view.route = Page::Library;
                self.scan_versions()?;
            }
            "grid" | "list" => self.view.library.grid = key == "grid",
            "stars" | "all" => {
                self.view.library.stars = key == "stars";
                self.view.library.page = 0;
            }
            "search" | "clear" => {
                self.focus_search(true);
                if key == "clear" {
                    self.clear_search()
                }
            }
            "reset" => self.view.library = Library::default(),
            "filter" => {
                self.view.library.loader = index()?;
                self.view.library.page = 0;
                self.show("")
            }
            "order" => {
                self.view.library.sort = index()?;
                self.view.library.page = 0;
                self.show("")
            }
            "page-" => self.view.library.page = self.view.library.page.saturating_sub(1),
            "page+" => self.view.library.page += 1,
            "prev" => self.state.current = (i + n - 1) % n,
            "next" => self.state.current = (i + 1) % n,
            "pick" => self.state.current = index()?,
            "fav" => {
                let p = &mut self.state.profiles[index()?];
                p.favorite = !p.favorite;
            }
            "play" | "launch" | "latest" => {
                if key == "launch" {
                    self.state.current = index()?
                }
                return self.start(key == "latest");
            }
            "plus" | "minus" | "memory" => {
                if self.subpage == "config" {
                    self.draft.memory = match key {
                        "plus" => self.draft.effective(&self.state.global).heap().step(1),
                        "minus" => self.draft.effective(&self.state.global).heap().step(-1),
                        _ => Memory::limited(arg.parse()?),
                    };
                    self.draft.change_option("auto", "")?;
                    return Ok(());
                }
                if !self.subpage.is_empty()
                    || !(home
                        || (self.view.route == Page::Settings && self.view.section == 0 && n > 0))
                {
                    return Ok(());
                }
                let p = &mut self.state.profiles[i];
                let m = match key {
                    "plus" => p.effective(&self.state.global).heap().step(1),
                    "minus" => p.effective(&self.state.global).heap().step(-1),
                    "memory" => Memory::limited(arg.parse()?),
                    _ => return Ok(()),
                };
                p.change_option("auto", "")?;
                if m == p.memory {
                    return Ok(());
                }
                p.memory = m;
            }
            "theme" => self.state.dark = !self.state.dark,
            "remember" => self.state.remember = !self.state.remember,
            "local-login" => return self.local_login(),
            "sign-in" => {
                self.sign_in(self.account.play, false);
                return Ok(());
            }
            "remember-offline" => {
                if self.account.remembered {
                    crate::auth::offline::forget()?;
                } else {
                    crate::auth::offline::remember(self.account.microsoft().context("请先登录")?)?;
                }
                self.account.remembered = !self.account.remembered;
            }
            "offline-login" => {
                self.account.identity = Some(Identity::Microsoft(crate::auth::offline::login()?));
                self.account.remembered = true;
                if std::mem::take(&mut self.account.play) {
                    self.start(false)?;
                }
            }
            "logout" => {
                if self.account.remembered {
                    crate::auth::offline::forget()?;
                    self.account.remembered = false;
                }
                self.account.play = false;
                self.queue.cancel_launches();
                self.account.identity = None;
                self.show("");
            }
            "close" => {
                if matches!(self.subpage.as_str(), "account" | "authorizing") {
                    if let Some(id) = self.account.ticket {
                        self.queue.cancel(id);
                    }
                    self.account.stop();
                }
                if self.subpage == "resolve" {
                    self.queue.discard_waiting(self.online.take());
                    self.view.hub.loading = false;
                    self.artwork_dirty = true;
                }
                if self.subpage == "identity" {
                    self.show("location");
                    return Ok(());
                }
                if self.subpage == "location" && !self.state.setup_done {
                    return Ok(());
                }
                self.artwork_dirty = true;
                if self.subpage == "local-option" {
                    self.show("config");
                } else if self.subpage == "versions" {
                    self.subpage = self.editor.clone()
                } else {
                    self.show("")
                }
                return Ok(());
            }
            "back" => {
                self.page = self.page.saturating_sub(1);
                return Ok(());
            }
            "forward" => {
                self.page += 1;
                return Ok(());
            }
            "tab" => {
                self.tab = index()?;
                self.page = 0;
                if self.subpage == "files" {
                    self.load_files();
                }
                return Ok(());
            }
            "folder" | "files" | "more" => {
                ensure!(n > 0, "先新建或导入实例");
                self.selected = if !arg.is_empty() {
                    index()?
                } else if self.subpage == "more" {
                    self.selected
                } else {
                    i
                };
                self.show(if key == "folder" { "files" } else { key });
                if self.subpage == "files" {
                    self.load_files();
                }
                return Ok(());
            }
            "open" | "open-tab" | "open-item" => {
                let mut dir = self.state.directory(&self.root, self.selected);
                if key != "open" {
                    dir.push(pages::FOLDERS[self.tab]);
                }
                if key == "open-item" {
                    let item = self.files.get(index()?).context("请重新扫描")?;
                    ensure!(item.1, "请选择目录");
                    dir.push(&item.0);
                }
                fs::create_dir_all(&dir)?;
                Command::new("xdg-open").arg(dir).spawn()?;
                self.artwork_dirty = true;
                return Ok(());
            }
            "manage-home" => {
                self.state.current = self.selected;
                self.view.route = Page::Home;
                self.show("")
            }
            "new" | "edit" | "config" => {
                if key == "config" {
                    self.config_advanced = false;
                    self.config_group = 0;
                    self.selected = i
                }
                self.draft = if key == "new" {
                    Profile {
                        isolated: self.state.isolate_new,
                        ..Profile::new(self.versions.first().map_or(VANILLA[0], String::as_str))
                    }
                } else {
                    self.state.profiles[self.selected].clone()
                };
                self.editor = key.into();
                self.show(key);
                self.select_all = true;
                return Ok(());
            }
            "field" => {
                self.select_all = true;
                return Ok(());
            }
            "draft-plus" => {
                self.draft.memory = self.draft.effective(&self.state.global).heap().step(1);
                self.draft.change_option("auto", "")?;
                return Ok(());
            }
            "draft-minus" => {
                self.draft.memory = self.draft.effective(&self.state.global).heap().step(-1);
                self.draft.change_option("auto", "")?;
                return Ok(());
            }
            "isolate" => {
                self.draft.isolated = !self.draft.isolated;
                return Ok(());
            }
            "resolution" => {
                self.draft.override_size();
                let pos = SIZES
                    .iter()
                    .position(|s| *s == self.draft.resolution)
                    .unwrap_or(2);
                if self.draft.resolution != "全屏" {
                    self.draft.windowed = self.draft.resolution.clone()
                }
                self.draft.resolution = SIZES[(pos + 1) % SIZES.len()].into();
                return Ok(());
            }
            "version" => {
                if self.draft.version != arg {
                    self.draft.jdk = None;
                    self.draft.version_dir = false;
                }
                self.draft.version = arg.into();
                self.subpage = self.editor.clone();
                return Ok(());
            }
            "save" => {
                self.draft.name = self.draft.name.trim().into();
                self.draft.valid()?;
                if self.subpage == "new" {
                    self.state.insert(self.draft.clone(), false)?;
                    self.reveal()
                } else {
                    let old = &self.state.profiles[self.selected];
                    ensure!(!self.queue.busy(old.id), "请等待该实例的任务完成");
                    self.draft.last_played = old.last_played;
                    self.state.profiles[self.selected] = self.draft.clone();
                    self.state.validate()?;
                    self.show("")
                }
            }
            "duplicate" => {
                let mut p = self.state.profiles[self.selected].clone();
                p.isolated = true;
                p.version_dir = false;
                self.state.insert(p, true)?;
                self.reveal()
            }
            "confirm-remove" => {
                ensure!(
                    !self.queue.busy(self.state.profiles[self.selected].id),
                    "该实例还有任务正在执行"
                );
                self.state.remove(self.selected);
                self.reveal()
            }
            "export" => {
                let path = self.state.profiles[self.selected].export(&self.root)?;
                self.message = format!("已导出配置\n{}", path.display());
                self.show("alerts");
                return Ok(());
            }
            "import" => {
                self.import_path.clear();
                self.show("import");
                return Ok(());
            }
            "import-file" => {
                let p = Profile::import(
                    std::path::Path::new(self.import_path.trim()),
                    &self.versions,
                )?;
                self.state.insert(p, true)?;
                self.reveal()
            }
            "alerts" => {
                self.state.unread = false;
                self.show("alerts")
            }
            "account" if self.account.ticket.is_some() => self.show("authorizing"),
            "sort" | "loader" | "account" | "versions" | "remove" => {
                self.show(key);
                return Ok(());
            }
            _ => return self.hub_action(key, arg),
        }
        self.artwork_dirty = true;
        Ok(())
    }
    fn form(&mut self) -> Result<Panel> {
        if matches!(self.subpage.as_str(), "account" | "authorizing") {
            return Ok(self.account_panel());
        }
        if let Some(panel) = self.hub_panel() {
            return Ok(panel);
        }
        if let Some(panel) = self.setup_panel() {
            return Ok(panel);
        }
        if let Some(panel) = self.studio_panel()? {
            return Ok(panel);
        }
        let mut panel = Panel::default();
        let title = match self.subpage.as_str() {
            "alerts" => "通知",
            "sort" => "排序方式",
            "loader" => "筛选加载器",
            "more" => "实例管理",
            "new" => "新建实例",
            "edit" => "编辑实例",
            "remove" => "移除实例",
            "versions" => "选择游戏版本",
            "import" => "导入实例",
            _ => return Ok(panel),
        };
        panel.add(Rect(24., 22., 400., 42.), title, Kind::Heading, "");
        match self.subpage.as_str() {
            "loader" | "sort" => {
                let (choices, key, selected) = if self.subpage == "loader" {
                    (&LOADERS[..], "filter", self.view.library.loader)
                } else {
                    (&SORT[..], "order", self.view.library.sort)
                };
                for (j, name) in choices.iter().enumerate() {
                    panel.button(
                        24. + (j % 2) as f32 * 252.,
                        104. + (j / 2) as f32 * 62.,
                        236.,
                        name,
                        &format!("{key}:{j}"),
                        j == selected,
                    )
                }
                panel.button(24., 316., 488., "返回实例库", "close", false);
            }
            "more" => {
                let p = &self.state.profiles[self.selected];
                panel.text(94., &format!("{:02}    /    {}", self.selected + 1, p.name));
                panel.add(
                    Rect(24., 127., 488., 24.),
                    &format!(
                        "{}    /    {}    /    {} GB",
                        p.version,
                        p.loader(),
                        p.memory
                    ),
                    Kind::Note,
                    "",
                );
                for (j, (key, name)) in [
                    ("manage-home", "前往启动台"),
                    ("edit", "编辑实例"),
                    ("resources", "管理资源"),
                    ("duplicate", "创建副本"),
                    ("export", "导出配置"),
                    ("remove", "移除实例"),
                ]
                .iter()
                .enumerate()
                {
                    panel.button(
                        24. + (j % 2) as f32 * 252.,
                        176. + (j / 2) as f32 * 67.,
                        236.,
                        name,
                        key,
                        j == 0,
                    )
                }
            }
            "remove" => {
                panel.text(100., &self.state.profiles[self.selected].name);
                panel.add(
                    Rect(24., 162., 488., 100.),
                    "仅从本地实例库中移除此配置。游戏文件、模组和存档会保留在原目录。",
                    Kind::Label,
                    "",
                );
                panel.button(24., 316., 236., "取消", "close", false);
                panel.button(276., 316., 236., "确认移除", "confirm-remove", true);
            }
            "import" => {
                panel.text(98., "选择或拖入 Lemon 实例配置，也可以粘贴 JSON 文件路径。");
                panel.add(
                    Rect(24., 146., 360., 44.),
                    &self.import_path,
                    Kind::Field,
                    "field",
                );
                panel.add(Rect(396., 146., 116., 44.), "选择文件", Kind::Browse, "");
                panel.add(
                    Rect(24., 210., 488., 80.),
                    "仅导入实例参数，使用新的独立游戏目录。模组与存档需另行添加。",
                    Kind::Note,
                    "",
                );
                panel.button(24., 316., 488., "导入配置", "import-file", true)
            }
            "new" | "edit" => {
                let p = &self.draft;
                panel.text(102., "实例名称");
                panel.add(Rect(132., 90., 380., 44.), &p.name, Kind::Field, "field");
                panel.text(158., "游戏版本");
                panel.button(
                    132.,
                    146.,
                    380.,
                    &format!("{}   /   {}   ›", p.version, p.loader()),
                    "versions",
                    false,
                );
                panel.text(214., "分配内存");
                panel.button(115., 202., 44., "−", "draft-minus", false);
                panel.add(
                    Rect(159., 213., 98., 32.),
                    &format!("{} GB", p.memory),
                    Kind::Number,
                    "",
                );
                panel.button(257., 202., 44., "+", "draft-plus", false);
                panel.button(
                    312.,
                    202.,
                    200.,
                    &format!("{}   ›", p.resolution),
                    "resolution",
                    false,
                );
                panel.toggle(
                    256.,
                    "独立游戏目录（不会移动原有存档）",
                    "isolate",
                    p.isolated,
                );
                panel.button(24., 316., 236., "取消", "close", false);
                panel.button(
                    276.,
                    316.,
                    236.,
                    if self.subpage == "new" {
                        "新建实例"
                    } else {
                        "保存更改"
                    },
                    "save",
                    true,
                )
            }
            "versions" => {
                let mut list = self.versions.clone();
                for id in VANILLA {
                    if !self.versions.iter().any(|s| s == id) {
                        list.push(id.into())
                    }
                }
                self.page = self.page.min(list.len().saturating_sub(1) / 4);
                for (j, id) in list.iter().skip(self.page * 4).take(4).enumerate() {
                    let flag = if self.versions.contains(id) {
                        "已安装"
                    } else {
                        "可安装"
                    };
                    panel.button(
                        24.,
                        90. + j as f32 * 54.,
                        488.,
                        &format!("{}    /    {flag}", id.chars().take(35).collect::<String>()),
                        &format!("version:{id}"),
                        *id == self.draft.version,
                    );
                }
                panel.page();
                if self.editor == "config" {
                    panel.button(176., 316., 336., "安装最新正式版", "latest", true)
                } else {
                    panel.button(176., 316., 336., "返回编辑", "close", false)
                }
            }
            _ => panel.add(
                Rect(24., 104., 488., 250.),
                if self.message.is_empty() {
                    "实例库已就绪。\n\n按 / 搜索，使用方向键切换启动台实例，按 Esc 返回上一级。"
                } else {
                    &self.message
                },
                Kind::Label,
                "",
            ),
        }
        Ok(panel)
    }
    fn update(&mut self, click: i32, key: &str) -> Result<View> {
        // Handle the hit against the same list that generated it. Worker
        // completions can reorder rows or change the selected version.
        let action = if key.is_empty() {
            self.targets.get(click as usize).map(|t| t.0.clone())
        } else {
            Some(key.into())
        };
        if let Some(a) = action {
            self.error.clear();
            self.artwork_dirty |= !self.subpage.is_empty() || self.queue.visible;
            let old = self.state.clone();
            let dirty_before = self.artwork_dirty;
            let result = self.act(&a).and_then(|_| {
                if self.state != old && a != "finish" {
                    self.state.save(&self.root)?;
                    // The native dial draws both the value and the handle. The
                    // page only changes when a +/- button becomes unavailable.
                    let adjust = matches!(a.as_str(), "plus" | "minus") || a.starts_with("memory:");
                    self.artwork_dirty = dirty_before || !adjust || {
                        let ends = [Memory::MIN, Memory::maximum()];
                        old.profiles[old.current]
                            .effective(&old.global)
                            .options
                            .has("auto")
                            || ends.contains(&old.profiles[old.current].memory)
                            || ends.contains(&self.state.profiles[self.state.current].memory)
                    };
                }
                Ok(())
            });
            if let Err(e) = result {
                self.state = old;
                if self.subpage.is_empty() {
                    self.message = format!("{e:#}");
                    self.show("alerts");
                } else {
                    self.error = e.to_string();
                }
            }
        }
        if let Err(e) = self.poll() {
            self.message = format!("操作失败 · {e:#}");
            self.show("alerts");
        }
        if let Err(e) = self.auto_preheat() {
            self.message = format!("预热失败 · {e:#}");
            self.show("alerts");
        }
        if let Err(e) = self.sync_resources() {
            self.message = format!("{e:#}");
            self.show("alerts");
            self.artwork_dirty = true;
        }
        let rgba = if self.artwork_dirty {
            if self.state.profiles.is_empty() && self.view.route == Page::Home {
                self.view.route = Page::Library
            }
            let mut form = Panel::default();
            if !self.subpage.is_empty() && !self.queue.visible && self.picker.is_none() {
                form = match self.form() {
                    Ok(f) => f,
                    Err(e) => {
                        self.message = e.to_string();
                        self.show("alerts");
                        self.form()?
                    }
                };
            }
            let mut effective;
            let state = if self.state.global == Default::default() {
                &self.state
            } else {
                effective = self.state.clone();
                for p in &mut effective.profiles {
                    *p = p.effective(&self.state.global);
                }
                &effective
            };
            let model = Model {
                java: self.java.as_deref(),
                activity: (
                    self.queue.active(),
                    self.queue.running(),
                    self.queue.unread,
                    self.queue.visible,
                ),
                state,
                root: &self.root,
                player: self.account.identity.as_ref().map_or("", Identity::name),
                versions: &self.versions,
                warm: self.pending_warm().map(|w| w.ready()),
                busy: self
                    .state
                    .profiles
                    .get(self.state.current)
                    .is_some_and(|p| self.queue.busy(p.id)),
            };
            let page = if self.queue.visible || !self.subpage.is_empty() {
                self.detail_screen(&model, &form)
            } else {
                let targets = self.art.targets(self.view.route);
                Screen::build(&model, &mut self.view, targets)
            };
            self.targets = page.targets;
            self.controls = self
                .targets
                .iter()
                .map(|(name, rect)| Control {
                    rect: *rect,
                    kind: i32::from(name == "scale"),
                })
                .collect();
            let image = self
                .art
                .render(self.view.route, self.state.dark, page.svg)?;
            self.artwork_dirty = false;
            image.data().as_ptr()
        } else {
            std::ptr::null()
        };
        let normal = self.subpage.is_empty() && !self.queue.visible;
        let home = normal && self.view.route == Page::Home;
        let config = !self.queue.visible && self.subpage == "config" && !self.config_advanced;
        let visible = home
            || config
            || (normal && self.view.route == Page::Settings && self.view.section == 0);
        let profile = if config {
            Some(&self.draft)
        } else {
            self.state.profiles.get(self.state.current)
        };
        let (depth, section) = self.scene();
        let memory = MemoryView {
            sheet: if visible && profile.is_some() {
                self.art.digits(self.state.dark)
            } else {
                std::ptr::null()
            },
            value: profile
                .map_or(Memory::MIN, |p| p.effective(&self.state.global).heap())
                .tenths(),
            min: Memory::MIN.tenths(),
            max: Memory::maximum().tenths(),
            track: if home {
                screens::Ruler::HOME
            } else {
                screens::Ruler::SETTINGS
            },
        };
        Ok(View {
            memory,
            rgba,
            controls: self.controls.as_ptr(),
            count: self.controls.len(),
            depth,
            section,
            indicator: screens::indicator(self.view.route),
            dark: self.state.dark,
            editing: !self.queue.visible && self.picker.is_none() && self.editing(),
            reduce_motion: self.state.reduce_motion,
            settings: normal && self.view.route == Page::Settings,
        })
    }
}
extern "C" fn update(context: *mut c_void, click: i32, key: *const c_char, out: *mut View) -> bool {
    // lemon_run_desktop never retains these pointers outside its main-thread event loop.
    let app = unsafe { &mut *context.cast::<App>() };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.update(click, unsafe { CStr::from_ptr(key) }.to_str()?)
    })) {
        Ok(Ok(view)) => {
            unsafe { out.write(view) };
            true
        }
        Ok(Err(e)) => {
            app.failure = Some(e);
            false
        }
        Err(_) => {
            app.failure = Some(anyhow::anyhow!("窗口绘制异常"));
            false
        }
    }
}

pub fn run(root: PathBuf, anchor: PathBuf, args: Args) -> Result<()> {
    let font = if let Some(font) = args.font {
        font
    } else {
        let output = Command::new("fc-match")
            .args([
                "-f",
                "%{file}",
                "WenQuanYi Micro Hei:lang=zh-cn:charset=4e2d",
            ])
            .output()
            .context("请安装 fontconfig 或指定 --font")?;
        PathBuf::from(String::from_utf8(output.stdout)?)
    };
    let (mut state, versions) = Settings::load_with_versions(&root)?;
    if !state.remember {
        state.current = 0;
    }
    if let Some(key) = args.instance.as_deref() {
        state.current = state.index(key)?
    }
    if let Some(memory) = args.memory
        && let Some(p) = state.profiles.get_mut(state.current)
    {
        p.memory = memory;
    }
    state.dark |= args.dark;
    let player = args
        .name
        .or_else(|| state.player.clone())
        .unwrap_or_else(|| "Player".into());
    validate_alias(&player)?;
    let mut view = Workspace::new(&state);
    if args.instance.is_some() {
        view.route = Page::Home;
    }
    let mut app = App {
        online: None,
        plan: vec![],
        account: account::Account::default(),
        setup: setup::Setup {
            anchor,
            ..Default::default()
        },
        versions,
        root,
        state,
        player,
        java: args.java,
        art: Art::new(&font)?,
        artwork_dirty: true,
        controls: Vec::new(),
        subpage: String::new(),
        view,
        targets: vec![],
        selected: 0,
        draft: Profile::new(VANILLA[0]),
        editor: String::new(),
        import_path: String::new(),
        option_value: String::new(),
        config_advanced: false,
        config_group: 0,
        select_all: false,
        error: String::new(),
        page: 0,
        tab: 0,
        files: Vec::new(),
        picker: None,
        message: String::new(),
        warm: None,
        preheated: false,
        queue: Queue::new(|| unsafe { lemon_redraw() }),
        failure: None,
        scanner: None,
        refresh_pending: false,
    };
    if !app.state.setup_done && args.instance.is_none() {
        app.setup_action("setup")?;
    }
    let font = CString::new(font.as_os_str().as_encoded_bytes())?;
    let mut icon = crate::desktop::window_icon()?;
    let driver = args.backend.driver().map_or(std::ptr::null(), CStr::as_ptr);
    // Tessel runs synchronously. SDL copies the application icon while this
    // RGBA buffer is live, and never takes ownership of the Rust allocation.
    let result = unsafe {
        lemon_run_desktop(
            font.as_ptr(),
            crate::desktop::ID.as_ptr(),
            driver,
            icon.as_mut_ptr(),
            crate::desktop::WINDOW_ICON_SIZE,
            (&raw mut app).cast(),
            update,
        )
    };
    if let Some(error) = app.failure {
        return Err(error);
    }
    ensure!(result == 0, "Tessel 窗口运行失败");
    Ok(())
}
