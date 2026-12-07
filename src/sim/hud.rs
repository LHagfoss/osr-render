//! Judgement popups, the minimal HUD (combo, accuracy, pp) and the cursor.

use super::judge::{EventKind, Hit};
use super::text::{self, Style};
use super::{Scene, Sprite, cursor, kind, push_text};
use crate::skin::tex;

/// How long a 300/100/50/miss popup stays on screen, real ms.
const POPUP_MS: f64 = 800.0;

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}
const TRAIL_MS: f64 = 110.0;
/// Time constant of the score/accuracy/pp counters, real ms.
const COUNTER_TAU_MS: f64 = 90.0;
const TRAIL_STEP_MS: f64 = 1.5;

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

    /// White text with a soft shadow; `h` in 768p units.
    fn hud_text(
        &self,
        out: &mut Vec<Sprite>,
        s: &str,
        at: [f32; 2],
        h: f32,
        align: i32,
        alpha: f32,
    ) {
        let h = h * self.ui;
        let off = (h * 0.05).max(1.0);
        let shadow = Style::new(h, [0.0, 0.0, 0.0, 0.55 * alpha], align);
        text::push(out, s, [at[0] + off, at[1] + off], shadow);
        text::push(
            out,
            s,
            at,
            Style::new(h, [1.0, 1.0, 1.0, 0.95 * alpha], align),
        );
    }

    pub(super) fn draw_hud(&self, out: &mut Vec<Sprite>, t: f64, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let ui = self.ui;
        let margin = 14.0 * ui;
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
                [margin, self.height - margin - h * ui / 2.0],
                h * pop,
                -1,
                alpha,
            );
        }
        let right = self.width - margin;
        let mut y = margin;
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
                h,
                1,
                alpha,
            );
            y += h * ui + 6.0 * ui;
        }
        if self.look.accuracy {
            let h = 22.0;
            let v = |i: usize| self.judgements.states[i].accuracy(self.lazer) * 100.0;
            let shown = text::smoothed(&self.event_t, 100.0, v, t, tau);
            self.hud_text(
                out,
                &format!("{shown:.2}%"),
                [right, y + h * ui / 2.0],
                h,
                1,
                alpha,
            );
            y += h * ui + 4.0 * ui;
        }
        if self.look.pp && !self.pp.is_empty() {
            let h = 19.0;
            let shown = text::smoothed(&self.pp_t, 0.0, |i| self.pp[i].1, t, tau);
            self.hud_text(
                out,
                &format!("{shown:.0}pp"),
                [right, y + h * ui / 2.0],
                h,
                1,
                alpha,
            );
        }
    }

    pub(super) fn draw_cursor(&self, out: &mut Vec<Sprite>, t: f64) {
        let pressed = cursor::keys_at(&self.frames, t) & 0b1111 != 0;
        let pos = self.px(cursor::position_at(&self.frames, t));
        let Some(skin) = &self.skin else {
            self.draw_builtin_cursor(out, t, pressed, pos);
            return;
        };
        let s = self.ui * self.look.cursor_size;
        if self.region(tex::TRAIL).is_some() {
            let n = (TRAIL_MS / TRAIL_STEP_MS) as usize;
            for k in (1..=n).rev() {
                let p = self.px(cursor::position_at(
                    &self.frames,
                    t - k as f64 * TRAIL_STEP_MS,
                ));
                let f = 1.0 - k as f32 / (n as f32 + 1.0);
                out.extend(self.tex(tex::TRAIL, p, s, [1.0, 1.0, 1.0, f * 0.6], 0.0));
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
        let samples = 42;
        for k in (1..=samples).rev() {
            let p = cursor::position_at(&self.frames, t - k as f64 * 7.0 / 3.0);
            let f = 1.0 - k as f32 / (samples as f32 + 1.0);
            out.push(Sprite::circle(
                kind::TRAIL,
                self.px(p),
                12.0 * self.pf.scale * (0.5 + 0.5 * f),
                [1.0, 0.85, 0.4, 0.22 * f],
            ));
        }
        out.push(Sprite::circle(
            kind::CURSOR,
            pos,
            16.0 * self.pf.scale * if pressed { 1.15 } else { 1.0 },
            [1.0, 0.85, 0.4, 1.0],
        ));
    }
}
