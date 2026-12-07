//! One render job: resolve the preset, load map/replay/skin, judge, mix hitsounds,
//! then render frames into ffmpeg (or a single debug PNG).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::config::preset::{self, Preset};
use crate::sim::{Look, Scene, SkinView};
use crate::{
    RenderArgs, audio, coded, config, default_name, encode, fetch, outputs, render, skin,
    thumbnail, video,
};

/// The preset with this run's flags applied on top.
fn settings(args: &RenderArgs, mods: &[String]) -> Result<(String, Preset)> {
    let dir = config::config_dir();
    let cfg = preset::load_config(&dir).map_err(coded(2))?;
    let name = preset::choose(&cfg, args.preset.as_deref(), mods);
    let mut p = preset::resolve(&dir, &name).map_err(coded(2))?;
    let v = &mut p.video;
    v.aspect = args.aspect.clone().or(v.aspect.take());
    v.width = args.width.or(v.width);
    v.height = args.height.or(v.height);
    v.fps = args.fps.or(v.fps);
    v.blur_samples = args.blur_samples.or(v.blur_samples);
    v.bitrate = args.bitrate.clone().or(v.bitrate.take());
    v.apply_aspect().map_err(coded(1))?;
    let l = &mut p.look;
    l.skin = args.skin.clone().or(l.skin.take());
    l.background_dim = args.background_dim.or(l.background_dim);
    l.background_blur = args.background_blur.or(l.background_blur);
    l.parallax = args.parallax.or(l.parallax);
    p.hud.judgement_size = args.judgement_size.or(p.hud.judgement_size);
    if args.no_background {
        l.background = Some(false);
    }
    let a = &mut p.audio;
    a.offset_ms = args.audio_offset.or(a.offset_ms);
    a.music_volume = args.music_volume.or(a.music_volume);
    a.hitsound_volume = args.hitsound_volume.or(a.hitsound_volume);
    if args.no_audio {
        a.music = Some(false);
    }
    if args.no_hitsounds {
        a.hitsounds = Some(false);
    }
    if args.no_hud {
        let h = &mut p.hud;
        for f in [
            &mut h.combo,
            &mut h.accuracy,
            &mut h.pp,
            &mut h.judgements,
            &mut h.score,
            &mut h.keys,
            &mut h.hit_error,
            &mut h.intro_screen,
            &mut h.result_screen,
        ] {
            *f = Some(false);
        }
    }
    p.hud.intro_seconds = args.intro_seconds.or(p.hud.intro_seconds);
    if args.no_intro {
        p.hud.intro_screen = Some(false);
    }
    if args.no_result {
        p.hud.result_screen = Some(false);
    }
    Ok((name, p))
}

/// The result screen's numbers: the replay header's (official) values where it has
/// them, else our simulation's.
fn summary(scene: &Scene, rep: &crate::parser::Replay) -> crate::sim::result::Summary {
    use crate::sim::{pp, score};
    let sim = scene.judgements.state_at(f64::MAX);
    let stats = rep.lazer_statistics.as_ref();
    let stat =
        |which: &str, key: &str| stats.and_then(|s| s[which][key].as_u64()).map(|v| v as u32);
    let header = rep.n300 as u32 + rep.n100 as u32 + rep.n50 as u32 + rep.nmiss as u32 > 0;
    let counts = if header {
        [
            rep.n300 as u32,
            rep.n100 as u32,
            rep.n50 as u32,
            rep.nmiss as u32,
        ]
    } else {
        [sim.n300, sim.n100, sim.n50, sim.misses]
    };
    let max_combo = if header {
        rep.max_combo as u32
    } else {
        sim.max_combo
    };
    // Lazer accuracy from the stored statistics, else the simulated one.
    let accuracy = match (
        stat("maximum", "great"),
        stat("statistics", "large_tick_hit"),
        stat("statistics", "slider_tail_hit"),
    ) {
        (Some(objs), ticks, tails) if rep.is_lazer => {
            let max_ticks = stat("maximum", "large_tick_hit").unwrap_or(0);
            let max_tails = stat("maximum", "slider_tail_hit").unwrap_or(0);
            let num = 300.0 * counts[0] as f64
                + 100.0 * counts[1] as f64
                + 50.0 * counts[2] as f64
                + 30.0 * ticks.unwrap_or(0) as f64
                + 150.0 * tails.unwrap_or(0) as f64;
            let den = 300.0 * objs as f64 + 30.0 * max_ticks as f64 + 150.0 * max_tails as f64;
            if den > 0.0 { num / den } else { 1.0 }
        }
        _ => sim.accuracy(rep.is_lazer),
    };
    let c = pp::Counts {
        n300: counts[0],
        n100: counts[1],
        n50: counts[2],
        misses: counts[3],
        max_combo,
        large_tick_hits: stat("statistics", "large_tick_hit"),
        slider_end_hits: stat("statistics", "slider_tail_hit"),
    };
    let (pp, map_max, stars) = match pp::final_pp(
        &scene.map.source,
        rep.mods.bits,
        rep.mods.clock_rate,
        rep.is_lazer,
        &c,
    ) {
        Ok((pp, m, st)) => (Some(pp), Some(m), Some(st)),
        Err(_) => (None, None, None),
    };
    let silver = rep.mods.hidden || rep.mods.flashlight;
    let rank = rep
        .rank
        .clone()
        .unwrap_or_else(|| score::rank(accuracy, counts[3], silver).to_string());
    let total = if header && rep.score > 0 {
        rep.score as u64
    } else {
        scene.score.last().copied().unwrap_or(0)
    };
    crate::sim::result::Summary {
        player: rep.player.clone(),
        mods: rep.mods.acronyms.clone(),
        score: total,
        accuracy,
        max_combo,
        map_max_combo: map_max,
        pp,
        stars,
        counts,
        rank,
    }
}

