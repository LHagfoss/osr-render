mod audio;
mod config;
mod encode;
mod fetch;
mod font;
mod job;
mod parser;
mod render;
mod sim;
mod skin;
mod video;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::json;

use parser::{Beatmap, Replay};

/// Headless osu! replay renderer. Built for agents: never prompts, `--json` for machine output.
#[derive(Parser)]
#[command(name = "osr-render", version)]
struct Cli {
    /// Print one JSON object on stdout instead of human text.
    #[arg(long, global = true)]
    json: bool,
    /// Use only cached maps; never touch the network.
    #[arg(long, global = true)]
    offline: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)]
enum Cmd {
    /// Show player, map, mods, accuracy and length of a replay.
    Inspect { replay: PathBuf },
    /// Download the beatmap a replay was played on into cache/.
    Fetch { replay: PathBuf },
    /// Render a replay to video (or one PNG with --debug-frame).
    Render {
        replay: PathBuf,
        #[command(flatten)]
        args: RenderArgs,
    },
    /// Render several replays in a row with the same options.
    Batch {
        replays: Vec<PathBuf>,
        #[command(flatten)]
        args: RenderArgs,
    },
    /// Presets in ~/.config/osr-render/presets plus the built-in tiers.
    Preset {
        #[command(subcommand)]
        cmd: PresetCmd,
    },
    /// Skins installed in skins/.
    Skin {
        #[command(subcommand)]
        cmd: SkinCmd,
    },
    /// Check ffmpeg, the encoder, the GPU and directories.
    Doctor,
}

#[derive(Subcommand)]
enum PresetCmd {
    /// List preset names.
    List,
    /// Print a preset with inheritance resolved (TOML).
    Show { name: String },
}

#[derive(Subcommand)]
enum SkinCmd {
    /// List installed skins.
    List,
    /// Install an .osk file as skins/<name>/ (the .osk is left untouched).
    Add {
        osk: PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
}

/// Options for `render` and `batch`. Unset options come from the preset.
#[derive(Args, Clone)]
pub struct RenderArgs {
    /// Preset name. Default: config.toml's mod_presets match, else default_preset, else "default".
    #[arg(long)]
    pub preset: Option<String>,
    /// Use this .osu instead of fetching it.
    #[arg(long)]
    pub beatmap: Option<PathBuf>,
    /// Music file instead of the beatmapset's.
    #[arg(long)]
    pub audio: Option<PathBuf>,
    /// Skin name in skins/, a skin folder path, or "none".
    #[arg(long)]
    pub skin: Option<String>,
    /// Output file (render only). Default: out/<player> - <artist> - <title> [<diff>] +<mods>.mp4
    #[arg(long, short)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub width: Option<u32>,
    #[arg(long)]
    pub height: Option<u32>,
    #[arg(long)]
    pub fps: Option<u32>,
    /// Sub-frames blended per frame (1 = no motion blur).
    #[arg(long)]
    pub blur_samples: Option<u32>,
    /// Render one frame to a PNG in debug/ and exit: map time in ms, "mid", or "obj:<index>".
    #[arg(long)]
    pub debug_frame: Option<String>,
    /// Visual only: draw objects as if Hidden were off (fades and approach circles).
    #[arg(long)]
    pub no_hd_fade: bool,
    /// First map time to render (ms). Default: just before the first object.
    #[arg(long, allow_hyphen_values = true)]
    pub start: Option<f64>,
    /// Last map time to render (ms). Default: just after the replay ends.
    #[arg(long)]
    pub end: Option<f64>,
    /// Background brightness reduction, 0 (full) to 1 (black).
    #[arg(long)]
    pub background_dim: Option<f32>,
    /// Do not draw the beatmap background.
    #[arg(long)]
    pub no_background: bool,
    /// Background blur in px at 1080p (0 = sharp).
    #[arg(long)]
    pub background_blur: Option<f32>,
    /// Background parallax against the cursor, fraction of the screen (0 = off).
    #[arg(long)]
    pub parallax: Option<f32>,
    /// Size of the 300/100/50/miss popups (1 = osu! size).
    #[arg(long)]
    pub judgement_size: Option<f32>,
    /// Skip the result screen at the end.
    #[arg(long)]
    pub no_result: bool,
    /// Shift the music (ms): positive plays it later relative to the picture.
    #[arg(long, allow_hyphen_values = true)]
    pub audio_offset: Option<f64>,
    /// Render without music.
    #[arg(long)]
    pub no_audio: bool,
    /// Render without hitsounds.
    #[arg(long)]
    pub no_hitsounds: bool,
    /// Music volume, 0 to 1.
    #[arg(long)]
    pub music_volume: Option<f32>,
    /// Hitsound volume, 0 to 1.
    #[arg(long)]
    pub hitsound_volume: Option<f32>,
    /// Hide combo, accuracy, pp and judgements.
    #[arg(long)]
    pub no_hud: bool,
    /// Video bitrate for the hardware encoder.
    #[arg(long)]
    pub bitrate: Option<String>,
}

/// Exit codes: 1 usage/other, 2 missing input or map, 3 network, 4 GPU/ffmpeg.
#[derive(Debug)]
struct Coded(u8);

impl std::fmt::Display for Coded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "exit code {}", self.0)
    }
}

