//! Highlights: when a whole play does not fit a platform's length limit, pick
//! the stretch worth keeping. The live pp timeline is the signal: pp climbs
//! fastest through the hard sections and drops at misses, so the window with
//! the steepest pp climb (pp per second) is the hardest well-played part.
//! Windows that end on the last object get a bonus, because they lead into
//! the result screen.

use anyhow::{Result, bail};

use super::Scene;

/// Share of the play's peak pp added to a window that ends on the finish.
const FINISH_BONUS: f64 = 0.1;

/// Lead-in before a highlight window, map ms at 1x.
const LEAD_MS: f64 = 1500.0;

/// A window that stops early ends at least this long (map ms at 1x) before
/// the finish: cutting a few seconds short of the end throws the ending away.
const MIN_TAIL_MS: f64 = 5000.0;

/// A highlight cut of the gameplay (map time).
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub start: f64,
    pub end: f64,
    /// Ends on the last object, so the result screen follows.
    pub finish: bool,
}

/// When the whole video (hook, intro, play, result screen) would be longer
/// than `max` seconds, the best stretch of gameplay that fits. A cut video
/// has no intro; the hook and result screen stay in the budget.
pub fn plan(
    scene: &Scene,
    max: f64,
    hook_s: f64,
    intro_ms: f64,
    result_ms: f64,
) -> Result<Option<Cut>> {
    let rate = scene.mods.clock_rate;
    let first = scene.map.objects.first().map_or(0.0, |o| o.t);
    let last = scene
        .map
        .objects
        .iter()
        .map(|o| o.end_t)
        .fold(0.0, f64::max);
    let last_frame = scene.frames.last().map_or(0.0, |f| f.t);
    let play_ms = last.max(last_frame) + 1000.0 - scene.gameplay_start();
    let whole = hook_s + (intro_ms + result_ms) / 1000.0 + play_ms / rate / 1000.0;
    if whole <= max {
        return Ok(None);
    }
    let lead = LEAD_MS * rate;
    // Map ms of gameplay a window may have. After an early stop the video
    // runs on 300 ms; after the finish come 600 ms of gap and then the result
    // screen (`Scene::result_start`), so a finish window gets less.
    let budget = (max - hook_s) * 1000.0 * rate - lead;
    let len = budget - 300.0 * rate;
    let finish_len = budget - (600.0 + result_ms) * rate;
    if finish_len < 5000.0 * rate {
        bail!("--max-seconds {max} leaves under 5 s of gameplay after the hook and result screen");
    }
    Ok(
        best_window(&scene.pp, first, last, len, finish_len, MIN_TAIL_MS * rate).map(|(s, e)| {
            Cut {
                // Never before the song starts (map time 0): that would be silence.
                start: (s - lead).max(first.min(0.0)),
                end: e + 300.0 * rate,
                finish: e >= last,
            }
        }),
    )
}

/// pp at map time `t`: the last timeline entry at or before `t` (0 before any).
fn pp_at(pp: &[(f64, f64)], t: f64) -> f64 {
    let i = pp.partition_point(|&(pt, _)| pt <= t);
    if i == 0 { 0.0 } else { pp[i - 1].1 }
}

