//! The frame loop: sim → GPU → ffmpeg, with progress reporting.

use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use serde_json::json;

use crate::encode::{Encoder, Settings};
use crate::render::Renderer;
use crate::sim::Scene;

pub struct Range {
    /// Map time of the first frame (ms).
    pub start: f64,
    /// Map time after the last frame (ms).
    pub end: f64,
}

/// Frames shown before the range, all frozen at one map time (the result hook).
#[derive(Clone, Copy)]
pub struct Hook {
    pub t: f64,
    pub frames: u64,
}

pub struct Summary {
    pub frames: u64,
    pub video_seconds: f64,
    pub wall_seconds: f64,
}

impl Summary {
    pub fn fps(&self) -> f64 {
        self.frames as f64 / self.wall_seconds.max(1e-9)
    }

    pub fn realtime(&self) -> f64 {
        self.video_seconds / self.wall_seconds.max(1e-9)
    }
}

/// Frames needed to cover `range` (one frame advances map time by 1000/fps * rate).
pub fn frame_count(range: &Range, fps: u32, rate: f64) -> u64 {
    let step = 1000.0 / fps as f64 * rate;
    ((range.end - range.start) / step).ceil().max(1.0) as u64
}

pub fn render(
    scene: &Scene,
    renderer: &mut Renderer,
    out: &Path,
    settings: &Settings,
    range: &Range,
    hook: Option<Hook>,
    json: bool,
) -> Result<Summary> {
    let rate = scene.mods.clock_rate;
    // One video frame advances map time by 1000/fps * rate.
    let step = 1000.0 / settings.fps as f64 * rate;
    let held = hook.map_or(0, |h| h.frames);
    let frames = held + frame_count(range, settings.fps, rate);
    let mut enc = Encoder::spawn(out, settings)?;
    let started = Instant::now();
    let mut last_report = Instant::now();
    // Frames handed to ffmpeg so far: the renderer returns them a little late.
    let mut pushed = 0u64;
    let mut push = |enc: &mut Encoder, mut f: Vec<u8>| -> Result<()> {
        if settings.transitions.is_some()
            && let Some(l) = crate::edit::look(pushed, frames, settings.fps)
        {
            crate::edit::apply(&mut f, settings.width, settings.height, l);
        }
        pushed += 1;
        enc.push(f)
    };
    for i in 0..frames {
        let n = renderer.blur_samples;
        let subs: Vec<_> = match hook {
            Some(h) if i < held => (0..n).map(|_| scene.draw_sub(h.t, h.t)).collect(),
            _ => {
                let t = range.start + (i - held) as f64 * step;
                (0..n)
                    .map(|k| scene.draw_sub(t + step * k as f64 / n as f64, t))
                    .collect()
            }
        };
        for f in renderer.submit(&subs)? {
            push(&mut enc, f)?;
        }
        if last_report.elapsed().as_secs_f64() >= 1.0 {
            last_report = Instant::now();
            report(i + 1, frames, started, settings.fps, json);
        }
    }
    for f in renderer.finish()? {
        push(&mut enc, f)?;
    }
    enc.finish()?;
    let summary = Summary {
        frames,
        video_seconds: frames as f64 / settings.fps as f64,
        wall_seconds: started.elapsed().as_secs_f64(),
    };
    if !json {
        eprintln!();
    }
    Ok(summary)
}

fn report(done: u64, total: u64, started: Instant, fps: u32, json: bool) {
    let wall = started.elapsed().as_secs_f64();
    let rfps = done as f64 / wall;
    let realtime = rfps / fps as f64;
    if json {
        println!(
            "{}",
            json!({ "event": "progress", "frame": done, "frames": total,
                    "percent": (done as f64 / total as f64 * 1000.0).round() / 10.0,
                    "fps": rfps.round(), "realtime": (realtime * 100.0).round() / 100.0 })
        );
    } else {
        eprint!(
            "\r  {:5.1}%  frame {done}/{total}  {rfps:.0} fps  {realtime:.2}x realtime   ",
            done as f64 / total as f64 * 100.0
        );
    }
}
