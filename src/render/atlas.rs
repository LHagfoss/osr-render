//! Glyph atlas: a grid of square cells (printable ASCII) holding a signed
//! distance field of each glyph, R8 (0.5 = the outline, more = inside). The
//! shader turns distance into coverage at the size the glyph is drawn, so text
//! stays sharp both small and large. Digits are vertically centred in cells.
//!
//! Each glyph is rasterized at `OVERSAMPLE`× the cell size, the exact
//! Euclidean distance to the other side is computed there
//! (Felzenszwalb–Huttenlocher), and averaged down to the cell.

use anyhow::{Context, Result};

use crate::font;

pub const CELL: u32 = 128;
/// Distance (in cell texels) that maps to the full 0..1 range around 0.5.
/// Must match `GLYPH_SPREAD` in shader.wgsl.
pub const SPREAD: f32 = 6.0;
const OVERSAMPLE: u32 = 4;

/// 1D squared distance transform of `f` (0 at sites, INF elsewhere).
fn edt_1d(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    let mut k = 0;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q - p) as f32);
            if s <= z[k] && k > 0 {
                k -= 1;
            } else {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = f32::INFINITY;
                break;
            }
        }
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let p = v[k];
        let dq = q as f32 - p as f32;
        *out = dq * dq + f[p];
    }
}

/// Squared distance from every pixel to the nearest pixel where `site` is true.
fn edt(site: &[bool], w: usize, h: usize) -> Vec<f32> {
    const INF: f32 = 1e20;
    let mut grid: Vec<f32> = site.iter().map(|&s| if s { 0.0 } else { INF }).collect();
    let n = w.max(h);
    let (mut f, mut d) = (vec![0.0; n], vec![0.0; n]);
    let (mut v, mut z) = (vec![0usize; n], vec![0.0f32; n + 1]);
    for x in 0..w {
        for y in 0..h {
            f[y] = grid[y * w + x];
        }
        edt_1d(&f[..h], &mut d[..h], &mut v, &mut z);
        for y in 0..h {
            grid[y * w + x] = d[y];
        }
    }
    for y in 0..h {
        f[..w].copy_from_slice(&grid[y * w..(y + 1) * w]);
        edt_1d(&f[..w], &mut d[..w], &mut v, &mut z);
        grid[y * w..(y + 1) * w].copy_from_slice(&d[..w]);
    }
    grid
}

/// The distance field of one glyph cell, `CELL`×`CELL` bytes.
fn glyph_sdf(f: &fontdue::Font, ch: char) -> Vec<u8> {
    let big = (CELL * OVERSAMPLE) as usize;
    let size = (CELL * OVERSAMPLE) as f32 * font::SIZE_IN_CELL;
    let digit_h = f.metrics('0', size).height as i32;
    let baseline = (big as i32 + digit_h) / 2;
    let (m, bitmap) = f.rasterize(ch, size);
    let mut inside = vec![false; big * big];
    // Centre the glyph's advance box in the cell, like the layout code assumes.
    let x0 = (big as i32 - m.advance_width.round() as i32) / 2 + m.xmin;
    let y0 = baseline - m.height as i32 - m.ymin;
    for y in 0..m.height {
        for x in 0..m.width {
            let (dx, dy) = (x0 + x as i32, y0 + y as i32);
            if dx >= 0 && dy >= 0 && (dx as usize) < big && (dy as usize) < big {
                inside[dy as usize * big + dx as usize] = bitmap[y * m.width + x] >= 128;
            }
        }
    }
    let outside: Vec<bool> = inside.iter().map(|b| !b).collect();
    let to_inside = edt(&inside, big, big);
    let to_outside = edt(&outside, big, big);
    let o = OVERSAMPLE as usize;
    let mut out = vec![0u8; (CELL * CELL) as usize];
    for cy in 0..CELL as usize {
        for cx in 0..CELL as usize {
            let mut sum = 0.0;
            for sy in 0..o {
                for sx in 0..o {
                    let i = (cy * o + sy) * big + cx * o + sx;
                    // Positive inside, in hi-res pixels (half-pixel edge correction).
                    sum += if inside[i] {
                        to_outside[i].sqrt() - 0.5
                    } else {
                        0.5 - to_inside[i].sqrt()
                    };
                }
            }
            let d = sum / (o * o) as f32 / OVERSAMPLE as f32;
            let v = (0.5 + d / (2.0 * SPREAD)).clamp(0.0, 1.0);
            out[cy * CELL as usize + cx] = (v * 255.0).round() as u8;
        }
    }
    out
}

/// Returns `(width, height, pixels)`.
pub fn build() -> Result<(u32, u32, Vec<u8>)> {
    let f = font::get()
        .font
        .as_ref()
        .context("no usable font found for HUD text")?;
    let (w, h) = (CELL * font::COLUMNS, CELL * font::ROWS);
    let mut px = vec![0u8; (w * h) as usize];
    let cells: Vec<Vec<u8>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..font::COUNT)
            .map(|i| {
                s.spawn(move || {
                    let ch = char::from(font::FIRST as u8 + i as u8);
                    glyph_sdf(f, ch)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for (i, cell) in cells.iter().enumerate() {
        let (cx, cy) = (
            (i as u32 % font::COLUMNS) * CELL,
            (i as u32 / font::COLUMNS) * CELL,
        );
        for y in 0..CELL {
            let row = &cell[(y * CELL) as usize..((y + 1) * CELL) as usize];
            let at = ((cy + y) * w + cx) as usize;
            px[at..at + CELL as usize].copy_from_slice(row);
        }
    }
    Ok((w, h, px))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edt_measures_distance() {
        // One site in the middle of a 5×1 row.
        let site = [false, false, true, false, false];
        let d = edt(&site, 5, 1);
        assert_eq!(d, vec![4.0, 1.0, 0.0, 1.0, 4.0]);
        // 3×3 with a corner site: the far corner is sqrt(8) away.
        let mut s = [false; 9];
        s[0] = true;
        assert_eq!(edt(&s, 3, 3)[8], 8.0);
    }
}
