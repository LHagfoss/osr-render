//! Animated map-stats intro before gameplay starts. Layers are pre-drawn by
//! `thumbnail::intro` into the overlay texture; here they smoothly enter, hold,
//! and exit while the background dims into gameplay. Timings are in real
//! (video) milliseconds from the start of the intro.

use super::keys::shape;
use super::result::{Part, overlay};
use super::{Scene, Sprite};

fn clamp01(x: f64) -> f32 {
    x.clamp(0.0, 1.0) as f32
}

fn ease_out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

fn ease_in_cubic(x: f32) -> f32 {
    x * x * x
}

fn ease_in_out_cubic(x: f32) -> f32 {
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

fn prog(t: f64, start: f64, dur: f64) -> f32 {
    if dur <= 0.0 {
        return if t >= start { 1.0 } else { 0.0 };
    }
    clamp01((t - start) / dur)
}

/// How the background looks at time `t` during the intro (brightness, zoom, parallax blend).
pub(super) struct IntroBg {
    pub brightness: f32,
    pub zoom: f32,
    pub parallax_mix: f32,
}

impl Scene {
    /// Map time where normal gameplay begins (just before the first object).
    pub fn gameplay_start(&self) -> f64 {
        let first = self.map.objects.first().map_or(0.0, |o| o.t) - self.preempt - 1000.0;
        first.max(0.0)
    }

    /// Map time the intro starts, if enabled.
    pub fn intro_start(&self) -> Option<f64> {
        if self.look.intro_ms <= 0.0 {
            return None;
        }
        Some(self.gameplay_start() - self.look.intro_ms * self.mods.clock_rate)
    }

    /// Real video ms into the intro (negative before it, `>= intro_ms` once gameplay starts).
    pub(super) fn intro_elapsed(&self, t: f64) -> Option<f64> {
        Some((t - self.intro_start()?) / self.mods.clock_rate)
    }

    /// Background animation parameters during the intro, or `None` once gameplay has begun.
    pub(super) fn intro_bg(&self, t: f64) -> Option<IntroBg> {
        let dur = self.look.intro_ms;
        if dur <= 0.0 {
            return None;
        }
        let el = self.intro_elapsed(t)?;
        if el >= dur {
            return None;
        }
        let el = el.max(0.0);
        let fade_in = ease_out_cubic(prog(el, 0.0, 500.0));
        let exit = ease_in_out_cubic(prog(el, (dur - 850.0).max(0.0), 850.0));
        let intro_dim = (self.background_dim * 0.62).clamp(0.25, 0.65);
        let dim = intro_dim + (self.background_dim - intro_dim) * exit;
        let base_zoom = 1.0 + self.parallax;
        let start_zoom = base_zoom.max(1.07);
        let zoom_p = ease_out_cubic(prog(el, 0.0, dur));
        let zoom = start_zoom + (base_zoom - start_zoom) * zoom_p;
        Some(IntroBg {
            brightness: (1.0 - dim) * fade_in,
            zoom,
            parallax_mix: exit,
        })
    }

    /// HUD opacity ramp at the end of the intro (0 during the card, 1 once gameplay starts).
    pub(super) fn intro_hud_alpha(&self, t: f64) -> f32 {
        let dur = self.look.intro_ms;
        if dur <= 0.0 {
            return 1.0;
        }
        let Some(el) = self.intro_elapsed(t) else {
            return 1.0;
        };
        if el >= dur {
            return 1.0;
        }
        let fade = 450.0f64.min(dur * 0.25);
        ease_out_cubic(prog(el, dur - fade, fade))
    }

    /// Draw the animated map-stats intro card layers.
    pub(super) fn draw_intro(&self, out: &mut Vec<Sprite>, t: f64) {
        let dur = self.look.intro_ms;
        if dur <= 0.0 {
            return;
        }
        let Some(el) = self.intro_elapsed(t) else {
            return;
        };
        if el < 0.0 || el >= dur {
            return;
        }
        let (w, h) = (self.width, self.height);
        let full = [w / 2.0, h / 2.0];
        let exit_dur = 750.0f64.min(dur * 0.35);
        let exit_start = (dur - exit_dur).max(0.0);

        // Soft dark scrim so the intro typography reads cleanly over bright backgrounds.
        let scrim_in = ease_out_cubic(prog(el, 0.0, 500.0));
        let scrim_out = 1.0 - ease_in_out_cubic(prog(el, exit_start, exit_dur));
        let scrim = 0.34 * scrim_in * scrim_out;
        if scrim > 0.001 {
            out.push(shape(full, full, 0.0, 0.0, [0.0, 0.0, 0.0, scrim]));
        }

        let lift = 26.0 * w.min(h) / 720.0;
        let drift_out = 20.0 * w.min(h) / 720.0;
        for c in &self.card {
            let (in_start, in_dur, out_delay, scale_in) = match c.part {
                Part::IntroBanner => (120.0, 680.0, 0.0, true),
                Part::IntroTitle => (280.0, 650.0, 40.0, false),
                Part::IntroStats => (460.0, 650.0, 80.0, false),
                Part::IntroMeta => (620.0, 600.0, 110.0, false),
                _ => continue,
            };
            let p_in = prog(el, in_start, in_dur);
            if p_in <= 0.0 {
                continue;
            }
            let e_in = ease_out_cubic(p_in);
            let p_out = prog(
                el,
                exit_start + out_delay,
                (exit_dur - out_delay).max(150.0),
            );
            let e_out = ease_in_cubic(p_out);
            let alpha = e_in * (1.0 - e_out);
            if alpha <= 0.001 {
                continue;
            }
            let (scale, dy) = if scale_in {
                let s = 0.95 + 0.05 * e_in - 0.02 * e_out;
                (s, -drift_out * 0.5 * e_out)
            } else {
                (1.0, lift * (1.0 - e_in) - drift_out * e_out)
            };
            out.push(overlay(c, [c.center[0], c.center[1] + dy], scale, alpha));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intro_easings_and_progress_bounds() {
        assert!((ease_out_cubic(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_out_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_in_cubic(0.0) - 0.0).abs() < 1e-6);
        assert!((ease_in_cubic(1.0) - 1.0).abs() < 1e-6);
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-6);
        assert_eq!(prog(100.0, 200.0, 500.0), 0.0);
        assert!((prog(450.0, 200.0, 500.0) - 0.5).abs() < 1e-6);
        assert_eq!(prog(900.0, 200.0, 500.0), 1.0);
    }
}
