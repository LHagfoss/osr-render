//! Glyph atlas: a grid of square cells (printable ASCII) rasterized from the UI font,
//! R8 coverage. Digits are vertically centred in their cells.

use anyhow::{Context, Result};

use crate::font;

pub const CELL: u32 = 160;

/// Returns `(width, height, pixels)`.
pub fn build() -> Result<(u32, u32, Vec<u8>)> {
    let f = font::get()
        .font
        .as_ref()
        .context("no usable font found for HUD text")?;
    let (w, h) = (CELL * font::COLUMNS, CELL * font::ROWS);
    let mut px = vec![0u8; (w * h) as usize];
    let size = CELL as f32 * font::SIZE_IN_CELL;
    let digit_h = f.metrics('0', size).height as i32;
    let baseline = (CELL as i32 + digit_h) / 2;
    for i in 0..font::COUNT {
        let ch = char::from(font::FIRST as u8 + i as u8);
        let (m, bitmap) = f.rasterize(ch, size);
        let (cx, cy) = (
            (i as u32 % font::COLUMNS) as i32 * CELL as i32,
            (i as u32 / font::COLUMNS) as i32 * CELL as i32,
        );
        // Centre the glyph's advance box in the cell, like the layout code assumes.
        let x0 = cx + (CELL as i32 - m.advance_width.round() as i32) / 2 + m.xmin;
        let y0 = cy + baseline - m.height as i32 - m.ymin;
        for y in 0..m.height {
            for x in 0..m.width {
                let (dx, dy) = (x0 + x as i32, y0 + y as i32);
                if dx < cx || dx >= cx + CELL as i32 || dy < cy || dy >= cy + CELL as i32 {
                    continue;
                }
                px[(dy as u32 * w + dx as u32) as usize] = bitmap[y * m.width + x];
            }
        }
    }
    Ok((w, h, px))
}
