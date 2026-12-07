//! Live performance points: rosu-pp's gradual calculator fed with the simulated
//! judgements, one object at a time.

use std::path::Path;

use anyhow::{Context, Result};
use rosu_pp::osu::{OsuGradualPerformance, OsuScoreState};
use rosu_pp::{Beatmap, Difficulty};

use super::judge::{EventKind, Hit, Judgements};

/// `(time, pp)` after each object is fully judged, times non-decreasing.
pub type Timeline = Vec<(f64, f64)>;

pub fn timeline(
    osu_file: &Path,
    legacy_mods: u32,
    clock_rate: f64,
    lazer: bool,
    objects: usize,
    j: &Judgements,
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
