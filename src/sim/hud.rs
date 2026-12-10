//! Judgement popups, the minimal HUD (combo, score, accuracy with the live
//! rank, pp, the player badge and the running 300/100/50/miss) and the cursor.

use super::judge::{EventKind, Hit};
use super::layout::MapCardPos;
use super::result::{Part, rank_display};
use super::text::{self, Style};
use super::{Scene, Sprite, cursor, kind, push_text, score};
use crate::font;
use crate::skin::tex;

/// How long a 300/100/50/miss popup stays on screen, real ms.
const POPUP_MS: f64 = 800.0;

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}
/// Cursor trail: one sprite per step, each fading over `TRAIL_MS` (map ms).
const TRAIL_MS: f64 = 80.0;
/// Time constant of the score/accuracy/pp counters, real ms.
const COUNTER_TAU_MS: f64 = 90.0;
const TRAIL_STEP_MS: f64 = 4.0;
/// lazer's `OsuColour.ForHitResult` for Great, Ok, Meh and Miss.
pub const JUDGEMENT_COLORS: [(&str, [f32; 3]); 4] = [
    ("300", [0.4, 0.8, 1.0]),
    ("100", [0.533, 0.702, 0.0]),
    ("50", [1.0, 0.8, 0.133]),
    ("miss", [0.929, 0.067, 0.129]),
];

impl Scene {
    pub(super) fn draw_judgements(&self, out: &mut Vec<Sprite>, t: f64) {
        if !self.look.judgements {
            return;
        }
        let ev = &self.judgements.events;
        // Popup timings are real (video) ms, so DT does not rush them.
        let rate = self.mods.clock_rate;
        let first = ev.partition_point(|e| e.t < t - POPUP_MS * rate);
        for e in &ev[first..] {
            if e.t > t {
                break;
            }
            let EventKind::Object(hit) = e.kind else {
                continue;
            };
            if hit == Hit::Great && !self.look.show_300 {
                continue;
            }
            let age = (t - e.t) / rate;
            // Fade in quickly, hold, fade out over the last 200 ms.
            let alpha = ((age / 60.0).min(1.0) * ((POPUP_MS - age) / 200.0).clamp(0.0, 1.0)) as f32;
            let pop = ease_out((age / 180.0).min(1.0) as f32);
            let mut c = self.px(e.pos);
            let (slot, scale, rot) = if hit == Hit::Miss {
                // Misses drop a little and tilt; the tilt direction depends on the object.
                c[1] += (age / POPUP_MS) as f32 * 16.0 * self.pf.scale;
                let tilt = if e.obj % 2 == 0 { 0.12 } else { -0.12 };
                (tex::HIT0, 1.4 - 0.4 * pop, tilt * pop)
            } else {
                let slot = match hit {
                    Hit::Great => tex::HIT300,
                    Hit::Ok => tex::HIT100,
                    _ => tex::HIT50,
                };
                (slot, 0.75 + 0.25 * pop, 0.0)
            };
            let s = self.pf.scale * 0.6 * self.look.judgement_size * scale;
            match self.tex(slot, c, s, [1.0, 1.0, 1.0, alpha], rot) {
                Some(sp) => out.push(sp),
                None => {
                    let (text, col) = match hit {
                        Hit::Great => ("300", [0.4, 0.8, 1.0]),
                        Hit::Ok => ("100", [0.4, 1.0, 0.4]),
                        Hit::Meh => ("50", [1.0, 0.75, 0.3]),
                        Hit::Miss => ("x", [1.0, 0.25, 0.25]),
                    };
                    let h =
                        self.radius_osu * self.pf.scale * 0.9 * self.look.judgement_size * scale;
                    push_text(out, text, c, h, [col[0], col[1], col[2], alpha]);
                }
            }
        }
    }

    /// HUD text with a soft shadow. The style height is in 768p units.
    pub(super) fn hud_text(&self, out: &mut Vec<Sprite>, s: &str, at: [f32; 2], mut style: Style) {
        style.h *= self.ui;
        soft_shadow(out, s, at, style.h, style.align, style.color[3]);
        style.color[3] *= 0.95;
        text::push(out, s, at, style);
    }

