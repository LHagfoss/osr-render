//! CPU drawing in logical 1280×720 coordinates onto an image at any scale:
//! pixel = (logical - origin) × k. Layers for the video's result screen are
//! small canvases with their own origin; the thumbnail is one full canvas.
//! Blending is proper straight-alpha "over", so transparent layers work.

use image::{RgbaImage, imageops};

use super::assets::Face;

pub type Color = [f32; 4];

pub struct Canvas {
    pub img: RgbaImage,
    /// Output pixels per logical pixel.
    pub k: f32,
    /// Logical position of the image's top-left corner.
    pub origin: [f32; 2],
}

impl Canvas {
    /// A transparent canvas covering the logical rect `[x, y, w, h]` at scale `k`.
    pub fn new([x, y, w, h]: [f32; 4], k: f32) -> Canvas {
        let (pw, ph) = ((w * k).ceil().max(1.0), (h * k).ceil().max(1.0));
        Canvas {
            img: RgbaImage::new(pw as u32, ph as u32),
            k,
            origin: [x, y],
        }
    }

    fn px(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [(x - self.origin[0]) * self.k, (y - self.origin[1]) * self.k]
    }

    /// Composite colour `c` with coverage `cover` over pixel `(x, y)`.
    pub fn blend(&mut self, x: i32, y: i32, c: Color, cover: f32) {
        if x < 0 || y < 0 || x >= self.img.width() as i32 || y >= self.img.height() as i32 {
            return;
        }
        let a = (c[3] * cover).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let p = self.img.get_pixel_mut(x as u32, y as u32);
        let da = p[3] as f32 / 255.0;
        let oa = a + da * (1.0 - a);
        for k in 0..3 {
            let d = p[k] as f32 / 255.0;
            let v = (c[k] * a + d * da * (1.0 - a)) / oa;
            p[k] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        p[3] = (oa * 255.0).round() as u8;
    }

    /// Filled, anti-aliased rounded rectangle (logical top-left, size, radius).
    pub fn rounded_rect(&mut self, [x, y, w, h]: [f32; 4], r: f32, c: Color) {
        let [x, y] = self.px([x, y]);
        let (w, h, r) = (w * self.k, h * self.k, r * self.k);
        let r = r.min(w / 2.0).min(h / 2.0);
        for py in y.floor() as i32..(y + h).ceil() as i32 {
            for px in x.floor() as i32..(x + w).ceil() as i32 {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                let dx = (x + r - fx).max(fx - (x + w - r)).max(0.0);
                let dy = (y + r - fy).max(fy - (y + h - r)).max(0.0);
                let d = (dx * dx + dy * dy).sqrt() - r;
                let ex = (fx - x).min(x + w - fx).clamp(0.0, 1.0);
                let ey = (fy - y).min(y + h - fy).clamp(0.0, 1.0);
                let cover = (0.5 - d).clamp(0.0, 1.0) * ex * ey;
                if cover > 0.0 {
                    self.blend(px, py, c, cover);
                }
            }
        }
    }

    /// Text with its baseline at logical `y`; `align` -1 left, 0 centre, 1 right.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        face: &Face,
        s: &str,
        [x, y]: [f32; 2],
        size: f32,
        c: Color,
        align: i32,
    ) {
        let w = face.width(s, size);
        let lx = match align {
            -1 => x,
            1 => x - w,
            _ => x - w / 2.0,
        };
        let [mut cx, by] = self.px([lx, y]);
        let px = size * self.k;
        for ch in s.chars() {
            let Some(f) = face.font_for(ch) else { return };
            let (m, bitmap) = f.rasterize(ch, px);
            let left = cx.round() as i32 + m.xmin;
            let top = by.round() as i32 - m.ymin - m.height as i32;
            for gy in 0..m.height {
                for gx in 0..m.width {
                    let a = bitmap[gy * m.width + gx] as f32 / 255.0;
                    if a > 0.0 {
                        self.blend(left + gx as i32, top + gy as i32, c, a);
                    }
                }
            }
            cx += m.advance_width;
        }
    }

    /// Text with a soft dark shadow so it reads on any background.
    pub fn shadowed(
        &mut self,
        face: &Face,
        s: &str,
        at: [f32; 2],
        size: f32,
        c: Color,
        align: i32,
    ) {
        let off = (size / 22.0).max(2.0);
        let shadow = [0.0, 0.0, 0.0, 0.55 * c[3]];
        self.text(face, s, [at[0] + off, at[1] + off], size, shadow, align);
        self.text(face, s, at, size, c, align);
    }

