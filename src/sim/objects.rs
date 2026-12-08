//! Hit circles, sliders, spinners and approach circles, skinned or built-in.

use super::judge::Hit;
use super::{DrawList, DrawOp, Scene, Sprite, cursor, kind, push_text};
use crate::parser::{HitObject, ObjectKind, Vec2};
use crate::skin::tex;

use super::difficulty::FADE_OUT;

/// Hit circles burst out over this long after being hit.
const HIT_FADE: f64 = 240.0;
/// Missed circles fade out over this long.
const MISS_FADE: f64 = 100.0;
/// How long a later reverse arrow takes to fade in (map ms).
const REVERSE_FADE_IN_MS: f64 = 100.0;
/// Reverse arrows are drawn a little see-through so they don't glare.
const REVERSE_ALPHA: f32 = 0.82;
/// How much bigger a reverse arrow is on the beat.
const REVERSE_PULSE: f32 = 0.14;

/// Reverse arrow scale `since` ms into its slider: a small kick on each beat
/// (from the slider's start, which mappers put on the beat) easing back to 1.
pub(super) fn reverse_pulse(since: f64, bpm: f64) -> f32 {
    if bpm.is_nan() || bpm <= 0.0 || since < 0.0 {
        return 1.0;
    }
    let beat = 60_000.0 / bpm;
    let p = (since.rem_euclid(beat) / beat) as f32;
    1.0 + REVERSE_PULSE * (1.0 - p).powi(3)
}

impl Scene {
    /// @1x skin pixels → output pixels for playfield objects (hitcircle.png is 128 px).
    fn obj_scale(&self) -> f32 {
        self.pf.scale * self.radius_osu / 64.0
    }

    pub(super) fn draw_object(&self, dl: &mut DrawList, from: &mut usize, i: usize, t: f64) {
        let o = &self.map.objects[i];
        let judged = self.judgements.judged_t[i];
        let last = o.end_t.max(judged) + FADE_OUT.max(HIT_FADE);
        if t < o.t - self.preempt || t > last {
            return;
        }
        let col = self.combo_color(o);
        let a = self.object_alpha(o, t);
        match &o.kind {
            ObjectKind::Spinner => {
                self.draw_spinner(&mut dl.sprites, o, t);
                return;
            }
            ObjectKind::Slider { spans, ticks, .. } => {
                let body_a = self.slider_body_alpha(o, t);
                if body_a > 0.0 {
                    self.push_slider_body(dl, from, i, t, col, body_a);
                    self.push_ticks(&mut dl.sprites, o, ticks, t, body_a);
                    self.push_reverse_arrows(&mut dl.sprites, o, *spans, t, body_a);
                }
                if t >= o.t && t <= o.end_t + 60.0 {
                    self.push_ball(&mut dl.sprites, o, t, col);
                }
                self.push_head_state(&mut dl.sprites, i, t, col, a, true);
            }
            ObjectKind::Circle => self.push_head_state(&mut dl.sprites, i, t, col, a, false),
        }
        let hidden_approach = self.mods.hidden && i > 0;
        if t < o.t.min(judged) && !hidden_approach {
            let p = ((o.t - t) / self.preempt).clamp(0.0, 1.0) as f32;
            let fade = ((t - (o.t - self.preempt)) / self.fade_in.min(self.preempt)).clamp(0.0, 1.0)
                as f32;
            let c = self.px(o.pos);
            let tint = [col[0], col[1], col[2], fade * 0.9];
            match self.tex(
                tex::APPROACH,
                c,
                self.obj_scale() * (1.0 + 3.0 * p),
                tint,
                0.0,
            ) {
                Some(s) => dl.sprites.push(s),
                None => {
                    let r = self.radius_osu * self.pf.scale;
                    dl.sprites.push(
                        Sprite::circle(kind::APPROACH, c, r * (1.0 + 3.0 * p), tint)
                            .with_params([r, 0.0, 0.0, 0.0]),
                    );
                }
            }
        }
    }

