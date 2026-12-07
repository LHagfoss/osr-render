//! Stable difficulty formulas (osu! wiki: Approach rate, Circle size).

/// Circle radius in osu! pixels.
pub fn radius(cs: f32) -> f32 {
    54.4 - 4.48 * cs
}

/// Time (ms) an object is on screen before its hit time.
pub fn preempt(ar: f32) -> f64 {
    let ar = ar as f64;
    if ar < 5.0 {
        1200.0 + 600.0 * (5.0 - ar) / 5.0
    } else {
        1200.0 - 750.0 * (ar - 5.0) / 5.0
    }
}

/// Time (ms) an object takes to fade in, starting at `t - preempt`.
pub fn fade_in(ar: f32) -> f64 {
    let ar = ar as f64;
    if ar < 5.0 {
        800.0 + 400.0 * (5.0 - ar) / 5.0
    } else {
        800.0 - 500.0 * (ar - 5.0) / 5.0
    }
}

/// Fade-out after an object ends (ms).
pub const FADE_OUT: f64 = 240.0;

/// Hidden: fade in over 40% of preempt, then fade out over the next 30%.
pub fn hidden_alpha(t: f64, hit_t: f64, preempt: f64) -> f32 {
    let start = hit_t - preempt;
    let fade_in_end = start + preempt * 0.4;
    let fade_out_end = fade_in_end + preempt * 0.3;
    if t < fade_in_end {
        ((t - start) / (preempt * 0.4)).clamp(0.0, 1.0) as f32
    } else {
        (1.0 - (t - fade_in_end) / (fade_out_end - fade_in_end)).clamp(0.0, 1.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preempt_table() {
        for (ar, want) in [
            (0.0, 1800.0),
            (5.0, 1200.0),
            (9.0, 600.0),
            (10.0, 450.0),
            (11.0, 300.0),
        ] {
            assert!((preempt(ar) - want).abs() < 1e-6, "AR{ar}");
        }
    }

    #[test]
    fn fade_in_table() {
        for (ar, want) in [(0.0, 1200.0), (5.0, 800.0), (9.0, 400.0), (10.0, 300.0)] {
            assert!((fade_in(ar) - want).abs() < 1e-6, "AR{ar}");
        }
    }

    #[test]
    fn radius_table() {
        for (cs, want) in [(0.0, 54.4), (4.0, 36.48), (5.0, 32.0), (7.0, 23.04)] {
            assert!((radius(cs) - want).abs() < 1e-4, "CS{cs}");
        }
    }
}
