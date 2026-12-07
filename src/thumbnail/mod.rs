//! A 1280×720 JPG thumbnail for a render: the map background, the player's
//! avatar and name, the map, lazer-style mod icons, accuracy, combo, the
//! 300/100/50/miss counts, the rank letter and pp. Drawn on the CPU; no GPU.

mod assets;
pub mod mods;

use std::path::Path;

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage, imageops};

pub use assets::Assets;
use assets::Face;

use crate::sim::result::{Summary, rank_display};

pub const W: u32 = 1280;
pub const H: u32 = 720;

/// What goes on the thumbnail besides the play summary.
pub struct Info<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub version: &'a str,
    pub background: Option<image::DynamicImage>,
    pub avatar: Option<image::DynamicImage>,
    /// Leaderboard position of this score on the map.
    pub map_rank: Option<u64>,
    /// Playback speed, for the "1.30x" tab on a custom-speed DT/HT.
    pub clock_rate: f64,
    pub assets: &'a Assets,
}

type Color = [f32; 4];
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

fn blend(img: &mut RgbaImage, x: i32, y: i32, c: Color, cover: f32) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let a = (c[3] * cover).clamp(0.0, 1.0);
    let p = img.get_pixel_mut(x as u32, y as u32);
    for k in 0..3 {
        let dst = p[k] as f32 / 255.0;
        p[k] = ((dst + (c[k] - dst) * a) * 255.0).round() as u8;
    }
    p[3] = 255;
}

/// Filled rounded rectangle (anti-aliased) with top-left `(x, y)`.
fn rounded_rect(img: &mut RgbaImage, [x, y, w, h]: [f32; 4], r: f32, c: Color) {
    let r = r.min(w / 2.0).min(h / 2.0);
    for py in y.floor() as i32..(y + h).ceil() as i32 {
        for px in x.floor() as i32..(x + w).ceil() as i32 {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            // Distance from the inner rectangle shrunk by r.
            let dx = (x + r - fx).max(fx - (x + w - r)).max(0.0);
            let dy = (y + r - fy).max(fy - (y + h - r)).max(0.0);
            let d = (dx * dx + dy * dy).sqrt() - r;
            let edge_x = (fx - x).min(x + w - fx);
            let edge_y = (fy - y).min(y + h - fy);
            let cover = (0.5 - d).clamp(0.0, 1.0) * edge_x.clamp(0.0, 1.0) * edge_y.clamp(0.0, 1.0);
            if cover > 0.0 {
                blend(img, px, py, c, cover);
            }
        }
    }
}

/// `text` cut with "..." to fit `max` pixels.
fn fit(face: &Face, text: &str, px: f32, max: f32) -> String {
    if face.width(text, px) <= max {
        return text.to_string();
    }
    let mut s: String = text.to_string();
    while !s.is_empty() && face.width(&format!("{s}..."), px) > max {
        s.pop();
    }
    format!("{}...", s.trim_end())
}

/// Text with its baseline at `y`; `align` -1 left, 0 centre, 1 right of `x`.
fn text(
    img: &mut RgbaImage,
    face: &Face,
    s: &str,
    [x, y]: [f32; 2],
    px: f32,
    c: Color,
    align: i32,
) {
    let w = face.width(s, px);
    let mut cx = match align {
        -1 => x,
        1 => x - w,
        _ => x - w / 2.0,
    };
    for ch in s.chars() {
        let Some(f) = face.font_for(ch) else { return };
        let (m, bitmap) = f.rasterize(ch, px);
        let left = cx.round() as i32 + m.xmin;
        let top = y.round() as i32 - m.ymin - m.height as i32;
        for gy in 0..m.height {
            for gx in 0..m.width {
                let a = bitmap[gy * m.width + gx] as f32 / 255.0;
                if a > 0.0 {
                    blend(img, left + gx as i32, top + gy as i32, c, a);
                }
            }
        }
        cx += m.advance_width;
    }
}

/// Draw `tex` scaled into `[x, y, w, h]`, its colour multiplied by `tint`
/// (osu! textures are white so they can be tinted).
fn blit(img: &mut RgbaImage, tex: &RgbaImage, [x, y, w, h]: [f32; 4], tint: Color) {
    let (tw, th) = (w.round().max(1.0) as u32, h.round().max(1.0) as u32);
    let t = imageops::resize(tex, tw, th, imageops::FilterType::Lanczos3);
    let (ox, oy) = (x.round() as i32, y.round() as i32);
    for (px, py, p) in t.enumerate_pixels() {
        let a = p[3] as f32 / 255.0;
        if a > 0.0 {
            let c = [
                p[0] as f32 / 255.0 * tint[0],
                p[1] as f32 / 255.0 * tint[1],
                p[2] as f32 / 255.0 * tint[2],
                tint[3],
            ];
            blend(img, ox + px as i32, oy + py as i32, c, a);
        }
    }
}

