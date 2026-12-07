//! Mod badges drawn the way osu!lazer's `ModIcon` does: a hexagon tinted by
//! the mod's type, the mod glyph (or acronym) in a near-black shade of that
//! colour on top, and a tab on the right for a custom speed ("1.30x").

use image::RgbaImage;

use super::assets::Assets;
use super::{Color, blit, text};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Reduction,
    Increase,
    Conversion,
    Automation,
    Fun,
    System,
}

use Kind::*;

/// osu!standard mods: acronym, icon file in osu-resources
/// (`Textures/Icons/Mods/mod-<file>.png`) and type (from lazer's `Mod.Type`).
const TABLE: &[(&str, &str, Kind)] = &[
    ("EZ", "easy", Reduction),
    ("NF", "no-fail", Reduction),
    ("HT", "half-time", Reduction),
    ("DC", "daycore", Reduction),
    ("HR", "hard-rock", Increase),
    ("SD", "sudden-death", Increase),
    ("PF", "perfect", Increase),
    ("DT", "double-time", Increase),
    ("NC", "nightcore", Increase),
    ("HD", "hidden", Increase),
    ("FL", "flashlight", Increase),
    ("BL", "blinds", Increase),
    ("ST", "strict-tracking", Increase),
    ("AC", "accuracy-challenge", Increase),
    ("TP", "target-practice", Conversion),
    ("DA", "difficulty-adjust", Conversion),
    ("CL", "classic", Conversion),
    ("RD", "random", Conversion),
    ("MR", "mirror", Conversion),
    ("AL", "alternate", Conversion),
    ("SG", "single-tap", Conversion),
    ("AT", "autoplay", Automation),
    ("CN", "cinema", Automation),
    ("RX", "relax", Automation),
    ("AP", "autopilot", Automation),
    ("SO", "spun-out", Automation),
    ("TR", "transform", Fun),
    ("WG", "wiggle", Fun),
    ("SI", "spin-in", Fun),
    ("GR", "grow", Fun),
    ("DF", "deflate", Fun),
    ("WU", "wind-up", Fun),
    ("WD", "wind-down", Fun),
    ("TC", "traceable", Fun),
    ("BR", "barrel-roll", Fun),
    ("AD", "approach-different", Fun),
    ("MU", "muted", Fun),
    ("NS", "no-scope", Fun),
    ("MG", "magnetised", Fun),
    ("RP", "repel", Fun),
    ("AS", "adaptive-speed", Fun),
    ("FR", "freeze-frame", Fun),
    ("BU", "bubbles", Fun),
    ("SY", "synesthesia", Fun),
    ("DP", "depth", Fun),
    ("BM", "bloom", Fun),
    ("TD", "touch-device", System),
    ("SV2", "score-v2", System),
];

pub struct ModInfo {
    pub file: Option<&'static str>,
    pub kind: Kind,
}

pub fn info(acronym: &str) -> ModInfo {
    match TABLE.iter().find(|(a, ..)| *a == acronym) {
        Some(&(_, file, kind)) => ModInfo {
            file: Some(file),
            kind,
        },
        None => ModInfo {
            file: None,
            kind: Fun,
        },
    }
}

/// "HDDTSV2" → ["HD", "DT", "SV2"]: two letters plus any digits.
pub fn split(acronyms: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ch in acronyms.chars().filter(|c| c.is_ascii_alphanumeric()) {
        match out.last_mut() {
            Some(last) if last.len() < 2 || ch.is_ascii_digit() => last.push(ch),
            _ => out.push(ch.to_string()),
        }
    }
    out
}

fn hex(rgb: u32) -> Color {
    let c = |s: u32| ((rgb >> s) & 0xff) as f32 / 255.0;
    [c(16), c(8), c(0), 1.0]
}