impl std::error::Error for Coded {}

pub fn coded(code: u8) -> impl FnOnce(anyhow::Error) -> anyhow::Error {
    move |e| e.context(Coded(code))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let code = e
                .chain()
                .find_map(|c| c.downcast_ref::<Coded>())
                .map_or(1, |c| c.0);
            let msg = e
                .chain()
                .filter(|c| c.downcast_ref::<Coded>().is_none())
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(": ");
            if json {
                println!(
                    "{}",
                    json!({ "ok": false, "error": msg, "exit_code": code })
                );
            } else {
                eprintln!("error: {msg}");
            }
            ExitCode::from(code)
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        Cmd::Inspect { replay } => inspect(&replay, cli.json, cli.offline),
        Cmd::Fetch { replay } => {
            let (map, _) = load(&replay, None, cli.offline)?;
            emit(
                cli.json,
                json!({ "ok": true, "beatmap_id": map.beatmap_id, "title": map.title }),
                &format!("cached beatmap {} ({})", map.beatmap_id, map.title),
            );
            Ok(())
        }
        Cmd::Render { replay, args } => {
            let v = job::render(&replay, &args, cli.json, cli.offline)?;
            let human = v
                .get("human")
                .and_then(|h| h.as_str())
                .unwrap_or("")
                .to_string();
            emit(cli.json, v, &human);
            Ok(())
        }
        Cmd::Batch { replays, args } => job::batch(&replays, &args, cli.json, cli.offline),
        Cmd::Preset { cmd } => preset_cmd(cmd, cli.json),
        Cmd::Skin { cmd } => skin_cmd(cmd, cli.json),
        Cmd::Doctor => doctor(cli.json),
    }
}

/// `{player} - {artist} - {title} [{diff}] {mods}.mp4`, safe for file systems.
pub fn default_name(map: &Beatmap, rep: &Replay) -> String {
    let mods = if rep.mods.acronyms.is_empty() {
        String::new()
    } else {
        format!(" +{}", rep.mods.acronyms)
    };
    let name = format!(
        "{} - {} - {} [{}]{}",
        rep.player, map.artist, map.title, map.version, mods
    );
    let safe: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{safe}.mp4")
}

pub fn emit(json: bool, value: serde_json::Value, human: &str) {
    if json {
        println!("{value}");
    } else {
        println!("{human}");
    }
}

/// Load a replay and its beatmap (given, cached, or fetched by the ID in the filename).
pub fn load(
    replay_path: &Path,
    beatmap: Option<&Path>,
    offline: bool,
) -> Result<(Beatmap, Replay)> {
    if !replay_path.exists() {
        return Err(anyhow::anyhow!(
            "replay not found: {}",
            replay_path.display()
        ))
        .map_err(coded(2));
    }
    let replay = Replay::load(replay_path).map_err(coded(2))?;
    let map_path = match beatmap {
        Some(p) => p.to_path_buf(),
        None => {
            let id = fetch::beatmap_id_from_filename(replay_path)
                .context("no beatmap ID in the replay filename; pass --beatmap (API lookup by hash lands in M4)")
                .map_err(coded(2))?;
            fetch::osu_file(id, offline).map_err(coded(3))?
        }
    };
    let mut map = Beatmap::load(&map_path).map_err(coded(2))?;
    if map.md5 != replay.beatmap_md5 {
        eprintln!(
            "warning: beatmap MD5 {} does not match the replay's {}; the map may have been updated since this play",
            map.md5, replay.beatmap_md5
        );
    }
    map.apply_mods(&replay.mods);
    Ok((map, replay))
}

