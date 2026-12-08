//! Stage 2: what to render. `timing` decides the intro, result screen, hook
//! and highlight cut (the scene and play card depend on them); `plan` turns
//! that into one `(output, range)` per video: the whole replay or one clip per
//! miss.

use std::path::PathBuf;

use anyhow::Result;

use super::prepare::Prepared;
use crate::config::preset::Preset;
use crate::sim::Scene;
use crate::sim::highlight::Cut;
use crate::{RenderArgs, coded, outputs, video};

/// The screens around the gameplay and the highlight cut.
pub struct Timing {
    /// Map-stats intro length (ms of video); 0 = none.
    pub intro_ms: f64,
    /// Result screen length (ms of video); 0 = none.
    pub result_ms: f64,
    /// The result screen shown first, frozen, for this long (s); 0 = none.
    pub hook_s: f64,
    /// `--max-seconds`'s best stretch of the play.
    pub cut: Option<Cut>,
}

pub fn timing(scene: &Scene, p: &Preset, args: &RenderArgs) -> Result<Timing> {
    let mut intro_ms =
        if p.hud.intro_screen.unwrap() && args.start.is_none() && args.around_miss.is_none() {
            p.hud.intro_seconds.unwrap().max(0.0) as f64 * 1000.0
        } else {
            0.0
        };
    let result_ms = if p.hud.result_screen.unwrap() {
        p.hud.result_seconds.unwrap().max(0.0) as f64 * 1000.0
    } else {
        0.0
    };
    let mut hook_s = args.hook.unwrap_or(0.0).max(0.0);
    if hook_s > 0.0 && result_ms <= 0.0 {
        eprintln!("warning: --hook needs the result screen; no hook");
        hook_s = 0.0;
    }
    let cut = match args.max_seconds {
        Some(max) => crate::sim::highlight::plan(scene, max, hook_s, intro_ms, result_ms)
            .map_err(coded(1))?,
        None => None,
    };
    if cut.is_some() {
        intro_ms = 0.0;
    }
    Ok(Timing {
        intro_ms,
        result_ms,
        hook_s,
        cut,
    })
}

/// The videos to write.
pub struct Plan {
    /// `(output, range)` per video; empty when `--around-miss` finds nothing.
    pub jobs: Vec<(PathBuf, video::Range)>,
    pub hook: Option<video::Hook>,
    /// Map times of the misses and combo breaks (for the sidecar).
    pub misses: Vec<f64>,
    /// One clip per miss instead of one video.
    pub clips: bool,
}

pub fn plan(prep: &Prepared, args: &RenderArgs) -> Plan {
    let scene = &prep.scene;
    let t = &prep.timing;
    let (auto_start, auto_end) = scene.time_range();
    let full = match t.cut {
        Some(c) => video::Range {
            start: c.start,
            end: if c.finish { auto_end } else { c.end },
        },
        None => video::Range {
            start: args.start.unwrap_or(auto_start),
            end: args.end.unwrap_or(auto_end),
        },
    };
    // The hook: the result screen frozen once every layer is in.
    let hook = match scene.result_start() {
        Some(rs) if t.hook_s > 0.0 => Some(video::Hook {
            t: rs + (t.result_ms - 2500.0).max(0.0) * prep.rate,
            frames: (t.hook_s * prep.fps as f64).round() as u64,
        }),
        _ => None,
    };
    let misses = scene.judgements.miss_times();
    let jobs = match args.around_miss {
        Some(secs) => {
            let hi = scene.result_start().unwrap_or(full.end).min(full.end);
            outputs::miss_ranges(&misses, secs.max(0.5) * 1000.0 * prep.rate, full.start, hi)
                .into_iter()
                .enumerate()
                .map(|(i, r)| (outputs::clip_path(&prep.out, i + 1), r))
                .collect()
        }
        None => vec![(prep.out.clone(), full)],
    };
    Plan {
        jobs,
        hook,
        misses,
        clips: args.around_miss.is_some(),
    }
}