    /// Circle or slider head: normal until judged, then a hit burst or a miss fade.
    fn push_head_state(
        &self,
        out: &mut Vec<Sprite>,
        i: usize,
        t: f64,
        col: [f32; 3],
        a: f32,
        slider: bool,
    ) {
        let o = &self.map.objects[i];
        let jt = self.judgements.judged_t[i];
        let hit = self.judgements.result[i] != Hit::Miss;
        if t < jt {
            if a > 0.0 {
                self.push_head(out, o, 1.0, col, a, slider);
            }
            return;
        }
        let age = t - jt;
        if hit {
            if self.mods.hidden {
                return;
            }
            let f = (age / HIT_FADE).clamp(0.0, 1.0) as f32;
            if f < 1.0 {
                self.push_head(out, o, 1.0 + 0.4 * f, col, 1.0 - f, slider);
            }
        } else {
            let at_judge = self.object_alpha(o, jt);
            let f = (age / MISS_FADE).clamp(0.0, 1.0) as f32;
            if f < 1.0 && at_judge > 0.0 {
                self.push_head(out, o, 1.0, col, at_judge * (1.0 - f), slider);
            }
        }
    }

    /// Slider bodies stay visible while sliding; under Hidden they fade out by the end.
    fn slider_body_alpha(&self, o: &HitObject, t: f64) -> f32 {
        if !self.mods.hidden {
            return self.object_alpha(o, t);
        }
        let start = o.t - self.preempt;
        let fade_in_end = start + self.preempt * 0.4;
        if t < fade_in_end {
            return ((t - start) / (self.preempt * 0.4)).clamp(0.0, 1.0) as f32;
        }
        (1.0 - (t - fade_in_end) / (o.end_t - fade_in_end).max(1.0)).clamp(0.0, 1.0) as f32
    }

    /// Hit circle (or slider head) with its combo number, scaled by `grow`.
    fn push_head(
        &self,
        out: &mut Vec<Sprite>,
        o: &HitObject,
        grow: f32,
        col: [f32; 3],
        a: f32,
        slider: bool,
    ) {
        let c = self.px(o.pos);
        let Some(skin) = &self.skin else {
            let r = self.radius_osu * self.pf.scale * grow;
            out.push(Sprite::circle(
                kind::CIRCLE,
                c,
                r,
                [col[0], col[1], col[2], a],
            ));
            push_text(
                out,
                &o.combo_number.to_string(),
                c,
                r * 0.95,
                [1.0, 1.0, 1.0, a],
            );
            return;
        };
        let s = self.obj_scale() * grow;
        let (base, overlay) = if slider && self.region(tex::SLIDERSTART).is_some() {
            (tex::SLIDERSTART, tex::SLIDERSTART_OVERLAY)
        } else {
            (tex::HITCIRCLE, tex::HITCIRCLE_OVERLAY)
        };
        out.extend(self.tex(base, c, s, [col[0], col[1], col[2], a], 0.0));
        let white = [1.0, 1.0, 1.0, a];
        if !skin.ini.overlay_above_number {
            out.extend(self.tex(overlay, c, s, white, 0.0));
        }
        // Numbers disappear once the circle is hit.
        if grow <= 1.0 {
            self.push_number(out, o.combo_number, c, s * 0.8, white);
        }
        if skin.ini.overlay_above_number {
            out.extend(self.tex(overlay, c, s, white, 0.0));
        }
    }

    fn push_number(&self, out: &mut Vec<Sprite>, n: u32, c: [f32; 2], s: f32, tint: [f32; 4]) {
        let overlap = self
            .skin
            .as_ref()
            .map_or(0.0, |sk| sk.ini.hitcircle_overlap);
        let digits: Vec<usize> = n
            .to_string()
            .bytes()
            .map(|b| tex::DIGITS + (b - b'0') as usize)
            .collect();
        let widths: Vec<f32> = digits
            .iter()
            .map(|&d| self.region(d).map_or(0.0, |r| r.size[0] * s))
            .collect();
        let total: f32 = widths.iter().sum::<f32>() - overlap * s * (digits.len() as f32 - 1.0);
        let mut x = c[0] - total / 2.0;
        for (d, w) in digits.iter().zip(widths) {
            out.extend(self.tex(*d, [x + w / 2.0, c[1]], s, tint, 0.0));
            x += w - overlap * s;
        }
    }

