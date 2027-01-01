//! Native Studio screens. Static SVG artwork is rendered once per page and theme.
use crate::ui::Rect;
use anyhow::{Context, Result};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::{collections::VecDeque, path::Path};
use xmltree::{Element, XMLNode};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Library,
    Home,
    #[default]
    Resources,
    Settings,
}

pub type Target = (String, Rect);
pub struct Art {
    options: usvg::Options<'static>,
    targets: [Vec<Target>; 4],
    backgrounds: [Option<Pixmap>; 8],
    digits: [Pixmap; 2],
    recent: VecDeque<(usize, String, Pixmap)>,
}

const PAGES: [&str; 4] = [
    include_str!("../teakber/lemon/library.svg"),
    include_str!("../teakber/lemon/launch.svg"),
    include_str!("../teakber/lemon/resources.svg"),
    include_str!("../teakber/lemon/settings.svg"),
];

fn controls(node: &Element, out: &mut Vec<Target>) -> Result<()> {
    let children = node.children.iter().filter_map(XMLNode::as_element);
    if let Some(action) = node.attributes.get("data-action") {
        let base = children
            .clone()
            .find(|el| el.attributes.get("class").is_some_and(|c| c == "base"))
            .context("缺少按钮区域")?;
        let v = |key: &str| -> Result<f32> {
            Ok(base.attributes.get(key).context("缺少按钮尺寸")?.parse()?)
        };
        out.push((
            action.clone(),
            Rect(v("x")?, v("y")?, v("width")?, v("height")?),
        ));
    }
    for child in children {
        controls(child, out)?;
    }
    Ok(())
}

fn draw(source: &str, options: &usvg::Options<'_>, pixels: &mut Pixmap, dark: bool) -> Result<()> {
    // Only replace paint attributes. User-entered text can contain color codes.
    let mut svg = source.to_owned();
    if dark {
        for (color, inverse) in [
            ("#F6F6F3", "rgb(20,20,20)"),
            ("#141414", "#F6F6F3"),
            ("#383937", "#F6F6F3"),
            ("#595B5C", "#B9BDBF"),
            ("#C5C6C3", "#454747"),
            ("#EEEEE9", "#242525"),
            ("#ECECE7", "#292B2A"),
            ("#D3D4CE", "#454747"),
            ("#B6B7B0", "#535554"),
        ] {
            for key in ["fill", "stroke"] {
                svg = svg.replace(
                    &format!("{key}=\"{color}\""),
                    &format!("{key}=\"{inverse}\""),
                );
            }
        }
    }
    let tree = usvg::Tree::from_str(&svg, options)?;
    resvg::render(&tree, Transform::identity(), &mut pixels.as_mut());
    Ok(())
}

// Ten tabular digit cells, a fixed decimal point and the Bodoni unit. Render
// each theme once so animation never parses SVG or reads fonts on a drag.
fn digit_sheet(options: &usvg::Options<'_>, dark: bool) -> Result<Pixmap> {
    use std::fmt::Write;
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="920" height="100">
        <rect width="920" height="100" fill="#F6F6F3"/>
        <g font-family="Inter" font-weight="700" font-size="108" text-anchor="middle" fill="#141414">"##,
    );
    for n in 0..10 {
        write!(svg, r#"<text x="{}" y="89">{n}</text>"#, n * 80 + 40)?;
    }
    svg.push_str(r##"<text x="816" y="89">.</text></g>
        <text x="840" y="89" font-family="Bodoni Moda" font-style="italic" font-size="52" letter-spacing="-2" fill="#141414">GB</text></svg>"##);
    let mut sheet = Pixmap::new(920, 100).context("无法绘制内存数字")?;
    draw(&svg, options, &mut sheet, dark)?;
    Ok(sheet)
}

impl Art {
    pub fn new(font: &Path) -> Result<Self> {
        let mut options = usvg::Options::default();
        let db = options.fontdb_mut();
        let fonts: [&[u8]; 6] = [
            include_bytes!("../teakber/fonts/inter-400.ttf"),
            include_bytes!("../teakber/fonts/inter-700.ttf"),
            include_bytes!("../teakber/fonts/noto-400.otf"),
            include_bytes!("../teakber/fonts/noto-700.otf"),
            include_bytes!("../teakber/fonts/bodoni-italic-400.ttf"),
            include_bytes!("../teakber/fonts/dm-mono-400.ttf"),
        ];
        for data in fonts {
            db.load_font_data(data.to_vec());
        }
        db.load_font_file(font)?;
        db.set_sans_serif_family("Inter");
        let mut targets: [Vec<Target>; 4] = Default::default();
        for (src, list) in PAGES.iter().zip(&mut targets) {
            controls(&Element::parse(src.as_bytes())?, list)?;
        }
        Ok(Self {
            digits: [digit_sheet(&options, false)?, digit_sheet(&options, true)?],
            options,
            targets,
            backgrounds: Default::default(),
            recent: VecDeque::new(),
        })
    }

    pub fn digits(&self, dark: bool) -> *const u8 {
        self.digits[dark as usize].data().as_ptr()
    }

    pub fn targets(&self, page: Page) -> Vec<Target> {
        self.targets[page as usize].clone()
    }

    pub fn render(&mut self, page: Page, dark: bool, overlay: String) -> Result<&Pixmap> {
        let index = page as usize + PAGES.len() * dark as usize;
        if let Some(i) = self
            .recent
            .iter()
            .position(|(j, key, _)| *j == index && *key == overlay)
        {
            let item = self.recent.remove(i).unwrap();
            self.recent.push_front(item);
            return Ok(&self.recent[0].2);
        }
        let slot = &mut self.backgrounds[index];
        if slot.is_none() {
            let mut pixels = Pixmap::new(1440, 900).unwrap();
            draw(PAGES[page as usize], &self.options, &mut pixels, dark)?;
            *slot = Some(pixels);
        }
        let mut pixels = slot.as_ref().unwrap().clone();
        draw(&overlay, &self.options, &mut pixels, dark)?;
        self.recent.push_front((index, overlay, pixels));
        self.recent.truncate(3);
        Ok(&self.recent[0].2)
    }
}
