//! Stage 1: resolve the preset, load the skin and HUD font, build the scene
//! (judgements, score and pp timelines) and the assets every output shares:
//! beatmapset, blurred background and the play card overlay.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use serde_json::{Value, json};

use super::plan::{self, Timing};
use crate::config::preset::{self, Preset};
use crate::config::preset::{ProgressMode, ProgressTime};
use crate::fetch::api::Online;
use crate::parser::Replay;
use crate::sim::layout::Layout;
use crate::sim::result::Summary;
use crate::sim::{Look, Scene, SkinView};
use crate::{Loaded, RenderArgs, coded, config, default_name, fetch, outputs, skin, thumbnail};

/// Everything one render's outputs share.
pub struct Prepared {
    pub preset_name: String,
    pub p: Preset,
    pub rep: Replay,
    pub online: Online,
    /// `-o`, else `out/<default name>`.
    pub out: PathBuf,
    pub scene: Scene,
    pub skin: Option<skin::Skin>,
    /// The skin's texture atlas, taken out of `skin` for the renderer.
    pub atlas: Option<image::RgbaImage>,
    pub set_dir: Option<PathBuf>,
    pub background: Option<image::RgbaImage>,
    /// The play card's layers (`thumbnail::card`); always drawn, an `Option`
    /// so it can be moved into the renderer.
    pub overlay: Option<image::RgbaImage>,
    pub timing: Timing,
    pub cam_rect: Option<[f32; 4]>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub rate: f64,
    /// The official numbers (result screen, sidecar).
    pub final_sum: Summary,
    /// `final_sum` with osu!'s own pp when known.
    pub shown: Summary,
    /// Our simulation's numbers, for the `--json` `score`.
    pub score: Value,
    card: Card,
}

/// The play card's images, owned, so the thumbnail can be drawn after the videos.
struct Card {
    assets: thumbnail::Assets,
    background: Option<image::DynamicImage>,
    avatar: Option<image::DynamicImage>,
}

impl Prepared {
    /// The play card's input, borrowing from the scene and the owned card images.
    pub fn card_info(&self) -> thumbnail::Info<'_> {
        card_info(&self.scene, &self.online, &self.card)
    }
}

fn card_info<'a>(scene: &'a Scene, online: &Online, c: &'a Card) -> thumbnail::Info<'a> {
    thumbnail::Info {
        artist: &scene.map.artist,
        title: &scene.map.title,
        version: &scene.map.version,
        background: c.background.clone(),
        avatar: c.avatar.clone(),
        map_rank: online.global_rank,
        player_rank: online.player_rank,
        clock_rate: scene.mods.clock_rate,
        assets: &c.assets,
    }
}