    /// Body discs (snaking in over the first third of preempt) and the composite quad.
    fn push_slider_body(
        &self,
        dl: &mut DrawList,
        from: &mut usize,
        i: usize,
        t: f64,
        col: [f32; 3],
        a: f32,
    ) {
        let o = &self.map.objects[i];
        let r = self.radius_osu * self.pf.scale;
        let pts = &self.body[i];
        let snake = ((t - (o.t - self.preempt)) / (self.preempt / 3.0)).clamp(0.0, 1.0);
        let n = ((pts.len() as f64 * snake).ceil() as usize).clamp(1, pts.len());
        let (track, border) = match &self.skin {
            Some(s) => (
                s.ini.slider_track.map_or(col, super::rgb_f),
                super::rgb_f(s.ini.slider_border),
            ),
            // No skin: a dark tint of the combo colour, so the body does not
            // outshine the circles (lazer's default skin does the same).
            None => (col.map(|c| c * 0.45), [1.0, 1.0, 1.0]),
        };
        dl.mark_sprites(*from);
        let start = dl.sprites.len() as u32;
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for &p in &pts[..n] {
            let c = self.px(p);
            lo = [lo[0].min(c[0]), lo[1].min(c[1])];
            hi = [hi[0].max(c[0]), hi[1].max(c[1])];
            dl.sprites.push(
                Sprite::circle(kind::SLIDER_BODY, c, r, [track[0], track[1], track[2], 1.0])
                    .with_params([border[0], border[1], border[2], 0.0]),
            );
        }
        let end = dl.sprites.len() as u32;
        let mut comp = Sprite::circle(kind::COMPOSITE, [0.0; 2], 0.0, [1.0, 1.0, 1.0, a]);
        comp.center = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        comp.half = [
            (hi[0] - lo[0]) / 2.0 + r + 2.0,
            (hi[1] - lo[1]) / 2.0 + r + 2.0,
        ];
        dl.sprites.push(comp);
        dl.ops.push(DrawOp::Slider {
            start,
            end,
            composite: end,
        });
        *from = dl.sprites.len();
    }

    /// Tick dots of the current span that the ball has not reached yet.
    fn push_ticks(
        &self,
        out: &mut Vec<Sprite>,
        o: &HitObject,
        ticks: &[crate::parser::beatmap::Tick],
        t: f64,
        a: f32,
    ) {
        let ObjectKind::Slider { spans, .. } = &o.kind else {
            return;
        };
        let span_dur = (o.end_t - o.t) / *spans as f64;
        let span = if t < o.t {
            0
        } else {
            ((t - o.t) / span_dur).floor() as u32
        };
        for tk in ticks
            .iter()
            .filter(|tk| !tk.repeat && tk.span == span && tk.t > t)
        {
            let Some(p) = o.slider_ball(tk.t) else {
                continue;
            };
            let c = self.px(p);
            match self.tex(tex::TICK, c, self.obj_scale(), [1.0, 1.0, 1.0, a], 0.0) {
                Some(s) => out.push(s),
                None => out.push(Sprite::circle(
                    kind::TRAIL,
                    c,
                    self.radius_osu * self.pf.scale * 0.22,
                    [1.0, 1.0, 1.0, a],
                )),
            }
        }
    }

    /// Ball (rotated along its travel) and the follow circle while the player tracks it.
    fn push_ball(&self, out: &mut Vec<Sprite>, o: &HitObject, t: f64, col: [f32; 3]) {
        let tt = t.min(o.end_t);
        let Some(ball) = o.slider_ball(tt) else {
            return;
        };
        let ahead = o.slider_ball((tt + 4.0).min(o.end_t)).unwrap_or(ball);
        let behind = o.slider_ball((tt - 4.0).max(o.t)).unwrap_or(ball);
        let rot = (ahead.y - behind.y).atan2(ahead.x - behind.x);
        let c = self.px(ball);
        let r = self.radius_osu * self.pf.scale;
        let fade = 1.0 - ((t - o.end_t) / 60.0).clamp(0.0, 1.0) as f32;
        let tracking = cursor::keys_at(&self.frames, t) & 0b11 != 0
            && cursor::position_at(&self.frames, t).dist(ball) <= self.radius_osu * 2.4;
        let Some(skin) = &self.skin else {
            if t <= o.end_t {
                out.push(Sprite::circle(
                    kind::SLIDER_BALL,
                    c,
                    r,
                    [col[0], col[1], col[2], 1.0],
                ));
            }
            return;
        };
        let tint = if skin.ini.allow_ball_tint {
            [col[0], col[1], col[2], fade]
        } else {
            [1.0, 1.0, 1.0, fade]
        };
        if t <= o.end_t {
            out.extend(self.tex(tex::SLIDER_BALL, c, self.obj_scale(), tint, rot));
        }
        if tracking {
            match self.tex(tex::FOLLOW, c, self.obj_scale(), [1.0, 1.0, 1.0, fade], 0.0) {
                Some(s) => out.push(s),
                None => out.extend(follow_ring(c, r, fade)),
            }
        }
    }

