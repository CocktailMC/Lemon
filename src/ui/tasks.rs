//! Main-thread scheduler. Only four top-level jobs may run, regardless of
//! which screen submitted them. Workers report data, never mutate the UI.
use super::*;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

pub(super) const LIMIT: usize = 4;
pub(super) type Ticket = u64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Work {
    Query,
    Scan,
    Login,
    Launch(u32, PathBuf),
    Version(u32),
    Instance(String, usize, String),
    Runtime(u64),
    Crac(u64),
    Resource(u32, PathBuf),
    Horizon,
}

impl Work {
    pub fn transient(&self) -> bool {
        matches!(self, Self::Query | Self::Scan)
    }
    pub fn profile(&self) -> Option<u32> {
        match self {
            Self::Launch(id, _) | Self::Version(id) | Self::Resource(id, _) => Some(*id),
            _ => None,
        }
    }
    fn conflicts(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Launch(_, a), Self::Launch(_, b)) => a == b,
            (Self::Resource(_, a), Self::Launch(_, b))
            | (Self::Launch(_, a), Self::Resource(_, b))
            | (Self::Resource(_, a), Self::Resource(_, b)) => a == b,
            _ => !self.transient() && self == other,
        }
    }
}

pub(super) enum Effect {
    Query(hub::Reply),
    Inventory(crate::resources::Inventory),
    Identity(crate::auth::Identity),
    Installed(String),
    Exited(String),
    Created(Box<Profile>),
    Pack(Box<install::modrinth::pack::Prepared>),
    Java,
    Crac,
    Resource(PathBuf, usize, String),
    Horizon(install::horizon::Status),
}

pub(super) enum Event {
    Progress(String),
    Started,
    Done(Result<Effect>),
}
pub(super) struct Reporter {
    id: Ticket,
    tx: mpsc::Sender<(Ticket, Event)>,
    redraw: fn(),
    wake_pending: Arc<AtomicBool>,
}
impl Reporter {
    fn send(&self, event: Event) {
        if self.tx.send((self.id, event)).is_ok() && !self.wake_pending.swap(true, Ordering::AcqRel)
        {
            (self.redraw)()
        }
    }
    pub fn progress(&self, s: String) {
        self.send(Event::Progress(s))
    }
    pub fn started(&self) {
        self.send(Event::Started)
    }
}

type Job = Box<dyn FnOnce(&Reporter) -> Result<Effect> + Send>;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Status {
    Waiting,
    Running,
    Done,
    Failed,
    Cancelled,
}
pub(super) struct Task {
    pub id: Ticket,
    pub title: String,
    pub work: Work,
    pub status: Status,
    pub detail: String,
    pub profile: Option<u32>,
    job: Option<Job>,
    started: Option<Instant>,
}
impl Task {
    pub fn active(&self) -> bool {
        matches!(self.status, Status::Waiting | Status::Running)
    }
    pub fn percent(&self) -> Option<u32> {
        if self.status == Status::Done {
            return Some(100);
        }
        let (left, right) = self.detail.rsplit_once(" / ")?;
        let done = left.split_whitespace().next_back()?.parse::<u64>().ok()?;
        let total = right.split_whitespace().next()?.parse::<u64>().ok()?;
        (total > 0).then(|| (u128::from(done.min(total)) * 100 / u128::from(total)) as u32)
    }
}
pub(super) struct Queue {
    next: Ticket,
    pub rows: VecDeque<Task>,
    tx: mpsc::Sender<(Ticket, Event)>,
    rx: mpsc::Receiver<(Ticket, Event)>,
    redraw: fn(),
    wake_pending: Arc<AtomicBool>,
    pub unread: bool,
    pub visible: bool,
    pub page: usize,
    pub filter: usize,
    pub selected: Option<Ticket>,
}

