//! The result screen's card: the thumbnail's parts drawn at video resolution,
//! stacked into one premultiplied overlay texture for the GPU, plus where each
//! goes on screen.

use image::RgbaImage;

use super::intro::{self, IntroInfo};
use super::{Info, layers, rect};
use crate::sim::layout::{Aspect, BUTTONS_X, Layout, SAFE};
use crate::sim::result::{CardPart, Part, Summary};

const PAD: u32 = 2;

/// Portrait design width in logical px: the widest result layer (Row, 900)
/// plus margins fits inside the platform overlays.
const PORTRAIT_CARD_W: f32 = 920.0;

/// Portrait intro: left edge inside TikTok's zoom crop plus a 14 ui gap;
/// layers (720 logical px wide) end a gap before TikTok's button column.
fn intro_margin(width: u32) -> f32 {
    let w = width as f32;
    w * SAFE.side + 14.0 * w / 640.0
}

fn intro_k(width: u32, height: u32) -> f32 {
    let w = width as f32;
    ((w * BUTTONS_X - intro_margin(width) - 14.0 * w / 640.0) / 720.0)
        .min(height as f32 * 0.64 / 1052.0)
}

/// Portrait result layers: `PORTRAIT_CARD_W` design units across the part
/// of the width TikTok always shows; returns (scale, left edge).
fn portrait_k(width: u32, height: u32) -> (f32, f32) {
    let w = width as f32;
    (
        ((w * BUTTONS_X - intro_margin(width) - 14.0 * w / 640.0) / PORTRAIT_CARD_W)
            .min(height as f32 * 0.64 / 1000.0),
        intro_margin(width),
    )
}

/// Top-left of a layer in output px on a portrait (9:16) video. Result
/// metadata and counts stack around a rank and pp row, and the
/// player badge sits bottom-left beside the key overlay.
fn portrait_pos(
    part: Part,
    size: (u32, u32),
    layout: &Layout,
    width: u32,
    height: u32,
) -> [f32; 2] {
    let h = height as f32;
    let ph = size.1 as f32;
    let (k, x0) = portrait_k(width, height);
    let y0 = h * 0.46 - 500.0 * k;
    match part {
        Part::Map => [x0, y0],
        Part::Player => [x0, y0 + 196.0 * k],
        Part::Rank => [x0 - 20.0 * k, y0 + 355.0 * k],
        Part::Pp => [x0 + 395.0 * k, y0 + 468.0 * k],
        Part::Score => [x0 + 395.0 * k, y0 + 594.0 * k],
        Part::Row => [x0, y0 + 714.0 * k],
        Part::Counts => [x0, y0 + 824.0 * k],
        // Only the 16:9 HUD uses the cover; it places it itself.
        Part::MapCover => [0.0, 0.0],
        Part::Badge => [layout.combo[0], layout.keys[1] - ph / 2.0],
        Part::IntroBanner | Part::IntroTitle | Part::IntroStats | Part::IntroMeta => {
            let ki = intro_k(width, height);
            let r = intro::portrait_rect(part);
            let dy = h * 0.46 - 526.0 * ki;
            [intro_margin(width), r[1] * ki + dy]
        }
    }
}

/// Compose the settled result layers over artwork for a standalone portrait cover.
pub fn portrait_cover(sum: &Summary, info: &Info, width: u32, height: u32) -> RgbaImage {
    use image::{Rgba, imageops};

    let mut image = match &info.background {
        Some(bg) => imageops::fast_blur(&super::canvas::cover(bg, width, height), 3.0),
        None => RgbaImage::from_pixel(width, height, Rgba([24, 26, 34, 255])),
    };
    for pixel in image.pixels_mut() {
        for channel in &mut pixel.0[..3] {
            *channel = (*channel as f32 * 0.34) as u8;
        }
    }
    let layout = Layout::new(width, height);
    for (part, layer) in layers(sum, info, portrait_k(width, height).0, true) {
        if Part::ALL.contains(&part) {
            let [x, y] = portrait_pos(part, layer.img.dimensions(), &layout, width, height);
            imageops::overlay(&mut image, &layer.img, x.round() as i64, y.round() as i64);
        }
    }
    image
}

