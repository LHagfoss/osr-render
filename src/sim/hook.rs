//! Hook text (preset `[edit] hook_text`): the play's headline numbers in big
//! type over the first seconds of a Short, "1037pp • 99.11% • FC" over
//! "+DTHD • 8.86 stars". It pops in, holds and fades out; times are real
//! (video) milliseconds from the first frame.

use super::keys::shape;
use super::result::Summary;
use super::text::{self, Style};
use super::{Scene, Sprite};

/// How long the text is on screen (video ms), fade out included.
pub const HOOK_MS: f64 = 2200.0;
/// Pop in: scale from `POP_SCALE` to 1 and fade in.
const IN_MS: f64 = 260.0;
const POP_SCALE: f32 = 1.3;
/// Fade (and shrink a little) out at the end.
const OUT_MS: f64 = 380.0;
/// The second line starts this much after the first.
const STAGGER_MS: f64 = 110.0;

/// What to show and from when.
#[derive(Clone, Debug, PartialEq)]
pub struct HookText {
    /// Map time of the video's first frame.
    pub start: f64,
    /// Lines of items; items are separated by a dot.
    pub lines: Vec<Vec<String>>,
}

/// The two lines for a play: pp, accuracy and FC (or misses), then mods and
/// stars. Missing numbers are left out.
pub fn lines(sum: &Summary) -> Vec<Vec<String>> {
    let mut first = Vec::new();
    if let Some(pp) = sum.pp {
        first.push(format!("{}pp", pp.round() as i64));
    }
    first.push(format!("{:.2}%", sum.accuracy * 100.0));
    first.push(match sum.counts[3] {
        0 => "FC".to_string(),
        1 => "1 miss".to_string(),
        n => format!("{n} misses"),
    });
    let mut second = Vec::new();
    if !sum.mods.is_empty() {
        second.push(format!("+{}", sum.mods));
    }
    if let Some(stars) = sum.stars {
        second.push(format!("{stars:.2} stars"));
    }
    let mut out = vec![first];
    if !second.is_empty() {
        out.push(second);
    }
    out
}

/// `(alpha, scale)` of a line `ms` video milliseconds after it starts, or
/// `None` when it is not on screen. `len` is how long it stays.
pub fn anim(ms: f64, len: f64) -> Option<(f32, f32)> {
    if !(0.0..len).contains(&ms) {
        return None;
    }
    let p_in = (ms / IN_MS).clamp(0.0, 1.0) as f32;
    let back = 1.0 - (1.0 - p_in).powi(3);
    let p_out = ((ms - (len - OUT_MS)) / OUT_MS).clamp(0.0, 1.0) as f32;
    let out = p_out * p_out;
    let alpha = p_in.min(1.0) * (1.0 - out);
    let scale = POP_SCALE + (1.0 - POP_SCALE) * back - 0.08 * out;
    Some((alpha, scale))
}

impl Scene {
    pub(super) fn draw_hook(&self, out: &mut Vec<Sprite>, t: f64) {
        let Some(hook) = &self.hook else {
            return;
        };
        let ms = (t - hook.start) / self.mods.clock_rate;
        if !(0.0..HOOK_MS).contains(&ms) {
            return;
        }
        let portrait = self.height > self.width;
        // Text heights relative to the frame's short side.
        let short = self.width.min(self.height);
        let (h1, h2) = if portrait {
            (short * 0.085, short * 0.055)
        } else {
            (short * 0.075, short * 0.048)
        };
        let cx = self.width / 2.0;
        let y0 = self.height * if portrait { 0.3 } else { 0.4 };
        let mut y = y0;
        for (i, items) in hook.lines.iter().enumerate() {
            let h = if i == 0 { h1 } else { h2 };
            let delay = i as f64 * STAGGER_MS;
            // Shrink a line that would not fit 90% of the width.
            let h = h * fit_scale(items, h, self.width * 0.9);
            if let Some((alpha, scale)) = anim(ms - delay, HOOK_MS - delay) {
                line(out, items, [cx, y], h * scale, alpha, i == 0);
            }
            y += if i == 0 {
                h1 * 1.25 + h2 * 0.5
            } else {
                h2 * 1.6
            };
        }
    }
}

