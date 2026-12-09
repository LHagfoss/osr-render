//! The play card: the player's avatar and name, the map, lazer-style mod
//! icons, accuracy, combo, the 300/100/50/miss counts, the rank letter, pp and
//! score. Drawn on the CPU (no GPU) in logical 1280×720 coordinates, either as
//! one JPG thumbnail over the map background, or as separate layers at video
//! resolution that the result screen animates (see `card`).

mod assets;
mod canvas;
pub mod card;
pub mod intro;
pub mod mods;

use std::path::Path;

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage, imageops};

pub use assets::Assets;
use assets::Face;
use canvas::{Canvas, Color};

use crate::sim::result::{Part, Summary, rank_display};
use crate::sim::text::grouped;

pub const W: u32 = 1280;
pub const H: u32 = 720;

/// What goes on the card besides the play summary.
pub struct Info<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub version: &'a str,
    pub background: Option<image::DynamicImage>,
    pub avatar: Option<image::DynamicImage>,
    /// Leaderboard position of this score on the map.
    pub map_rank: Option<u64>,
    /// The player's current global rank, shown under their name in the HUD.
    pub player_rank: Option<u64>,
    /// Playback speed, for the "1.30x" tab on a custom-speed DT/HT.
    pub clock_rate: f64,
    pub assets: &'a Assets,
}

const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

pub(super) fn dim(a: f32) -> Color {
    [1.0, 1.0, 1.0, a]
}

/// Logical rect `[x, y, w, h]` of each part; generous so shadows fit.
pub fn rect(part: Part) -> [f32; 4] {
    match part {
        Part::Player => [40.0, 28.0, 780.0, 170.0],
        Part::Map => [40.0, 214.0, 830.0, 196.0],
        Part::Row => [40.0, 410.0, 900.0, 96.0],
        Part::Counts => [40.0, 520.0, 700.0, 134.0],
        Part::Rank => [820.0, 140.0, 460.0, 360.0],
        Part::Pp => [820.0, 520.0, 460.0, 126.0],
        Part::Score => [820.0, 646.0, 460.0, 50.0],
        Part::Badge => [6.0, 4.0, 420.0, 64.0],
        Part::MapCover => [0.0, 0.0, 64.0, 64.0],
        Part::IntroBanner | Part::IntroTitle | Part::IntroStats | Part::IntroMeta => {
            intro::rect(part)
        }
    }
}

/// `text` cut with "..." to fit `max` logical pixels.
pub(super) fn fit(face: &Face, text: &str, px: f32, max: f32) -> String {
    if face.width(text, px) <= max {
        return text.to_string();
    }
    let mut s: String = text.to_string();
    while !s.is_empty() && face.width(&format!("{s}..."), px) > max {
        s.pop();
    }
    format!("{}...", s.trim_end())
}

/// A rounded chip with centred text, `h` tall; returns its width.
pub(super) fn chip(
    c: &mut Canvas,
    face: &Face,
    label: &str,
    [x, y, h]: [f32; 3],
    bg: Color,
    fg: Color,
) -> f32 {
    let px = h * 0.56;
    let w = face.width(label, px) + h * 0.7;
    c.rounded_rect([x, y, w, h], h * 0.28, bg);
    c.text(
        face,
        label,
        [x + w / 2.0, y + h * 0.5 + px * 0.36],
        px,
        fg,
        0,
    );
    w
}

/// lazer's `OsuColour.ForHitResult` for Great, Ok, Meh and Miss.
const JUDGEMENTS: [(&str, Color); 4] = [
    ("300", [0.4, 0.8, 1.0, 1.0]),
    ("100", [0.533, 0.702, 0.0, 1.0]),
    ("50", [1.0, 0.8, 0.133, 1.0]),
    ("MISS", [0.929, 0.067, 0.129, 1.0]),
];

