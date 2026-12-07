//! Animated result screen after the replay: the rank letter in a circle, score
//! counting up, combo, pp, accuracy and judgement counts sliding in one by one.
//! All timings are in real (video) milliseconds since the screen started.

use super::hiterror::hit_color;
use super::judge::Hit;
use super::keys::shape;
use super::text::{self, Style};
use super::{Scene, Sprite};

/// What the result screen shows (the replay's own numbers where it has them).
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub player: String,
    pub title: String,
    pub version: String,
    pub mods: String,
    pub score: u64,
    /// 0..=1.
    pub accuracy: f64,
    pub max_combo: u32,
    pub map_max_combo: Option<u32>,
    pub pp: Option<f64>,
    /// Star rating with the play's mods.
    pub stars: Option<f64>,
    /// 300, 100, 50, miss.
    pub counts: [u32; 4],
    /// Lazer rank: X, XH, S, SH, A, B, C, D.
    pub rank: String,
}

fn clamp01(x: f64) -> f32 {
    x.clamp(0.0, 1.0) as f32
}

fn ease_out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}

fn ease_out_back(x: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

/// Progress 0..1 of an animation starting at `start` lasting `dur` (ms).
fn prog(r: f64, start: f64, dur: f64) -> f32 {
    clamp01((r - start) / dur)
}

pub fn rank_display(rank: &str) -> (&'static str, [f32; 3]) {
    match rank {
        "X" => ("SS", [1.0, 0.82, 0.35]),
        "XH" => ("SS", [0.85, 0.9, 0.98]),
        "S" => ("S", [1.0, 0.8, 0.3]),
        "SH" => ("S", [0.85, 0.9, 0.98]),
        "A" => ("A", [0.55, 0.9, 0.45]),
        "B" => ("B", [0.35, 0.65, 1.0]),
        "C" => ("C", [0.75, 0.5, 1.0]),
        _ => ("D", [1.0, 0.4, 0.4]),
    }
}

impl Scene {
    /// Map time the result screen starts, if there is one.
    pub fn result_start(&self) -> Option<f64> {
        self.result.as_ref()?;
        let last_obj = self.map.objects.iter().map(|o| o.end_t).fold(0.0, f64::max);
        Some(last_obj + 600.0 * self.mods.clock_rate)
    }

    /// Real ms into the result screen (negative before it).
    pub(super) fn result_elapsed(&self, t: f64) -> Option<f64> {
        Some((t - self.result_start()?) / self.mods.clock_rate)
    }

    pub(super) fn draw_result(&self, out: &mut Vec<Sprite>, t: f64) {
        let (Some(sum), Some(r)) = (&self.result, self.result_elapsed(t)) else {
            return;
        };
        if r < 0.0 || self.look.result_ms <= 0.0 {
            return;
        }
        let ui = self.ui;
        let (w, h) = (self.width, self.height);
        let full = [w / 2.0, h / 2.0];

        // Dim everything behind.
        out.push(shape(
            full,
            full,
            0.0,
            0.0,
            [0.0, 0.0, 0.0, 0.6 * prog(r, 0.0, 450.0)],
        ));

        // Circle with the rank letter.
        let (cx, cy) = (w * 0.36, h * 0.53);
        let radius = 245.0 * ui;
        let pc = prog(r, 150.0, 650.0);
        if pc > 0.0 {
            let s = 0.6 + 0.4 * ease_out_back(pc);
            let a = pc.min(1.0);
            out.push(shape(
                [cx, cy],
                [radius * s, radius * s],
                radius * s,
                0.0,
                [0.07, 0.08, 0.11, 0.8 * a],
            ));
            out.push(shape(
                [cx, cy],
                [radius * s, radius * s],
                radius * s,
                2.0 * ui,
                [1.0, 1.0, 1.0, 0.55 * a],
            ));
        }
        let (letter, col) = rank_display(&sum.rank);
        let pl = prog(r, 650.0, 500.0);
        if pl > 0.0 {
            let e = ease_out_cubic(pl);
            let size = 300.0 * ui * (1.7 - 0.7 * e);
            // Soft glow: a few larger, faint copies behind.
            for (k, ga) in [(1.10, 0.10), (1.05, 0.16)] {
                text::push(
                    out,
                    letter,
                    [cx, cy],
                    Style::new(size * k, [col[0], col[1], col[2], ga * e], 0),
                );
            }
            text::push(
                out,
                letter,
                [cx, cy],
                Style::new(size, [col[0], col[1], col[2], e], 0),
            );
        }
        // Pulse ring when the letter lands.
        let pr = prog(r, 1150.0, 700.0);
        if pr > 0.0 && pr < 1.0 {
            let e = ease_out_cubic(pr);
            let rr = radius * (1.0 + 0.25 * e);
            out.push(shape(
                [cx, cy],
                [rr, rr],
                rr,
                3.0 * ui,
                [col[0], col[1], col[2], 0.7 * (1.0 - e)],
            ));
        }

        // Header: map and player, sliding down.
        let ph = ease_out_cubic(prog(r, 250.0, 550.0));
        if ph > 0.0 {
            let x = 48.0 * ui;
            let y = (58.0 - 24.0 * (1.0 - ph)) * ui;
            let white = |a: f32| [1.0, 1.0, 1.0, a * ph];
            text::push(
                out,
                &sum.title,
                [x, y],
                Style::new(30.0 * ui, white(1.0), -1),
            );
            text::push(
                out,
                &format!("[{}]", sum.version),
                [x, y + 38.0 * ui],
                Style::new(19.0 * ui, white(0.75), -1),
            );
            let mods = if sum.mods.is_empty() {
                String::new()
            } else {
                format!("  +{}", sum.mods)
            };
            text::push(
                out,
                &format!("played by {}{mods}", sum.player),
                [x, y + 68.0 * ui],
                Style::new(16.0 * ui, white(0.6), -1),
            );
        }

        // Right column, staggered.
        let x0 = cx + radius + 60.0 * ui;
        let item = |i: usize| {
            let p = ease_out_cubic(prog(r, 700.0 + 110.0 * i as f64, 450.0));
            (x0 + 40.0 * ui * (1.0 - p), p)
        };
        let count_up = ease_out_cubic(prog(r, 750.0, 1300.0)) as f64;

        let (x, a) = item(0);
        text::push(
            out,
            "Score",
            [x, cy - 175.0 * ui],
            Style::new(15.0 * ui, [1.0, 1.0, 1.0, 0.6 * a], -1),
        );
        let shown = (sum.score as f64 * count_up).round() as u64;
        text::push(
            out,
            &text::grouped(shown),
            [x, cy - 135.0 * ui],
            Style::new(46.0 * ui, [1.0, 1.0, 1.0, a], -1),
        );

        let (x, a) = item(1);
        let combo = format!("{}x", sum.max_combo);
        let cs = Style::new(26.0 * ui, [1.0, 1.0, 1.0, 0.95 * a], -1);
        text::push(out, &combo, [x, cy - 72.0 * ui], cs);
        if let Some(m) = sum.map_max_combo {
            let cw = text::width(&combo, cs.h);
            text::push(
                out,
                &format!(" / {m}x"),
                [x + cw, cy - 72.0 * ui],
                Style::new(20.0 * ui, [1.0, 1.0, 1.0, 0.5 * a], -1),
            );
        }

        let (x, a) = item(2);
        if let Some(pp) = sum.pp {
            let label = format!("{:.0}pp", pp * count_up);
            let final_w = text::width(&format!("{pp:.0}pp"), 26.0 * ui);
            let half = [final_w / 2.0 + 18.0 * ui, 22.0 * ui];
            out.push(shape(
                [x + half[0], cy - 12.0 * ui],
                half,
                10.0 * ui,
                0.0,
                [0.28, 0.5, 0.95, 0.92 * a],
            ));
            text::push(
                out,
                &label,
                [x + half[0], cy - 12.0 * ui],
                Style::new(26.0 * ui, [1.0, 1.0, 1.0, a], 0),
            );
        }

        let (x, a) = item(3);
        text::push(
            out,
            &format!("{:.2}%", sum.accuracy * 100.0 * count_up),
            [x, cy + 50.0 * ui],
            Style::new(30.0 * ui, [1.0, 1.0, 1.0, 0.9 * a], -1),
        );

        let chip = [44.0 * ui, 21.0 * ui];
        for (k, (n, hit, label)) in [
            (sum.counts[0], Hit::Great, "300"),
            (sum.counts[1], Hit::Ok, "100"),
            (sum.counts[2], Hit::Meh, "50"),
            (sum.counts[3], Hit::Miss, "miss"),
        ]
        .into_iter()
        .enumerate()
        {
            let (x, a) = item(4 + k);
            let c = hit_color(hit);
            let center = [
                x + chip[0] + k as f32 * (chip[0] * 2.0 + 8.0 * ui),
                cy + 120.0 * ui,
            ];
            out.push(shape(
                center,
                chip,
                9.0 * ui,
                0.0,
                [c[0], c[1], c[2], 0.9 * a],
            ));
            text::push(
                out,
                &n.to_string(),
                [center[0], center[1] + 1.0 * ui],
                Style::new(20.0 * ui, [0.05, 0.06, 0.1, a], 0),
            );
            text::push(
                out,
                label,
                [center[0], center[1] - 33.0 * ui],
                Style::new(12.0 * ui, [1.0, 1.0, 1.0, 0.6 * a], 0),
            );
        }

        // Fade to black at the very end.
        let end = self.look.result_ms;
        let fade = prog(r, end - 600.0, 600.0);
        if fade > 0.0 {
            out.push(shape(full, full, 0.0, 0.0, [0.0, 0.0, 0.0, fade]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_ends() {
        assert!((ease_out_back(1.0) - 1.0).abs() < 1e-6);
        assert!(ease_out_back(0.0).abs() < 1e-6);
        assert!(ease_out_back(0.7) > 1.0); // overshoot
        assert_eq!(rank_display("SH").0, "S");
        assert_eq!(rank_display("X").0, "SS");
    }
}