    pub(super) fn draw_hud(&self, out: &mut Vec<Sprite>, t: f64, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        if self.look.edge_shade && self.layout.map_card.is_some() {
            self.draw_edge_shade(out, alpha);
        }
        let ui = self.ui;
        let rate = self.mods.clock_rate;
        // Counters ease toward new values like lazer's rolling counters.
        let tau = COUNTER_TAU_MS * rate;
        let n = self.event_t.partition_point(|&e| e <= t);
        let cur = n
            .checked_sub(1)
            .map_or_else(Default::default, |i| self.judgements.states[i]);
        if self.look.combo {
            // The combo changes at once, with a small pop when it goes up.
            let h = 44.0;
            let age = n
                .checked_sub(1)
                .map_or(f64::MAX, |i| (t - self.event_t[i]) / rate);
            let up = n >= 2 && cur.combo > self.judgements.states[n - 2].combo;
            let pop = if up {
                1.0 + 0.1 * (-age / 70.0).exp() as f32
            } else {
                1.0
            };
            self.hud_text(
                out,
                &format!("{}x", cur.combo),
                self.layout.combo,
                Style::new(h * pop, [1.0, 1.0, 1.0, alpha], -1),
            );
        }
        let [right, mut y] = self.layout.stats;
        if self.look.score {
            let h = 34.0;
            let v = |i: usize| self.score.get(i).copied().unwrap_or(0) as f64;
            let shown = text::smoothed(&self.event_t, 0.0, v, t, tau)
                .round()
                .max(0.0) as u64;
            self.hud_text(
                out,
                &text::grouped(shown),
                [right, y + h * ui / 2.0],
                Style::new(h, [1.0, 1.0, 1.0, alpha], 1),
            );
            y += h * ui + 6.0 * ui;
        }
        let mut accuracy_pie = None;
        if self.look.accuracy {
            let h = 22.0;
            let v = |i: usize| self.judgements.states[i].accuracy(self.lazer) * 100.0;
            let shown = text::smoothed(&self.event_t, 100.0, v, t, tau);
            let acc = format!("{shown:.2}%");
            let cy = y + h * ui / 2.0;
            self.hud_text(
                out,
                &acc,
                [right, cy],
                Style::new(h, [1.0, 1.0, 1.0, alpha], 1),
            );
            let silver = self.mods.hidden || self.mods.flashlight;
            let rank = score::rank(cur.accuracy(self.lazer), cur.misses, silver);
            let rank = if n == 0 {
                if silver { "XH" } else { "X" }
            } else {
                rank
            };
            let edge = right - font::get().width(&acc, h * ui) - 8.0 * ui;
            let icon = tex::RANK_NAMES
                .iter()
                .position(|&name| name == rank)
                .and_then(|index| {
                    let slot = tex::RANKS + index;
                    let [w, h] = self.region(slot)?.size;
                    let scale = ui * (32.0 / w).min(20.0 / h);
                    self.tex(
                        slot,
                        [edge - w * scale / 2.0, cy],
                        scale,
                        [1.0, 1.0, 1.0, alpha],
                        0.0,
                    )
                });
            if self.layout.aspect == super::layout::Aspect::Landscape {
                let rank_width = icon.as_ref().map_or(24.0 * ui, |icon| 2.0 * icon.half[0]);
                accuracy_pie = Some([edge - rank_width - 15.0 * ui, cy]);
            }
            if let Some(icon) = icon {
                out.push(icon);
            } else {
                let (letter, [r, g, b]) = rank_display(rank);
                text::push(
                    out,
                    letter,
                    [edge, cy],
                    Style::new(17.0 * ui, [r, g, b, alpha], 1),
                );
            }
            y += h * ui + 4.0 * ui;
        }
        if self.look.pp
            && let Some(&(last_t, final_pp)) = self.pp.last()
        {
            let h = 19.0;
            let shown = if t >= last_t {
                final_pp
            } else {
                text::smoothed(&self.pp_t, 0.0, |i| self.pp[i].1, t, tau)
            };
            self.hud_text(
                out,
                &format!("{shown:.0}pp"),
                [right, y + h * ui / 2.0],
                Style::new(h, [1.0, 1.0, 1.0, alpha], 1),
            );
            y += (h + 4.0) * ui;
        }
        self.draw_progress(out, t, alpha, y, accuracy_pie);
        // Portrait: map title block in the top band.
        if let Some([x, mut y]) = self.layout.info {
            let map = &self.map;
            // Room up to the score column (widest score: 7 digits at 34 px).
            let score_w = font::get().width("0 000 000", 34.0 * ui);
            let max_w = self.layout.stats[0] - score_w - 24.0 * ui - x;
            let mut diff = format!("[{}]", map.version);
            if let Some(s) = self.stars {
                diff.push_str(&format!("  {s:.2}*"));
            }
            if !self.mods.acronyms.is_empty() {
                diff.push_str(&format!("  +{}", self.mods.acronyms));
            }
            let lines = [
                (map.title.clone(), 30.0, 1.0),
                (map.artist.clone(), 17.0, 0.82),
                (diff, 19.0, 0.65),
                (format!("mapped by {}", map.creator), 14.0, 0.48),
            ];
            for (s, h, grey) in lines {
                let s = text::fit(&s, h * ui, max_w);
                self.hud_text(
                    out,
                    &s,
                    [x, y + h * ui / 2.0],
                    Style::new(h, [grey, grey, grey, alpha], -1),
                );
                y += h * ui * 1.25;
            }
        }
        // 16:9 map card: top-centre, top-left with the player badge under
        // it, or bottom-right under the counts.
        let ui = self.ui;
        let mut counts = self.layout.counts;
        let mut badge_dy = 0.0;
        if self.look.map_card
            && let Some([right, bottom]) = self.layout.map_card
        {
            let m = self.width - right;
            let [w, h] = self.map_card_size();
            let top_left = match self.look.map_card_pos {
                MapCardPos::TopLeft => [m, m],
                MapCardPos::TopCenter => [(self.width - w) / 2.0, m],
                MapCardPos::BottomRight => [right - w, bottom - h],
            };
            self.draw_map_card(out, top_left, alpha);
            match self.look.map_card_pos {
                MapCardPos::TopLeft => badge_dy = top_left[1] + h + 4.0 * ui,
                MapCardPos::TopCenter => {}
                MapCardPos::BottomRight => counts[1] = top_left[1] - 6.0 * ui - 17.0 * ui / 2.0,
            }
        }
        // Player avatar and name, top-left (pre-drawn into the overlay
        // texture), drawn a little smaller with its top-left corner kept.
        if let Some(c) = self.card.iter().find(|c| c.part == Part::Badge) {
            let k = BADGE_SCALE;
            let center = [
                c.center[0] - c.half[0] * (1.0 - k),
                c.center[1] - c.half[1] * (1.0 - k) + badge_dy,
            ];
            out.push(super::result::overlay(c, center, k, alpha));
        }
        if self.look.keys {
            self.draw_counts(out, cur, counts, alpha);
        }
    }

