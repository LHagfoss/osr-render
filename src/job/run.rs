//! Stage 3: render every planned video: mix the hitsound/transition track,
//! set up the encoder (music, intro audio, face cam) and run the frame loop.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::plan::Plan;
use super::prepare::Prepared;
use crate::{RenderArgs, audio, coded, config, encode, fetch, render, video};

/// The encoder's inputs that don't change between videos.
pub struct Media {
    pub codec: encode::Codec,
    /// The song file, when music is on and found.
    pub music: Option<PathBuf>,
    /// The face cam: file, rect in the frame, and its sync to the map.
    pub cam: Option<(PathBuf, [f32; 4], crate::facecam::Synced)>,
}

pub fn media(prep: &Prepared, args: &RenderArgs) -> Result<Media> {
    let scene = &prep.scene;
    let set_dir = prep.set_dir.as_deref();
    let want_music = prep.p.audio.music.unwrap() && args.debug_frame.is_none();
    let codec = encode::Codec::detect().map_err(coded(4))?;
    let music = match &args.audio {
        Some(path) if want_music => Some(path.clone()),
        _ if !want_music => None,
        _ => set_dir.and_then(|d| {
            let found = fetch::find_in_set(d, &scene.map.audio_file);
            if found.is_none() {
                eprintln!(
                    "warning: {} not in beatmapset; rendering without music",
                    scene.map.audio_file
                );
            }
            found
        }),
    };
    let cam = match (&args.facecam, prep.cam_rect) {
        (Some(path), Some(rect)) => {
            let song = args
                .audio
                .clone()
                .or_else(|| set_dir.and_then(|d| fetch::find_in_set(d, &scene.map.audio_file)));
            let synced =
                crate::facecam::sync(path, args.facecam_offset, song.as_deref(), scene, &prep.rep)
                    .map_err(coded(1))?;
            Some((path.clone(), rect, synced))
        }
        _ => None,
    };
    Ok(Media { codec, music, cam })
}

/// Pick the song position (ms) for the muffled intro audio: the mapper's
/// `PreviewTime` when set and not too close to the end, else ~45% into the map.
fn intro_preview_ms(
    map: &crate::parser::Beatmap,
    gameplay_start: f64,
    duration_s: f64,
    rate: f64,
) -> f64 {
    let map_end = map.objects.iter().map(|o| o.end_t).fold(0.0, f64::max);
    let need_ms = duration_s * 1000.0 * rate;
    let max_start = (map_end - need_ms).max(0.0);
    if map.preview_time > 0 && (map.preview_time as f64) < max_start {
        map.preview_time as f64
    } else {
        (gameplay_start + map.length_ms() * 0.45).clamp(0.0, max_start)
    }
}

/// What the videos came to.
pub struct Rendered {
    /// One entry per video: output, range and length.
    pub videos: Vec<Value>,
    pub total: video::Summary,
    /// The last hitsound mix's placed/missing counts.
    pub hitsounds: Value,
    pub adapter: Value,
}