/// Draw one part in logical coordinates.
fn draw_part(c: &mut Canvas, part: Part, sum: &Summary, info: &Info, portrait: bool) {
    let a = info.assets;
    let left = 64.0;
    let max_w = 780.0;
    match part {
        Part::Player => {
            let (ax, ay, size) = (64.0, 52.0, 120.0);
            let name_x = match &info.avatar {
                Some(av) => {
                    c.avatar(av, [ax, ay], size);
                    ax + size + 32.0
                }
                None => ax,
            };
            let name = if portrait {
                std::borrow::Cow::Owned(fit(&a.heavy, &sum.player, 56.0, 796.0 - name_x))
            } else {
                std::borrow::Cow::Borrowed(sum.player.as_str())
            };
            c.shadowed(&a.heavy, &name, [name_x, 122.0], 56.0, WHITE, -1);
            if let Some(r) = info.map_rank {
                let s = format!("#{r} on this map");
                c.text(&a.body, &s, [name_x, 164.0], 28.0, dim(0.7), -1);
            }
        }
        Part::Map => {
            let artist = fit(&a.body, info.artist, 32.0, max_w);
            c.shadowed(&a.body, &artist, [left, 262.0], 32.0, dim(0.8), -1);
            let title_px = if portrait {
                (66.0 * max_w / a.heavy.width(info.title, 66.0).max(max_w)).max(50.0)
            } else {
                66.0
            };
            let title = fit(&a.heavy, info.title, title_px, max_w);
            c.shadowed(&a.heavy, &title, [left, 334.0], title_px, WHITE, -1);
            let mut version = format!("[{}]", info.version);
            if let Some(st) = sum.stars {
                version = format!("{version}  {st:.2}\u{2605}");
            }
            let version = fit(&a.body, &version, 32.0, max_w);
            c.shadowed(&a.body, &version, [left, 384.0], 32.0, dim(0.85), -1);
        }
        Part::Row => {
            let (mut x, y, row) = (left, 418.0, 76.0);
            for m in mods::split(&sum.mods) {
                x += mods::draw(c, a, &m, info.clock_rate, [x, y], row) + 8.0;
            }
            if x > left {
                x += 8.0;
            }
            let (ch, cy) = (60.0, y + (row - 60.0) / 2.0);
            let dark = [0.05, 0.06, 0.1, 1.0];
            let acc = format!("{:.2}%", sum.accuracy * 100.0);
            x += chip(c, &a.heavy, &acc, [x, cy, ch], dim(0.92), dark) + 12.0;
            let fc = sum.counts[3] == 0 && sum.map_max_combo.is_none_or(|m| sum.max_combo + 3 >= m);
            let combo = match sum.map_max_combo {
                Some(m) if !fc => format!("{}/{m}x", sum.max_combo),
                _ => format!("{}x", sum.max_combo),
            };
            let (label, bg) = if fc {
                (format!("FC {combo}"), [0.45, 0.85, 0.45, 0.95])
            } else {
                (combo, [0.0, 0.0, 0.0, 0.5])
            };
            chip(c, &a.heavy, &label, [x, cy, ch], bg, WHITE);
        }
        Part::Counts => {
            let (x, y, cell, h) = (left, 528.0, 165.0, 116.0);
            c.rounded_rect([x, y, cell * 4.0, h], 22.0, [0.0, 0.0, 0.0, 0.42]);
            for (i, (label, col)) in JUDGEMENTS.iter().enumerate() {
                let cx = x + cell * (i as f32 + 0.5);
                c.text(&a.heavy, label, [cx, y + 40.0], 26.0, *col, 0);
                let n = sum.counts[i];
                let nc = if i == 3 && n == 0 { dim(0.45) } else { WHITE };
                c.shadowed(&a.heavy, &n.to_string(), [cx, y + 96.0], 50.0, nc, 0);
                if i > 0 {
                    let sx = x + cell * i as f32;
                    c.rounded_rect([sx - 1.0, y + 22.0, 2.0, h - 44.0], 1.0, dim(0.12));
                }
            }
        }
        Part::Rank => {
            let (letter, col) = rank_display(&sum.rank);
            let size = if letter.len() > 1 { 250.0 } else { 320.0 };
            for (grow, al) in [(1.08, 0.10), (1.04, 0.18)] {
                let g = [col[0], col[1], col[2], al];
                c.text(
                    &a.heavy,
                    letter,
                    [1050.0, 460.0 + 10.0 * grow],
                    size * grow,
                    g,
                    0,
                );
            }
            let rc = [col[0], col[1], col[2], 1.0];
            c.shadowed(&a.heavy, letter, [1050.0, 460.0], size, rc, 0);
        }
        Part::Pp => {
            if let Some(pp) = sum.pp {
                c.shadowed(
                    &a.heavy,
                    &format!("{pp:.0}pp"),
                    [1050.0, 610.0],
                    96.0,
                    WHITE,
                    0,
                );
            }
        }
        Part::MapCover => {
            if let Some(bg) = &info.background {
                c.rounded_image(bg, [0.0, 0.0, 64.0, 64.0], 9.0);
            }
        }
        Part::Badge => {
            let (x, y, size) = (12.0, 9.0, 44.0);
            let name_x = match &info.avatar {
                Some(av) => {
                    c.avatar(av, [x, y], size);
                    x + size + 12.0
                }
                None => x,
            };
            let name = fit(&a.body, &sum.player, 24.0, 340.0);
            match info.player_rank {
                Some(r) => {
                    c.soft_shadowed(&a.body, &name, [name_x, y + 21.0], 24.0, dim(0.95), -1);
                    let rank = format!("#{}", grouped(r));
                    c.soft_shadowed(&a.body, &rank, [name_x, y + 43.0], 17.0, dim(0.7), -1);
                }
                None => {
                    c.soft_shadowed(
                        &a.body,
                        &name,
                        [name_x, y + size / 2.0 + 8.0],
                        24.0,
                        dim(0.95),
                        -1,
                    );
                }
            }
        }
        Part::Score => {
            if sum.score > 0 {
                let s = grouped(sum.score);
                c.shadowed(&a.body, &s, [1050.0, 676.0], 30.0, dim(0.75), 0);
            }
        }
        Part::IntroBanner | Part::IntroTitle | Part::IntroStats | Part::IntroMeta => {}
    }
}