/// The preset with this run's flags applied on top.
pub fn settings(args: &RenderArgs, mods: &[String]) -> Result<(String, Preset)> {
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
    v.max_realtime = args.max_realtime.or(v.max_realtime);
    if args.full_speed {
        v.max_realtime = Some(0.0);
        v.low_priority = Some(false);
    }
    v.apply_aspect().map_err(coded(1))?;
    let l = &mut p.look;
    l.skin = args.skin.clone().or(l.skin.take());
    l.background_dim = args.background_dim.or(l.background_dim);
    l.background_blur = args.background_blur.or(l.background_blur);
    l.parallax = args.parallax.or(l.parallax);
    l.playfield_zoom = args.playfield_zoom.or(l.playfield_zoom);
    l.cursor_size = args.cursor_size.or(l.cursor_size);
    p.hud.progress = args.progress.or(p.hud.progress);
    p.hud.progress_time = args.progress_time.or(p.hud.progress_time);
    p.hud.judgement_size = args.judgement_size.or(p.hud.judgement_size);
    if args.no_background {
        l.background = Some(false);
    }
    let a = &mut p.audio;
    a.offset_ms = args.audio_offset.or(a.offset_ms);
    a.music_volume = args.music_volume.or(a.music_volume);
    a.hitsound_volume = args.hitsound_volume.or(a.hitsound_volume);
    a.hitsound_source = args.hitsounds_from.or(a.hitsound_source);
    if args.no_audio {
        a.music = Some(false);
    }
    if args.no_hitsounds {
        a.hitsounds = Some(false);
    }
    let c = &mut p.facecam;
    c.mic_volume = args.mic_volume.or(c.mic_volume);
    c.delay_ms = args.facecam_delay.or(c.delay_ms);
    c.crop = args.facecam_crop.or(c.crop);
    c.gamma = args.facecam_gamma.or(c.gamma);
    if args.no_mic {
        c.mic = Some(false);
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
            &mut h.map_card,
            &mut h.edge_shade,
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
    if args.hook_text {
        p.edit.hook_text = Some(true);
    }
    if args.no_hook_text {
        p.edit.hook_text = Some(false);
    }
    Ok((name, p))
}

/// The result screen's numbers: the replay header's (official) values where it has
/// them, else our simulation's.
fn summary(scene: &Scene, rep: &Replay) -> Summary {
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
    Summary {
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
/// A skin's folder: `skins/<name>/`, else `name` as a path; `None` for "none".
pub fn skin_dir(name: &str) -> Option<PathBuf> {
    if name.eq_ignore_ascii_case("none") || name.is_empty() {
        return None;
    }
    let by_name = config::skins_dir().join(name);
    Some(if by_name.is_dir() {
        by_name
    } else {
        PathBuf::from(name)
    })
}

fn load_skin(name: &str, score_font: bool) -> Result<Option<skin::Skin>> {
    let Some(path) = skin_dir(name) else {
        return Ok(None);
    };
    if !path.is_dir() {
        return Err(anyhow!(
            "skin {name:?} not found (installed: {})",
            skin::list(&config::skins_dir()).join(", ")
        ))
        .map_err(coded(2));
    }
    skin::Skin::load(&path, score_font)
        .map(Some)
        .map_err(coded(2))
}

pub fn mod_list(acronyms: &str) -> Vec<String> {
    acronyms
        .as_bytes()
        .chunks(2)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect()
}

/// The pp timeline for the HUD, ending on `shown_pp` (osu!'s own pp when known).
fn pp_timeline(scene: &Scene, rep: &Replay, shown_pp: Option<f64>) -> Vec<(f64, f64)> {
    match crate::sim::pp::timeline(
        &scene.map.source,
        rep.mods.bits,
        rep.mods.clock_rate,
        rep.is_lazer,
        scene.map.objects.len(),
        &scene.judgements,
        shown_pp,
    ) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("warning: no pp ({e:#})");
            Vec::new()
        }
    }
}

/// osu!'s own star rating (with mods) when known; rosu-pp can lag behind.
fn online_stars(online: &Online, rep: &Replay, offline: bool) -> Option<f64> {
    let id = online.beatmap_id?;
    match fetch::api::attributes(
        id,
        &mod_list(&rep.mods.acronyms),
        rep.mods.clock_rate,
        offline,
    ) {
        Ok(Some(a)) => a["star_rating"].as_f64(),
        Ok(None) => None,
        Err(e) => {
            eprintln!("warning: star rating lookup: {e:#}");
            None
        }
    }
}

pub fn prepare(
    loaded: Loaded,
    args: &RenderArgs,
    offline: bool,
    portrait_cover: bool,
) -> Result<Prepared> {
    let Loaded {
        map,
        replay: mut rep,
        online,
        ..
    } = loaded;
    let (preset_name, p) = settings(args, &mod_list(&rep.mods.acronyms))?;
    if args.max_seconds.is_some()
        && (args.start.is_some() || args.end.is_some() || args.around_miss.is_some())
    {
        return Err(anyhow!(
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
    let progress = p.hud.progress.unwrap_or_default();
    let progress_time = p.hud.progress_time.unwrap_or_default();
    let mut skin = load_skin(
        p.look.skin.as_deref().unwrap_or("none"),
        progress != ProgressMode::Off && progress_time != ProgressTime::Off,
    )?;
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
    scene.set_layout(Layout::with(
        width,
        height,
        p.hud.safe_area.unwrap_or_default(),
        p.look.playfield_zoom.unwrap_or(1.0),
    ));
    let cam_rect = match &args.facecam {
        Some(cam) if !cam.exists() => {
            return Err(anyhow!("face cam not found: {}", cam.display())).map_err(coded(2));
        }
        Some(_) => Some(scene.use_facecam(p.facecam.shape.unwrap_or(1.5).clamp(0.5, 2.5))),
        None => None,
    };
    let multiplier = crate::sim::score::multiplier(&rep.mods, &rep.timestamp);
    scene.score = crate::sim::score::timeline(&scene.judgements, rep.is_lazer, multiplier);
    let mut final_sum = summary(&scene, &rep);
    // osu!'s own pp for the play when known (pp formulas change over time).
    let shown_pp = online.pp.or(final_sum.pp);
    let pp = pp_timeline(&scene, &rep, shown_pp);
    scene.set_pp(pp);
    let timing = plan::timing(&scene, &p, args)?;
    final_sum.stars = online_stars(&online, &rep, offline).or(final_sum.stars);
    scene.stars = final_sum.stars;
    scene.ss_pp = crate::sim::pp::ss_pp(
        &scene.map.source,
        rep.mods.bits,
        rep.mods.clock_rate,
        rep.is_lazer,
    )
    .ok();
    if timing.result_ms > 0.0 {
        scene.result = Some(final_sum.clone());
    }
    let look = Look {
        combo: p.hud.combo.unwrap(),
        accuracy: p.hud.accuracy.unwrap(),
        pp: p.hud.pp.unwrap(),
        judgements: p.hud.judgements.unwrap(),
        show_300: p.hud.show_300.unwrap(),
        progress,
        progress_time,
        judgement_size: p.hud.judgement_size.unwrap().max(0.0),
        score: p.hud.score.unwrap(),
        keys: p.hud.keys.unwrap(),
        hit_error: p.hud.hit_error.unwrap(),
        map_card: p.hud.map_card.unwrap_or(true),
        map_card_pos: p.hud.map_card_pos.unwrap_or_default(),
        edge_shade: p.hud.edge_shade.unwrap_or(true),
        intro_ms: timing.intro_ms,
        result_ms: timing.result_ms,
        cursor_size: p.look.cursor_size.unwrap().max(0.0),
        beatmap_colors: p.look.beatmap_colors.unwrap(),
        beat_pulse: p.edit.beat_pulse.unwrap(),
    };
    let view = skin.as_ref().map(|s| SkinView {
        regions: s.regions.clone(),
        ini: s.ini.clone(),
    });
    scene.set_skin(view, look);
    let atlas = skin.as_mut().map(|s| std::mem::take(&mut s.atlas));

    let want_music = p.audio.music.unwrap() && args.debug_frame.is_none();
    let want_bg = p.look.background.unwrap();
    let cam_sync = args.facecam.is_some() && args.facecam_offset.is_none();
    let set_dir =
        if want_music || want_bg || portrait_cover || p.audio.hitsounds.unwrap() || cam_sync {
            match fetch::beatmapset(scene.map.beatmap_set_id, offline) {
                Ok(d) => Some(d),
                Err(e) => {
                    eprintln!(
                        "warning: no beatmapset (music/background/map hitsounds skipped): {e:#}"
                    );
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
    let want_thumb =
        (!args.no_thumbnail || (portrait_cover && height > width)) && args.debug_frame.is_none();
    let want_cover = want_thumb || timing.intro_ms > 0.0 || p.hud.map_card.unwrap_or(true);
    let card = Card {
        assets: thumbnail::Assets::load(&thumbnail::mods::split(&final_sum.mods), offline),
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
    };
    let mut shown = final_sum.clone();
    shown.pp = shown_pp;
    let overlay = build_overlay(
        &mut scene,
        (width, height),
        &card,
        &online,
        &rep,
        (&shown, &final_sum),
        &timing,
    );

    let s = scene.judgements.state_at(f64::MAX);
    let final_pp = scene.pp.last().map(|x| x.1);
    let score = json!({
        "counts": { "300": s.n300, "100": s.n100, "50": s.n50, "miss": s.misses },
        "max_combo": s.max_combo,
        "accuracy": (s.accuracy(rep.is_lazer) * 10000.0).round() / 100.0,
        "pp": final_pp.map(|p| (p * 10.0).round() / 10.0),
    });
    Ok(Prepared {
        preset_name,
        p,
        rep,
        online,
        out,
        scene,
        skin,
        atlas,
        set_dir,
        background,
        overlay: Some(overlay),
        timing,
        cam_rect,
        width,
        height,
        fps,
        rate,
        final_sum,
        shown,
        score,
        card,
    })
}

/// Draw the play card (and the map-stats intro's layers when there is an
/// intro) into one overlay texture; the scene gets the parts' positions.
fn build_overlay(
    scene: &mut Scene,
    (width, height): (u32, u32),
    card: &Card,
    online: &Online,
    rep: &Replay,
    (shown, final_sum): (&Summary, &Summary),
    timing: &Timing,
) -> image::RgbaImage {
    let rate = scene.mods.clock_rate;
    let info = card_info(scene, online, card);
    let intro_info = (timing.intro_ms > 0.0).then(|| thumbnail::intro::IntroInfo {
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
        background: info.background.as_ref(),
        assets: &card.assets,
    });
    let (img, parts) = thumbnail::card::build(
        shown,
        &info,
        intro_info.as_ref(),
        scene.layout(),
        width,
        height,
    );
    scene.card = parts;
    img
}

/// `render --debug-frame`: one PNG instead of a video.
pub fn debug_png(prep: Prepared, at: &str, args: &RenderArgs) -> Result<Value> {
    crate::debug_frame::debug_png(
        &prep.scene,
        at,
        prep.width,
        prep.height,
        prep.background,
        prep.atlas,
        prep.overlay,
        args.output.clone(),
        &prep.preset_name,
        args.safe_zones,
        prep.cam_rect,
    )
}
