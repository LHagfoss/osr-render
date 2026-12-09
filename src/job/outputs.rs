//! Stage 4: the thumbnail and sidecar next to the (first) video, and the
//! `--json` result.

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::plan::Plan;
use super::prepare::Prepared;
use super::run::{Media, Rendered};
use crate::{RenderArgs, coded, outputs, thumbnail};

pub fn finish(
    prep: &Prepared,
    plan: &Plan,
    media: &Media,
    done: &Rendered,
    args: &RenderArgs,
    portrait_cover: Option<&std::path::Path>,
) -> Result<Value> {
    let (out, clips, fps) = (&prep.out, plan.clips, prep.fps);
    let (preset_name, p, total) = (&prep.preset_name, &prep.p, &done.total);
    let thumb = (!args.no_thumbnail).then(|| outputs::side_file(out, clips, ".jpg"));
    if let Some(path) = &thumb {
        thumbnail::write(&prep.shown, &prep.card_info(), path).map_err(coded(4))?;
    }
    if let Some(path) = portrait_cover.filter(|_| prep.height > prep.width) {
        let cover = thumbnail::card::portrait_cover(
            &prep.shown,
            &prep.card_info(),
            prep.width,
            prep.height,
        );
        image::DynamicImage::ImageRgba8(cover)
            .to_rgb8()
            .save(path)
            .with_context(|| format!("writing {}", path.display()))
            .map_err(coded(4))?;
    }
    let sidecar = (!args.no_sidecar).then(|| outputs::side_file(out, clips, ".json"));
    let render_info = json!({
        "preset": preset_name, "skin": p.look.skin, "width": prep.width, "height": prep.height,
        "fps": fps, "codec": media.codec.name(), "frames": total.frames,
        "video_seconds": (total.video_seconds * 10.0).round() / 10.0,
        "wall_seconds": (total.wall_seconds * 10.0).round() / 10.0,
        "realtime": (total.realtime() * 100.0).round() / 100.0,
        "build": crate::version::build(),
    });
    if let Some(path) = &sidecar {
        let doc = outputs::sidecar(&outputs::SidecarIn {
            map: &prep.scene.map,
            replay: &prep.rep,
            summary: &prep.final_sum,
            online: &prep.online,
            misses: &plan.misses,
            video_start: plan.jobs[0].1.start,
            clips,
            videos: &done.videos,
            thumbnail: thumb.as_deref(),
            render: &render_info,
        });
        std::fs::write(path, serde_json::to_vec_pretty(&doc)?)
            .with_context(|| format!("writing {}", path.display()))?;
    }

    let what = if clips {
        format!("{} miss clips next to {}", plan.jobs.len(), out.display())
    } else {
        out.display().to_string()
    };
    let human = format!(
        "wrote {what} ({} frames, {:.1}s video in {:.1}s: {:.0} fps, {:.2}x realtime, preset {preset_name}, skin {})",
        total.frames,
        total.video_seconds,
        total.wall_seconds,
        total.fps(),
        total.realtime(),
        p.look.skin.as_deref().unwrap_or("none"),
    );
    let output = if clips { Value::Null } else { json!(out) };
    let hook = plan.hook;
    let cut = prep.timing.cut;
    Ok(
        json!({ "ok": true, "output": output, "clips": if clips { json!(done.videos) } else { Value::Null },
               "sidecar": sidecar, "thumbnail": thumb,
               "preset": preset_name, "online": prep.online,
               "skin": p.look.skin, "frames": total.frames,
               "video_seconds": (total.video_seconds * 10.0).round() / 10.0,
               "wall_seconds": (total.wall_seconds * 10.0).round() / 10.0,
               "fps": total.fps().round(), "realtime": (total.realtime() * 100.0).round() / 100.0,
               "codec": media.codec.name(), "adapter": done.adapter, "music": media.music,
               "hitsounds": done.hitsounds, "score": prep.score,
               "highlight": cut.map(|c| json!({ "start_ms": c.start.round(), "end_ms": c.end.round(), "finish": c.finish })),
               "hook_seconds": hook.map_or(0.0, |h| h.frames as f64 / fps as f64),
               "facecam": media.cam.as_ref().map(|(_, rect, s)| s.json(*rect)),
               "human": human }),
    )
}
