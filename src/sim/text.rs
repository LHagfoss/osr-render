//! Text layout into glyph sprites, plus lazer-style counters that ease toward
//! each new value (`smoothed`).

use super::{Sprite, kind};
use crate::font;

/// Text style: height `h` (≈ cap height of digits, px), colour and alignment
/// (-1 left edge at x, 0 centred, 1 right edge at x).
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub h: f32,
    pub color: [f32; 4],
    pub align: i32,
}

impl Style {
    pub fn new(h: f32, color: [f32; 4], align: i32) -> Self {
        Self { h, color, align }
    }
}

fn glyph(ch: char, center: [f32; 2], h: f32, color: [f32; 4], clip: [f32; 2]) -> Option<Sprite> {
    let idx = font::index(ch)?;
    if ch == ' ' {
        return None;
    }
    let cell = h * font::SIZE_PER_H / font::SIZE_IN_CELL;
    Some(Sprite {
        center,
        half: [cell / 2.0, cell / 2.0],
        color,
        params: [idx as f32, clip[0], clip[1], 0.0],
        kind: kind::GLYPH,
        rot: 0.0,
        _pad: [0; 2],
    })
}

/// Left edge of `text` laid out with `style` at `x`.
fn left_edge(text: &str, x: f32, s: &Style) -> f32 {
    let w = font::get().width(text, s.h);
    match s.align {
        -1 => x,
        1 => x - w,
        _ => x - w / 2.0,
    }
}

/// `text` cut with "..." so it is at most `max` px wide at height `h`.
pub fn fit(text: &str, h: f32, max: f32) -> String {
    let f = font::get();
    if f.width(text, h) <= max {
        return text.to_string();
    }
    let room = max - f.width("...", h);
    let mut w = 0.0;
    let mut out = String::new();
    for ch in text.chars() {
        w += f.advance(ch, h);
        if w > room {
            break;
        }
        out.push(ch);
    }
    format!("{}...", out.trim_end())
}

/// Static text.
pub fn push(out: &mut Vec<Sprite>, text: &str, [x, y]: [f32; 2], s: Style) {
    let f = font::get();
    let mut cx = left_edge(text, x, &s);
    for ch in text.chars() {
        let adv = f.advance(ch, s.h);
        out.extend(glyph(ch, [cx + adv / 2.0, y], s.h, s.color, [0.0, 0.0]));
        cx += adv;
    }
}

/// The value a lazer-style rolling counter shows at `t`: after each change it
/// eases exponentially (time constant `tau`, same clock as `changes`) toward
/// the new value, so a burst of changes reads as one smooth count instead of
/// digits that never settle. `value(i)` is the value after change `i`;
/// `initial` the value before the first.
pub fn smoothed(
    changes: &[f64],
    initial: f64,
    value: impl Fn(usize) -> f64,
    t: f64,
    tau: f64,
) -> f64 {
    let n = changes.partition_point(|&c| c <= t);
    if n == 0 {
        return initial;
    }
    let mut shown = value(n - 1);
    for i in (0..n).rev() {
        let age = t - changes[i];
        if age > tau * 8.0 {
            break;
        }
        let before = if i == 0 { initial } else { value(i - 1) };
        shown -= (value(i) - before) * (-age / tau).exp();
    }
    shown
}

pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1 000");
        assert_eq!(grouped(48_997_833), "48 997 833");
    }

    #[test]
    fn smoothed_eases_to_each_new_value() {
        let t = [0.0, 100.0];
        let v = |i: usize| [10.0, 30.0][i];
        assert_eq!(smoothed(&t, 0.0, v, -1.0, 50.0), 0.0);
        // Right at a change nothing has moved yet; long after it has settled.
        assert!((smoothed(&t, 0.0, v, 0.0, 50.0) - 0.0).abs() < 1e-9);
        assert!(
            (smoothed(&t, 0.0, v, 99.0, 50.0) - 10.0 * (1.0 - (-99.0f64 / 50.0).exp())).abs()
                < 1e-9
        );
        assert!((smoothed(&t, 0.0, v, 2000.0, 50.0) - 30.0).abs() < 1e-6);
    }
}
