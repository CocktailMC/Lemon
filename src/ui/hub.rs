use super::*;
use crate::{
    install::{catalog, horizon, jdk, modrinth},
    screens::{Hub, Tab},
};

pub(super) enum Reply {
    Games(Vec<catalog::Game>),
    Horizon(horizon::Status),
    Opened,
    Builds(Vec<String>),
    Projects(Vec<modrinth::Project>, usize),
    Plan(Vec<modrinth::Download>),
}
impl App {
    fn request(&mut self, job: impl FnOnce() -> Result<Reply> + Send + 'static) {
        self.queue.discard_waiting(self.online.take());
        let h = &mut self.view.hub;
        let name = match h.tab {
            Tab::Game if h.loader != 0 => "查询加载器版本",
            Tab::Game => "读取 Minecraft 版本",
            Tab::Horizon => "读取 Horizon 状态",
            _ => "查询 Modrinth",
        };
        h.loading = true;
        h.error.clear();
        self.artwork_dirty = true;
        self.online = Some(
            self.queue
                .submit(name, Work::Query, move |_| Ok(Effect::Query(job()?))),
        );
    }
    pub(super) fn accept_query(&mut self, reply: Reply) {
        let h = &mut self.view.hub;
        match reply {
            Reply::Horizon(info) => h.horizon = info,
            Reply::Opened => (),
            Reply::Games(list) => h.games = list,
            Reply::Builds(list) => h.builds = list,
            Reply::Projects(list, n) => {
                h.projects = list;
                h.total = n;
            }
            Reply::Plan(plan) if self.subpage == "resolve" => {
                self.plan = plan;
                self.show("install-mod");
            }
            Reply::Plan(_) => (),
        }
    }
    fn mod_filter(&self) -> Result<modrinth::Filter> {
        let profile = self
            .state
            .profiles
            .get(self.state.current)
            .context("先创建实例")?;
        Ok(modrinth::Filter {
            game: profile.base_version(&self.root),
            loader: profile.loader().to_lowercase(),
            category: self.view.hub.category,
        })
    }
    pub(super) fn load_projects(&mut self) -> Result<()> {
        let h = &mut self.view.hub;
        h.projects.clear();
        h.total = 0;
        h.pick = 0;
        h.error.clear();
        self.queue.discard_waiting(self.online.take());
        h.loading = false;
        let (query, page) = (h.query.trim().to_string(), h.page);
        if self.state.profiles.is_empty() {
            return Ok(());
        }
        let f = self.mod_filter()?;
        if f.category == 0 && f.loader == "原版" {
            return Ok(());
        }
        self.request(move || {
            let (list, n) = f.search(&query, page)?;
            Ok(Reply::Projects(list, n))
        });
        Ok(())
    }
    fn engines(&mut self) -> Result<()> {
        let h = &mut self.view.hub;
        h.builds.clear();
        h.build = 0;
        if !h.games.is_empty() {
            self.queue.discard_waiting(self.online.take());
            h.loading = false;
            h.error.clear();
        }
        if h.loader > 0
            && let Some(g) = h.game()
        {
            let (i, id) = (h.loader, g.id.clone());
            let source = self.state.download_source;
            self.request(move || Ok(Reply::Builds(catalog::builds(i, &id, source)?)));
        }
        Ok(())
    }
    pub(super) fn hub_action(&mut self, key: &str, arg: &str) -> Result<()> {
        self.artwork_dirty = true;
        let index = || -> Result<usize> { Ok(arg.parse()?) };
        let root = self.root.clone();
        let source = self.state.download_source;
        let h = &mut self.view.hub;
        match key {
            "hub" => {
                let tab = match arg {
                    "game" => Tab::Game,
                    "horizon" => Tab::Horizon,
                    "mods" => Tab::Mods,
                    "java" => Tab::Java,
                    _ => Tab::Local,
                };
                *h = Hub {
                    tab,
                    games: std::mem::take(&mut h.games),
                    ..Hub::default()
                };
                self.view.route = Page::Resources;
                self.queue.discard_waiting(self.online.take());
                self.view.resources.root = None;
                match tab {
                    Tab::Game if h.games.is_empty() => {
                        self.request(move || Ok(Reply::Games(catalog::games(source)?)))
                    }
                    Tab::Horizon => {
                        self.request(|| Ok(Reply::Horizon(horizon::status(&horizon::location()?)?)))
                    }
                    Tab::Mods => self.load_projects()?,
                    Tab::Java => {
                        let rec = self
                            .state
                            .profiles
                            .get(self.state.current)
                            .and_then(|p| p.java(&root))
                            .unwrap_or(21);
                        h.pick = jdk::MAJORS.iter().position(|m| *m == rec).unwrap_or(1);
                    }
                    _ => (),
                }
            }
            "get-horizon" => {
                if !self
                    .queue
                    .rows
                    .iter()
                    .any(|t| t.active() && t.work == Work::Horizon)
                {
                    self.queue.submit("安装 Horizon", Work::Horizon, |r| {
                        Ok(Effect::Horizon(horizon::install(
                            &horizon::location()?,
                            |s| r.progress(s),
                        )?))
                    });
                } else {
                    self.queue.open();
                }
            }
            "open-horizon" => {
                self.request(|| {
                    horizon::open(&horizon::location()?)?;
                    Ok(Reply::Opened)
                });
            }
            "hub-search" | "hub-clear" => {
                h.searching = true;
                self.select_all = true;
                if key == "hub-clear" {
                    h.query.clear();
                    h.page = 0;
                    h.pick = 0;
                    if h.tab == Tab::Game {
                        self.engines()?
                    } else {
                        self.load_projects()?
                    }
                }
            }
            "hub-find" => {
                h.page = 0;
                h.pick = 0;
                h.searching = false;
                if h.tab == Tab::Game {
                    h.games.clear();
                    h.loader = 0;
                    self.request(move || Ok(Reply::Games(catalog::games(source)?)));
                } else {
                    self.load_projects()?
                }
            }
            "hub-next" | "hub-prev" => {
                let page = if key == "hub-next" {
                    (h.page + 1).min(h.pages() - 1)
                } else {
                    h.page.saturating_sub(1)
                };
                if page != h.page {
                    h.pick = 0;
                    h.page = page;
                    if h.tab == Tab::Mods {
                        self.load_projects()?
                    } else {
                        self.engines()?
                    }
                }
            }
            "channel" => {
                let leaving_horizon = h.tab == Tab::Horizon;
                h.tab = Tab::Game;
                h.snapshot = arg == "1";
                h.page = 0;
                h.pick = 0;
                if leaving_horizon && h.games.is_empty() {
                    self.request(move || Ok(Reply::Games(catalog::games(source)?)));
                } else {
                    self.engines()?
                }
            }
            "hub-pick" => {
                h.pick = index()?;
                if h.tab == Tab::Game {
                    self.engines()?
                }
            }
            "engine" => {
                let i = index()?;
                ensure!(i < catalog::LOADERS.len(), "未知加载器");
                h.loader = i;
                self.engines()?
            }
            "builds" => {
                if h.builds.is_empty() {
                    self.engines()?
                } else {
                    self.show("builds")
                }
            }
            "build" => {
                h.build = index()?;
                self.show("")
            }
            "create-game" => {
                let g = h.game().context("请选择游戏版本")?;
                let mut p = Profile::new(&g.id);
                let prefix = if h.loader == 0 {
                    "MC"
                } else {
                    catalog::LOADERS[h.loader]
                };
                p.name = format!("{prefix} {}", g.id).chars().take(24).collect();
                p.isolated = self.state.isolate_new;
                let mut tmp = self.state.clone();
                tmp.insert(p, true)?;
                self.draft = tmp.profiles.pop().unwrap();
                self.show("install-game");
                self.select_all = true;
            }
            "confirm-game" => {
                let mut p = self.draft.clone();
                p.name = p.name.trim().into();
                self.state.clone().insert(p.clone(), false)?;
                let loader = h.loader;
                let build = if loader == 0 {
                    String::new()
                } else {
                    h.builds.get(h.build).context("请选择加载器版本")?.clone()
                };
                let java = self.java.clone();
                self.show("");
                self.queue.submit(
                    format!("安装实例 · {} · {}", p.name, source.label()),
                    Work::Instance(p.version.clone(), loader, build.clone()),
                    move |r| {
                        p.version = catalog::create(
                            &root,
                            &p.version,
                            loader,
                            &build,
                            java.as_deref(),
                            source,
                            |s| r.progress(s),
                        )?;
                        Ok(Effect::Created(Box::new(p)))
                    },
                );
            }
            "remote-kind" => {
                h.category = index()?;
                h.page = 0;
                self.load_projects()?
            }
            "repair-mod" => {
                h.category = 0;
                let f = self.mod_filter()?;
                let dir = self.game_dir();
                self.message = "正在用已启用模组的 SHA-1 查询 Modrinth 必需依赖…".into();
                self.show("resolve");
                self.request(move || Ok(Reply::Plan(f.repair(&dir)?)));
            }
            "resolve-mod" => {
                let id = h.projects.get(h.pick).context("请先搜索")?.id.clone();
                let f = self.mod_filter()?;
                self.message = "正在检查版本和必要依赖…".into();
                self.show("resolve");
                self.request(move || Ok(Reply::Plan(f.resolve(&id)?)));
            }
            "choose-world" => {
                self.view.hub.worlds = modrinth::worlds(&self.game_dir())?;
                self.show("worlds");
            }
            "confirm-mod" => {
                let category = h.category;
                let world = if category == modrinth::DATA {
                    Some(h.worlds.get(index()?).context("请选择存档")?.clone())
                } else {
                    None
                };
                let dir = self.game_dir();
                let plan = std::mem::take(&mut self.plan);
                self.show("");
                if category == modrinth::PACK {
                    let game = self.mod_filter()?.game;
                    let item = plan.into_iter().next().context("请选择整合包")?;
                    let java = self.java.clone();
                    self.queue.submit(
                        format!("安装整合包 · {}", item.file),
                        Work::Instance(game.clone(), category, item.file.clone()),
                        move |r| {
                            Ok(Effect::Pack(Box::new(modrinth::pack::prepare(
                                &root,
                                &item,
                                &game,
                                java.as_deref(),
                                source,
                                |s| r.progress(s),
                            )?)))
                        },
                    );
                    return Ok(());
                }
                let name = self.state.profiles[self.state.current].name.clone();
                self.queue.submit(
                    format!("安装资源 · {name}"),
                    Work::Resource(self.state.profiles[self.state.current].id, dir.clone()),
                    move |r| {
                        let target = if let Some(world) = world {
                            ensure!(modrinth::worlds(&dir)?.contains(&world), "存档已变更");
                            dir.join("saves").join(world)
                        } else {
                            dir.clone()
                        };
                        let file = modrinth::download(&target, category, &plan, |s| r.progress(s))?;
                        Ok(Effect::Resource(dir, category, file))
                    },
                );
            }
            "get-java" => {
                let m = jdk::MAJORS[h.pick];
                if !self
                    .queue
                    .rows
                    .iter()
                    .any(|t| t.active() && t.work == Work::Runtime(m))
                {
                    self.queue.submit(
                        format!("安装 Temurin JDK {m}"),
                        Work::Runtime(m),
                        move |r| {
                            jdk::download(&root, m, |s| r.progress(s))?;
                            Ok(Effect::Java)
                        },
                    );
                } else {
                    self.queue.open();
                }
            }
            "java-auto" | "java-select" => {
                let m = jdk::MAJORS[h.pick];
                let p = &mut self.state.profiles[self.state.current];
                if key == "java-select" {
                    ensure!(jdk::installed(&root, m), "请先安装 JDK");
                }
                p.jdk = (key == "java-select").then_some(m);
            }
            _ => return self.studio_action(key, arg),
        }
        Ok(())
    }

