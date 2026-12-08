//! Live performance points: rosu-pp's gradual calculator fed with the simulated
//! judgements, one object at a time.

use std::path::Path;

use anyhow::{Context, Result};
use rosu_pp::osu::{OsuGradualPerformance, OsuScoreState};
use rosu_pp::{Beatmap, Difficulty};

use super::judge::{EventKind, Hit, Judgements};

/// `(time, pp)` after each object is fully judged, times non-decreasing.
pub type Timeline = Vec<(f64, f64)>;

/// Use the result screen’s pp for the last judgement when available.
pub fn timeline(
    osu_file: &Path,
    legacy_mods: u32,
    clock_rate: f64,
    lazer: bool,
    objects: usize,
    j: &Judgements,
    final_pp: Option<f64>,
) -> Result<Timeline> {
    let map = Beatmap::from_path(osu_file)
        .with_context(|| format!("reading {} for pp", osu_file.display()))?;
    let diff = Difficulty::new()
        .mods(legacy_mods)
        .clock_rate(clock_rate)
        .lazer(lazer);
    let mut gradual =
        OsuGradualPerformance::new(diff, &map).map_err(|e| anyhow::anyhow!("pp: {e}"))?;

    // Per object: its own results, and when its last judgement happened.
    #[derive(Clone, Copy, Default)]
    struct Own {
        hit: Option<Hit>,
        ticks: u32,
        tail: bool,
        done_t: f64,
    }
    let mut own = vec![Own::default(); objects];
    for e in &j.events {
        let o = &mut own[e.obj];
        o.done_t = o.done_t.max(e.t);
        match e.kind {
            EventKind::Object(h) => o.hit = Some(h),
            EventKind::Tick { hit: true, .. } => o.ticks += 1,
            EventKind::Tail { hit } => o.tail = hit,
            _ => {}
        }
    }

    let mut state = OsuScoreState::new();
    let mut out = Vec::with_capacity(objects);
    let mut last_t = f64::MIN;
    for o in &own {
        let r = &mut state.hitresults;
        match o.hit.unwrap_or(Hit::Miss) {
            Hit::Great => r.n300 += 1,
            Hit::Ok => r.n100 += 1,
            Hit::Meh => r.n50 += 1,
            Hit::Miss => r.misses += 1,
        }
        r.large_tick_hits += o.ticks;
        if o.tail {
            r.slider_end_hits += 1;
        }
        last_t = last_t.max(o.done_t);
        state.max_combo = j.state_at(last_t).max_combo;
        let Some(attrs) = gradual.next(state.clone()) else {
            break;
        };
        out.push((last_t, attrs.pp));
    }
    // Our judgements (and lazer's tick/tail counts) can differ a little from
    // osu!'s, so the gradual pp may end off the official number. Ease the
    // whole curve towards it over the play instead of jumping on the last note.
    if let (Some(&(end_t, last)), Some(final_pp)) = (out.last(), final_pp)
        && last > 0.0
    {
        let start_t = out[0].0;
        let span = (end_t - start_t).max(1.0);
        let ratio = final_pp / last;
        for (t, pp) in &mut out {
            let k = ((*t - start_t) / span).clamp(0.0, 1.0);
            *pp *= 1.0 + (ratio - 1.0) * k;
        }
    }
    if let (Some((_, pp)), Some(final_pp)) = (out.last_mut(), final_pp) {
        *pp = final_pp;
    }
    Ok(out)
}

/// Final judgement counts of a play (for the official pp and the map's max combo).
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub n300: u32,
    pub n100: u32,
    pub n50: u32,
    pub misses: u32,
    pub max_combo: u32,
    /// Lazer only: slider ticks/repeats and tails hit (None = let rosu-pp assume).
    pub large_tick_hits: Option<u32>,
    pub slider_end_hits: Option<u32>,
}

/// pp for an SS (every object a 300, full combo) with these mods.
pub fn ss_pp(osu_file: &Path, legacy_mods: u32, clock_rate: f64, lazer: bool) -> Result<f64> {
    let map = Beatmap::from_path(osu_file)
        .with_context(|| format!("reading {} for pp", osu_file.display()))?;
    Ok(rosu_pp::Performance::new(&map)
        .mods(legacy_mods)
        .clock_rate(clock_rate)
        .lazer(lazer)
        .calculate()
        .pp())
}

/// `(pp, map max combo, star rating with mods)` for a finished play.
pub fn final_pp(
    osu_file: &Path,
    legacy_mods: u32,
    clock_rate: f64,
    lazer: bool,
    c: &Counts,
) -> Result<(f64, u32, f64)> {
    let map = Beatmap::from_path(osu_file)
        .with_context(|| format!("reading {} for pp", osu_file.display()))?;
    let mut p = rosu_pp::Performance::new(&map)
        .mods(legacy_mods)
        .clock_rate(clock_rate)
        .lazer(lazer)
        .n300(c.n300)
        .n100(c.n100)
        .n50(c.n50)
        .misses(c.misses)
        .combo(c.max_combo);
    if let Some(n) = c.large_tick_hits {
        p = p.large_tick_hits(n);
    }
    if let Some(n) = c.slider_end_hits {
        p = p.slider_end_hits(n);
    }
    let attrs = p.calculate();
    Ok((attrs.pp(), attrs.max_combo(), attrs.stars()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::judge::{Event, State};

    #[test]
    fn last_live_pp_matches_result_with_different_judgements() {
        let map = std::env::temp_dir().join(format!("osr-final-pp-{}.osu", std::process::id()));
        std::fs::write(
            &map,
            concat!(
                "osu file format v14\n\n[General]\nMode:0\n\n",
                "[Difficulty]\nCircleSize:4\nOverallDifficulty:8\n\n",
                "[TimingPoints]\n0,500,4,2,1,100,1,0\n\n",
                "[HitObjects]\n64,192,1000,1,0\n448,192,1200,1,0\n",
            ),
        )
        .unwrap();
        let j = Judgements {
            events: vec![
                Event {
                    t: 1000.0,
                    obj: 0,
                    kind: EventKind::Object(Hit::Great),
                    pos: Default::default(),
                },
                Event {
                    t: 1200.0,
                    obj: 1,
                    kind: EventKind::Object(Hit::Ok),
                    pos: Default::default(),
                },
            ],
            states: vec![
                State {
                    max_combo: 1,
                    ..Default::default()
                },
                State {
                    max_combo: 2,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let counts = Counts {
            n300: 2,
            max_combo: 2,
            ..Default::default()
        };
        let (result_pp, _, _) = final_pp(&map, 0, 1.0, true, &counts).unwrap();
        let simulated = timeline(&map, 0, 1.0, true, 2, &j, None).unwrap();
        let live = timeline(&map, 0, 1.0, true, 2, &j, Some(result_pp)).unwrap();
        std::fs::remove_file(map).unwrap();

        assert_eq!(live[..1], simulated[..1]);
        assert_ne!(simulated.last(), live.last());
        assert_eq!(live.last(), Some(&(1200.0, result_pp)));
    }
}
