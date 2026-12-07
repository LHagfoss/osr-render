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

/// Effective AR after applying a clock-rate mod (DT/HT/custom speed).
pub fn effective_ar(ar: f32, clock_rate: f64) -> f64 {
    let rate = if clock_rate > 0.0 { clock_rate } else { 1.0 };
    let p = preempt(ar) / rate;
    if p > 1200.0 {
        (1800.0 - p) / 120.0
    } else {
        (1200.0 - p) / 150.0 + 5.0
    }
}

/// Effective OD after applying a clock-rate mod (DT/HT/custom speed).
pub fn effective_od(od: f32, clock_rate: f64) -> f64 {
    let rate = if clock_rate > 0.0 { clock_rate } else { 1.0 };
    let hit300 = (80.0 - 6.0 * od as f64) / rate;
    (80.0 - hit300) / 6.0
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

    #[test]
    fn effective_ar_and_od_table() {
        for (ar, rate, want) in [
            (9.0, 1.0, 9.0),
            (9.0, 1.5, 10.333333),
            (10.0, 1.5, 11.0),
            (8.0, 1.5, 9.666667),
            (8.0, 0.75, 6.333333),
            (4.0, 0.75, 0.333333),
        ] {
            assert!(
                (effective_ar(ar, rate) - want).abs() < 1e-4,
                "AR{ar}@{rate}x: got {}, want {want}",
                effective_ar(ar, rate)
            );
        }
        for (od, rate, want) in [
            (8.0, 1.0, 8.0),
            (8.0, 1.5, 9.777778),
            (9.0, 1.5, 10.444444),
            (10.0, 1.5, 11.111111),
            (8.0, 0.75, 6.222222),
        ] {
            assert!(
                (effective_od(od, rate) - want).abs() < 1e-4,
                "OD{od}@{rate}x: got {}, want {want}",
                effective_od(od, rate)
            );
        }
    }
}
