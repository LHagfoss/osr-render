//! The result screen's card: the thumbnail's parts drawn at video resolution,
//! stacked into one premultiplied overlay texture for the GPU, plus where each
//! goes on screen.

use image::RgbaImage;

use super::intro::{self, IntroInfo};
use super::{Info, layers, rect};
use crate::sim::result::{CardPart, Summary};

const PAD: u32 = 2;

/// Overlay texture and the layers in it, for a `width`×`height` video. The
/// 1280×720 design is scaled to the video height and centred horizontally.
pub fn build(
    sum: &Summary,
    info: &Info,
    intro_info: Option<&IntroInfo>,
    width: u32,
    height: u32,
) -> (RgbaImage, Vec<CardPart>) {
    let k = height as f32 / super::H as f32;
    let x_off = (width as f32 - super::W as f32 * k) / 2.0;
    let mut parts = layers(sum, info, k);
    if let Some(ii) = intro_info {
        parts.extend(intro::layers(ii, k));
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
        let r = rect(*part);
        out.push(CardPart {
            part: *part,
            center: [x_off + r[0] * k + w as f32 / 2.0, r[1] * k + h as f32 / 2.0],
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
    }
}
