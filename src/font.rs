//! The UI font: loaded once, shared by the glyph atlas (render) and text layout (sim).
//! Nunito SemiBold when it is cached (`fetch::ui_font`, fetched at the start
//! of a render), else a system font. Printable ASCII only.

use std::path::PathBuf;
use std::sync::OnceLock;

/// Characters in the glyph atlas, in cell order: printable ASCII from ' ' to '~'.
pub const FIRST: char = ' ';
pub const COUNT: usize = 95;
/// Atlas grid.
pub const COLUMNS: u32 = 16;
pub const ROWS: u32 = COUNT.div_ceil(COLUMNS as usize) as u32;
/// Font size inside a cell, as a fraction of the cell. Leaves room for ascenders
/// and descenders around the vertically centred digits.
pub const SIZE_IN_CELL: f32 = 0.72;
/// Text "height" `h` (what callers pass) is the font size divided by this.
pub const SIZE_PER_H: f32 = 0.95;

/// UI font weight used for the HUD.
pub const HUD_WEIGHT: u16 = 600;

const SYSTEM_FONTS: &[&str] = if cfg!(target_os = "linux") {
    &[
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    ]
} else {
    &[
        "/System/Library/Fonts/Supplemental/Arial Rounded Bold.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/Library/Fonts/Arial Bold.ttf",
    ]
};

pub(crate) fn system_fonts() -> Vec<PathBuf> {
    if cfg!(target_os = "windows") {
        let root = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
        return vec![PathBuf::from(root).join("Fonts").join("arialbd.ttf")];
    }
    SYSTEM_FONTS.iter().map(PathBuf::from).collect()
}

pub struct Font {
    pub font: Option<fontdue::Font>,
    /// Advance per glyph at font size 1.
    advances: Vec<f32>,
}

pub fn get() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| {
        let ui = crate::fetch::ui_font_cached(HUD_WEIGHT);
        let font = ui.into_iter().chain(system_fonts()).find_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()
        });
        let advances = (0..COUNT)
            .map(|i| {
                let ch = char::from(FIRST as u8 + i as u8);
                font.as_ref()
                    .map_or(0.6, |f| f.metrics(ch, 100.0).advance_width / 100.0)
            })
            .collect();
        Font { font, advances }
    })
}

/// Atlas cell of `ch`, if it is in the atlas.
pub fn index(ch: char) -> Option<usize> {
    let i = (ch as u32).checked_sub(FIRST as u32)? as usize;
    (i < COUNT).then_some(i)
}

impl Font {
    /// Horizontal advance of `ch` for text height `h`. Digits share the width of '0'
    /// so counters do not wobble.
    pub fn advance(&self, ch: char, h: f32) -> f32 {
        let ch = if ch.is_ascii_digit() { '0' } else { ch };
        let a = index(ch).map_or(0.6, |i| self.advances[i]);
        a * h * SIZE_PER_H
    }

    pub fn width(&self, text: &str, h: f32) -> f32 {
        text.chars().map(|c| self.advance(c, h)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_tabular_and_ascii_is_indexed() {
        let f = get();
        assert_eq!(f.advance('1', 10.0), f.advance('8', 10.0));
        assert_eq!(index(' '), Some(0));
        assert_eq!(index('~'), Some(94));
        assert_eq!(index('é'), None);
        assert!(f.width("Score", 20.0) > 0.0);
    }
}