/// Width of a line of items at height `h`, pill padding included.
fn line_width(items: &[String], h: f32) -> f32 {
    let f = crate::font::get();
    let text: f32 = items.iter().map(|s| f.width(s, h)).sum();
    text + h * GAP * items.len().saturating_sub(1) as f32 + 2.0 * h * PAD_X
}

/// Scale (<= 1) that makes the line at most `max` px wide.
fn fit_scale(items: &[String], h: f32, max: f32) -> f32 {
    let w = line_width(items, h);
    if w > max { max / w } else { 1.0 }
}

/// Space between items and the pill's side padding, in text heights.
const GAP: f32 = 0.9;
const PAD_X: f32 = 0.55;

/// One centred line of items with dots between them, over a dark pill; the
/// headline's first item (the pp) in gold.
fn line(
    out: &mut Vec<Sprite>,
    items: &[String],
    [cx, y]: [f32; 2],
    h: f32,
    alpha: f32,
    headline: bool,
) {
    let f = crate::font::get();
    let gap = h * GAP;
    let widths: Vec<f32> = items.iter().map(|s| f.width(s, h)).collect();
    let total = widths.iter().sum::<f32>() + gap * items.len().saturating_sub(1) as f32;
    let pad = [h * PAD_X, h * 0.45];
    out.push(shape(
        [cx, y],
        [total / 2.0 + pad[0], h / 2.0 + pad[1]],
        h / 2.0 + pad[1],
        0.0,
        [0.0, 0.0, 0.0, 0.55 * alpha],
    ));
    let mut x = cx - total / 2.0;
    for (i, (s, w)) in items.iter().zip(&widths).enumerate() {
        if i > 0 {
            let r = h * 0.09;
            out.push(shape(
                [x - gap / 2.0, y],
                [r, r],
                r,
                0.0,
                [1.0, 1.0, 1.0, 0.7 * alpha],
            ));
        }
        // Shadow, then the text.
        let off = h * 0.05;
        text::push(
            out,
            s,
            [x, y + off],
            Style::new(h, [0.0, 0.0, 0.0, 0.6 * alpha], -1),
        );
        let color = if headline && i == 0 {
            [1.0, 0.86, 0.35, alpha]
        } else {
            [1.0, 1.0, 1.0, alpha]
        };
        text::push(out, s, [x, y], Style::new(h, color, -1));
        x += w + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(pp: Option<f64>, misses: u32, mods: &str, stars: Option<f64>) -> Summary {
        Summary {
            player: "mrekk".into(),
            mods: mods.into(),
            score: 0,
            accuracy: 0.991_14,
            max_combo: 100,
            map_max_combo: Some(100),
            pp,
            stars,
            counts: [100, 1, 0, misses],
            rank: "S".into(),
        }
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn lines_for_a_play() {
        let cases = [
            (
                sum(Some(1036.6), 0, "DTHD", Some(8.861)),
                vec![s(&["1037pp", "99.11%", "FC"]), s(&["+DTHD", "8.86 stars"])],
            ),
            (
                sum(None, 1, "", Some(6.0)),
                vec![s(&["99.11%", "1 miss"]), s(&["6.00 stars"])],
            ),
            (
                sum(Some(400.2), 3, "", None),
                vec![s(&["400pp", "99.11%", "3 misses"])],
            ),
        ];
        for (input, want) in cases {
            assert_eq!(lines(&input), want);
        }
    }

    #[test]
    fn anim_pops_in_holds_and_fades() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        // (ms, alpha, scale); None = hidden.
        let len = HOOK_MS;
        let cases: [(f64, Option<(f32, f32)>); 7] = [
            (-1.0, None),
            (0.0, Some((0.0, POP_SCALE))),
            (IN_MS / 2.0, Some((0.5, 1.0 + (POP_SCALE - 1.0) * 0.125))),
            (IN_MS, Some((1.0, 1.0))),
            (1000.0, Some((1.0, 1.0))),
            (len - OUT_MS / 2.0, Some((0.75, 1.0 - 0.08 * 0.25))),
            (len, None),
        ];
        for (ms, want) in cases {
            let got = anim(ms, len);
            match (got, want) {
                (None, None) => {}
                (Some((a, s)), Some((wa, ws))) => {
                    assert!(close(a, wa) && close(s, ws), "{ms}: {a} {s}")
                }
                _ => panic!("{ms}: {got:?} vs {want:?}"),
            }
        }
    }
}