/// Blur the background once on the CPU. `px` is the blur in 1080p screen pixels;
/// the image is scaled to the frame height, so convert to the image's own pixels.
fn blur_background(img: image::DynamicImage, px: f32) -> image::RgbaImage {
    let img = img.to_rgba8();
    if px <= 0.0 {
        return img;
    }
    let sigma = px * img.height() as f32 / 1080.0;
    image::imageops::fast_blur(&img, sigma.max(0.5))
}

/// Skin by name in `skins/`, or a folder path; "none" = built-in look.
fn load_skin(name: &str) -> Result<Option<skin::Skin>> {
    if name.eq_ignore_ascii_case("none") || name.is_empty() {
        return Ok(None);
    }
    let by_name = config::skins_dir().join(name);
    let path = if by_name.is_dir() {
        by_name
    } else {
        PathBuf::from(name)
    };
    if !path.is_dir() {
        return Err(anyhow::anyhow!(
            "skin {name:?} not found (installed: {})",
            skin::list(&config::skins_dir()).join(", ")
        ))
        .map_err(coded(2));
    }
    skin::Skin::load(&path).map(Some).map_err(coded(2))
}

fn mod_list(acronyms: &str) -> Vec<String> {
    acronyms
        .as_bytes()
        .chunks(2)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect()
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

pub fn render(replay: &Path, args: &RenderArgs, json: bool, offline: bool) -> Result<Value> {
    let crate::Loaded {
        map,
        replay: mut rep,
        online,
        ..
    } = crate::load(replay, args.beatmap.as_deref(), offline)?;
    let (preset_name, p) = settings(args, &mod_list(&rep.mods.acronyms))?;
    if args.max_seconds.is_some()
        && (args.start.is_some() || args.end.is_some() || args.around_miss.is_some())
    {
        return Err(anyhow::anyhow!(
            "--max-seconds picks its own range; drop --start/--end/--around-miss"
        ))
        .map_err(coded(1));
    }
    // The HUD font; cached once, read by `font::get` (Arial if this fails).
    if let Err(e) = fetch::ui_font(crate::font::HUD_WEIGHT, offline) {
        eprintln!("warning: HUD font: {e:#}");
    }
    let (width, height) = (p.video.width.unwrap(), p.video.height.unwrap());
    let fps = p.video.fps.unwrap();
    let mut skin = load_skin(p.look.skin.as_deref().unwrap_or("none"))?;
    let real_hidden = rep.mods.hidden;
    if args.no_hd_fade {
        rep.mods.hidden = false;
    }
    let out = args
        .output
        .clone()
        .unwrap_or_else(|| config::out_dir().join(default_name(&map, &rep)));
    let rate = rep.mods.clock_rate;
    let mut scene = Scene::new(
        map,
        rep.frames.clone(),
        rep.mods.clone(),
        rep.is_lazer,
        width,
        height,
    );
    let n = scene.map.objects.len();
    let pp_timeline = match crate::sim::pp::timeline(
        &scene.map.source,
        rep.mods.bits,
        rate,
        rep.is_lazer,
        n,
        &scene.judgements,
    ) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("warning: no pp ({e:#})");
            Vec::new()
        }
    };
    scene.set_pp(pp_timeline);
    let multiplier = crate::sim::score::multiplier(&rep.mods, &rep.timestamp);
    scene.score = crate::sim::score::timeline(&scene.judgements, rep.is_lazer, multiplier);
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
        Some(max) => crate::sim::highlight::plan(&scene, max, hook_s, intro_ms, result_ms)
            .map_err(coded(1))?,
        None => None,
    };
    if cut.is_some() {
        intro_ms = 0.0;
    }
    let mut final_sum = summary(&scene, &rep);
    // osu!'s own star rating (with mods) when known; rosu-pp can lag behind.
    if let Some(id) = online.beatmap_id {
        match fetch::api::attributes(
            id,
            &mod_list(&rep.mods.acronyms),
            rep.mods.clock_rate,
            offline,
        ) {
            Ok(Some(a)) => final_sum.stars = a["star_rating"].as_f64().or(final_sum.stars),
            Ok(None) => {}
            Err(e) => eprintln!("warning: star rating lookup: {e:#}"),
        }
    }
    scene.stars = final_sum.stars;
    if result_ms > 0.0 {
        scene.result = Some(final_sum.clone());
    }
    let look = Look {
        combo: p.hud.combo.unwrap(),
        accuracy: p.hud.accuracy.unwrap(),
        pp: p.hud.pp.unwrap(),
        judgements: p.hud.judgements.unwrap(),
        show_300: p.hud.show_300.unwrap(),
        judgement_size: p.hud.judgement_size.unwrap().max(0.0),
        score: p.hud.score.unwrap(),
        keys: p.hud.keys.unwrap(),
        hit_error: p.hud.hit_error.unwrap(),
        intro_ms,
        result_ms,
        cursor_size: p.look.cursor_size.unwrap(),
        beatmap_colors: p.look.beatmap_colors.unwrap(),
    };
    let view = skin.as_ref().map(|s| SkinView {
        regions: s.regions.clone(),
        ini: s.ini.clone(),
    });
    scene.set_skin(view, look);
    let atlas = skin.as_mut().map(|s| std::mem::take(&mut s.atlas));

    let want_music = p.audio.music.unwrap() && args.debug_frame.is_none();
    let want_bg = p.look.background.unwrap();
    let set_dir = if want_music || want_bg || p.audio.hitsounds.unwrap() {
        match fetch::beatmapset(scene.map.beatmap_set_id, offline) {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("warning: no beatmapset (music/background/map hitsounds skipped): {e:#}");
                None
            }
        }
    } else {
        None
    };
    let background = if want_bg {
        set_dir
            .as_deref()
            .and_then(|d| fetch::find_in_set(d, &scene.map.background_file))
            .and_then(|p| image::open(&p).ok())
            .map(|img| blur_background(img, p.look.background_blur.unwrap()))
    } else {
        None
    };
    scene.has_background = background.is_some();
    scene.background_dim = p.look.background_dim.unwrap().clamp(0.0, 1.0);
    scene.parallax = p.look.parallax.unwrap().clamp(0.0, 0.2);

    // The play card: the thumbnail, the result screen's layers, the map-stats
    // intro layers and the HUD's player badge.
    let want_thumb = !args.no_thumbnail && args.debug_frame.is_none();
    let want_cover = want_thumb || intro_ms > 0.0;
    let assets = Some(thumbnail::Assets::load(
        &thumbnail::mods::split(&final_sum.mods),
        offline,
    ));
    // osu!'s own pp for the play when known (pp formulas change over time).
    let mut shown = final_sum.clone();
    shown.pp = online.pp.or(shown.pp);
    let card_info = assets.as_ref().map(|a| thumbnail::Info {
        artist: &scene.map.artist,
        title: &scene.map.title,
        version: &scene.map.version,
        background: want_cover
            .then(|| {
                set_dir
                    .as_deref()
                    .and_then(|d| fetch::find_in_set(d, &scene.map.background_file))
                    .and_then(|p| image::open(p).ok())
                    .or_else(|| outputs::online_image(online.cover_url.as_deref(), offline))
            })
            .flatten(),
        avatar: outputs::online_image(online.avatar_url.as_deref(), offline),
        map_rank: online.global_rank,
        clock_rate: scene.mods.clock_rate,
        assets: a,
    });
    let intro_info = (intro_ms > 0.0).then(|| {
        let a = assets.as_ref().unwrap();
        let bg = card_info.as_ref().and_then(|i| i.background.as_ref());
        thumbnail::intro::IntroInfo {
            artist: &scene.map.artist,
            title: &scene.map.title,
            version: &scene.map.version,
            creator: online.mapper.as_deref().unwrap_or(&scene.map.creator),
            status: online.status.as_deref(),
            stars: final_sum.stars.or(online.stars),
            playcount: online.playcount,
            cs: scene.map.cs,
            ar: crate::sim::difficulty::effective_ar(scene.map.ar, rate),
            od: crate::sim::difficulty::effective_od(scene.map.od, rate),
            hp: scene.map.hp,
            bpm: scene.map.bpm * rate,
            length_ms: scene.map.length_ms() / rate,
            objects: scene.map.objects.len(),
            mods: &rep.mods.acronyms,
            clock_rate: rate,
            background: bg,
            assets: a,
        }
    });
    let overlay = card_info.as_ref().map(|info| {
        let (img, parts) = thumbnail::card::build(&shown, info, intro_info.as_ref(), width, height);
        scene.card = parts;
        img
    });

    let s = scene.judgements.state_at(f64::MAX);
    let final_pp = scene.pp.last().map(|x| x.1);
    let score = json!({
        "counts": { "300": s.n300, "100": s.n100, "50": s.n50, "miss": s.misses },
        "max_combo": s.max_combo,
        "accuracy": (s.accuracy(rep.is_lazer) * 10000.0).round() / 100.0,
        "pp": final_pp.map(|p| (p * 10.0).round() / 10.0),
    });

    if let Some(at) = &args.debug_frame {
        return debug_png(
            &scene,
            at,
            width,
            height,
            background,
            atlas,
            overlay,
            args.output.clone(),
            &preset_name,
            args.safe_zones,
        );
    }

    let codec = encode::Codec::detect().map_err(coded(4))?;
    let music = match &args.audio {
        Some(path) if want_music => Some(path.clone()),
        _ if !want_music => None,
        _ => set_dir.as_deref().and_then(|d| {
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
    let (auto_start, auto_end) = scene.time_range();
    let full = match cut {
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
        Some(rs) if hook_s > 0.0 => Some(video::Hook {
            t: rs + (result_ms - 2500.0).max(0.0) * rate,
            frames: (hook_s * fps as f64).round() as u64,
        }),
        _ => None,
    };
    let misses = scene.judgements.miss_times();
    // (output, range) per video: the whole replay, or one clip per miss.
    let jobs: Vec<(PathBuf, video::Range)> = match args.around_miss {
        Some(secs) => {
            let hi = scene.result_start().unwrap_or(full.end).min(full.end);
            outputs::miss_ranges(&misses, secs.max(0.5) * 1000.0 * rate, full.start, hi)
                .into_iter()
                .enumerate()
                .map(|(i, r)| (outputs::clip_path(&out, i + 1), r))
                .collect()
        }
        None => vec![(out.clone(), full)],
    };
    if jobs.is_empty() {
        let human = "no misses or combo breaks in this replay; nothing to clip".to_string();
        return Ok(json!({ "ok": true, "clips": [], "online": online, "human": human }));
    }

    let mut renderer = render::Renderer::new(render::Options {
        width,
        height,
        blur_samples: p.video.blur_samples.unwrap(),
        background,
        skin_atlas: atlas,
        overlay,
    })
    .map_err(coded(4))?;
    let mut videos = Vec::new();
    let mut total = video::Summary {
        frames: 0,
        video_seconds: 0.0,
        wall_seconds: 0.0,
    };
    let mut hitsound_info = Value::Null;
    for (path, range) in &jobs {
        let frames = video::frame_count(range, fps, rate);
        let hitsound_track = if p.audio.hitsounds.unwrap() {
            let tmp = config::cache_dir()
                .join("tmp")
                .join(format!("hitsounds-{}.wav", std::process::id()));
            let (wav, placed, missing) = audio::render_track(
                &scene.map,
                &scene.judgements,
                &audio::Sources {
                    skin: skin.as_ref(),
                    set_dir: set_dir.as_deref(),
                },
                &audio::MixParams {
                    start_ms: range.start,
                    clock_rate: rate,
                    duration_s: frames as f64 / fps as f64,
                    volume: p.audio.hitsound_volume.unwrap(),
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
            codec,
            bitrate: p.video.bitrate.clone().unwrap(),
            audio: music.clone().map(|path| encode::Audio {
                path,
                start_ms: audio_start,
                rate,
                volume: p.audio.music_volume.unwrap() as f64,
                intro: audio_intro,
            }),
            hitsounds: hitsound_track.as_ref().map(|w| w.0.clone()),
            log_dir: config::debug_dir(),
            lead_s: hook.map_or(0.0, |h| h.frames as f64 / fps as f64),
        };
        let sum = video::render(&scene, &mut renderer, path, &settings, range, hook, json)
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

    // Thumbnail and sidecar next to the (first) video.
    let clips = args.around_miss.is_some();
    let thumb = (!args.no_thumbnail).then(|| outputs::side_file(&out, clips, ".jpg"));
    if let (Some(path), Some(info)) = (&thumb, &card_info) {
        thumbnail::write(&shown, info, path).map_err(coded(4))?;
    }
    let sidecar = (!args.no_sidecar).then(|| outputs::side_file(&out, clips, ".json"));
    let first_start = jobs[0].1.start;
    let render_info = json!({
        "preset": preset_name, "skin": p.look.skin, "width": width, "height": height,
        "fps": fps, "codec": codec.name(), "frames": total.frames,
        "video_seconds": (total.video_seconds * 10.0).round() / 10.0,
        "wall_seconds": (total.wall_seconds * 10.0).round() / 10.0,
        "realtime": (total.realtime() * 100.0).round() / 100.0,
    });
    if let Some(path) = &sidecar {
        let doc = outputs::sidecar(&outputs::SidecarIn {
            map: &scene.map,
            replay: &rep,
            summary: &final_sum,
            online: &online,
            misses: &misses,
            video_start: first_start,
            clips,
            videos: &videos,
            thumbnail: thumb.as_deref(),
            render: &render_info,
        });
        std::fs::write(path, serde_json::to_vec_pretty(&doc)?)
            .with_context(|| format!("writing {}", path.display()))?;
    }

    let _ = real_hidden;
    let what = if clips {
        format!("{} miss clips next to {}", jobs.len(), out.display())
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
    Ok(
        json!({ "ok": true, "output": output, "clips": if clips { json!(videos) } else { Value::Null },
               "sidecar": sidecar, "thumbnail": thumb,
               "preset": preset_name, "online": online,
               "skin": p.look.skin, "frames": total.frames,
               "video_seconds": (total.video_seconds * 10.0).round() / 10.0,
               "wall_seconds": (total.wall_seconds * 10.0).round() / 10.0,
               "fps": total.fps().round(), "realtime": (total.realtime() * 100.0).round() / 100.0,
               "codec": codec.name(), "adapter": renderer.adapter_info, "music": music,
               "hitsounds": hitsound_info, "score": score,
               "highlight": cut.map(|c| json!({ "start_ms": c.start.round(), "end_ms": c.end.round(), "finish": c.finish })),
               "hook_seconds": hook.map_or(0.0, |h| h.frames as f64 / fps as f64),
               "human": human }),
    )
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

/// Tint TikTok's covered areas red (debug frames only).
fn shade_safe_zones(pixels: &mut [u8], width: u32, height: u32) {
    for [x, y, w, h] in crate::sim::layout::tiktok_covered(width, height) {
        let (x0, y0) = (x as u32, y as u32);
        let (x1, y1) = (((x + w) as u32).min(width), ((y + h) as u32).min(height));
        for py in y0..y1 {
            for px in x0..x1 {
                let i = ((py * width + px) * 4) as usize;
                pixels[i] = (pixels[i] as f32 * 0.6 + 255.0 * 0.4) as u8;
                pixels[i + 1] = (pixels[i + 1] as f32 * 0.6) as u8;
                pixels[i + 2] = (pixels[i + 2] as f32 * 0.6) as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn debug_png(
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
    })
    .map_err(coded(4))?;
    let list = scene.draw(t);
    let sprites = list.sprites.len();
    let start = std::time::Instant::now();
    let mut pixels = renderer.render(&[list]).map_err(coded(4))?;
    if safe_zones && height > width {
        shade_safe_zones(&mut pixels, width, height);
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