/// Text with a soft dark shadow so it reads on any background.
fn shadowed(
    img: &mut RgbaImage,
    face: &Face,
    s: &str,
    at: [f32; 2],
    px: f32,
    c: Color,
    align: i32,
) {
    let off = (px / 22.0).max(2.0);
    text(
        img,
        face,
        s,
        [at[0] + off, at[1] + off],
        px,
        [0.0, 0.0, 0.0, 0.55 * c[3]],
        align,
    );
    text(img, face, s, at, px, c, align);
}

/// Scale and crop `img` to cover `w`×`h`.
fn cover(img: &image::DynamicImage, w: u32, h: u32) -> RgbaImage {
    let s = (w as f32 / img.width() as f32).max(h as f32 / img.height() as f32);
    let (sw, sh) = (
        (img.width() as f32 * s).ceil() as u32,
        (img.height() as f32 * s).ceil() as u32,
    );
    let scaled = imageops::resize(&img.to_rgba8(), sw, sh, imageops::FilterType::Triangle);
    imageops::crop_imm(&scaled, (sw - w) / 2, (sh - h) / 2, w, h).to_image()
}

/// A circular crop of `img`, `size` px across, drawn at top-left `(x, y)` with a ring.
fn avatar(canvas: &mut RgbaImage, img: &image::DynamicImage, x: i32, y: i32, size: u32) {
    let a = cover(img, size, size);
    let r = size as f32 / 2.0;
    rounded_rect(
        canvas,
        [
            x as f32 - 4.0,
            y as f32 - 4.0,
            size as f32 + 8.0,
            size as f32 + 8.0,
        ],
        r + 4.0,
        [1.0, 1.0, 1.0, 0.9],
    );
    for (px, py, p) in a.enumerate_pixels() {
        let d = ((px as f32 + 0.5 - r).powi(2) + (py as f32 + 0.5 - r).powi(2)).sqrt();
        let cov = (r - d + 0.5).clamp(0.0, 1.0);
        if cov > 0.0 {
            let c = [
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
                1.0,
            ];
            blend(canvas, x + px as i32, y + py as i32, c, cov);
        }
    }
}