pub fn run(
    prep: &mut Prepared,
    plan: &Plan,
    media: &Media,
    args: &RenderArgs,
    json: bool,
) -> Result<Rendered> {
    let (width, height, fps, rate) = (prep.width, prep.height, prep.fps, prep.rate);
    if prep.p.video.low_priority.unwrap_or(false) {
        video::lower_priority();
    }
    let mut renderer = render::Renderer::new(render::Options {
        width,
        height,
        blur_samples: prep.p.video.blur_samples.unwrap(),
        background: prep.background.take(),
        skin_atlas: prep.atlas.take(),
        overlay: prep.overlay.take(),
        nv12: true,
    })
    .map_err(coded(4))?;
    let p = &prep.p;
    let scene = &prep.scene;
    let intro_ms = prep.timing.intro_ms;
    let hook = plan.hook;
    let mut videos = Vec::new();
    let mut total = video::Summary {
        frames: 0,
        video_seconds: 0.0,
        wall_seconds: 0.0,
    };
    let mut hitsound_info = Value::Null;
    for (path, range) in &plan.jobs {
        let frames = video::frame_count(range, fps, rate);
        let video_s = frames as f64 / fps as f64;
        let transitions = p.edit.transitions.unwrap() && args.around_miss.is_none();
        let sfx_gain = p.edit.transition_sound.unwrap().max(0.0) * 0.4;
        let sfx = if transitions && sfx_gain > 0.0 {
            vec![
                (0.0, audio::sfx::whoosh_in(), sfx_gain),
                (
                    (video_s - crate::edit::OUT_S).max(0.0),
                    audio::sfx::whoosh_out(crate::edit::OUT_S),
                    sfx_gain * 0.6,
                ),
            ]
        } else {
            Vec::new()
        };
        let hitsound_track = if p.audio.hitsounds.unwrap() || !sfx.is_empty() {
            let tmp = config::cache_dir()
                .join("tmp")
                .join(format!("hitsounds-{}.wav", std::process::id()));
            let (wav, placed, missing) = audio::render_track(
                &scene.map,
                &scene.judgements,
                &audio::Sources {
                    skin: prep.skin.as_ref(),
                    set_dir: prep.set_dir.as_deref(),
                    map_samples: p.audio.hitsound_source.unwrap_or_default()
                        == crate::config::preset::HitsoundSource::Map,
                },
                &audio::MixParams {
                    start_ms: range.start,
                    clock_rate: rate,
                    duration_s: video_s,
                    // Silent hits when only the transition sounds are wanted.
                    volume: if p.audio.hitsounds.unwrap() {
                        p.audio.hitsound_volume.unwrap()
                    } else {
                        0.0
                    },
                    sfx,
                },
                &tmp,
            )
            .context("mixing hitsounds")?;
            hitsound_info = json!({ "placed": placed, "missing_samples": missing });
            Some(wav)
        } else {
            None
        };
        let audio_intro = (intro_ms > 0.0).then(|| encode::IntroAudio {
            duration_s: intro_ms / 1000.0,
            preview_ms: intro_preview_ms(
                &scene.map,
                scene.gameplay_start(),
                intro_ms / 1000.0,
                rate,
            ),
        });
        let audio_start = if audio_intro.is_some() {
            scene.gameplay_start() - p.audio.offset_ms.unwrap()
        } else {
            range.start - p.audio.offset_ms.unwrap()
        };
        let settings = encode::Settings {
            width,
            height,
            fps,
            codec: media.codec,
            bitrate: p.video.bitrate.clone().unwrap(),
            audio: media.music.clone().map(|path| encode::Audio {
                path,
                start_ms: audio_start,
                rate,
                volume: p.audio.music_volume.unwrap() as f64,
                intro: audio_intro,
            }),
            hitsounds: hitsound_track.as_ref().map(|w| w.0.clone()),
            log_dir: config::debug_dir(),
            lead_s: hook.map_or(0.0, |h| h.frames as f64 / fps as f64),
            transitions: transitions.then_some(video_s),
            normalize: p.audio.normalize.unwrap(),
            nv12: renderer.is_nv12(),
            facecam: media.cam.as_ref().map(|(path, rect, synced)| {
                let hook_s = hook.map_or(0.0, |h| h.frames as f64 / fps as f64);
                crate::facecam::overlay(
                    path.clone(),
                    *rect,
                    *synced,
                    range.start,
                    rate,
                    crate::facecam::Shown {
                        hook_s,
                        intro_s: if intro_ms > 0.0 {
                            ((scene.gameplay_start() - range.start) / rate / 1000.0).max(0.0)
                        } else {
                            0.0
                        },
                        result_s: scene
                            .result_start()
                            .filter(|_| prep.timing.result_ms > 0.0)
                            .map(|r| (r - range.start) / rate / 1000.0),
                    },
                    &p.facecam,
                )
            }),
        };
        let pace = video::Pace {
            json,
            max_realtime: p.video.max_realtime.unwrap_or(0.0).max(0.0),
        };
        let sum = video::render(scene, &mut renderer, path, &settings, range, hook, pace)
            .map_err(coded(4))?;
        drop(hitsound_track);
        total.frames += sum.frames;
        total.video_seconds += sum.video_seconds;
        total.wall_seconds += sum.wall_seconds;
        videos.push(json!({
            "output": path,
            "start_ms": range.start.round(),
            "end_ms": range.end.round(),
            "seconds": (sum.video_seconds * 10.0).round() / 10.0,
        }));
    }
    Ok(Rendered {
        videos,
        total,
        hitsounds: hitsound_info,
        adapter: json!(renderer.adapter_info),
    })
}
