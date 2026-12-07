//! Fonts and textures for the thumbnail: Inter (lazer's UI font family that is
//! free to use; Torus needs a commercial licence) with system fallbacks for
//! CJK, and lazer's mod icons from osu-resources. Everything is downloaded once
//! into `cache/`; without network the thumbnail falls back to system fonts and
//! text-only mod badges.

use std::collections::HashMap;
use std::path::Path;

use image::RgbaImage;

use super::mods;
use crate::fetch;

/// System fonts tried after the main one, for glyphs it lacks (CJK titles).
const FALLBACKS: &[&str] = &[
    "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
];
/// Used first when Inter cannot be downloaded.
const SYSTEM_MAIN: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial Rounded Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
];

fn font_file(path: &Path) -> Option<fontdue::Font> {
    let bytes = std::fs::read(path).ok()?;
    let settings = fontdue::FontSettings {
        scale: 64.0,
        ..fontdue::FontSettings::default()
    };
    fontdue::Font::from_bytes(bytes, settings).ok()
}

/// One typeface plus fallbacks; each character uses the first font that has it.
pub struct Face {
    fonts: Vec<fontdue::Font>,
}

impl Face {
    fn new(main: Option<fontdue::Font>) -> Face {
        let mut fonts: Vec<_> = main.into_iter().collect();
        if fonts.is_empty() {
            fonts.extend(SYSTEM_MAIN.iter().find_map(|p| font_file(Path::new(p))));
        }
        fonts.extend(FALLBACKS.iter().filter_map(|p| font_file(Path::new(p))));
        Face { fonts }
    }

    pub fn font_for(&self, ch: char) -> Option<&fontdue::Font> {
        self.fonts
            .iter()
            .find(|f| f.lookup_glyph_index(ch) != 0)
            .or(self.fonts.first())
    }

    /// Width of `text` at font size `px`.
    pub fn width(&self, text: &str, px: f32) -> f32 {
        text.chars()
            .filter_map(|ch| self.font_for(ch).map(|f| f.metrics(ch, px).advance_width))
            .sum()
    }
}

pub struct Assets {
    /// Semibold, for most text.
    pub body: Face,
    /// Extrabold, for the title, numbers and the rank letter.
    pub heavy: Face,
    /// `mod-icon.png`: the white hexagon behind a mod glyph (135×100).
    pub hexagon: Option<RgbaImage>,
    /// `mod-icon-extender.png`: the tab behind a mod's extra info (194×100).
    pub extender: Option<RgbaImage>,
    /// Mod glyphs by acronym (white on transparent).
    pub icons: HashMap<String, RgbaImage>,
}

/// Decode a cached download (no file extension, so the format is sniffed).
fn png(path: anyhow::Result<std::path::PathBuf>) -> Option<RgbaImage> {
    let img = path.and_then(|p| {
        Ok(image::ImageReader::open(p)?
            .with_guessed_format()?
            .decode()?)
    });
    match img {
        Ok(i) => Some(i.to_rgba8()),
        Err(e) => {
            eprintln!("warning: thumbnail icon: {e:#}");
            None
        }
    }
}

impl Assets {
    /// Fonts and the icons for `acronyms`, downloading what is not cached.
    /// Failures are warnings; whatever is missing falls back.
    pub fn load(acronyms: &[String], offline: bool) -> Assets {
        let inter = |w| match fetch::inter(w, offline) {
            Ok(p) => font_file(&p),
            Err(e) => {
                eprintln!("warning: thumbnail font: {e:#}");
                None
            }
        };
        let res = |rel: &str| png(fetch::osu_resource(rel, offline));
        let icons = acronyms
            .iter()
            .filter_map(|a| {
                let file = mods::info(a).file?;
                let img = res(&format!("Textures/Icons/Mods/mod-{file}.png"))?;
                Some((a.clone(), img))
            })
            .collect();
        Assets {
            body: Face::new(inter(600)),
            heavy: Face::new(inter(800)),
            hexagon: res("Textures/Icons/BeatmapDetails/mod-icon.png"),
            extender: res("Textures/Icons/BeatmapDetails/mod-icon-extender.png"),
            icons,
        }
    }

    /// System fonts only, no downloads.
    #[cfg(test)]
    pub fn system() -> Assets {
        Assets {
            body: Face::new(None),
            heavy: Face::new(None),
            hexagon: None,
            extender: None,
            icons: HashMap::new(),
        }
    }
}
