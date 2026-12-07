//! Lazer standardised score (ScoreProcessor, osu! ruleset):
//!
//! total = (500 000 · acc · comboProgress + 500 000 · acc⁵ · accProgress) · multiplier
//!
//! - comboProgress = Σ base(max)·√(combo after) so far / the same sum for a perfect play
//! - accProgress = judgements so far / all judgements
//! - base: 300/100/50 for objects, 30 for ticks and repeats, 150 for slider tails.
//!
//! Bonus spinner spins are not simulated.

use super::judge::{EventKind, Hit, Judgements};
use crate::parser::Mods;

fn base_max(k: EventKind) -> f64 {
    match k {
        EventKind::Object(_) => 300.0,
        EventKind::Tick { .. } => 30.0,
        EventKind::Tail { .. } => 150.0,
    }
}

fn hit(k: EventKind) -> bool {
    match k {
        EventKind::Object(h) => h != Hit::Miss,
        EventKind::Tick { hit, .. } | EventKind::Tail { hit } => hit,
    }
}

/// Score after each judgement event (same indexing as `Judgements::events`), with
/// the mod multiplier applied.
pub fn timeline(j: &Judgements, lazer: bool, multiplier: f64) -> Vec<u64> {
    let n = j.events.len();
    // Every event affects combo when hit in a perfect play, so combo after event i = i + 1.
    let max_combo_portion: f64 = j
        .events
        .iter()
        .enumerate()
        .map(|(i, e)| base_max(e.kind) * ((i + 1) as f64).sqrt())
        .sum();
    let mut combo_portion = 0.0;
    let mut out = Vec::with_capacity(n);
    for (i, (e, s)) in j.events.iter().zip(&j.states).enumerate() {
        if hit(e.kind) {
            combo_portion += base_max(e.kind) * (s.combo as f64).sqrt();
        }
        let acc = s.accuracy(lazer);
        let combo_progress = if max_combo_portion > 0.0 {
            combo_portion / max_combo_portion
        } else {
            1.0
        };
        let acc_progress = (i + 1) as f64 / n as f64;
        let raw = 500_000.0 * acc * combo_progress + 500_000.0 * acc.powi(5) * acc_progress;
        out.push((raw.round() * multiplier).round() as u64);
    }
    out
}

/// The date lazer switched to OsuScoreMultiplierCalculatorV2 (TotalScoreVersion
/// 30000017). Scores set before it keep the V1 multipliers.
const V2_SINCE: &str = "2026-05-28";

/// Lazer's mod multiplier for the common mods: V1 for scores played before
/// `V2_SINCE` (`played_at` is RFC 3339), V2 after.
pub fn multiplier(mods: &Mods, played_at: &str) -> f64 {
    let v2 = played_at >= V2_SINCE;
    let has = |a: &str| {
        mods.acronyms
            .as_bytes()
            .chunks(2)
            .any(|c| c == a.as_bytes())
    };
    let mut m = 1.0;
    let mut times = |c: bool, v1: f64, v2v: f64| {
        if c {
            m *= if v2 { v2v } else { v1 };
        }
    };
    times(has("EZ"), 0.5, 0.8);
    times(has("NF"), 0.5, 0.5);
    times(has("HR"), 1.06, 1.09);
    times(has("HD"), 1.06, 1.04);
    times(has("FL"), 1.12, 1.2);
    times(has("SO"), 0.9, 0.95);
    times(has("CL"), 0.96, 0.96);
    let r = mods.clock_rate;
    let v = (r * 10.0).floor() / 10.0;
    if r > 1.0 {
        m *= if v2 {
            let penalty = if v != 1.5 { 0.01 } else { 0.0 };
            (v - 1.0) * 0.46 + 1.0 - penalty
        } else {
            1.0 + (v - 1.0) / 5.0
        };
    } else if r < 1.0 {
        m *= if v2 {
            (r * 20.0).floor() / 20.0 * 1.4 - 0.5
        } else {
            0.6 + (v - 1.0)
        };
    }
    m
}

/// Lazer rank from accuracy (0..=1): X/S lose to A with any miss; HD/FL make them silver.
pub fn rank(acc: f64, misses: u32, silver: bool) -> &'static str {
    let r = if acc >= 1.0 {
        "X"
    } else if acc >= 0.95 {
        "S"
    } else if acc >= 0.9 {
        "A"
    } else if acc >= 0.8 {
        "B"
    } else if acc >= 0.7 {
        "C"
    } else {
        "D"
    };
    let r = if misses > 0 && (r == "X" || r == "S") {
        "A"
    } else {
        r
    };
    match (r, silver) {
        ("X", true) => "XH",
        ("S", true) => "SH",
        _ => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Vec2;
    use crate::sim::judge::{Event, State};

    fn judgements(kinds: &[EventKind]) -> Judgements {
        let mut s = State::default();
        let mut events = Vec::new();
        let mut states = Vec::new();
        for (i, &k) in kinds.iter().enumerate() {
            s.apply(k);
            events.push(Event {
                t: i as f64 * 100.0,
                obj: i,
                kind: k,
                pos: Vec2 { x: 0.0, y: 0.0 },
            });
            states.push(s);
        }
        Judgements {
            events,
            states,
            result: Vec::new(),
            judged_t: Vec::new(),
        }
    }

    #[test]
    fn perfect_play_is_one_million() {
        let k = [
            EventKind::Object(Hit::Great),
            EventKind::Tick {
                hit: true,
                repeat: false,
            },
            EventKind::Tail { hit: true },
            EventKind::Object(Hit::Great),
        ];
        let t = timeline(&judgements(&k), true, 1.0);
        assert_eq!(*t.last().unwrap(), 1_000_000);
        assert!(t.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn miss_costs_combo_and_accuracy() {
        let k = [
            EventKind::Object(Hit::Great),
            EventKind::Object(Hit::Miss),
            EventKind::Object(Hit::Great),
        ];
        let t = timeline(&judgements(&k), true, 1.0);
        // acc 2/3; combo portion (300·1 + 300·1) / (300·(1 + √2 + √3)).
        let acc: f64 = 2.0 / 3.0;
        let combo = 2.0 / (1.0 + 2f64.sqrt() + 3f64.sqrt());
        let want = (500_000.0 * acc * combo + 500_000.0 * acc.powi(5)).round() as u64;
        assert_eq!(*t.last().unwrap(), want);
    }

    #[test]
    fn multipliers() {
        let mods = |a: &str, r: f64| Mods {
            acronyms: a.into(),
            clock_rate: r,
            ..Mods::default()
        };
        let new = "2026-06-01T00:00:00Z";
        let old = "2025-01-05T15:34:14Z";
        assert!((multiplier(&mods("HDDT", 1.5), new) - 1.04 * 1.23).abs() < 1e-9);
        assert!((multiplier(&mods("HDDT", 1.5), old) - 1.06 * 1.1).abs() < 1e-9);
        assert!((multiplier(&mods("HR", 1.0), new) - 1.09).abs() < 1e-9);
        assert!((multiplier(&mods("HT", 0.75), old) - 0.3).abs() < 1e-9);
    }

    #[test]
    fn ranks() {
        assert_eq!(rank(1.0, 0, false), "X");
        assert_eq!(rank(0.97, 0, true), "SH");
        assert_eq!(rank(0.97, 1, false), "A");
        assert_eq!(rank(0.85, 0, false), "B");
        assert_eq!(rank(0.5, 3, false), "D");
    }
}
