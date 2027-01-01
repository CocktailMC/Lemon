use super::*;
use crate::auth::{self, Identity, Session};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Account {
    pub identity: Option<Identity>,
    pub alias: String,
    pub checking_region: bool,
    pub ticket: Option<Ticket>,
    cancel: Arc<AtomicBool>,
    pub play: bool,
    pub remembered: bool,
    pub stage: String,
}

impl Account {
    pub fn microsoft(&self) -> Option<&Session> {
        self.identity.as_ref()?.microsoft()
    }
    pub fn stop(&mut self) {
        self.checking_region = false;
        self.cancel.store(true, Ordering::Relaxed);
        self.ticket = None;
        self.play = false;
    }
}

impl App {
    pub(super) fn sign_in(&mut self, play: bool, renew: bool) {
        self.account.stop();
        let cancel = Arc::new(AtomicBool::new(false));
        self.account.cancel = cancel.clone();
        let current = if renew {
            self.account.microsoft().cloned()
        } else {
            None
        };
        self.account.play = play;
        self.account.stage = if renew {
            "正在刷新登录…"
        } else {
            "正在打开系统浏览器…"
        }
        .into();
        self.show("authorizing");
        self.account.ticket = Some(self.queue.submit("Microsoft 登录", Work::Login, move |r| {
            ensure!(!cancel.load(Ordering::Relaxed), "登录已取消");
            let session = match current {
                Some(s) => s.renew()?,
                None => auth::login(&cancel, |s| r.progress(s.into()))?,
            };
            Ok(Effect::Identity(Identity::Microsoft(session)))
        }));
    }
    pub(super) fn local_login(&mut self) -> Result<()> {
        let alias = self.account.alias.trim().to_owned();
        validate_alias(&alias).context("本地昵称需为 3–16 位字母、数字或下划线")?;
        self.account.checking_region = true;
        self.account.stage = "正在检测公网出口 IP 地区…".into();
        self.show("authorizing");
        self.account.ticket = Some(self.queue.submit(
            "本地账户 · 检测网络地区",
            Work::Login,
            move |_| {
                Ok(Effect::Identity(Identity::Local(
                    auth::local::Player::check(&alias)?,
                )))
            },
        ));
        Ok(())
    }
    pub(super) fn accept_login(&mut self, identity: Identity) -> Result<()> {
        match &identity {
            Identity::Microsoft(session) => self.update_verified_account(session)?,
            Identity::Local(player) => {
                if self.player != player.name() {
                    let mut state = self.state.clone();
                    state.player = Some(player.name().into());
                    state.save(&self.root)?;
                    self.state = state;
                    self.player = player.name().into();
                }
                self.account.remembered = false;
            }
        }
        self.account.checking_region = false;
        self.account.identity = Some(identity);
        if self.subpage == "authorizing" {
            self.show("account");
        }
        if std::mem::take(&mut self.account.play) {
            self.start(false)?
        }
        Ok(())
    }
    fn update_verified_account(&mut self, session: &Session) -> Result<()> {
        // A new process may already have an opt-in session. Never
        // leave the previous player's cache behind on account switch.
        let cached = auth::offline::login().ok();
        let replace = cached.as_ref().is_some_and(|s| s.uuid != session.uuid);
        if replace {
            auth::offline::forget()?;
            self.account.remembered = false;
        } else if self.account.remembered || cached.is_some() {
            auth::offline::remember(session)?;
            self.account.remembered = true;
        }
        if self.account.identity.is_some()
            && !self
                .account
                .microsoft()
                .is_some_and(|old| old.uuid == session.uuid)
        {
            self.queue.cancel_launches();
        }
        Ok(())
    }
    pub(super) fn account_panel(&self) -> Panel {
        let mut p = Panel::default();
        p.add(Rect(24., 22., 400., 42.), "游戏账户", Kind::Heading, "");
        if self.subpage == "authorizing" {
            let waiting = self
                .account
                .ticket
                .and_then(|id| self.queue.get(id))
                .is_some_and(|t| t.status == tasks::Status::Waiting);
            p.add(
                Rect(24., 118., 488., 86.),
                if waiting {
                    "正在等待空闲任务位置…"
                } else {
                    &self.account.stage
                },
                Kind::Label,
                "",
            );
            p.add(
                Rect(24., 224., 488., 58.),
                if self.account.checking_region {
                    "仅检测网络地区，不会向地区查询服务发送昵称或账户资料。"
                } else if waiting {
                    "进入登录流程后将打开浏览器。"
                } else {
                    "请在 Microsoft 页面完成授权，然后返回启动器。"
                },
                Kind::Note,
                "",
            );
            p.button(
                24.,
                316.,
                488.,
                if self.account.checking_region {
                    "取消检测"
                } else {
                    "取消登录"
                },
                "close",
                false,
            );
        } else if let Some(Identity::Local(player)) = &self.account.identity {
            p.text(84., &format!("{}    /    本地账户", player.name()));
            p.add(
                Rect(24., 125., 488., 32.),
                &format!("本地 UUID    {}", player.uuid()),
                Kind::Note,
                "",
            );
            p.add(Rect(24.,175.,488.,100.),"使用本机昵称游玩，不连接 Microsoft 账户。\n本地身份不能使用 Realms 或加入要求正版验证的服务器。\n启动前会确认公网出口 IP 位于中国大陆。", Kind::Label,"");
            p.button(24., 316., 204., "退出本地账户", "logout", false);
            p.button(240., 316., 272., "使用 Microsoft 登录", "sign-in", true);
        } else if let Some(s) = self.account.microsoft() {
            let mode = if s.offline {
                "离线登录"
            } else {
                "Microsoft"
            };
            p.text(84., &format!("{}    /    {mode}", s.name));
            p.add(
                Rect(24., 125., 488., 32.),
                &format!("UUID    {}", s.uuid),
                Kind::Note,
                "",
            );
            if s.offline {
                p.text(
                    178.,
                    if s.valid() {
                        "已恢复验证过的 Java 版账户"
                    } else {
                        "离线会话已过期，请联网登录"
                    },
                );
                p.add(
                    Rect(24., 222., 488., 48.),
                    "退出登录将清除这台设备上的离线会话。",
                    Kind::Note,
                    "",
                );
            } else if s.valid() {
                p.toggle(
                    172.,
                    "允许离线登录",
                    "remember-offline",
                    self.account.remembered,
                );
                p.add(
                    Rect(24., 226., 488., 52.),
                    "开启后将会话暂存到系统密钥环，有效期内可离线登录。",
                    Kind::Note,
                    "",
                );
            } else {
                p.text(184., "下次启动将刷新登录");
            }
            p.button(24., 316., 204., "退出登录", "logout", false);
            p.button(
                240.,
                316.,
                272.,
                if s.offline {
                    "联网登录"
                } else {
                    "切换账户"
                },
                "sign-in",
                true,
            );
        } else {
            p.text(90., "本地昵称");
            p.add(
                Rect(137., 84., 375., 44.),
                &self.account.alias,
                Kind::Field,
                "field",
            );
            p.add(Rect(24.,147.,488.,85.),
                "中国大陆网络可使用本地账户，无需 Microsoft 登录。\n本地账户使用独立身份，不能加入要求正版验证的服务器。",
                Kind::Label,"");
            p.add(Rect(24.,228.,488.,64.),
                "选择本地账户时会通过 Country.is 查询出口 IP 地区，失败时尝试 Cloudflare。\n断网时可恢复密钥环中仍有效的已验证会话。",
                Kind::Note,"");
            p.button(24., 316., 143., "恢复已验证会话", "offline-login", false);
            p.button(
                176.,
                316.,
                134.,
                if self.account.play {
                    "本地启动"
                } else {
                    "本地账户"
                },
                "local-login",
                false,
            );
            p.button(319., 316., 193., "Microsoft 登录", "sign-in", true);
        }
        p
    }
}