/// Overlay texture and the layers in it, for a `width`×`height` video. In
/// 16:9 the 1280×720 design is scaled to the video height and centred
/// horizontally; in 9:16 the layers are rearranged by `portrait_pos`.
pub fn build(
    sum: &Summary,
    info: &Info,
    intro_info: Option<&IntroInfo>,
    layout: &Layout,
    width: u32,
    height: u32,
) -> (RgbaImage, Vec<CardPart>) {
    let portrait = Aspect::of(width, height) == Aspect::Portrait;
    let (k, k_intro) = if portrait {
        (portrait_k(width, height).0, intro_k(width, height))
    } else {
        let k = height as f32 / super::H as f32;
        (k, k)
    };
    let x_off = (width as f32 - super::W as f32 * k) / 2.0;
    let mut parts = layers(sum, info, k, portrait);
    if let Some(ii) = intro_info {
        parts.extend(intro::layers(ii, k_intro, portrait));
    }
    let tw = parts.iter().map(|(_, c)| c.img.width()).max().unwrap_or(1);
    let th: u32 = parts.iter().map(|(_, c)| c.img.height() + PAD).sum();
    let mut atlas = RgbaImage::new(tw, th.max(1));
    let mut out = Vec::new();
    let mut y = 0;
    for (part, c) in &parts {
        let (w, h) = c.img.dimensions();
        for (px, py, p) in c.img.enumerate_pixels() {
            let a = p[3] as u32;
            let pre = |v: u8| ((v as u32 * a + 127) / 255) as u8;
            atlas.put_pixel(
                px,
                y + py,
                image::Rgba([pre(p[0]), pre(p[1]), pre(p[2]), p[3]]),
            );
        }
        let [x, y0] = if portrait {
            portrait_pos(*part, (w, h), layout, width, height)
        } else {
            let r = rect(*part);
            [x_off + r[0] * k, r[1] * k]
        };
        out.push(CardPart {
            part: *part,
            center: [x + w as f32 / 2.0, y0 + h as f32 / 2.0],
            half: [w as f32 / 2.0, h as f32 / 2.0],
            uv: [
                0.0,
                y as f32 / atlas.height() as f32,
                w as f32 / tw as f32,
                (y + h) as f32 / atlas.height() as f32,
            ],
        });
        y += h + PAD;
    }
    (atlas, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thumbnail::Assets;

    #[test]
    fn layers_stack_without_overlap() {
        let assets = Assets::system();
        let info = Info {
            artist: "a",
            title: "t",
            version: "v",
            background: None,
            avatar: None,
            map_rank: None,
            player_rank: None,
            clock_rate: 1.5,
            assets: &assets,
        };
        let sum = Summary {
            player: "p".into(),
            rank: "A".into(),
            ..Summary::default()
        };
        let (atlas, parts) = build(&sum, &info, None, &Layout::new(1920, 1080), 1920, 1080);
        assert_eq!(parts.len(), 8);
        for w in parts.windows(2) {
            assert!(w[0].uv[3] <= w[1].uv[1]);
        }
        assert!(atlas.height() <= 8192);
        // Centred: a 16:9 video has no horizontal offset.
        assert!((parts[0].center[0] - parts[0].half[0] - 40.0 * 1.5).abs() < 0.01);

        // The result layers clear TikTok's overlays. The HUD badge has its own anchor.
        let (_, parts) = build(&sum, &info, None, &Layout::new(1080, 1920), 1080, 1920);
        for p in parts
            .iter()
            .filter(|p| !matches!(p.part, Part::Badge | Part::MapCover))
        {
            let (l, r) = (p.center[0] - p.half[0], p.center[0] + p.half[0]);
            let (t, b) = (p.center[1] - p.half[1], p.center[1] + p.half[1]);
            assert!(
                l >= 1080.0 * SAFE.side && r <= 1080.0 * BUTTONS_X,
                "{:?} x {l}..{r}",
                p.part
            );
            assert!(
                t >= 1920.0 * SAFE.top && b <= 1920.0 * SAFE.caption,
                "{:?} y {t}..{b}",
                p.part
            );
        }
    }
}