    /// Text over a soft shadow (spread in a small ring and nudged down)
    /// instead of a hard offset copy.
    pub fn soft_shadowed(
        &mut self,
        face: &Face,
        s: &str,
        at: [f32; 2],
        size: f32,
        c: Color,
        align: i32,
    ) {
        let r = (size * 0.07).max(1.0);
        let dy = size * 0.05;
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::TAU / 8.0;
            let p = [at[0] + r * a.cos(), at[1] + dy + r * a.sin()];
            self.text(face, s, p, size, [0.0, 0.0, 0.0, 0.09 * c[3]], align);
        }
        let core = [0.0, 0.0, 0.0, 0.22 * c[3]];
        self.text(face, s, [at[0], at[1] + dy], size, core, align);
        self.text(face, s, at, size, c, align);
    }

    /// `tex` scaled into the logical rect, its colour multiplied by `tint`
    /// (osu! textures are white so they can be tinted).
    pub fn blit(&mut self, tex: &RgbaImage, [x, y, w, h]: [f32; 4], tint: Color) {
        let [x, y] = self.px([x, y]);
        let (w, h) = (w * self.k, h * self.k);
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
                self.blend(ox + px as i32, oy + py as i32, c, a);
            }
        }
    }

    /// A circular crop of `img`, `size` logical px across, at top-left `(x, y)`,
    /// with a white ring.
    pub fn avatar(&mut self, img: &image::DynamicImage, [x, y]: [f32; 2], size: f32) {
        let ring = (size * 0.035).max(1.5);
        self.rounded_rect(
            [x - ring, y - ring, size + 2.0 * ring, size + 2.0 * ring],
            size / 2.0 + ring,
            [1.0, 1.0, 1.0, 0.9],
        );
        let ps = (size * self.k).round().max(1.0) as u32;
        let a = cover(img, ps, ps);
        let r = ps as f32 / 2.0;
        let [ox, oy] = self.px([x, y]);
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
                self.blend(
                    ox.round() as i32 + px as i32,
                    oy.round() as i32 + py as i32,
                    c,
                    cov,
                );
            }
        }
    }

    /// Scale-and-crop `img` into a rounded rectangle with a subtle bottom
    /// gradient and a thin light border.
    pub fn rounded_image(&mut self, img: &image::DynamicImage, [x, y, w, h]: [f32; 4], r: f32) {
        let [ox, oy] = self.px([x, y]);
        let (pw, ph, pr) = (w * self.k, h * self.k, r * self.k);
        let pr = pr.min(pw / 2.0).min(ph / 2.0);
        let (tw, th) = (pw.round().max(1.0) as u32, ph.round().max(1.0) as u32);
        let cropped = cover(img, tw, th);
        let (ix, iy) = (ox.round() as i32, oy.round() as i32);
        let border = (1.5 * self.k).max(1.0);
        for (px, py, p) in cropped.enumerate_pixels() {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            let dx = (pr - fx).max(fx - (tw as f32 - pr)).max(0.0);
            let dy = (pr - fy).max(fy - (th as f32 - pr)).max(0.0);
            let d = (dx * dx + dy * dy).sqrt() - pr;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            // Subtle dark vignette at the bottom and top edges so overlaid pills pop.
            let v = fy / th as f32;
            let shade = 0.88 - 0.28 * v * v - 0.12 * (1.0 - v).powi(3);
            let mut rgb = [
                p[0] as f32 / 255.0 * shade,
                p[1] as f32 / 255.0 * shade,
                p[2] as f32 / 255.0 * shade,
            ];
            // Thin subtle inner border.
            if d > -border {
                let b = ((d + border) / border).clamp(0.0, 1.0) * 0.22;
                for ch in &mut rgb {
                    *ch = *ch * (1.0 - b) + b;
                }
            }
            self.blend(
                ix + px as i32,
                iy + py as i32,
                [rgb[0], rgb[1], rgb[2], 1.0],
                cov,
            );
        }
    }
}

/// Scale and crop `img` to cover `w`×`h` pixels.
pub fn cover(img: &image::DynamicImage, w: u32, h: u32) -> RgbaImage {
    let s = (w as f32 / img.width() as f32).max(h as f32 / img.height() as f32);
    let (sw, sh) = (
        (img.width() as f32 * s).ceil() as u32,
        (img.height() as f32 * s).ceil() as u32,
    );
    let scaled = imageops::resize(&img.to_rgba8(), sw, sh, imageops::FilterType::Triangle);
    imageops::crop_imm(&scaled, (sw - w) / 2, (sh - h) / 2, w, h).to_image()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn over_blend_on_transparent_keeps_colour() {
        let mut c = Canvas::new([10.0, 10.0, 4.0, 4.0], 2.0);
        assert_eq!(c.img.dimensions(), (8, 8));
        c.blend(0, 0, [1.0, 0.0, 0.0, 1.0], 0.5);
        let p = c.img.get_pixel(0, 0);
        assert_eq!((p[0], p[1], p[3]), (255, 0, 128));
        c.blend(0, 0, [1.0, 0.0, 0.0, 1.0], 1.0);
        assert_eq!(c.img.get_pixel(0, 0)[3], 255);
    }
}