impl Queue {
    pub fn new(redraw: fn()) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            redraw,
            wake_pending: Arc::default(),
            next: 1,
            rows: VecDeque::new(),
            unread: false,
            visible: false,
            page: 0,
            filter: 0,
            selected: None,
        }
    }
    pub fn open(&mut self) {
        self.visible = true;
        self.unread = false;
        self.filter = 0;
        self.page = 0;
        self.selected = None;
    }
    pub fn cancel_launches(&mut self) {
        for task in &mut self.rows {
            if task.status == Status::Waiting && matches!(task.work, Work::Launch(..)) {
                task.job = None;
                task.status = Status::Cancelled;
                task.detail = "登录账户已变更".into();
            }
        }
    }
    pub fn active(&self) -> usize {
        self.rows.iter().filter(|t| t.active()).count()
    }
    pub fn running(&self) -> usize {
        self.rows
            .iter()
            .filter(|t| t.status == Status::Running)
            .count()
    }
    pub fn busy(&self, id: u32) -> bool {
        self.rows
            .iter()
            .any(|t| t.active() && t.work.profile() == Some(id))
    }
    pub fn get(&self, id: Ticket) -> Option<&Task> {
        self.rows.iter().find(|t| t.id == id)
    }
    pub fn submit(
        &mut self,
        title: impl Into<String>,
        work: Work,
        job: impl FnOnce(&Reporter) -> Result<Effect> + Send + 'static,
    ) -> Ticket {
        let id = self.next;
        self.next += 1;
        self.rows.push_front(Task {
            id,
            title: title.into(),
            profile: work.profile(),
            work,
            status: Status::Waiting,
            detail: "等待执行".into(),
            job: Some(Box::new(job)),
            started: None,
        });
        self.dispatch();
        id
    }
    fn dispatch(&mut self) {
        while self.running() < LIMIT {
            // A conflicting destination must not block independent jobs behind it.
            let Some(i) = self.rows.iter().rposition(|t| {
                t.status == Status::Waiting
                    && !self.rows.iter().any(|other| {
                        other.status == Status::Running && t.work.conflicts(&other.work)
                    })
            }) else {
                break;
            };
            let t = &mut self.rows[i];
            t.status = Status::Running;
            t.detail = "正在准备…".into();
            t.started = Some(Instant::now());
            let job = t.job.take().unwrap();
            let reporter = Reporter {
                id: t.id,
                tx: self.tx.clone(),
                redraw: self.redraw,
                wake_pending: self.wake_pending.clone(),
            };
            thread::spawn(move || {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&reporter)))
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("后台任务中断")));
                reporter.send(Event::Done(result));
            });
        }
    }
    pub fn receive(&self) -> Option<(Ticket, Event)> {
        self.rx.try_recv().ok()
    }
    pub fn progress(&mut self, id: Ticket, msg: String) {
        if let Some(t) = self.rows.iter_mut().find(|t| t.id == id) {
            t.detail = msg;
        }
    }
    pub fn finish(&mut self, id: Ticket, outcome: Result<(String, Option<u32>)>) {
        let Some(t) = self.rows.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if t.work.transient() {
            self.rows.retain(|t| t.id != id);
        } else {
            self.unread = !self.visible;
            match outcome {
                Ok((msg, profile)) => {
                    t.status = Status::Done;
                    t.profile = profile.or(t.profile);
                    let seconds = t.started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                    t.detail = format!("{msg}   ·   {seconds} 秒");
                }
                Err(e) => {
                    t.detail = format!("{e:#}");
                    t.status = Status::Failed;
                }
            }
        }
        let mut count = 0;
        self.rows.retain(|t| {
            if t.active() || Some(t.id) == self.selected {
                return true;
            }
            count += 1;
            count <= 80
        });
        self.dispatch()
    }
    pub fn cancel(&mut self, id: Ticket) {
        if let Some(t) = self
            .rows
            .iter_mut()
            .find(|t| t.id == id && t.status == Status::Waiting && !t.work.transient())
        {
            t.job = None;
            t.status = Status::Cancelled;
            t.detail = "已取消排队".into();
        }
    }
    pub fn discard_waiting(&mut self, id: Option<Ticket>) {
        self.rows
            .retain(|t| Some(t.id) != id || t.status != Status::Waiting || !t.work.transient());
    }
    pub fn filtered(&self) -> Vec<&Task> {
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .filter(|t| match self.filter {
                1 => t.active(),
                2 => !t.active(),
                _ => true,
            })
            .collect();
        rows.sort_by_key(|t| match t.status {
            Status::Running => (0, t.id),
            Status::Waiting => (1, t.id),
            _ => (2, u64::MAX - t.id),
        });
        rows
    }
}

