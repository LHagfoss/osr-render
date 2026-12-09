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
/// plus margins spans the video width.
const PORTRAIT_CARD_W: f32 = 1000.0;

/// Portrait intro: left edge inside TikTok's zoom crop plus a 14 ui gap;
/// layers (1112 logical px wide) end a gap before TikTok's button column.
fn intro_margin(width: u32) -> f32 {
    let w = width as f32;
    w * SAFE.side + 14.0 * w / 640.0
}

fn intro_k(width: u32) -> f32 {
    let w = width as f32;
    (w * BUTTONS_X - intro_margin(width) - 14.0 * w / 640.0) / 1112.0
}

/// Portrait result layers: `PORTRAIT_CARD_W` design units across the part
/// of the width TikTok always shows; returns (scale, left edge).
fn portrait_k(width: u32) -> (f32, f32) {
    let w = width as f32;
    (w * (1.0 - 2.0 * SAFE.side) / PORTRAIT_CARD_W, w * SAFE.side)
}

/// Top-left of a layer in output px on a portrait (9:16) video. Result
/// layers stack in one column (rank, pp, score centred; the rest left
/// aligned), the intro stack is centred where the playfield is, and the
/// player badge sits bottom-left beside the key overlay.
fn portrait_pos(part: Part, size: (u32, u32), width: u32, height: u32) -> [f32; 2] {
    let (w, h) = (width as f32, height as f32);
    let (pw, ph) = (size.0 as f32, size.1 as f32);
    let (k, x0) = portrait_k(width);
    let centred = (w - pw) / 2.0;
    // Below TikTok's tabs.
    let y0 = h * SAFE.top;
    match part {
        Part::Rank => [centred, y0 + 30.0 * k],
        Part::Pp => [centred, y0 + 400.0 * k],
        Part::Score => [centred, y0 + 526.0 * k],
        Part::Player => [x0 + 50.0 * k, y0 + 610.0 * k],
        Part::Map => [x0 + 50.0 * k, y0 + 780.0 * k],
        Part::Row => [x0 + 50.0 * k, y0 + 980.0 * k],
        Part::Counts => [x0 + 50.0 * k, y0 + 1090.0 * k],
        // Only the 16:9 HUD uses the cover; it places it itself.
        Part::MapCover => [0.0, 0.0],
        Part::Badge => {
            let l = Layout::new(width, height);
            [l.combo[0], l.keys[1] - ph / 2.0]
        }
        Part::IntroBanner | Part::IntroTitle | Part::IntroStats | Part::IntroMeta => {
            // The intro rects span y 76..710 of 720; centre that block at 43%,
            // left of TikTok's button column.
            let ki = intro_k(width);
            let r = rect(part);
            let dy = h * 0.43 - (76.0 + 710.0) / 2.0 * ki;
            [intro_margin(width), r[1] * ki + dy]
        }
    }
}

/// Overlay texture and the layers in it, for a `width`×`height` video. In
/// 16:9 the 1280×720 design is scaled to the video height and centred
/// horizontally; in 9:16 the layers are rearranged by `portrait_pos`.
pub fn build(
    sum: &Summary,
    info: &Info,
    intro_info: Option<&IntroInfo>,
    width: u32,
    height: u32,
) -> (RgbaImage, Vec<CardPart>) {
    let portrait = Aspect::of(width, height) == Aspect::Portrait;
    let (k, k_intro) = if portrait {
        (portrait_k(width).0, intro_k(width))
    } else {
        let k = height as f32 / super::H as f32;
        (k, k)
    };
    let x_off = (width as f32 - super::W as f32 * k) / 2.0;
    let mut parts = layers(sum, info, k);
    if let Some(ii) = intro_info {
        parts.extend(intro::layers(ii, k_intro));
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
            portrait_pos(*part, (w, h), width, height)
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
        let (atlas, parts) = build(&sum, &info, None, 1920, 1080);
        assert_eq!(parts.len(), 8);
        for w in parts.windows(2) {
            assert!(w[0].uv[3] <= w[1].uv[1]);
        }
        assert!(atlas.height() <= 8192);
        // Centred: a 16:9 video has no horizontal offset.
        assert!((parts[0].center[0] - parts[0].half[0] - 40.0 * 1.5).abs() < 0.01);

        // 9:16: every layer inside the frame and clear of TikTok's top 7% and
        // bottom 20%; the badge is the exception (it is HUD, beside the keys).
        let (_, parts) = build(&sum, &info, None, 1080, 1920);
        for p in parts
            .iter()
            .filter(|p| !matches!(p.part, Part::Badge | Part::MapCover))
        {
            let (l, r) = (p.center[0] - p.half[0], p.center[0] + p.half[0]);
            let (t, b) = (p.center[1] - p.half[1], p.center[1] + p.half[1]);
            assert!(l >= 0.0 && r <= 1080.0, "{:?} x {l}..{r}", p.part);
            assert!(
                t >= 1920.0 * 0.07 && b <= 1920.0 * 0.8,
                "{:?} y {t}..{b}",
                p.part
            );
        }
    }
}