/// A rounded chip with centred text, `h` tall; returns its width.
fn chip(
    img: &mut RgbaImage,
    face: &Face,
    label: &str,
    [x, y, h]: [f32; 3],
    bg: Color,
    fg: Color,
) -> f32 {
    let px = h * 0.56;
    let w = face.width(label, px) + h * 0.7;
    rounded_rect(img, [x, y, w, h], h * 0.28, bg);
    text(
        img,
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

/// The 300/100/50/miss counts in a dark panel at top-left `(x, y)`.
fn counts(img: &mut RgbaImage, a: &Assets, sum: &Summary, [x, y]: [f32; 2]) {
    let (cell, h) = (165.0, 116.0);
    rounded_rect(img, [x, y, cell * 4.0, h], 22.0, [0.0, 0.0, 0.0, 0.42]);
    for (i, (label, col)) in JUDGEMENTS.iter().enumerate() {
        let cx = x + cell * (i as f32 + 0.5);
        text(img, &a.heavy, label, [cx, y + 40.0], 26.0, *col, 0);
        let n = sum.counts[i];
        let c = if i == 3 && n == 0 {
            [1.0, 1.0, 1.0, 0.45]
        } else {
            WHITE
        };
        shadowed(img, &a.heavy, &n.to_string(), [cx, y + 96.0], 50.0, c, 0);
        if i > 0 {
            let sx = x + cell * i as f32;
            rounded_rect(
                img,
                [sx - 1.0, y + 22.0, 2.0, h - 44.0],
                1.0,
                [1.0, 1.0, 1.0, 0.12],
            );
        }
    }
}

pub fn draw(sum: &Summary, info: &Info) -> RgbaImage {
    let a = info.assets;
    let mut img = match &info.background {
        Some(bg) => imageops::fast_blur(&cover(bg, W, H), 2.0),
        None => RgbaImage::from_pixel(W, H, Rgba([24, 26, 34, 255])),
    };
    // Darken, more on the left where the text is.
    for (x, _, p) in img.enumerate_pixels_mut() {
        let f = 0.30 + 0.22 * (x as f32 / W as f32);
        for k in 0..3 {
            p[k] = (p[k] as f32 * f) as u8;
        }
    }

    // Player.
    let (ax, ay, size) = (64, 52, 120);
    let name_x = match &info.avatar {
        Some(av) => {
            avatar(&mut img, av, ax, ay, size);
            (ax + size as i32 + 32) as f32
        }
        None => ax as f32,
    };
    shadowed(
        &mut img,
        &a.heavy,
        &sum.player,
        [name_x, 122.0],
        56.0,
        WHITE,
        -1,
    );
    if let Some(r) = info.map_rank {
        let s = format!("#{r} on this map");
        text(
            &mut img,
            &a.body,
            &s,
            [name_x, 164.0],
            28.0,
            [1.0, 1.0, 1.0, 0.7],
            -1,
        );
    }

    // Map.
    let left = 64.0;
    let max_w = 780.0;
    let dim = |k: f32| [1.0, 1.0, 1.0, k];
    let artist = fit(&a.body, info.artist, 32.0, max_w);
    shadowed(
        &mut img,
        &a.body,
        &artist,
        [left, 262.0],
        32.0,
        dim(0.8),
        -1,
    );
    let title = fit(&a.heavy, info.title, 66.0, max_w);
    shadowed(&mut img, &a.heavy, &title, [left, 334.0], 66.0, WHITE, -1);
    let mut version = format!("[{}]", info.version);
    if let Some(st) = sum.stars {
        version = format!("{version}  {st:.2}\u{2605}");
    }
    let version = fit(&a.body, &version, 32.0, max_w);
    shadowed(
        &mut img,
        &a.body,
        &version,
        [left, 384.0],
        32.0,
        dim(0.85),
        -1,
    );

    // Mods, accuracy, combo.
    let (mut x, y, row) = (left, 418.0, 76.0);
    for m in mods::split(&sum.mods) {
        x += mods::draw(&mut img, a, &m, info.clock_rate, [x, y], row) + 8.0;
    }
    if x > left {
        x += 8.0;
    }
    let (ch, cy) = (60.0, y + (row - 60.0) / 2.0);
    let dark = [0.05, 0.06, 0.1, 1.0];
    let acc = format!("{:.2}%", sum.accuracy * 100.0);
    x += chip(&mut img, &a.heavy, &acc, [x, cy, ch], dim(0.92), dark) + 12.0;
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
    chip(&mut img, &a.heavy, &label, [x, cy, ch], bg, WHITE);

    counts(&mut img, a, sum, [left, 528.0]);

    // Rank letter and pp on the right.
    let (letter, col) = rank_display(&sum.rank);
    let rc = [col[0], col[1], col[2], 1.0];
    let cx = 1050.0;
    let size = if letter.len() > 1 { 250.0 } else { 320.0 };
    for (grow, al) in [(1.08, 0.10), (1.04, 0.18)] {
        let c = [col[0], col[1], col[2], al];
        text(
            &mut img,
            &a.heavy,
            letter,
            [cx, 460.0 + 10.0 * grow],
            size * grow,
            c,
            0,
        );
    }
    shadowed(&mut img, &a.heavy, letter, [cx, 460.0], size, rc, 0);
    if let Some(pp) = sum.pp {
        shadowed(
            &mut img,
            &a.heavy,
            &format!("{pp:.0}pp"),
            [cx, 610.0],
            96.0,
            WHITE,
            0,
        );
    }
    img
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

    #[test]
    fn draws_full_size_and_fits_text() {
        let sum = Summary {
            player: "p".into(),
            rank: "SH".into(),
            mods: "HDDT".into(),
            accuracy: 0.98,
            pp: Some(400.0),
            ..Summary::default()
        };
        let assets = Assets::system();
        let info = Info {
            artist: "a",
            title: "t",
            version: "v",
            background: None,
            avatar: None,
            map_rank: Some(1),
            clock_rate: 1.3,
            assets: &assets,
        };
        let img = draw(&sum, &info);
        assert_eq!(img.dimensions(), (W, H));
        let long = "x".repeat(200);
        assert!(
            assets
                .body
                .width(&fit(&assets.body, &long, 40.0, 300.0), 40.0)
                <= 300.0
        );
    }

    /// Visual check: `cargo test -- --ignored sample_thumbnail`, then look at
    /// `debug/thumbnail-sample.png`. Uses cached assets only (no network).
    #[test]
    #[ignore]
    fn sample_thumbnail() {
        let sum = Summary {
            player: "Player".into(),
            rank: "XH".into(),
            mods: "HDDTHR".into(),
            accuracy: 1.0,
            max_combo: 939,
            map_max_combo: Some(939),
            counts: [700, 0, 0, 0],
            stars: Some(9.12),
            pp: Some(812.0),
            ..Summary::default()
        };
        let assets = Assets::load(&mods::split(&sum.mods), true);
        let info = Info {
            artist: "白上フブキ",
            title: "オーバーライド",
            version: "Expert",
            background: None,
            avatar: None,
            map_rank: None,
            clock_rate: 1.3,
            assets: &assets,
        };
        std::fs::create_dir_all("debug").unwrap();
        draw(&sum, &info)
            .save("debug/thumbnail-sample.png")
            .unwrap();
    }
}