impl App {
    pub(super) fn scan_versions(&mut self) -> Result<()> {
        // An installer can have published the parent JAR while a child
        // profile is still pending. Do not auto-create cards for either.
        self.versions = if self
            .queue
            .rows
            .iter()
            .any(|t| t.active() && matches!(t.work, Work::Version(_) | Work::Instance(..)))
        {
            self.state.refresh_metadata(&self.root)?
        } else {
            self.state.discover(&self.root)?
        };
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Result<()> {
        // All workers share one wake-up. Clear it before draining so a
        // send racing the end of the drain always schedules another poll.
        self.queue.wake_pending.store(false, Ordering::Release);
        while let Some((id, event)) = self.queue.receive() {
            let Some(task) = self.queue.get(id) else {
                continue;
            };
            let work = task.work.clone();
            match event {
                Event::Progress(s) => {
                    self.artwork_dirty |=
                        self.warm.as_ref().is_some_and(|(ticket, _)| *ticket == id);
                    if self.account.ticket == Some(id) {
                        self.account.stage.clone_from(&s);
                        self.artwork_dirty |= !self.queue.visible && self.subpage == "authorizing";
                    }
                    self.queue.progress(id, s);
                    self.artwork_dirty |= self.queue.visible
                        && self.queue.selected.is_none_or(|ticket| ticket == id)
                        && self.queue.filter != 2;
                }
                Event::Started => {
                    self.queue.progress(id, "游戏运行中".into());
                    self.artwork_dirty = true;
                    if let Some(p) = self
                        .state
                        .profiles
                        .iter_mut()
                        .find(|p| Some(p.id) == work.profile())
                    {
                        p.last_played = screens::now();
                        self.state.save(&self.root)?;
                    }
                }
                Event::Done(result) => {
                    self.artwork_dirty = true;
                    let stale = match work {
                        Work::Query => self.online != Some(id),
                        Work::Scan => self.scanner != Some(id),
                        Work::Login => self.account.ticket != Some(id),
                        _ => false,
                    };
                    if stale && work == Work::Login {
                        if let Some(t) = self.queue.rows.iter_mut().find(|t| t.id == id) {
                            t.status = Status::Cancelled;
                            t.detail = "登录已取消".into();
                        }
                        self.queue.dispatch();
                        continue;
                    }
                    let result = if stale {
                        Ok(("已取消".to_string(), None))
                    } else {
                        match work {
                            Work::Query => {
                                self.online = None;
                                self.view.hub.loading = false;
                            }
                            Work::Scan => {
                                self.scanner = None;
                                self.view.resources.loading = false;
                            }
                            Work::Login => self.account.ticket = None,
                            _ => (),
                        }
                        result.and_then(|effect| self.apply_effect(&work, effect))
                    };
                    if let Err(e) = &result {
                        match work {
                            Work::Query if self.subpage != "resolve" => {
                                self.view.hub.error = format!(
                                    "{} · 请重试",
                                    e.to_string().chars().take(52).collect::<String>()
                                )
                            }
                            Work::Login if self.subpage != "authorizing" => self.account.stop(),
                            Work::Login if self.account.checking_region => {
                                self.account.checking_region = false;
                                self.account.identity = None;
                                let alias = self.account.alias.clone();
                                self.show("account");
                                self.account.alias = alias;
                                self.error = e.to_string();
                            }
                            Work::Scan | Work::Query | Work::Login => {
                                self.message = format!("{e:#}");
                                if work == Work::Login {
                                    self.account.stop();
                                }
                                if work != Work::Scan || self.subpage.is_empty() {
                                    self.show("alerts");
                                }
                            }
                            _ => (),
                        }
                    }
                    self.queue.finish(id, result);
                }
            }
        }
        Ok(())
    }
    fn apply_effect(&mut self, work: &Work, effect: Effect) -> Result<(String, Option<u32>)> {
        let mut link = None;
        let label = match effect {
            Effect::Query(reply) => {
                self.accept_query(reply);
                String::new()
            }
            Effect::Inventory(inventory) => {
                let b = &mut self.view.resources;
                b.inventory = inventory;
                b.analyze();
                if let Some(file) = b.focus_file.take()
                    && let Some(i) = b.items().iter().position(|m| m.file == file)
                {
                    b.pick = i;
                    b.page = i / 6;
                }
                String::new()
            }
            Effect::Identity(s) => {
                let local = matches!(s, crate::auth::Identity::Local(_));
                self.accept_login(s)?;
                if local {
                    "已使用本地账户".into()
                } else {
                    "已登录".into()
                }
            }
            Effect::Exited(detail) if detail.is_empty() => "游戏已关闭".into(),
            Effect::Exited(detail) => format!("游戏已关闭 · {detail}"),
            Effect::Installed(version) => {
                let mut next = self.state.clone();
                let p = next
                    .profiles
                    .iter_mut()
                    .find(|p| Some(p.id) == work.profile())
                    .context("该实例已移除")?;
                if p.version != version {
                    p.jdk = None;
                    p.version_dir = false;
                }
                p.version = version.clone();
                self.versions = next.refresh_metadata(&self.root)?;
                next.save(&self.root)?;
                self.state = next;
                format!("{version} 安装完成")
            }
            Effect::Pack(pack) => {
                self.versions = pack.publish(&self.root, &mut self.state)?;
                let p = self.state.profiles.last().context("未能创建实例")?;
                link = Some(p.id);
                format!("{} 已加入实例库", p.name)
            }
            Effect::Created(p) => {
                let mut next = self.state.clone();
                let selected = next.current;
                let keep = !next.profiles.is_empty();
                next.insert(*p, true)?;
                let p = &next.profiles[next.current];
                link = Some(p.id);
                let label = format!("{} 已加入实例库", p.name);
                fs::create_dir_all(next.directory(&self.root, next.current))?;
                if keep {
                    next.current = selected;
                }
                self.versions = next.refresh_metadata(&self.root)?;
                next.save(&self.root)?;
                self.state = next;
                label
            }
            Effect::Crac => "已安装 Zulu CRaC JDK，可在实验功能中启用".into(),
            Effect::Java => "已安装，可在 Java / JDK 中选择".into(),
            Effect::Horizon(info) => {
                let tag = info.game.clone().unwrap_or_default();
                if self.view.hub.tab == Tab::Horizon {
                    self.queue.discard_waiting(self.online.take());
                    self.view.hub.loading = false;
                    self.view.hub.horizon = info;
                }
                format!("客户端已安装   {tag}")
            }
            Effect::Resource(path, category, file) => {
                if self.view.route == Page::Resources
                    && !self.state.profiles.is_empty()
                    && self.game_dir() == path
                {
                    let b = &mut self.view.resources;
                    // Keep the current directory usable by an open file confirmation.
                    if matches!(self.subpage.as_str(), "discard" | "fileDetails") {
                        self.refresh_pending = true;
                    } else {
                        b.root = None;
                    }
                    if b.category == category {
                        b.focus_file = Some(file.clone());
                    }
                }
                file
            }
        };
        Ok((label, link))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    const TIMEOUT: Duration = Duration::from_secs(5);

    fn finish_one(queue: &mut Queue) -> Ticket {
        let (id, Event::Done(result)) = queue.rx.recv_timeout(TIMEOUT).unwrap() else {
            panic!("expected completion");
        };
        queue.finish(id, result.map(|_| ("完成".into(), None)));
        id
    }

    #[test]
    fn mixed_jobs_share_four_slots_and_refill_in_order() {
        let mut q = Queue::new(|| {});
        let (started, running) = mpsc::channel();
        let mut gates = vec![];
        let mut ids = vec![];
        for (i, work) in [
            Work::Instance("1.20.1".into(), 1, "0.17".into()),
            Work::Runtime(21),
            Work::Resource(3, "mods".into()),
            Work::Version(8),
            Work::Horizon,
            Work::Launch(42, "saves".into()),
        ]
        .into_iter()
        .enumerate()
        {
            let (release, wait) = mpsc::channel();
            gates.push(release);
            let ready = started.clone();
            ids.push(q.submit("task", work, move |_| {
                ready.send(i)?;
                wait.recv_timeout(TIMEOUT)?;
                Ok(Effect::Java)
            }));
        }
        let mut first: Vec<_> = (0..4)
            .map(|_| running.recv_timeout(TIMEOUT).unwrap())
            .collect();
        first.sort_unstable();
        assert_eq!(first, [0, 1, 2, 3]);
        assert_eq!((q.running(), q.active()), (4, 6));
        assert_eq!(q.get(ids[4]).unwrap().status, Status::Waiting);
        q.cancel(ids[2]);
        assert_eq!(q.get(ids[2]).unwrap().status, Status::Running);
        gates[1].send(()).unwrap();
        assert_eq!(finish_one(&mut q), ids[1]);
        assert_eq!(running.recv_timeout(TIMEOUT).unwrap(), 4);
        assert_eq!(q.running(), 4);
        q.cancel(ids[5]);
        assert!(!q.busy(42));
        assert_eq!(q.get(ids[5]).unwrap().status, Status::Cancelled);
        for i in [0, 2, 3, 4] {
            gates[i].send(()).unwrap();
            assert_eq!(finish_one(&mut q), ids[i]);
        }
        assert_eq!(q.active(), 0);
        assert!(running.try_recv().is_err());
    }

    #[test]
    fn pending_updates_share_one_wake_and_keep_all_results() {
        use std::sync::atomic::AtomicUsize;
        static WAKES: AtomicUsize = AtomicUsize::new(0);
        let q = Queue::new(|| {
            WAKES.fetch_add(1, Ordering::Relaxed);
        });
        let report = Reporter {
            id: 1,
            tx: q.tx.clone(),
            redraw: q.redraw,
            wake_pending: q.wake_pending.clone(),
        };
        for i in 0..25 {
            report.progress(i.to_string());
        }
        assert_eq!(WAKES.load(Ordering::Relaxed), 1);
        q.wake_pending.store(false, Ordering::Release);
        for i in 0..25 {
            let Some((1, Event::Progress(s))) = q.receive() else {
                panic!("missing update")
            };
            assert_eq!(s, i.to_string());
        }
        report.started();
        assert_eq!(WAKES.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn same_destination_waits_without_blocking_unrelated_jobs() {
        let mut q = Queue::new(|| {});
        let (release, wait) = mpsc::channel();
        let first = q.submit("a", Work::Resource(1, "shared".into()), move |_| {
            wait.recv_timeout(TIMEOUT)?;
            anyhow::bail!("write error")
        });
        let second = q.submit("b", Work::Resource(2, "shared".into()), |_| {
            Ok(Effect::Java)
        });
        let other = q.submit("c", Work::Resource(3, "isolated".into()), |_| {
            Ok(Effect::Java)
        });
        q.progress(first, "下载资源  3 / 4 MiB".into());
        assert_eq!(q.get(first).unwrap().percent(), Some(75));
        assert_eq!(finish_one(&mut q), other);
        assert_eq!(q.get(second).unwrap().status, Status::Waiting);
        release.send(()).unwrap();
        assert_eq!(finish_one(&mut q), first);
        assert_eq!(q.get(first).unwrap().status, Status::Failed);
        assert_eq!(finish_one(&mut q), second);
        assert_eq!(q.get(second).unwrap().profile, Some(2));
        assert_eq!(q.get(second).unwrap().percent(), Some(100));
        assert!(q.unread);
    }
}
