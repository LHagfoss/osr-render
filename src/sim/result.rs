//! Animated result screen after the replay. The card itself (the same design
//! as the thumbnail) is drawn on the CPU into layers by `thumbnail::card`; here
//! the layers fade and slide in one after another. Timings are in real (video)
//! milliseconds since the screen started.

use super::keys::shape;
use super::{Scene, Sprite, kind};

/// The parts of the play card, each its own layer on the result screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Player,
    Map,
    Row,
    Counts,
    Rank,
    Pp,
    Score,
    /// The HUD's small avatar and name (not part of the result screen).
    Badge,
    /// The map's cover art, a rounded square for the 16:9 HUD map card.
    MapCover,
    /// Map-only intro card layers shown before gameplay starts.
    IntroBanner,
    IntroTitle,
    IntroStats,
    IntroMeta,
}

impl Part {
    pub const ALL: [Part; 7] = [
        Part::Player,
        Part::Map,
        Part::Row,
        Part::Counts,
        Part::Rank,
        Part::Pp,
        Part::Score,
    ];

    pub const INTRO: [Part; 4] = [
        Part::IntroBanner,
        Part::IntroTitle,
        Part::IntroStats,
        Part::IntroMeta,
    ];
}

/// One pre-drawn layer of the card: where it goes on screen (output px) and
/// its UV rect in the overlay texture.
#[derive(Clone, Copy, Debug)]
pub struct CardPart {
    pub part: Part,
    pub center: [f32; 2],
    pub half: [f32; 2],
    pub uv: [f32; 4],
}

/// What the result screen shows (the replay's own numbers where it has them).
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub player: String,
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
        let (Some(_), Some(r)) = (&self.result, self.result_elapsed(t)) else {
            return;
        };
        if r < 0.0 || self.look.result_ms <= 0.0 {
            return;
        }
        let (w, h) = (self.width, self.height);
        let full = [w / 2.0, h / 2.0];
        // Dim the gameplay behind the card.
        let dim = 0.62 * ease_out_cubic(prog(r, 0.0, 600.0));
        out.push(shape(full, full, 0.0, 0.0, [0.0, 0.0, 0.0, dim]));

        // Each pre-drawn layer fades in while sliding up, one after another.
        // The rank letter grows in with a slight overshoot, then flashes once.
        let lift = 28.0 * w.min(h) / 720.0;
        for c in &self.card {
            let start = match c.part {
                Part::Badge
                | Part::MapCover
                | Part::IntroBanner
                | Part::IntroTitle
                | Part::IntroStats
                | Part::IntroMeta => continue,
                Part::Map => 200.0,
                Part::Player => 380.0,
                Part::Row => 560.0,
                Part::Counts => 740.0,
                Part::Rank => 950.0,
                Part::Pp => 1350.0,
                Part::Score => 1500.0,
            };
            let p = prog(r, start, 700.0);
            if p <= 0.0 {
                continue;
            }
            let e = ease_out_cubic(p);
            let (scale, dy) = if c.part == Part::Rank {
                // Grow in (never above ~1.1x, so the bitmap stays sharp).
                let s = 0.55 + 0.45 * ease_out_back(prog(r, start, 650.0));
                (s, 0.0)
            } else {
                (1.0, lift * (1.0 - e))
            };
            out.push(overlay(c, [c.center[0], c.center[1] + dy], scale, e));
            if c.part == Part::Rank {
                let f = prog(r, start + 650.0, 700.0);
                if f > 0.0 && f < 1.0 {
                    let fe = ease_out_cubic(f);
                    out.push(overlay(c, c.center, 1.0 + 0.12 * fe, 0.4 * (1.0 - fe)));
                }
            }
        }

        // Fade to black at the very end.
        let end = self.look.result_ms;
        let fade = prog(r, end - 600.0, 600.0);
        if fade > 0.0 {
            out.push(shape(full, full, 0.0, 0.0, [0.0, 0.0, 0.0, fade]));
        }
    }
}

pub(super) fn overlay(c: &CardPart, center: [f32; 2], scale: f32, alpha: f32) -> Sprite {
    Sprite {
        center,
        half: [c.half[0] * scale, c.half[1] * scale],
        color: [1.0, 1.0, 1.0, alpha],
        params: c.uv,
        kind: kind::OVERLAY,
        rot: 0.0,
        _pad: [0; 2],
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