    /// Soft dark gradients along the top and bottom edges, so the HUD reads
    /// on bright backgrounds without boxes; darkest at the edge.
    fn draw_edge_shade(&self, out: &mut Vec<Sprite>, alpha: f32) {
        let (w, h) = (self.width, self.height);
        for (depth, max_a, dir) in [(0.2 * h, 0.5, 1.0), (0.16 * h, 0.4, -1.0)] {
            let y = if dir > 0.0 {
                depth / 2.0
            } else {
                h - depth / 2.0
            };
            let mut s = super::keys::shape(
                [w / 2.0, y],
                [w / 2.0, depth / 2.0],
                0.0,
                0.0,
                [0.0, 0.0, 0.0, max_a * alpha],
            );
            s.params[2] = dir;
            out.push(s);
        }
    }

    /// The map card's text lines: `(text, size, grey)`, already fitted.
    fn map_card_lines(&self) -> Vec<(String, f32, f32)> {
        let ui = self.ui;
        let map = &self.map;
        let mut diff = format!("[{}]", map.version);
        if let Some(s) = self.stars {
            diff.push_str(&format!("  {s:.2}*"));
        }
        if !self.mods.acronyms.is_empty() {
            diff.push_str(&format!("  +{}", self.mods.acronyms));
        }
        if let Some(pp) = self.ss_pp {
            diff.push_str(&format!("  SS {pp:.0}pp"));
        }
        let max_w = self.width * 0.3;
        [
            (map.title.clone(), 17.0, 1.0),
            (diff, 13.0, 0.78),
            (
                format!("{} - mapped by {}", map.artist, map.creator),
                11.0,
                0.55,
            ),
        ]
        .into_iter()
        .map(|(s, h, grey)| (text::fit(&s, h * ui, max_w), h, grey))
        .collect()
    }

