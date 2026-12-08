//! Short-form transitions on finished RGBA frames (preset `[edit]`): the video
//! cuts in with a zoom settling to 1x under a fading white flash, and
//! ends with a slow push-in that fades to black. Only frames inside a
//! transition are touched: on the GPU for NV12 output (`render::Post`),
//! else on the CPU here.

/// Length of the cut in at the start (s).
pub const IN_S: f64 = 0.8;
/// Length of the fade out at the end (s).
pub const OUT_S: f64 = 0.6;
/// Extra scale on the first frame of the cut in.
const IN_ZOOM: f64 = 0.18;
/// How long the white flash lasts (s).
const FLASH_S: f64 = 0.22;

/// How one frame is changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Scale about the centre (1 = unchanged).
    pub zoom: f32,
    /// Mix toward white (0..1).
    pub flash: f32,
    /// Mix toward black (0..1).
    pub black: f32,
}

/// The change for frame `i` of `total` at `fps`, or `None` outside the transitions.
pub fn look(i: u64, total: u64, fps: u32) -> Option<Look> {
    let fps = fps as f64;
    let t = i as f64 / fps;
    // Seconds from this frame to the end of the last frame.
    let left = total.saturating_sub(i) as f64 / fps;
    if left <= OUT_S {
        // 0 on the first faded frame, 1 on the last: the video ends on black.
        let p = (1.0 - (left - 1.0 / fps) / (OUT_S - 1.0 / fps)).clamp(0.0, 1.0);
        let e = p * p;
        return Some(Look {
            zoom: (1.0 + 0.06 * e) as f32,
            flash: 0.0,
            black: e as f32,
        });
    }
    if t < IN_S {
        let p = t / IN_S;
        let ease_out = 1.0 - (1.0 - p).powi(3);
        let flash = (1.0 - t / FLASH_S).max(0.0).powi(2) * 0.45;
        return Some(Look {
            zoom: (1.0 + IN_ZOOM * (1.0 - ease_out)) as f32,
            flash: flash as f32,
            black: 0.0,
        });
    }
    None
}

/// Apply `l` to one `w`x`h` RGBA frame in place.
pub fn apply(frame: &mut [u8], w: u32, h: u32, l: Look) {
    let (w, h) = (w as usize, h as usize);
    if l.zoom > 1.0005 {
        let src = frame.to_vec();
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let inv = 1.0 / l.zoom;
        for y in 0..h {
            let sy = (cy + (y as f32 + 0.5 - cy) * inv - 0.5).clamp(0.0, (h - 1) as f32);
            let (y0, fy) = (sy as usize, sy.fract());
            let y1 = (y0 + 1).min(h - 1);
            for x in 0..w {
                let sx = (cx + (x as f32 + 0.5 - cx) * inv - 0.5).clamp(0.0, (w - 1) as f32);
                let (x0, fx) = (sx as usize, sx.fract());
                let x1 = (x0 + 1).min(w - 1);
                let o = (y * w + x) * 4;
                for c in 0..4 {
                    let p = |xx: usize, yy: usize| src[(yy * w + xx) * 4 + c] as f32;
                    let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * fx;
                    let bot = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * fx;
                    frame[o + c] = (top + (bot - top) * fy).round() as u8;
                }
            }
        }
    }
    if l.flash > 0.0 || l.black > 0.0 {
        let keep = 1.0 - l.black;
        for px in frame.as_chunks_mut::<4>().0 {
            for c in &mut px[..3] {
                let v = *c as f32;
                *c = ((v + (255.0 - v) * l.flash) * keep).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_zoomed_with_a_flash_and_settles() {
        let first = look(0, 600, 60).unwrap();
        assert!((first.zoom - 1.18).abs() < 1e-6 && (first.flash - 0.45).abs() < 1e-6);
        // Past the flash, still settling.
        let mid = look(30, 600, 60).unwrap();
        assert_eq!(mid.flash, 0.0);
        assert!(mid.zoom > 1.0 && mid.zoom < 1.01);
        assert_eq!(look(48, 600, 60), None);
        assert_eq!(look(300, 600, 60), None);
    }

    #[test]
    fn ends_on_black() {
        let last = look(599, 600, 60).unwrap();
        assert_eq!(last.black, 1.0);
        let first_out = look(564, 600, 60).unwrap();
        assert_eq!(first_out.black, 0.0);
        assert_eq!(look(563, 600, 60), None);
    }

    #[test]
    fn black_and_flash_mix_colours() {
        let mut f = vec![100, 100, 100, 255];
        apply(
            &mut f,
            1,
            1,
            Look {
                zoom: 1.0,
                flash: 0.5,
                black: 0.0,
            },
        );
        assert_eq!(f, [178, 178, 178, 255]);
        apply(
            &mut f,
            1,
            1,
            Look {
                zoom: 1.0,
                flash: 0.0,
                black: 1.0,
            },
        );
        assert_eq!(f, [0, 0, 0, 255]);
    }

    #[test]
    fn zoom_keeps_the_centre() {
        // 4x1 gradient; zooming 2x shows the middle two pixels stretched.
        let mut f: Vec<u8> = [0u8, 80, 160, 240]
            .iter()
            .flat_map(|&v| [v, v, v, 255])
            .collect();
        apply(
            &mut f,
            4,
            1,
            Look {
                zoom: 2.0,
                flash: 0.0,
                black: 0.0,
            },
        );
        let r: Vec<u8> = f.chunks(4).map(|p| p[0]).collect();
        assert_eq!(r, [60, 100, 140, 180]);
    }
}