/// `OsuColour.ForModType`.
pub fn colour(kind: Kind) -> Color {
    hex(match kind {
        Automation => 0x66ccff,
        Increase => 0xff6666,
        Reduction => 0xb2ff66,
        Conversion => 0x8c66ff,
        Fun => 0xff66ab,
        System => 0xffcc22,
    })
}

/// lazer's `ExtendedIconInformation`: the speed of a rate mod when it is not
/// the default.
pub fn extended(acronym: &str, clock_rate: f64) -> Option<String> {
    let default = match acronym {
        "DT" | "NC" => 1.5,
        "HT" | "DC" => 0.75,
        _ => return None,
    };
    ((clock_rate - default).abs() > 1e-3).then(|| format!("{clock_rate:.2}x"))
}

fn scale(c: Color, k: f32) -> Color {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

/// Draw one mod at top-left `(x, y)`, `size` px tall (lazer's 80-unit square).
/// Returns the width used.
pub fn draw(
    img: &mut RgbaImage,
    assets: &Assets,
    acronym: &str,
    clock_rate: f64,
    [x, y]: [f32; 2],
    size: f32,
) -> f32 {
    let u = size / 80.0;
    let bg = colour(info(acronym).kind);
    // Interpolation.ValueAt(0.1, Black, bg): the glyph is bg at 10%.
    let fg = scale(bg, 0.1);
    let shape_h = size * 100.0 / 135.0;
    let top = y + (size - shape_h) / 2.0;
    let mut width = size;

    if let Some(ext) = extended(acronym, clock_rate) {
        let ex = x + 58.0 * u;
        let (ew, eh) = (116.0 * u, 116.0 * u * 100.0 / 194.0);
        let ey = y + (size - eh) / 2.0;
        match &assets.extender {
            Some(t) => blit(img, t, [ex, ey, ew, eh], scale(bg, 1.0 / 3.8)),
            None => super::rounded_rect(img, [ex, ey, ew, eh], eh / 2.0, scale(bg, 1.0 / 3.8)),
        }
        // Centred on the part right of the hexagon, like lazer (centre + 6).
        let cx = ex + ew / 2.0 + 6.0 * u;
        text(
            img,
            &assets.heavy,
            &ext,
            [cx, y + size / 2.0 + 12.0 * u],
            34.0 * u,
            bg,
            0,
        );
        width = 58.0 * u + ew;
    }

    match &assets.hexagon {
        Some(t) => blit(img, t, [x, top, size, shape_h], bg),
        None => super::rounded_rect(img, [x, top, size, shape_h * 0.92], 14.0 * u, bg),
    }
    match assets.icons.get(acronym) {
        Some(glyph) => {
            let (gw, gh) = (size * 131.0 / 135.0, size * 92.0 / 135.0);
            let gx = x + (size - gw) / 2.0;
            let gy = y + (size - gh) / 2.0;
            blit(img, glyph, [gx, gy, gw, gh], fg);
        }
        None => text(
            img,
            &assets.heavy,
            acronym,
            [x + size / 2.0, y + size / 2.0 + 8.0 * u],
            24.0 * u,
            fg,
            0,
        ),
    }
    width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_acronyms() {
        assert_eq!(split("HDDT"), vec!["HD", "DT"]);
        assert_eq!(split("HDHRSV2"), vec!["HD", "HR", "SV2"]);
        assert_eq!(split(""), Vec::<String>::new());
    }

    #[test]
    fn rate_tab_only_for_custom_speeds() {
        assert_eq!(extended("DT", 1.5), None);
        assert_eq!(extended("DT", 1.3), Some("1.30x".into()));
        assert_eq!(extended("HT", 0.75), None);
        assert_eq!(extended("HD", 1.3), None);
    }

    #[test]
    fn types_match_lazer() {
        assert_eq!(info("DT").kind, Increase);
        assert_eq!(info("EZ").kind, Reduction);
        assert_eq!(info("RX").kind, Automation);
        assert_eq!(info("XX").file, None);
    }
}
