//! Linux desktop integration. The launcher, task switcher and menu all use
//! the same app ID and the vector mark from the Lemon title bar.
use anyhow::{Context, Result, ensure};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::{
    env,
    ffi::CStr,
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

pub const ID: &CStr = c"io.github.CocktailMC.Lemon";
const ICON: &str = include_str!("../teakber/lemon/icon.svg");
const ENTRY: &str = include_str!("../packaging/linux/lemon.desktop.in");

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Backend {
    Auto,
    Wayland,
    X11,
}

impl Backend {
    pub fn driver(self) -> Option<&'static CStr> {
        match self {
            Self::Auto => None,
            Self::Wayland => Some(c"wayland"),
            Self::X11 => Some(c"x11"),
        }
    }
}

fn render(size: u32) -> Result<Pixmap> {
    let tree = usvg::Tree::from_str(ICON, &usvg::Options::default())?;
    let mut pixels = Pixmap::new(size, size).context("无法分配图标缓冲区")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Ok(pixels)
}

pub const WINDOW_ICON_SIZE: u32 = 128;
pub fn window_icon() -> Result<Vec<u8>> {
    // SDL expects straight-alpha RGBA. tiny-skia stores premultiplied RGBA.
    Ok(render(WINDOW_ICON_SIZE)?
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let p = pixel.demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect())
}

fn entry(exe: &Path, extract_appimage: bool) -> Result<String> {
    let path = exe.to_str().context("启动器路径需要使用 UTF-8")?;
    ensure!(
        exe.is_absolute() && !path.chars().any(char::is_control),
        "无效启动器路径"
    );
    // Exec is parsed twice: first as a desktop-entry string, then as a
    // quoted command line. It is never passed through a shell.
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '\\' | '"' | '$' | '`' => quoted.push('\\'),
            '%' => quoted.push('%'),
            _ => (),
        }
        quoted.push(c);
    }
    quoted.push('"');
    if extract_appimage {
        quoted.push_str(" --appimage-extract-and-run");
    }
    Ok(ENTRY
        .replace("@ID@", ID.to_str()?)
        .replace("@EXEC@", &quoted.replace('\\', "\\\\")))
}

fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let folder = path.parent().context("无效桌面目录")?;
    fs::create_dir_all(folder)?;
    let mut tmp = tempfile::NamedTempFile::new_in(folder)?;
    tmp.write_all(bytes)?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    tmp.persist(path)?;
    Ok(())
}

fn install_at(data: &Path, exe: &Path, extract_appimage: bool) -> Result<PathBuf> {
    let id = ID.to_str()?;
    let contents = entry(exe, extract_appimage)?;
    let icons = data.join("icons/hicolor");
    save(
        &icons.join(format!("scalable/apps/{id}.svg")),
        ICON.as_bytes(),
    )?;
    for size in [16, 22, 24, 32, 48, 64, 128, 256] {
        let png = render(size)?.encode_png()?;
        save(&icons.join(format!("{size}x{size}/apps/{id}.png")), &png)?;
    }
    let file = data.join(format!("applications/{id}.desktop"));
    save(&file, contents.as_bytes())?;
    Ok(file)
}

pub fn install() -> Result<()> {
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .context("未设置用户数据目录")?;
    let exe = env::current_exe()?;
    // A desktop shortcut must survive the unmount of the temporary AppDir.
    let (exe, extract) = if let (Some(dir), Some(image)) =
        (env::var_os("APPDIR"), env::var_os("APPIMAGE"))
        && exe.starts_with(&dir)
        && Path::new(&image).is_file()
    {
        // The pinned type-2 runtime uses appimage_extracted_* in FUSE-less
        // mode and .mount_* for a regular mount. Keep that mode in all actions.
        let extract = Path::new(&dir)
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"appimage_extracted_"));
        (PathBuf::from(image), extract)
    } else {
        (exe, false)
    };
    let entry = install_at(&data, &exe, extract)?;
    println!("已安装 {}", entry.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_and_window_use_the_same_icon() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let file = install_at(temp.path(), Path::new("/opt/My Lemon/50%/lemon"), false)?;
        let contents = fs::read_to_string(&file)?;
        let id = ID.to_str()?;
        assert_eq!(file.file_stem().unwrap(), id);
        assert!(contents.contains(&format!("Icon={id}\nStartupWMClass={id}\n")));
        assert!(contents.contains("Exec=\"/opt/My Lemon/50%%/lemon\" --backend x11"));
        assert!(contents.contains("--backend wayland"));
        assert!(entry(Path::new("/tmp/path\nExec=other"), false).is_err());
        let image = entry(Path::new("/opt/My Lemon.AppImage"), true)?;
        assert_eq!(image.matches("--appimage-extract-and-run").count(), 3);
        let png = temp
            .path()
            .join(format!("icons/hicolor/128x128/apps/{id}.png"));
        let pixels = Pixmap::load_png(png)?;
        assert_eq!(pixels.width(), WINDOW_ICON_SIZE);
        assert_eq!(pixels.pixel(0, 0).unwrap().alpha(), 0);
        let rgba = window_icon()?;
        let n = 4 * 64 * (WINDOW_ICON_SIZE as usize + 1);
        assert_eq!(&rgba[n..n + 4], &[255, 228, 30, 255]);
        Ok(())
    }
}