fn inspect(path: &Path, json: bool, offline: bool) -> Result<()> {
    let (map, r) = load(path, None, offline)?;
    let (circles, sliders, spinners) = map.counts();
    let len_s = map.length_ms() / r.mods.clock_rate / 1000.0;
    let sync = cursor_sync(&map, &r);
    let sim = simulate(&map, &r);
    let value = json!({
        "ok": true,
        "replay": path,
        "player": r.player,
        "mods": r.mods.acronyms,
        "clock_rate": r.mods.clock_rate,
        "lazer": r.is_lazer,
        "accuracy": (r.accuracy() * 100.0).round() / 100.0,
        "rank": r.rank,
        "max_combo": r.max_combo,
        "perfect": r.perfect,
        "counts": { "300": r.n300, "100": r.n100, "50": r.n50, "miss": r.nmiss, "geki": r.ngeki, "katu": r.nkatu },
        "score": r.score,
        "score_without_mods": r.score_without_mods,
        "lazer_statistics": r.lazer_statistics,
        "played_at": r.timestamp,
        "frames": r.frames.len(),
        "cursor_sync_radii": (sync * 100.0).round() / 100.0,
        "simulated": sim,
        "map": {
            "beatmap_id": map.beatmap_id,
            "beatmapset_id": map.beatmap_set_id,
            "artist": map.artist,
            "title": map.title,
            "version": map.version,
            "creator": map.creator,
            "md5_matches": map.md5 == r.beatmap_md5,
            "cs": map.cs, "ar": map.ar, "od": map.od, "hp": map.hp,
            "objects": { "circles": circles, "sliders": sliders, "spinners": spinners },
            "length_s": (len_s * 10.0).round() / 10.0,
            "audio_file": map.audio_file,
        },
    });
    let human = format!(
        "{} - {} [{}] by {}\n  player {} | {} | {:.2}% | {}x | 300:{} 100:{} 50:{} miss:{}\n  CS{:.1} AR{:.1} OD{:.1} | {} circles, {} sliders, {} spinners | {:.0}s | {} frames | cursor sync {:.2} radii{}",
        map.artist,
        map.title,
        map.version,
        map.creator,
        r.player,
        if r.mods.acronyms.is_empty() {
            "NM"
        } else {
            &r.mods.acronyms
        },
        r.accuracy(),
        r.max_combo,
        r.n300,
        r.n100,
        r.n50,
        r.nmiss,
        map.cs,
        map.ar,
        map.od,
        circles,
        sliders,
        spinners,
        len_s,
        r.frames.len(),
        sync,
        if map.md5 == r.beatmap_md5 {
            ""
        } else {
            " | MAP MD5 MISMATCH"
        },
    );
    emit(json, value, &human);
    Ok(())
}

/// Judge the replay ourselves and compare with the header (validates `sim::judge`).
fn simulate(map: &Beatmap, r: &Replay) -> serde_json::Value {
    let mut objects = map.objects.clone();
    let radius = sim::difficulty::radius(map.cs);
    let preempt = sim::difficulty::preempt(map.ar);
    let h = sim::stacking::stack_heights(&objects, preempt, map.stack_leniency);
    sim::stacking::apply(&mut objects, &h, radius);
    let j = sim::judge::judge(
        &objects,
        &r.frames,
        &sim::judge::Params {
            radius,
            od: map.od,
            preempt,
        },
    );
    let s = j.state_at(f64::MAX);
    let pp = sim::pp::timeline(
        &map.source,
        r.mods.bits,
        r.mods.clock_rate,
        r.is_lazer,
        objects.len(),
        &j,
    )
    .map(|t| t.last().map_or(0.0, |x| x.1));
    let mult = sim::score::multiplier(&r.mods, &r.timestamp);
    let score = sim::score::timeline(&j, r.is_lazer, mult)
        .last()
        .copied()
        .unwrap_or(0);
    json!({
        "score": score,
        "score_multiplier": (mult * 10000.0).round() / 10000.0,
        "counts": { "300": s.n300, "100": s.n100, "50": s.n50, "miss": s.misses },
        "max_combo": s.max_combo,
        "accuracy": (s.accuracy(r.is_lazer) * 10000.0).round() / 100.0,
        "ticks": [s.ticks_hit, s.ticks_total],
        "tails": [s.tails_hit, s.tails_total],
        "pp": pp.map(|p| (p * 10.0).round() / 10.0).map_err(|e| e.to_string()),
        "matches_header": s.n300 == r.n300 as u32 && s.n100 == r.n100 as u32
            && s.n50 == r.n50 as u32 && s.misses == r.nmiss as u32,
    })
}