pub fn draw(sum: &Summary, info: &Info) -> RgbaImage {
    let img = match &info.background {
        Some(bg) => imageops::fast_blur(&canvas::cover(bg, W, H), 2.0),
        None => RgbaImage::from_pixel(W, H, Rgba([24, 26, 34, 255])),
    };
    let mut c = Canvas {
        img,
        k: 1.0,
        origin: [0.0, 0.0],
    };
    // Darken, more on the left where the text is.
    for (x, _, p) in c.img.enumerate_pixels_mut() {
        let f = 0.30 + 0.22 * (x as f32 / W as f32);
        for k in 0..3 {
            p[k] = (p[k] as f32 * f) as u8;
        }
    }
    for part in Part::ALL {
        draw_part(&mut c, part, sum, info, false);
    }
    c.img
}

/// Each part (and the HUD badge) on its own transparent canvas at `k` output
/// px per logical px.
fn layers(sum: &Summary, info: &Info, k: f32, portrait: bool) -> Vec<(Part, Canvas)> {
    Part::ALL
        .iter()
        .chain(&[Part::Badge])
        .chain(info.background.is_some().then_some(&Part::MapCover))
        .map(|&part| {
            let mut c = Canvas::new(rect(part), k);
            draw_part(&mut c, part, sum, info, portrait);
            (part, c)
        })
        .collect()
}

/// Draw and save as JPEG.
pub fn write(sum: &Summary, info: &Info, path: &Path) -> Result<()> {
    let img = image::DynamicImage::ImageRgba8(draw(sum, info)).to_rgb8();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    img.save_with_format(path, image::ImageFormat::Jpeg)
        .with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Summary {
        Summary {
            player: "Player".into(),
            rank: "XH".into(),
            mods: "HDDTHR".into(),
            accuracy: 1.0,
            score: 1_234_567,
            max_combo: 939,
            map_max_combo: Some(939),
            counts: [700, 0, 0, 0],
            stars: Some(9.12),
            pp: Some(812.0),
        }
    }

    #[test]
    fn draws_full_size_and_fits_text() {
        let assets = Assets::system();
        let info = Info {
            artist: "a",
            title: "t",
            version: "v",
            background: None,
            avatar: None,
            map_rank: Some(1),
            player_rank: Some(12_345),
            clock_rate: 1.3,
            assets: &assets,
        };
        let img = draw(&sample(), &info);
        assert_eq!(img.dimensions(), (W, H));
        let long = "x".repeat(200);
        assert!(
            assets
                .body
                .width(&fit(&assets.body, &long, 40.0, 300.0), 40.0)
                <= 300.0
        );
        let l = layers(&sample(), &info, 1.5, false);
        assert_eq!(l.len(), Part::ALL.len() + 1);
        assert_eq!(l[0].1.img.width(), (780.0f32 * 1.5).ceil() as u32);
    }

    /// Visual check: `cargo test -- --ignored sample_thumbnail`, then look at
    /// `debug/thumbnail-sample.png`. Uses cached assets only (no network).
    #[test]
    #[ignore]
    fn sample_thumbnail() {
        let sum = sample();
        let assets = Assets::load(&mods::split(&sum.mods), true);
        let info = Info {
            artist: "白上フブキ",
            title: "オーバーライド",
            version: "Expert",
            background: None,
            avatar: None,
            map_rank: None,
            player_rank: None,
            clock_rate: 1.3,
            assets: &assets,
        };
        std::fs::create_dir_all("debug").unwrap();
        draw(&sum, &info)
            .save("debug/thumbnail-sample.png")
            .unwrap();
    }
}
