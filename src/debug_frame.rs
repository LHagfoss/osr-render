//! `--debug-frame`: one frame rendered to a PNG instead of a video, with
//! optional marks (TikTok's covered areas, the face cam box).

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::sim::Scene;
use crate::{coded, config, render};

/// Tint TikTok's covered areas red (debug frames only).
fn shade_safe_zones(pixels: &mut [u8], width: u32, height: u32) {
    for r in crate::sim::layout::tiktok_covered(width, height) {
        tint(pixels, width, height, r, [1.0, 0.0, 0.0]);
    }
}

/// Mix 40% of `rgb` into the box `[x, y, w, h]` of an RGBA buffer.
fn tint(pixels: &mut [u8], width: u32, height: u32, [x, y, w, h]: [f32; 4], rgb: [f32; 3]) {
    let (x0, y0) = (x.max(0.0) as u32, y.max(0.0) as u32);
    let (x1, y1) = (((x + w) as u32).min(width), ((y + h) as u32).min(height));
    for py in y0..y1 {
        for px in x0..x1 {
            let i = ((py * width + px) * 4) as usize;
            for c in 0..3 {
                pixels[i + c] = (pixels[i + c] as f32 * 0.6 + 255.0 * 0.4 * rgb[c]) as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn debug_png(
    scene: &Scene,
    at: &str,
    width: u32,
    height: u32,
    background: Option<image::RgbaImage>,
    atlas: Option<image::RgbaImage>,
    overlay: Option<image::RgbaImage>,
    output: Option<PathBuf>,
    preset_name: &str,
    safe_zones: bool,
    facecam: Option<[f32; 4]>,
) -> Result<Value> {
    let t = if at == "mid" {
        let (a, b) = scene.time_range();
        (a + b) / 2.0
    } else if let Some(ms) = at.strip_prefix("intro:") {
        let ms: f64 = ms.parse().context("intro:<ms into the intro screen>")?;
        scene
            .intro_start()
            .context("this render has no intro screen")?
            + ms * scene.mods.clock_rate
    } else if let Some(ms) = at.strip_prefix("result:") {
        let ms: f64 = ms.parse().context("result:<ms into the result screen>")?;
        scene
            .result_start()
            .context("this render has no result screen")?
            + ms * scene.mods.clock_rate
    } else if let Some(n) = at.strip_prefix("obj:") {
        let n: usize = n.parse().context("obj:<index>")?;
        scene
            .map
            .objects
            .get(n)
            .context("object index out of range")?
            .t
    } else {
        at.parse::<f64>().context(
            "--debug-frame takes a time in ms, \"mid\", \"obj:<index>\", \"intro:<ms>\" or \"result:<ms>\"",
        )?
    };
    let mut renderer = render::Renderer::new(render::Options {
        width,
        height,
        blur_samples: 1,
        background,
        skin_atlas: atlas,
        overlay,
        nv12: false,
    })
    .map_err(coded(4))?;
    let list = scene.draw(t);
    let sprites = list.sprites.len();
    let start = std::time::Instant::now();
    let mut pixels = renderer.render(&[list]).map_err(coded(4))?;
    if safe_zones && height > width {
        shade_safe_zones(&mut pixels, width, height);
    }
    // The face cam is added by ffmpeg; mark its box.
    if let Some(r) = facecam {
        tint(&mut pixels, width, height, r, [0.25, 0.5, 1.0]);
    }
    let gpu_ms = start.elapsed().as_secs_f64() * 1000.0;
    let out = output.unwrap_or_else(|| config::debug_dir().join("debug_frame.png"));
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    image::save_buffer(&out, &pixels, width, height, image::ColorType::Rgba8)
        .with_context(|| format!("writing {}", out.display()))?;
    let human = format!(
        "wrote {} at t={t:.0}ms ({} sprites, {:.1} ms, preset {preset_name})",
        out.display(),
        sprites,
        gpu_ms,
    );
    Ok(
        json!({ "ok": true, "output": out, "time_ms": t, "sprites": sprites, "preset": preset_name,
               "adapter": renderer.adapter_info, "frame_ms": gpu_ms, "human": human }),
    )
}