/// Median distance (in circle radii) between cursor and circle at each circle's hit time.
/// Well under 1.0 for a correctly synced replay; large values mean wrong map, flip or offset.
fn cursor_sync(map: &Beatmap, r: &Replay) -> f64 {
    let radius = sim::difficulty::radius(map.cs);
    let mut d: Vec<f32> = map
        .objects
        .iter()
        .filter(|o| matches!(o.kind, parser::ObjectKind::Circle))
        .map(|o| sim::cursor::position_at(&r.frames, o.t).dist(o.pos) / radius)
        .collect();
    if d.is_empty() {
        return 0.0;
    }
    d.sort_by(f32::total_cmp);
    d[d.len() / 2] as f64
}

fn doctor(json: bool) -> Result<()> {
    let ffmpeg = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output();
    let (ffmpeg_ok, vt) = match &ffmpeg {
        Ok(o) => (
            true,
            String::from_utf8_lossy(&o.stdout).contains("h264_videotoolbox"),
        ),
        Err(_) => (false, false),
    };
    let gpu = render::Renderer::new(render::Options {
        width: 64,
        height: 64,
        blur_samples: 1,
        background: None,
        skin_atlas: None,
    })
    .map(|r| r.adapter_info);
    let value = json!({
        "ok": ffmpeg_ok && vt && gpu.is_ok(),
        "ffmpeg": ffmpeg_ok,
        "h264_videotoolbox": vt,
        "gpu": gpu.as_ref().map_err(|e| e.to_string()),
        "home": config::home(),
        "out_dir": config::out_dir(),
        "debug_dir": config::debug_dir(),
        "skins_dir": config::skins_dir(),
        "config_dir": config::config_dir(),
        "cache_dir": config::cache_dir(),
    });
    let human = format!(
        "ffmpeg: {}\nh264_videotoolbox: {}\nGPU: {}\nhome: {}",
        if ffmpeg_ok { "ok" } else { "MISSING" },
        if vt {
            "ok"
        } else {
            "missing (will fall back to libx264)"
        },
        gpu.as_deref().unwrap_or("FAILED"),
        config::home().display()
    );
    emit(json, value, &human);
    Ok(())
}

fn preset_cmd(cmd: PresetCmd, json: bool) -> Result<()> {
    let dir = config::config_dir();
    match cmd {
        PresetCmd::List => {
            let cfg = config::preset::load_config(&dir)?;
            let list = config::preset::list(&dir);
            let human = list
                .iter()
                .map(|(n, b)| format!("{n}{}", if *b { " (built-in)" } else { "" }))
                .collect::<Vec<_>>()
                .join("\n");
            emit(
                json,
                json!({ "ok": true, "presets": list.iter().map(|(n, b)| json!({"name": n, "builtin": b})).collect::<Vec<_>>(),
                        "default_preset": cfg.default_preset, "mod_presets": cfg.mod_presets,
                        "dir": config::preset::presets_dir(&dir) }),
                &human,
            );
        }
        PresetCmd::Show { name } => {
            let p = config::preset::resolve(&dir, &name).map_err(coded(2))?;
            let text = toml::to_string_pretty(&p)?;
            emit(
                json,
                json!({ "ok": true, "name": name, "preset": p }),
                &text,
            );
        }
    }
    Ok(())
}

fn skin_cmd(cmd: SkinCmd, json: bool) -> Result<()> {
    let dir = config::skins_dir();
    match cmd {
        SkinCmd::List => {
            let list = skin::list(&dir);
            emit(
                json,
                json!({ "ok": true, "skins": list, "dir": dir }),
                &list.join("\n"),
            );
        }
        SkinCmd::Add { osk, name } => {
            let name = name.unwrap_or_else(|| {
                osk.file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "skin".into())
            });
            std::fs::create_dir_all(&dir)?;
            let path = skin::install(&osk, &dir, &name).map_err(coded(2))?;
            let loaded = skin::Skin::load(&path)?;
            let found = loaded.regions.iter().filter(|r| r.is_some()).count();
            emit(
                json,
                json!({ "ok": true, "name": name, "path": path, "skin_ini_name": loaded.ini.name, "textures_found": found }),
                &format!("installed {name} at {} ({found} textures)", path.display()),
            );
        }
    }
    Ok(())
}