/// The best stretch of gameplay between `first` and `last` (map time), or
/// `None` when the whole play fits. A window is `len` ms long, or
/// `finish_len` when it ends on the finish (the result screen that follows
/// takes the rest of the budget). `pp` is `(time, pp)` after each object
/// (`sim::pp::timeline`), times non-decreasing. Ties go to the later window.
pub fn best_window(
    pp: &[(f64, f64)],
    first: f64,
    last: f64,
    len: f64,
    finish_len: f64,
    min_tail: f64,
) -> Option<(f64, f64)> {
    if last - first <= finish_len || len <= 0.0 {
        return None;
    }
    let peak = pp.iter().map(|p| p.1).fold(0.0, f64::max);
    // A window ends at the earliest possible point, after any object, or on
    // the finish. Stopping just short of the finish is a poor edit (the end is
    // right there, with the result screen), so a window that stops early ends
    // at least the result screen's span, and `min_tail`, before the finish.
    let latest_open = last - (len - finish_len).max(min_tail);
    let open_ends = std::iter::once(first + len)
        .chain(pp.iter().map(|p| p.0))
        .filter(|&e| e >= first + len && e < latest_open)
        .map(|e| (e, len));
    let finish = (finish_len > 0.0).then_some((last, finish_len));
    let mut best: Option<(f64, f64, f64)> = None;
    for (end, l) in open_ends.chain(finish) {
        // pp per ms, so a shorter finish window competes fairly.
        let mut climb = pp_at(pp, end) - pp_at(pp, end - l);
        if end >= last {
            climb += FINISH_BONUS * peak;
        }
        let score = climb / l;
        if best.is_none_or(|(_, _, s)| score >= s) {
            best = Some((end, l, score));
        }
    }
    best.map(|(end, l, _)| (end - l, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One object per second; pp rises `rate(i)` per object.
    fn timeline(n: usize, rate: impl Fn(usize) -> f64) -> Vec<(f64, f64)> {
        let mut pp = 0.0;
        (0..n)
            .map(|i| {
                pp += rate(i);
                (i as f64 * 1000.0, pp)
            })
            .collect()
    }

    #[test]
    fn a_play_that_fits_is_not_cut() {
        let pp = timeline(10, |_| 1.0);
        assert_eq!(best_window(&pp, 0.0, 9000.0, 9000.0, 9000.0, 0.0), None);
        assert_eq!(best_window(&pp, 0.0, 9000.0, 20_000.0, 15_000.0, 0.0), None);
    }

    #[test]
    fn picks_the_hard_section() {
        // Easy, then a hard stretch at 40-60 s, then easy to the end.
        let pp = timeline(120, |i| if (40..60).contains(&i) { 10.0 } else { 1.0 });
        let (s, e) = best_window(&pp, 0.0, 119_000.0, 20_000.0, 15_000.0, 0.0).unwrap();
        assert_eq!(e - s, 20_000.0);
        assert!(s >= 39_000.0 && e <= 60_000.0, "{s}..{e}");
    }

    #[test]
    fn an_even_play_keeps_the_finish() {
        let pp = timeline(120, |_| 1.0);
        assert_eq!(
            best_window(&pp, 0.0, 119_500.0, 30_000.0, 30_000.0, 0.0),
            Some((89_500.0, 119_500.0))
        );
    }

    #[test]
    fn a_miss_pulls_the_window_away() {
        // Even pp, but a miss at 100 s costs 50 pp: keep the part before it.
        let pp = timeline(120, |i| if i == 100 { -50.0 } else { 2.0 });
        let (_, e) = best_window(&pp, 0.0, 119_000.0, 30_000.0, 30_000.0, 0.0).unwrap();
        assert!(e < 100_000.0, "ends at {e}");
    }

    #[test]
    fn no_window_stops_just_short_of_the_finish() {
        // Misses in the last 5 s cost pp, but stopping 1 s before the end
        // would drop the finish and the result screen.
        let pp = timeline(120, |i| if i >= 115 { -20.0 } else { 2.0 });
        let (_, e) = best_window(&pp, 0.0, 119_500.0, 110_000.0, 100_000.0, 0.0).unwrap();
        assert_eq!(e, 119_500.0);
    }

    #[test]
    fn without_a_result_screen_the_end_is_kept_or_left_well_alone() {
        // Even pp, finish window as long as the rest (no result screen):
        // a window may not stop in the last 5 s.
        let pp = timeline(120, |i| if i >= 116 { -5.0 } else { 2.0 });
        let (_, e) = best_window(&pp, 0.0, 119_500.0, 60_000.0, 59_000.0, 5000.0).unwrap();
        assert!(e == 119_500.0 || e <= 114_500.0, "ends at {e}");
    }

    #[test]
    fn the_finish_window_is_shorter() {
        let pp = timeline(120, |_| 1.0);
        assert_eq!(
            best_window(&pp, 0.0, 119_500.0, 30_000.0, 20_000.0, 0.0),
            Some((99_500.0, 119_500.0))
        );
    }
}