    /// The arrow at the end of the current span, if the ball turns around there.
    /// Like osu!, only the next arrow shows: later ones appear when the ball
    /// reaches the previous end, fading in over a short moment.
    fn push_reverse_arrows(
        &self,
        out: &mut Vec<Sprite>,
        o: &HitObject,
        spans: u32,
        t: f64,
        a: f32,
    ) {
        if spans < 2 {
            return;
        }
        let ObjectKind::Slider { path, .. } = &o.kind else {
            return;
        };
        let span_dur = (o.end_t - o.t) / spans as f64;
        let current = if t < o.t {
            0
        } else {
            ((t - o.t) / span_dur).floor() as u32
        };
        let pts = &path.points;
        if pts.len() < 2 {
            return;
        }
        let r = self.radius_osu * self.pf.scale;
        let ends = [(pts[pts.len() - 1], pts[pts.len() - 2]), (pts[0], pts[1])];
        // An arrow sits at the end of each span except the last.
        if current + 1 >= spans {
            return;
        }
        let s = current;
        let a = if s == 0 {
            a
        } else {
            let since = t - (o.t + span_dur * s as f64);
            a * (since / REVERSE_FADE_IN_MS.min(span_dur / 2.0)).clamp(0.0, 1.0) as f32
        };
        let a = a * REVERSE_ALPHA;
        let pulse = reverse_pulse(t - o.t, self.map.bpm);
        let (at, toward) = ends[(s % 2) as usize];
        let dir = Vec2::new(toward.x - at.x, toward.y - at.y);
        let len = (dir.x * dir.x + dir.y * dir.y).sqrt().max(1e-3);
        let c = self.px(at);
        let rot = dir.y.atan2(dir.x);
        let scale = self.obj_scale() * pulse;
        match self.tex(tex::REVERSE, c, scale, [1.0, 1.0, 1.0, a], rot) {
            Some(sp) => out.push(sp),
            None => out.push(
                Sprite::circle(kind::REVERSE, c, r * 0.6 * pulse, [1.0, 1.0, 1.0, a])
                    .with_params([dir.x / len, dir.y / len, 0.0, 0.0]),
            ),
        }
    }

    fn draw_spinner(&self, out: &mut Vec<Sprite>, o: &HitObject, t: f64) {
        let progress = ((t - o.t) / (o.end_t - o.t).max(1.0)).clamp(0.0, 1.0) as f32;
        let a = if t > o.end_t {
            1.0 - ((t - o.end_t) / FADE_OUT).clamp(0.0, 1.0) as f32
        } else {
            ((t - (o.t - self.preempt)) / self.fade_in).clamp(0.0, 1.0) as f32
        };
        let center = Vec2::new(256.0, 192.0);
        let c = self.px(center);
        if self.region(tex::SPINNER_CIRCLE).is_some() {
            let cur = cursor::position_at(&self.frames, t.clamp(o.t, o.end_t));
            let rot = (cur.y - center.y).atan2(cur.x - center.x);
            let white = [1.0, 1.0, 1.0, a];
            out.extend(self.tex(tex::SPINNER_CIRCLE, c, self.ui * 0.8, white, rot));
            if t <= o.end_t {
                let s = self.ui * 0.8 * (1.0 - progress).max(0.02);
                out.extend(self.tex(tex::SPINNER_APPROACH, c, s, white, 0.0));
            }
            return;
        }
        out.push(
            Sprite::circle(kind::SPINNER, c, 180.0 * self.pf.scale, [1.0, 1.0, 1.0, a])
                .with_params([progress, 0.0, 0.0, 0.0]),
        );
    }
}

/// Follow circle for skins without one (or with a blank one): a light disc
/// with a bold white ring, about the size of osu!'s default (2x the circle
/// radius), so it reads on a phone screen.
fn follow_ring(c: [f32; 2], r: f32, fade: f32) -> [Sprite; 2] {
    let rr = r * 2.0;
    let shape = |outline: f32, a: f32| {
        super::keys::shape(c, [rr, rr], rr, outline, [1.0, 1.0, 1.0, a * fade])
    };
    [shape(0.0, 0.12), shape((r * 0.16).max(3.0), 0.9)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_arrow_kicks_on_the_beat_and_settles() {
        // 120 BPM: a beat every 500 ms.
        for (since, want) in [
            (0.0, 1.0 + REVERSE_PULSE),
            (500.0, 1.0 + REVERSE_PULSE),
            (250.0, 1.0 + REVERSE_PULSE * 0.125),
            (-10.0, 1.0),
        ] {
            assert!((reverse_pulse(since, 120.0) - want).abs() < 1e-4, "{since}");
        }
        assert_eq!(reverse_pulse(100.0, 0.0), 1.0);
    }
}
