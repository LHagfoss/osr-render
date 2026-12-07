//! A 1280×720 JPG thumbnail for a render: the map background, the player's
//! avatar and name, the map, mods, accuracy, misses, the rank letter and pp.
//! Drawn on the CPU with the UI font; no GPU needed.

use std::path::Path;

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage, imageops};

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

fn font() -> Option<&'static fontdue::Font> {
    crate::font::get().font.as_ref()
}

/// Width of `text` at font size `px`.
pub fn text_width(text: &str, px: f32) -> f32 {
    font().map_or(0.0, |f| {
        text.chars().map(|ch| f.metrics(ch, px).advance_width).sum()
    })
}

/// `text` cut with "..." to fit `max` pixels.
fn fit(text: &str, px: f32, max: f32) -> String {
    if text_width(text, px) <= max {
        return text.to_string();
    }
    let mut s: String = text.to_string();
    while !s.is_empty() && text_width(&format!("{s}..."), px) > max {
        s.pop();
    }
    format!("{}...", s.trim_end())
}

/// Text with its baseline at `y`; `align` -1 left, 0 centre, 1 right of `x`.
fn text(img: &mut RgbaImage, s: &str, [x, y]: [f32; 2], px: f32, c: Color, align: i32) {
    let Some(f) = font() else { return };
    let w = text_width(s, px);
    let mut cx = match align {
        -1 => x,
        1 => x - w,
        _ => x - w / 2.0,
    };
    for ch in s.chars() {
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

/// Text with a soft dark shadow so it reads on any background.
fn shadowed(img: &mut RgbaImage, s: &str, at: [f32; 2], px: f32, c: Color, align: i32) {
    let off = (px / 22.0).max(2.0);
    text(
        img,
        s,
        [at[0] + off, at[1] + off],
        px,
        [0.0, 0.0, 0.0, 0.55 * c[3]],
        align,
    );
    text(img, s, at, px, c, align);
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

/// A rounded chip with centred text; returns its width.
fn chip(img: &mut RgbaImage, label: &str, x: f32, y: f32, bg: Color, fg: Color) -> f32 {
    let px = 40.0;
    let w = text_width(label, px) + 44.0;
    rounded_rect(img, [x, y, w, 64.0], 18.0, bg);
    text(img, label, [x + w / 2.0, y + 46.0], px, fg, 0);
    w
}

pub fn draw(sum: &Summary, info: &Info) -> RgbaImage {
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
    let (ax, ay, size) = (64, 56, 120);
    let name_x = match &info.avatar {
        Some(a) => {
            avatar(&mut img, a, ax, ay, size);
            (ax + size as i32 + 32) as f32
        }
        None => ax as f32,
    };
    shadowed(&mut img, &sum.player, [name_x, 128.0], 58.0, WHITE, -1);
    if let Some(r) = info.map_rank {
        let s = format!("#{r} on this map");
        text(
            &mut img,
            &s,
            [name_x, 172.0],
            28.0,
            [1.0, 1.0, 1.0, 0.7],
            -1,
        );
    }

    // Map.
    let left = 64.0;
    let max_w = 760.0;
    let artist = fit(info.artist, 32.0, max_w);
    shadowed(
        &mut img,
        &artist,
        [left, 300.0],
        32.0,
        [1.0, 1.0, 1.0, 0.8],
        -1,
    );
    let title = fit(info.title, 70.0, max_w);
    shadowed(&mut img, &title, [left, 375.0], 70.0, WHITE, -1);
    let mut version = format!("[{}]", info.version);
    if let Some(st) = sum.stars {
        version = format!("{version}  {st:.2}*");
    }
    let version = fit(&version, 34.0, max_w);
    shadowed(
        &mut img,
        &version,
        [left, 428.0],
        34.0,
        [1.0, 1.0, 1.0, 0.85],
        -1,
    );

    // Chips: mods, accuracy, misses.
    let dark = [0.05, 0.06, 0.1, 1.0];
    let mut x = left;
    let y = 500.0;
    if !sum.mods.is_empty() {
        x += chip(
            &mut img,
            &format!("+{}", sum.mods),
            x,
            y,
            [1.0, 0.4, 0.67, 0.95],
            WHITE,
        ) + 16.0;
    }
    let acc = format!("{:.2}%", sum.accuracy * 100.0);
    x += chip(&mut img, &acc, x, y, [1.0, 1.0, 1.0, 0.92], dark) + 16.0;
    let (miss, bg) = match sum.counts[3] {
        0 if sum.map_max_combo.is_none_or(|m| sum.max_combo + 3 >= m) => {
            ("FC".to_string(), [0.45, 0.85, 0.45, 0.95])
        }
        0 => (format!("{}x", sum.max_combo), [0.35, 0.65, 1.0, 0.95]),
        n => (format!("{n} miss"), [1.0, 0.35, 0.35, 0.95]),
    };
    chip(&mut img, &miss, x, y, bg, WHITE);

    // Rank letter and pp on the right.
    let (letter, col) = rank_display(&sum.rank);
    let rc = [col[0], col[1], col[2], 1.0];
    let cx = 1040.0;
    for (grow, a) in [(1.08, 0.10), (1.04, 0.18)] {
        text(
            &mut img,
            letter,
            [cx, 470.0 + 10.0 * grow],
            340.0 * grow,
            [col[0], col[1], col[2], a],
            0,
        );
    }
    shadowed(&mut img, letter, [cx, 470.0], 340.0, rc, 0);
    if let Some(pp) = sum.pp {
        shadowed(&mut img, &format!("{pp:.0}pp"), [cx, 620.0], 96.0, WHITE, 0);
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
            accuracy: 0.98,
            pp: Some(400.0),
            ..Summary::default()
        };
        let info = Info {
            artist: "a",
            title: "t",
            version: "v",
            background: None,
            avatar: None,
            map_rank: Some(1),
        };
        let img = draw(&sum, &info);
        assert_eq!(img.dimensions(), (W, H));
        let long = "x".repeat(200);
        assert!(text_width(&fit(&long, 40.0, 300.0), 40.0) <= 300.0);
    }
}