    const CARD_PAD: f32 = 6.0;

    /// Text block height (no trailing line gap).
    fn map_card_inner_h(&self, lines: &[(String, f32, f32)]) -> f32 {
        let ui = self.ui;
        lines.iter().map(|(_, h, _)| h * ui * 1.25).sum::<f32>() - 0.25 * 11.0 * ui
    }

    /// `[w, h]` of the map card panel in output px.
    fn map_card_size(&self) -> [f32; 2] {
        let ui = self.ui;
        let lines = self.map_card_lines();
        let f = font::get();
        let text_w = lines
            .iter()
            .map(|(s, h, _)| f.width(s, h * ui))
            .fold(0.0, f32::max);
        let inner_h = self.map_card_inner_h(&lines);
        let has_cover = self.card.iter().any(|c| c.part == Part::MapCover);
        let cover_w = if has_cover { inner_h + 8.0 * ui } else { 0.0 };
        let pad = Self::CARD_PAD * ui;
        [text_w + cover_w + 2.0 * pad, inner_h + 2.0 * pad]
    }

    /// Cover art, then left-aligned title, `[diff]  stars  +mods  SS pp` and
    /// `artist - mapped by` in a soft rounded panel at `[left, top]`.
    fn draw_map_card(&self, out: &mut Vec<Sprite>, [left, top]: [f32; 2], alpha: f32) {
        let ui = self.ui;
        let lines = self.map_card_lines();
        let inner_h = self.map_card_inner_h(&lines);
        let pad = Self::CARD_PAD * ui;
        let mut x = left + pad;
        if let Some(c) = self.card.iter().find(|c| c.part == Part::MapCover) {
            let center = [x + inner_h / 2.0, top + pad + inner_h / 2.0];
            out.push(super::result::overlay(
                c,
                center,
                inner_h / (2.0 * c.half[1]),
                alpha,
            ));
            x += inner_h + 8.0 * ui;
        }
        let mut y = top + pad;
        for (s, lh, grey) in &lines {
            self.hud_text(
                out,
                s,
                [x, y + lh * ui / 2.0],
                Style::new(*lh, [*grey, *grey, *grey, alpha], -1),
            );
            y += lh * ui * 1.25;
        }
    }

    /// Running 300/100/50/miss as one row ending at `[right, centre y]`.
    fn draw_counts(
        &self,
        out: &mut Vec<Sprite>,
        cur: super::judge::State,
        [mut x, y]: [f32; 2],
        alpha: f32,
    ) {
        let ui = self.ui;
        let f = font::get();
        let (lh, nh) = (12.0 * ui, 17.0 * ui);
        let counts = [cur.n300, cur.n100, cur.n50, cur.misses];
        for ((label, [r, g, b]), v) in JUDGEMENT_COLORS.iter().zip(counts).rev() {
            let dim = if v == 0 { 0.45 } else { 1.0 };
            let num = v.to_string();
            soft_shadow(out, &num, [x, y], nh, 1, alpha * dim);
            text::push(
                out,
                &num,
                [x, y],
                Style::new(nh, [1.0, 1.0, 1.0, 0.95 * alpha * dim], 1),
            );
            x -= f.width(&num, nh) + 5.0 * ui;
            text::push(
                out,
                label,
                [x, y],
                Style::new(lh, [*r, *g, *b, alpha * dim], 1),
            );
            x -= f.width(label, lh) + 16.0 * ui;
        }
    }

