//! Beat pulse (preset `[edit] beat_pulse`): during kiai sections the playfield
//! (objects, judgements, cursor) bumps up a little on every beat and settles
//! back, like osu!'s kiai flashes but as a zoom.

use crate::parser::beatmap::BeatPoint;

use super::{Scene, Sprite, kind};

/// Extra scale on the beat.
pub const PULSE: f32 = 0.025;
/// How long the bump takes to settle (video ms).
pub const DECAY_MS: f64 = 150.0;

/// Whether map time `t` is inside a kiai section (`[start, end)`, sorted).
pub fn in_kiai(kiai: &[[f64; 2]], t: f64) -> bool {
    let i = kiai.partition_point(|k| k[0] <= t);
    i > 0 && t < kiai[i - 1][1]
}

/// Map time of the last beat at or before `t`, from the timing point in
/// effect (the first one before the map's first point).
pub fn last_beat(beats: &[BeatPoint], t: f64) -> Option<f64> {
    let i = beats.partition_point(|b| b.t <= t);
    let b = beats.get(i.saturating_sub(1))?;
    if b.beat_len <= 0.0 {
        return None;
    }
    let n = ((t - b.t) / b.beat_len).floor();
    Some(b.t + n * b.beat_len)
}

/// Extra scale `age_ms` (video ms) after a beat: `PULSE` on the beat,
/// easing quadratically to 0 at `DECAY_MS`.
pub fn curve(age_ms: f64) -> f32 {
    if !(0.0..DECAY_MS).contains(&age_ms) {
        return 0.0;
    }
    let k = 1.0 - (age_ms / DECAY_MS) as f32;
    PULSE * k * k
}

/// Scale `sprites` about `c` by `z`: positions, sizes and the pixel-valued
/// shape parameters.
pub fn zoom(sprites: &mut [Sprite], c: [f32; 2], z: f32) {
    for s in sprites {
        s.center = [
            c[0] + (s.center[0] - c[0]) * z,
            c[1] + (s.center[1] - c[1]) * z,
        ];
        s.half = [s.half[0] * z, s.half[1] * z];
        if s.kind == kind::SHAPE {
            s.params[0] *= z;
            s.params[1] *= z;
        }
    }
}

impl Scene {
    /// Playfield scale at map time `t` (1 outside kiai or with the pulse off).
    pub(super) fn beat_zoom(&self, t: f64) -> f32 {
        if !self.look.beat_pulse {
            return 1.0;
        }
        let Some(beat) = last_beat(&self.map.beats, t) else {
            return 1.0;
        };
        if !in_kiai(&self.map.kiai, beat) {
            return 1.0;
        }
        1.0 + curve((t - beat) / self.mods.clock_rate)
    }

    /// Screen position of the playfield centre (what the pulse scales about).
    pub(super) fn pulse_center(&self) -> [f32; 2] {
        self.px(crate::parser::Vec2 { x: 256.0, y: 192.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kiai_lookup() {
        let kiai = [[1000.0, 2000.0], [5000.0, 6000.0]];
        let cases = [
            (0.0, false),
            (999.9, false),
            (1000.0, true),
            (1999.9, true),
            (2000.0, false),
            (3000.0, false),
            (5500.0, true),
            (7000.0, false),
        ];
        for (t, want) in cases {
            assert_eq!(in_kiai(&kiai, t), want, "t = {t}");
        }
        assert!(!in_kiai(&[], 10.0));
    }

    #[test]
    fn last_beat_follows_timing_points() {
        let beats = [
            BeatPoint {
                t: 100.0,
                beat_len: 500.0,
            },
            BeatPoint {
                t: 2000.0,
                beat_len: 300.0,
            },
        ];
        let cases = [
            // Before the first point: beats extend backwards from it.
            (0.0, Some(-400.0)),
            (100.0, Some(100.0)),
            (649.0, Some(600.0)),
            (1999.0, Some(1600.0)),
            (2000.0, Some(2000.0)),
            (2650.0, Some(2600.0)),
        ];
        for (t, want) in cases {
            assert_eq!(last_beat(&beats, t), want, "t = {t}");
        }
        assert_eq!(last_beat(&[], 5.0), None);
    }

    #[test]
    fn pulse_curve_decays_over_150_ms() {
        let cases = [
            (-1.0, 0.0),
            (0.0, PULSE),
            (37.5, PULSE * 0.5625),
            (75.0, PULSE * 0.25),
            (149.9, PULSE * (0.1 / 150.0f32).powi(2)),
            (150.0, 0.0),
            (400.0, 0.0),
        ];
        for (age, want) in cases {
            assert!(
                (curve(age) - want).abs() < 1e-6,
                "age {age}: {}",
                curve(age)
            );
        }
    }

    #[test]
    fn zoom_scales_about_the_centre() {
        let mut s = [Sprite::circle(kind::CIRCLE, [110.0, 50.0], 10.0, [1.0; 4])];
        zoom(&mut s, [100.0, 100.0], 1.1);
        assert!((s[0].center[0] - 111.0).abs() < 1e-4);
        assert!((s[0].center[1] - 45.0).abs() < 1e-4);
        assert!((s[0].half[0] - 11.0).abs() < 1e-4);
    }
}
