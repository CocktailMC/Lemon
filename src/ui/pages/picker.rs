//! A file choice is a temporary page. Keep the parent form and its draft intact.
use super::*;
use std::path::Path;

const ROWS: usize = 8;

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    Directory,
    Config,
    Resource,
}

impl Filter {
    fn accepts(self, path: &Path) -> bool {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        match self {
            Self::Directory => false,
            Self::Config => ext.eq_ignore_ascii_case("json"),
            Self::Resource => ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("jar"),
        }
    }
}

pub(in crate::ui) struct Picker {
    filter: Filter,
    dir: PathBuf,
    entries: Vec<(PathBuf, bool)>,
    page: usize,
    hidden: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/".into())
}

impl Picker {
    fn open(&mut self, dir: PathBuf) -> Result<()> {
        let mut entries = Vec::new();
        for item in fs::read_dir(&dir).context("无法打开文件夹")? {
            let Ok(item) = item else { continue };
            if !self.hidden && item.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let path = item.path();
            let is_dir = path.is_dir();
            if is_dir || (self.filter.accepts(&path) && path.is_file()) {
                entries.push((path, is_dir));
            }
        }
        entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        self.entries = entries;
        self.dir = dir;
        self.page = 0;
        Ok(())
    }
}

impl App {
    pub(super) fn browse(&mut self, action: &str) -> Result<bool> {
        if self.picker.is_none() {
            let (filter, input) = match action {
                "browse-directory" => (Filter::Directory, &self.setup.path),
                "browse-config" => (Filter::Config, &self.import_path),
                "browse-archive" => (Filter::Resource, &self.import_path),
                _ => return Ok(false),
            };
            let mut picker = Picker {
                filter,
                dir: PathBuf::new(),
                entries: vec![],
                page: 0,
                hidden: false,
            };
            let start = Path::new(input.trim())
                .ancestors()
                .find(|p| p.is_absolute() && p.is_dir())
                .map(PathBuf::from)
                .unwrap_or_else(home);
            picker.open(start)?;
            self.picker = Some(picker);
            return Ok(true);
        }
        let picker = self.picker.as_mut().unwrap();
        let (key, arg) = action.split_once(':').unwrap_or((action, ""));
        match key {
            "escape" | "close" => self.picker = None,
            "picker-up" | "backspace" => {
                if let Some(dir) = picker.dir.parent() {
                    picker.open(dir.to_owned())?;
                }
            }
            "picker-home" => picker.open(home())?,
            "picker-root" => picker.open(self.root.clone())?,
            "picker-hidden" => {
                picker.hidden = !picker.hidden;
                picker.open(picker.dir.clone())?;
            }
            "refresh" => picker.open(picker.dir.clone())?,
            "wheel+" | "forward" => {
                picker.page = (picker.page + 1).min(picker.entries.len().saturating_sub(1) / ROWS)
            }
            "wheel-" | "back" => picker.page = picker.page.saturating_sub(1),
            "picker-use" => {
                self.setup.path = picker.dir.to_str().context("路径无法显示")?.into();
                self.picker = None;
                self.select_all = true;
            }
            "picker-item" => {
                let (path, folder) = picker
                    .entries
                    .get(arg.parse::<usize>()?)
                    .context("请刷新目录")?;
                if *folder {
                    picker.open(path.clone())?;
                } else {
                    let path = path.to_str().context("路径无法显示")?.to_owned();
                    self.picker = None;
                    self.act(&format!("drop:{path}"))?;
                }
            }
            "drop" => {
                self.picker = None;
                self.act(action)?;
            }
            _ => (),
        }
        Ok(true)
    }
}

impl Screen {
    pub(super) fn picker_page(&mut self, p: &Picker) {
        self.back_link("返回");
        self.heading(
            if p.filter == Filter::Directory {
                "选择文件夹"
            } else {
                "选择文件"
            },
            "Browse",
        );
        self.page_button([56, 442, 300, 57], "个人目录", "picker-home", false);
        self.page_button([56, 514, 300, 57], "游戏目录", "picker-root", false);
        self.page_button(
            [56, 586, 300, 57],
            "显示隐藏项目",
            "picker-hidden",
            p.hidden,
        );
        if p.filter == Filter::Directory {
            self.page_button([56, 743, 300, 59], "使用当前目录", "picker-use", true);
        }
        if p.dir.parent().is_some() {
            self.page_button([426, 126, 176, 55], "上一级", "picker-up", false);
        }
        self.end(
            1384,
            162,
            match p.filter {
                Filter::Directory => "文件夹",
                Filter::Config => "JSON",
                Filter::Resource => "JAR  /  ZIP",
            },
            "M17",
            G,
        );
        self.text(426, 242, &tail(&p.dir.to_string_lossy(), 84), "M18", K);
        self.line(426, 270, 1384, 270, K, 1.4);
        if p.entries.is_empty() {
            self.label(900, 536, "当前目录没有可选项", "C20", G, "middle");
        }
        for (idx, (file, dir)) in p.entries.iter().enumerate().skip(p.page * ROWS).take(ROWS) {
            let y = 271 + (idx % ROWS) as i32 * 67;
            self.icon(
                if *dir { "folder" } else { "sheet" },
                442,
                y + 33,
                24,
                K,
                "none",
            );
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            self.text(474, y + 40, &shorten(&name, 74), "C19", K);
            self.icon(
                if *dir { "right" } else { "checkring" },
                1356,
                y + 33,
                22,
                G,
                "none",
            );
            self.line(426, y + 66, 1384, y + 66, L, 1.);
            self.hit(426, y, 958, 66, &format!("picker-item:{idx}"));
        }
        self.line(56, 832, 1384, 832, K, 1.);
        self.text(56, 869, "按 Esc 返回    /    Ctrl + R 重新扫描", "C15", G);
        self.pager(p.page, p.entries.len().div_ceil(ROWS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_filters_by_parent_form_and_hides_dotfiles() {
        let path = tempfile::tempdir().unwrap();
        fs::create_dir(path.path().join("worlds")).unwrap();
        for name in ["a.json", "b.JAR", "pack.zip", ".hidden.json", "other.txt"] {
            fs::write(path.path().join(name), []).unwrap();
        }
        let mut p = Picker {
            filter: Filter::Config,
            dir: PathBuf::new(),
            entries: vec![],
            page: 3,
            hidden: false,
        };
        p.open(path.path().into()).unwrap();
        assert_eq!(p.page, 0);
        assert_eq!(p.entries.len(), 2);
        assert!(p.entries[0].1);
        assert!(p.entries[1].0.ends_with("a.json"));
        p.hidden = true;
        p.open(path.path().into()).unwrap();
        assert_eq!(p.entries.len(), 3);
        p.filter = Filter::Directory;
        p.open(path.path().into()).unwrap();
        assert_eq!(p.entries.len(), 1);
        p.filter = Filter::Resource;
        p.open(path.path().into()).unwrap();
        assert_eq!(p.entries.len(), 3);
        assert!(p.entries[1].0.ends_with("b.JAR"));
    }
}