    pub(super) fn hub_panel(&mut self) -> Option<Panel> {
        let h = &self.view.hub;
        let title = match self.subpage.as_str() {
            "builds" => "加载器版本",
            "install-game" => "安装实例",
            "worlds" => "选择存档并安装数据包",
            "install-mod" => "安装资源",
            "resolve" => "检查资源",
            _ => return None,
        };
        let mut p = Panel::default();
        p.add(Rect(24., 22., 400., 42.), title, Kind::Heading, "");
        match self.subpage.as_str() {
            "builds" => {
                self.page = self.page.min(h.builds.len().saturating_sub(1) / 8);
                for (i, ver) in h.builds.iter().enumerate().skip(self.page * 8).take(8) {
                    p.button(
                        24. + (i % 2) as f32 * 252.,
                        92. + ((i % 8) / 2) as f32 * 54.,
                        236.,
                        ver,
                        &format!("build:{i}"),
                        i == h.build,
                    )
                }
                p.page();
                p.button(178., 316., 334., "返回", "close", false);
            }
            "install-game" => {
                p.text(
                    92.,
                    &format!(
                        "Minecraft {}    /    {}  {}",
                        self.draft.version,
                        catalog::LOADERS[h.loader],
                        h.builds.get(h.build).map_or("", String::as_str)
                    ),
                );
                p.text(155., "实例名称");
                p.add(
                    Rect(136., 143., 376., 44.),
                    &self.draft.name,
                    Kind::Field,
                    "field",
                );
                p.toggle(204., "独立存放存档和模组", "isolate", self.draft.isolated);
                p.add(
                    Rect(24., 257., 488., 36.),
                    &format!(
                        "下载源 · {}     /     安装后可在启动台调整内存。",
                        self.state.download_source.label()
                    ),
                    Kind::Note,
                    "",
                );
                p.button(24., 316., 154., "取消", "close", false);
                p.button(190., 316., 322., "确认安装", "confirm-game", true);
            }
            "worlds" => {
                self.page = self.page.min(h.worlds.len().saturating_sub(1) / 4);
                for (i, name) in h.worlds.iter().enumerate().skip(self.page * 4).take(4) {
                    p.button(
                        24.,
                        90. + (i % 4) as f32 * 52.,
                        488.,
                        name,
                        &format!("confirm-mod:{i}"),
                        false,
                    );
                }
                if h.worlds.len() > 4 {
                    p.page()
                }
                p.button(178., 316., 334., "取消", "close", false);
            }
            "install-mod" => {
                self.page = self.page.min(self.plan.len().saturating_sub(1) / 4);
                let note = if h.category == modrinth::PACK {
                    "将创建独立实例，并安装清单指定的游戏、加载器和客户端文件。".into()
                } else {
                    format!(
                        "{}    /    {} 个文件（含必要依赖）",
                        self.state.profiles[self.state.current].name,
                        self.plan.len()
                    )
                };
                p.text(88., &note);
                for (i, item) in self.plan.iter().skip(self.page * 4).take(4).enumerate() {
                    p.text(129. + i as f32 * 36., &item.file);
                }
                p.add(
                    Rect(24., 273., 488., 36.),
                    &format!(
                        "Modrinth   /   {}    ·    仅安装可信资源",
                        self.plan.first()?.version
                    ),
                    Kind::Note,
                    "",
                );
                if self.plan.len() > 4 {
                    p.page()
                } else {
                    p.button(24., 316., 142., "取消", "close", false)
                }
                if h.category == modrinth::DATA {
                    p.button(178., 316., 334., "选择目标存档", "choose-world", true)
                } else {
                    p.button(178., 316., 334., "确认下载并安装", "confirm-mod", true)
                }
            }
            _ => {
                p.add(Rect(24., 134., 488., 102.), &self.message, Kind::Label, "");
                p.button(24., 316., 488., "取消", "close", false);
            }
        }
        Some(p)
    }
}
