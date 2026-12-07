//! Text layout into glyph sprites, plus "rolling" numbers: when a value changes, each
//! changed character slides up and out while the new one slides in from below,
//! clipped to the line (like an odometer).

use super::{Sprite, kind};
use crate::font;

/// How long one roll takes, in video (real) milliseconds.
pub const ROLL_MS: f64 = 160.0;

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

pub fn width(text: &str, h: f32) -> f32 {
    font::get().width(text, h)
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

fn ease_out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Text that changed from `prev` to `cur`; `p` is the roll progress 0..1 (1 = settled).
/// Characters are matched from the right, so "99x" → "100x" rolls the "1" in and
/// both "9"s over to "0".
pub fn push_rolling(
    out: &mut Vec<Sprite>,
    prev: &str,
    cur: &str,
    p: f32,
    [x, y]: [f32; 2],
    s: Style,
) {
    if p >= 1.0 || prev == cur {
        push(out, cur, [x, y], s);
        return;
    }
    let f = font::get();
    let e = ease_out_cubic(p);
    // Digits are about 0.68 h tall; clip just outside them so a rolling digit
    // vanishes at the line's edge like an odometer.
    let travel = s.h * 0.85;
    let clip = [y - s.h * 0.42, y + s.h * 0.42];
    let cur_chars: Vec<char> = cur.chars().collect();
    let prev_chars: Vec<char> = prev.chars().collect();
    let mut cx = left_edge(cur, x, &s);
    for (i, &ch) in cur_chars.iter().enumerate() {
        let adv = f.advance(ch, s.h);
        let center_x = cx + adv / 2.0;
        cx += adv;
        let from_right = cur_chars.len() - 1 - i;
        let old = prev_chars
            .len()
            .checked_sub(1 + from_right)
            .map(|k| prev_chars[k]);
        if old == Some(ch) {
            out.extend(glyph(ch, [center_x, y], s.h, s.color, [0.0, 0.0]));
            continue;
        }
        let mut c_in = s.color;
        c_in[3] *= e;
        out.extend(glyph(
            ch,
            [center_x, y + travel * (1.0 - e)],
            s.h,
            c_in,
            clip,
        ));
        if let Some(o) = old {
            let mut c_out = s.color;
            c_out[3] *= 1.0 - e;
            out.extend(glyph(o, [center_x, y - travel * e], s.h, c_out, clip));
        }
    }
}

/// A value that changes at known times. `changes` are sorted times (any clock);
/// `roll` is the roll duration on that clock. Returns `(prev_index, cur_index, p)`
/// where indexes point into `changes` (`None` = before the first change).
pub fn roll_state(changes: &[f64], t: f64, roll: f64) -> (Option<usize>, Option<usize>, f32) {
    let n = changes.partition_point(|&c| c <= t);
    let Some(cur) = n.checked_sub(1) else {
        return (None, None, 1.0);
    };
    let p = ((t - changes[cur]) / roll).clamp(0.0, 1.0) as f32;
    (cur.checked_sub(1), Some(cur), p)
}

/// Group digits by thousands with a space: 1234567 → "1 234 567".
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
    fn roll_state_tracks_last_change() {
        let c = [100.0, 200.0];
        assert_eq!(roll_state(&c, 50.0, 10.0), (None, None, 1.0));
        assert_eq!(roll_state(&c, 105.0, 10.0), (None, Some(0), 0.5));
        assert_eq!(roll_state(&c, 300.0, 10.0), (Some(0), Some(1), 1.0));
    }

    #[test]
    fn rolling_only_animates_changed_digits() {
        let s = Style::new(20.0, [1.0; 4], -1);
        let mut out = Vec::new();
        push_rolling(&mut out, "129", "130", 0.5, [0.0, 0.0], s);
        // '1' static; '3' and '0' each have an incoming and an outgoing glyph.
        assert_eq!(out.len(), 5);
        assert_eq!(out.iter().filter(|g| g.params[2] > g.params[1]).count(), 4);
    }
}
