//! One render job: resolve the preset, load map/replay/skin, judge, mix hitsounds,
//! then render frames into ffmpeg (or a single debug PNG).
//!
//! Stages: `prepare` (preset, skin, scene, shared assets) → `plan` (which
//! videos, which ranges) → `run` (audio mix, encoder, frame loop) →
//! `outputs` (thumbnail, sidecar, `--json` result).

mod outputs;
mod plan;
pub mod prepare;
mod run;

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Value, json};

use crate::{Loaded, RenderArgs, coded};

pub fn render(replay: &Path, args: &RenderArgs, json: bool, offline: bool) -> Result<Value> {
    let loaded = crate::load(replay, args.beatmap.as_deref(), offline)?;
    render_loaded(loaded, args, json, offline, None)
}

/// `render` for a replay and map already loaded (`short::all` loads once for
/// its three templates).
pub fn render_loaded(
    loaded: Loaded,
    args: &RenderArgs,
    json: bool,
    offline: bool,
    portrait_cover: Option<&Path>,
) -> Result<Value> {
    let mut prep = prepare::prepare(loaded, args, offline, portrait_cover.is_some())?;
    if let Some(at) = &args.debug_frame {
        return prepare::debug_png(prep, at, args);
    }
    let media = run::media(&prep, args)?;
    let plan = plan::plan(&prep, args);
    if plan.jobs.is_empty() {
        let human = "no misses or combo breaks in this replay; nothing to clip".to_string();
        return Ok(json!({ "ok": true, "clips": [], "online": prep.online, "human": human }));
    }
    // The hook text over the start of the (single) video.
    if prep.p.edit.hook_text.unwrap() && !plan.clips {
        prep.scene.hook = Some(crate::sim::hook::HookText {
            start: plan.jobs[0].1.start,
            lines: crate::sim::hook::lines(&prep.shown),
        });
    }
    let done = run::run(&mut prep, &plan, &media, args, json)?;
    outputs::finish(&prep, &plan, &media, &done, args, portrait_cover)
}

pub fn batch(replays: &[PathBuf], args: &RenderArgs, json: bool, offline: bool) -> Result<()> {
    if args.output.is_some() && replays.len() > 1 {
        return Err(anyhow::anyhow!("--output only works with one replay")).map_err(coded(1));
    }
    let mut failed = 0;
    for r in replays {
        match render(r, args, json, offline) {
            Ok(v) => {
                if json {
                    println!("{v}");
                } else {
                    println!("{}", v["human"].as_str().unwrap_or(""));
                }
            }
            Err(e) => {
                failed += 1;
                if json {
                    println!(
                        "{}",
                        json!({ "ok": false, "replay": r, "error": format!("{e:#}") })
                    );
                } else {
                    eprintln!("failed {}: {e:#}", r.display());
                }
            }
        }
    }
    if failed > 0 {
        return Err(anyhow::anyhow!(
            "{failed} of {} renders failed",
            replays.len()
        ));
    }
    Ok(())
}
