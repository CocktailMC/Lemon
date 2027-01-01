use super::*;
use std::path::Path;

#[derive(Default)]
pub(super) struct Setup {
    pub anchor: PathBuf,
    pub path: String,
    pub name: String,
    pub isolate: bool,
    pub candidate: Option<(PathBuf, Settings)>,
}
impl Setup {
    fn directory(&self) -> Result<PathBuf> {
        let input = Path::new(self.path.trim());
        ensure!(
            input.is_absolute() && input.parent().is_some(),
            "请填写完整的文件夹路径"
        );
        ensure!(!self.path.contains(':'), "路径不能包含冒号");
        ensure!(!input.exists() || input.is_dir(), "所选路径不是文件夹");
        Ok(input.into())
    }
    fn remember(&self, root: &Path) -> Result<()> {
        let file = self.anchor.join(".lemon-location.json");
        if root == self.anchor && !file.exists() {
            return Ok(());
        }
        fs::create_dir_all(&self.anchor)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.anchor)?;
        serde_json::to_writer(&mut tmp, root)?;
        tmp.persist(file)?;
        Ok(())
    }
}

impl App {
    pub(super) fn setup_action(&mut self, key: &str) -> Result<()> {
        match key {
            "setup" => {
                ensure!(
                    !self
                        .queue
                        .rows
                        .iter()
                        .any(|t| t.active() && !t.work.transient()),
                    "请等当前任务结束后再切换游戏目录"
                );
                self.setup.path = self.root.to_string_lossy().into_owned();
                self.setup.name = self.player.clone();
                self.setup.isolate = self.state.isolate_new;
                self.show("location");
                self.select_all = true;
            }
            "location" => self.show("location"),
            "default-location" => {
                self.setup.path = self.setup.anchor.to_string_lossy().into_owned();
                self.select_all = true;
            }
            "identity" => {
                let path = self.setup.directory()?;
                let state = if path == self.root {
                    self.state.clone()
                } else {
                    Settings::load(&path)?
                };
                self.setup.isolate = state.isolate_new;
                if let Some(player) = &state.player
                    && path != self.root
                {
                    self.setup.name = player.clone();
                }
                self.setup.candidate = Some((path, state));
                self.show("identity");
                self.select_all = true;
            }
            "setup-isolate" => self.setup.isolate = !self.setup.isolate,
            "finish" => {
                let name = self.setup.name.trim();
                validate_alias(name).context("本机昵称需为 3–16 位字母、数字或下划线")?;
                let (root, mut state) =
                    self.setup.candidate.clone().context("请重新选择游戏目录")?;
                state.setup_done = true;
                state.player = Some(name.into());
                state.isolate_new = self.setup.isolate;
                let versions = state.discover(&root)?;
                state.save(&root).context("游戏目录不可写")?;
                self.setup.remember(&root)?;
                if self.player != name && matches!(self.account.identity, Some(Identity::Local(_)))
                {
                    self.account.identity = None;
                }
                self.player = name.into();
                // Profile identifiers are local to a game directory.
                if root != self.root {
                    self.queue.rows.retain(tasks::Task::active);
                    self.queue.unread = false;
                }
                self.root = root;
                self.versions = versions;
                self.state = state;
                self.setup.candidate = None;
                self.scanner = None;
                self.reveal();
                self.artwork_dirty = true;
            }
            _ => (),
        }
        Ok(())
    }
    pub(super) fn setup_panel(&self) -> Option<Panel> {
        let first = self.subpage == "location";
        if !first && self.subpage != "identity" {
            return None;
        }
        let mut p = Panel::default();
        p.add(
            Rect(24., 20., 432., 44.),
            if first {
                "欢迎使用 Lemon"
            } else {
                "玩家与实例"
            },
            Kind::Heading,
            "",
        );
        if first {
            p.text(92., "01   /   02      选择游戏和实例目录");
            let path = &self.setup.path;
            let suffix: String = path
                .chars()
                .skip(path.chars().count().saturating_sub(36))
                .collect();
            p.add(Rect(24., 140., 354., 44.), &suffix, Kind::Field, "field");
            p.add(
                Rect(390., 140., 122., 44.),
                "选择文件夹",
                Kind::Directory,
                "",
            );
            p.add(Rect(24.,205.,488.,86.),"可以选择已有的 .minecraft 目录，或使用新的空文件夹。\n会扫描 versions，保留已有存档。新实例可独立存放。",Kind::Note,"");
            p.button(24., 316., 176., "使用默认目录", "default-location", false);
            p.button(212., 316., 300., "下一步", "identity", true);
        } else {
            let count = self
                .setup
                .candidate
                .as_ref()
                .map_or(0, |(_, s)| s.profiles.len());
            p.text(
                90.,
                &format!("02   /   02      本机昵称          已发现 {count} 个实例"),
            );
            p.add(
                Rect(24., 132., 488., 44.),
                &self.setup.name,
                Kind::Field,
                "field",
            );
            p.toggle(
                194.,
                "为新实例分开存放存档和模组",
                "setup-isolate",
                self.setup.isolate,
            );
            p.add(
                Rect(24., 252., 488., 36.),
                "本地账户使用此昵称，Microsoft 登录使用正版玩家名。",
                Kind::Note,
                "",
            );
            p.button(24., 316., 142., "上一步", "location", false);
            p.button(178., 316., 334., "进入实例库", "finish", true);
        }
        Some(p)
    }
}