    pub(super) fn draw_cursor(&self, out: &mut Vec<Sprite>, t: f64) {
        let pressed = cursor::keys_at(&self.frames, t) & 0b1111 != 0;
        let pos = self.px(cursor::position_at(&self.frames, t));
        let Some(skin) = &self.skin else {
            self.draw_builtin_cursor(out, t, pressed, pos);
            return;
        };
        let s = cursor_scale(self.pf.scale, self.look.cursor_size);
        if self.region(tex::TRAIL).is_some() {
            // Like osu!: separate trail sprites left at fixed moments, each
            // fading out where it was placed (so motion blur does not smear them).
            let last = (t / TRAIL_STEP_MS).floor() * TRAIL_STEP_MS;
            let n = (TRAIL_MS / TRAIL_STEP_MS) as usize;
            for k in (0..n).rev() {
                let at = last - k as f64 * TRAIL_STEP_MS;
                let f = (1.0 - (t - at) / TRAIL_MS).clamp(0.0, 1.0) as f32;
                if f <= 0.0 {
                    continue;
                }
                let p = self.px(cursor::position_at(&self.frames, at));
                out.extend(self.tex(tex::TRAIL, p, s, [1.0, 1.0, 1.0, f * 0.7], 0.0));
            }
        }
        let expand = if pressed && skin.ini.cursor_expand {
            1.15
        } else {
            1.0
        };
        let white = [1.0, 1.0, 1.0, 1.0];
        match self.tex(tex::CURSOR, pos, s * expand, white, 0.0) {
            Some(sp) => out.push(sp),
            None => self.draw_builtin_cursor(out, t, pressed, pos),
        }
        out.extend(self.tex(tex::CURSOR_MIDDLE, pos, s, white, 0.0));
    }

    fn draw_builtin_cursor(&self, out: &mut Vec<Sprite>, t: f64, pressed: bool, pos: [f32; 2]) {
        let scale = self.pf.scale * self.look.cursor_size;
        let samples = 42;
        for k in (1..=samples).rev() {
            let p = cursor::position_at(&self.frames, t - k as f64 * 7.0 / 3.0);
            let f = 1.0 - k as f32 / (samples as f32 + 1.0);
            out.push(Sprite::circle(
                kind::TRAIL,
                self.px(p),
                12.0 * scale * (0.5 + 0.5 * f),
                [1.0, 0.85, 0.4, 0.22 * f],
            ));
        }
        out.push(Sprite::circle(
            kind::CURSOR,
            pos,
            16.0 * scale * if pressed { 1.15 } else { 1.0 },
            [1.0, 0.85, 0.4, 1.0],
        ));
    }
}

/// Scale of the skin's cursor textures. osu! draws them at screen height / 768
/// while an osu! pixel is height / 480, so size 1 keeps osu!'s cursor-to-circle
/// ratio in any layout and at any playfield zoom.
fn cursor_scale(pf_scale: f32, size: f32) -> f32 {
    pf_scale * 480.0 / 768.0 * size
}

/// The player badge is drawn at this fraction of its pre-drawn size.
const BADGE_SCALE: f32 = 0.78;

/// A soft drop shadow for HUD text: the text in black spread in a small ring
/// and nudged down, so it reads as a blur instead of a hard outline.
pub(super) fn soft_shadow(
    out: &mut Vec<Sprite>,
    s: &str,
    [x, y]: [f32; 2],
    h: f32,
    align: i32,
    alpha: f32,
) {
    let r = (h * 0.07).max(1.0);
    let dy = h * 0.05;
    const N: usize = 8;
    for i in 0..N {
        let a = i as f32 * std::f32::consts::TAU / N as f32;
        let at = [x + r * a.cos(), y + dy + r * a.sin()];
        text::push(
            out,
            s,
            at,
            Style::new(h, [0.0, 0.0, 0.0, 0.09 * alpha], align),
        );
    }
    text::push(
        out,
        s,
        [x, y + dy],
        Style::new(h, [0.0, 0.0, 0.0, 0.22 * alpha], align),
    );
}

#[cfg(test)]
mod tests {
    use super::cursor_scale;
    use crate::sim::playfield::Playfield;

    #[test]
    fn cursor_scales_with_the_playfield() {
        let hd = Playfield::new(1920, 1080);
        // 1 = osu!'s size: screen height / 768.
        for (scale, size, want) in [
            (hd.scale, 1.0, 1080.0 / 768.0),
            (hd.scale, 0.5, 540.0 / 768.0),
            (hd.zoomed(0.8).scale, 1.0, 864.0 / 768.0),
            // 9:16 at 1080x1920: 576 osu! pixels across.
            (1080.0 / 576.0, 1.0, 1.171_875),
            (hd.scale, 0.0, 0.0),
        ] {
            assert!((cursor_scale(scale, size) - want).abs() < 1e-4);
        }
    }
}
