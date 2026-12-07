//! Judgement popups, the minimal HUD (combo, accuracy, pp) and the cursor.

use super::judge::{EventKind, Hit};
use super::text::{self, Style};
use super::{Scene, Sprite, cursor, kind, push_text};
use crate::skin::tex;

/// How long a 300/100/50/miss popup stays on screen.
const POPUP_MS: f64 = 650.0;
const TRAIL_MS: f64 = 110.0;
const TRAIL_STEP_MS: f64 = 1.5;

impl Scene {
    pub(super) fn draw_judgements(&self, out: &mut Vec<Sprite>, t: f64) {
        if !self.look.judgements {
            return;
        }
        let ev = &self.judgements.events;
        let first = ev.partition_point(|e| e.t < t - POPUP_MS);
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
            let age = t - e.t;
            let alpha = if age < 400.0 {
                1.0
            } else {
                (1.0 - (age - 400.0) / (POPUP_MS - 400.0)).max(0.0) as f32
            };
            let pop = (age / 100.0).min(1.0) as f32;
            let mut c = self.px(e.pos);
            let (slot, scale, rot) = if hit == Hit::Miss {
                // Misses drop a little and tilt; the tilt direction depends on the object.
                c[1] += (age / POPUP_MS) as f32 * 20.0 * self.pf.scale;
                let tilt = if e.obj % 2 == 0 { 0.12 } else { -0.12 };
                (tex::HIT0, 1.6 - 0.6 * pop, tilt * pop)
            } else {
                let slot = match hit {
                    Hit::Great => tex::HIT300,
                    Hit::Ok => tex::HIT100,
                    _ => tex::HIT50,
                };
                (slot, 0.8 + 0.2 * pop, 0.0)
            };
            let s = self.pf.scale * 0.75 * self.look.judgement_size * scale;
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

    /// White rolling text with a soft shadow; `h` in 768p units.
    #[allow(clippy::too_many_arguments)]
    fn hud_roll(
        &self,
        out: &mut Vec<Sprite>,
        prev: &str,
        cur: &str,
        p: f32,
        at: [f32; 2],
        h: f32,
        align: i32,
        alpha: f32,
    ) {
        let h = h * self.ui;
        let off = (h * 0.05).max(1.0);
        text::push_rolling(
            out,
            prev,
            cur,
            p,
            [at[0] + off, at[1] + off],
            Style::new(h, [0.0, 0.0, 0.0, 0.55 * alpha], align),
        );
        text::push_rolling(
            out,
            prev,
            cur,
            p,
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
        let roll = text::ROLL_MS * self.mods.clock_rate;
        // Everything but pp changes on judgement events.
        let (prev_i, cur_i, p) = text::roll_state(&self.event_t, t, roll);
        let state =
            |i: Option<usize>| i.map_or_else(Default::default, |i| self.judgements.states[i]);
        let (prev, cur) = (state(prev_i), state(cur_i));
        if self.look.combo {
            let h = 52.0;
            self.hud_roll(
                out,
                &format!("{}x", prev.combo),
                &format!("{}x", cur.combo),
                p,
                [margin, self.height - margin - h * ui / 2.0],
                h,
                -1,
                alpha,
            );
        }
        let right = self.width - margin;
        let mut y = margin;
        if self.look.score {
            let h = 40.0;
            let sc = |i: Option<usize>| i.map_or(0, |i| self.score.get(i).copied().unwrap_or(0));
            self.hud_roll(
                out,
                &text::grouped(sc(prev_i)),
                &text::grouped(sc(cur_i)),
                p,
                [right, y + h * ui / 2.0],
                h,
                1,
                alpha,
            );
            y += h * ui + 6.0 * ui;
        }
        if self.look.accuracy {
            let h = 26.0;
            let acc = |s: &super::judge::State| format!("{:.2}%", s.accuracy(self.lazer) * 100.0);
            self.hud_roll(
                out,
                &acc(&prev),
                &acc(&cur),
                p,
                [right, y + h * ui / 2.0],
                h,
                1,
                alpha,
            );
            y += h * ui + 4.0 * ui;
        }
        if self.look.pp && !self.pp.is_empty() {
            let h = 22.0;
            let times: &[f64] = &self.pp_t;
            let (pi, ci, pp_p) = text::roll_state(times, t, roll);
            let v = |i: Option<usize>| i.map_or(0.0, |i| self.pp[i].1);
            self.hud_roll(
                out,
                &format!("{:.0}pp", v(pi)),
                &format!("{:.0}pp", v(ci)),
                pp_p,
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
