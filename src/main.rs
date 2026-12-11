mod audio;
mod caption;
mod config;
mod debug_frame;
mod edit;
mod encode;
mod facecam;
mod fetch;
mod font;
mod job;
mod library;
mod outputs;
mod parser;
mod publish;
mod render;
mod short;
mod sim;
mod skin;
mod thumbnail;
mod version;
mod video;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::json;

use parser::{Beatmap, Replay};
use publish::{AuthCmd, PublishCmd};

/// Headless osu! replay renderer. Built for agents: never prompts, `--json` for machine output.
#[derive(Parser)]
#[command(name = "osr-render", version = version::LONG)]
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
    /// TikTok-ready folder out/<play>/tiktok/: 9:16 video (tiktok preset), cover.jpg, caption.txt, post.json. -o sets the folder.
    Short {
        replay: PathBuf,
        #[command(flatten)]
        args: RenderArgs,
    },
    /// YouTube Shorts folder out/<play>/youtube-short/: 9:16 (yt-short preset), straight into the best <= 58 s with transitions, no intro or result screen; cover.jpg, caption.txt, post.json. -o sets the folder.
    YtShort {
        replay: PathBuf,
        #[command(flatten)]
        args: RenderArgs,
    },
    /// All three templates from one replay, in a row: short, yt-short, video (default folders).
    All {
        replay: PathBuf,
        #[command(flatten)]
        args: RenderArgs,
    },
    /// YouTube video folder out/<play>/youtube-video/: the full play in 16:9 (final preset), video.jpg thumbnail, caption.txt, post.json. -o sets the folder.
    Video {
        replay: PathBuf,
        #[command(flatten)]
        args: RenderArgs,
    },
    /// Rewrite caption.txt and post.json's caption in short folders from video.json
    /// with the current [caption] template (config.toml), without rendering.
    Caption { folders: Vec<PathBuf> },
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
    /// osu! API credentials (OSU_CLIENT_ID / OSU_CLIENT_SECRET in credentials.env)
    /// and social platform logins.
    Auth {
        #[command(subcommand)]
        cmd: AuthCmd,
    },
    /// Send a short folder somewhere (nothing is posted publicly).
    Publish {
        #[command(subcommand)]
        cmd: PublishCmd,
    },
    /// Check ffmpeg, the encoder, the GPU, API credentials and directories.
    Doctor,
    /// Template folders in out/ and whether they are current: stale when the look
    /// version went up or the preset, skin or replay changed since the render.
    Library {
        /// List only stale and pre-versioning folders.
        #[arg(long)]
        stale: bool,
        /// Re-render every out-of-date folder that is not uploaded, drafted or posted.
        #[arg(long)]
        rerender: bool,
        /// Render flags for folders made before versioning (they saved none).
        #[command(flatten)]
        args: RenderArgs,
    },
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
#[derive(Args, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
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
    /// Frame shape: "16:9" or "9:16" (phone layout). The shorter of width/height sets the size.
    #[arg(long)]
    pub aspect: Option<String>,
    #[arg(long)]
    pub width: Option<u32>,
    #[arg(long)]
    pub height: Option<u32>,
    #[arg(long)]
    pub fps: Option<u32>,
    /// Sub-frames blended per frame (1 = no motion blur).
    #[arg(long)]
    pub blur_samples: Option<u32>,
    /// Render at most this many times realtime (0 = uncapped). Default from the preset (2).
    #[arg(long, value_name = "X")]
    pub max_realtime: Option<f64>,
    /// As fast as the machine can: no speed cap, normal priority (loud fans).
    #[arg(long)]
    pub full_speed: bool,
    /// Render one frame to a PNG in debug/ and exit: map time in ms, "mid", "obj:<index>", "intro:<ms>" or "result:<ms>".
    #[arg(long)]
    pub debug_frame: Option<String>,
    /// With --debug-frame on a 9:16 video: shade the areas TikTok's UI covers (red).
    #[arg(long)]
    pub safe_zones: bool,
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

    /// Playfield size, 0.5 to 1 (below 1 = zoomed out).
    #[arg(long)]
    pub playfield_zoom: Option<f32>,
    /// Cursor and trail size (1 = osu!'s size next to the circles, 0 = hidden).
    #[arg(long)]
    pub cursor_size: Option<f32>,
    /// Size of the 300/100/50/miss popups (1 = osu! size).
    #[arg(long)]
    pub judgement_size: Option<f32>,
    /// Map progress indicator.
    #[arg(long, value_enum)]
    pub progress: Option<config::preset::ProgressMode>,
    /// Progress time label: remaining time, elapsed / total, or off.
    #[arg(long, value_enum)]
    pub progress_time: Option<config::preset::ProgressTime>,
    /// Skip the animated map-stats intro before gameplay.
    #[arg(long)]
    pub no_intro: bool,
    /// Length of the map-stats intro before gameplay in seconds (default 5).
    #[arg(long)]
    pub intro_seconds: Option<f32>,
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
    /// Hitsound samples from the skin (default) or the map's custom ones.
    #[arg(long, value_enum)]
    pub hitsounds_from: Option<config::preset::HitsoundSource>,
    /// Hide combo, accuracy, pp and judgements.
    #[arg(long)]
    pub no_hud: bool,
    /// Instead of the whole replay, one short clip per miss or combo break:
    /// SECONDS (default 3) before and after it, nearby misses merged.
    #[arg(long, value_name = "SECONDS", num_args = 0..=1, default_missing_value = "3")]
    pub around_miss: Option<f64>,
    /// Longest video allowed (seconds, hook and result screen included). A
    /// longer play is cut to its best stretch (biggest pp climb, the finish
    /// preferred) and loses the intro.
    #[arg(long, value_name = "SECONDS")]
    pub max_seconds: Option<f64>,
    /// Open with SECONDS of the result screen before the play (a hook for
    /// shorts). Needs the result screen.
    #[arg(long, value_name = "SECONDS")]
    pub hook: Option<f64>,
    /// Big pp / accuracy / FC / mods / stars text over the first ~2 s of the
    /// play (preset `[edit] hook_text`; on for yt-short).
    #[arg(long, conflicts_with = "no_hook_text")]
    pub hook_text: bool,
    /// No hook text, whatever the preset says.
    #[arg(long)]
    pub no_hook_text: bool,
    /// Face cam video to lay over the render (rounded box: top-left on 9:16, left
    /// of the playfield on 16:9). Synced by the song in its audio, or by the
    /// key taps its mic heard.
    #[arg(long, value_name = "VIDEO")]
    pub facecam: Option<PathBuf>,
    /// Skip the audio match: seconds into the face cam video where the song
    /// starts (its audio file position 0). The result's `facecam.offset_s`.
    #[arg(long, value_name = "SECONDS", allow_hyphen_values = true)]
    pub facecam_offset: Option<f64>,
    /// How late (ms) the camera's picture is behind the recorded sound.
    #[arg(long, value_name = "MS", allow_hyphen_values = true)]
    pub facecam_delay: Option<f64>,
    /// Part of the face cam to show, as fractions of its picture (0,0,1,1 =
    /// all of it). The box's shape is centre-cropped from that.
    #[arg(long, value_name = "X,Y,W,H", value_parser = parse_crop)]
    pub facecam_crop: Option<[f32; 4]>,
    /// Brighten a dark face cam (1 = as recorded).
    #[arg(long, value_name = "GAMMA")]
    pub facecam_gamma: Option<f32>,
    /// Volume of the recording's second audio track (the mic); 1 = levelled a
    /// little under the music.
    #[arg(long)]
    pub mic_volume: Option<f32>,
    /// Leave the recording's mic out.
    #[arg(long)]
    pub no_mic: bool,
    /// Do not write <video>.json with the play's details next to the video.
    #[arg(long)]
    pub no_sidecar: bool,
    /// Do not write a <video>.jpg thumbnail next to the video.
    #[arg(long)]
    pub no_thumbnail: bool,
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

/// `x,y,w,h`, all fractions, inside the picture.
fn parse_crop(s: &str) -> Result<[f32; 4], String> {
    let v: Vec<f32> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    match <[f32; 4]>::try_from(v) {
        Ok(c @ [x, y, w, h])
            if x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0 && x + w <= 1.0 && y + h <= 1.0 =>
        {
            Ok(c)
        }
        _ => Err("need four fractions x,y,w,h inside the picture, like 0.4,0,0.5,0.7".into()),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // `chain()` yields anyhow's context wrappers, which never downcast to
            // `Coded`; `Error::downcast_ref` looks through every context layer.
            let coded = e.downcast_ref::<Coded>().map(|c| c.0);
            let code = coded.unwrap_or(1);
            let marker = coded.map(|c| Coded(c).to_string());
            let msg = e
                .chain()
                .map(|c| c.to_string())
                .filter(|m| Some(m) != marker.as_ref())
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
    let cmd_kind = match &cli.cmd {
        Cmd::YtShort { .. } => Some(short::Kind::YtShort),
        Cmd::Video { .. } => Some(short::Kind::Long),
        Cmd::All { .. } => None,
        _ => Some(short::Kind::TikTok),
    };
    match cli.cmd {
        Cmd::Inspect { replay } => inspect(&replay, cli.json, cli.offline),
        Cmd::Fetch { replay } => {
            let l = load(&replay, None, cli.offline)?;
            emit(
                cli.json,
                json!({ "ok": true, "beatmap_id": l.map.beatmap_id, "title": l.map.title, "found_by": l.map_source, "online": l.online }),
                &format!(
                    "cached beatmap {} ({}, found by {})",
                    l.map.beatmap_id, l.map.title, l.map_source
                ),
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
        Cmd::Short { replay, args }
        | Cmd::YtShort { replay, args }
        | Cmd::Video { replay, args }
        | Cmd::All { replay, args } => {
            let (j, o) = (cli.json, cli.offline);
            let v = match cmd_kind {
                Some(kind) => short::make(&replay, &args, j, o, kind)?,
                None => short::all(&replay, &args, j, o)?,
            };
            let human = v["human"].as_str().unwrap_or("").to_string();
            emit(cli.json, v, &human);
            Ok(())
        }
        Cmd::Caption { folders } => {
            for dir in folders {
                let v = short::recaption(&dir)?;
                let human = v["human"].as_str().unwrap_or("").to_string();
                emit(cli.json, v, &human);
            }
            Ok(())
        }
        Cmd::Batch { replays, args } => job::batch(&replays, &args, cli.json, cli.offline),
        Cmd::Preset { cmd } => preset_cmd(cmd, cli.json),
        Cmd::Skin { cmd } => skin_cmd(cmd, cli.json),
        Cmd::Auth {
            cmd: AuthCmd::Status,
        } => auth_status(cli.json, cli.offline),
        Cmd::Auth { cmd } => publish::auth(cmd, cli.json),
        Cmd::Publish { cmd } => publish::dispatch(cmd, cli.json),
        Cmd::Doctor => doctor(cli.json),
        Cmd::Library {
            stale,
            rerender,
            args,
        } => {
            let v = library::run(stale, rerender, &args, cli.json, cli.offline)?;
            let human = v["human"].as_str().unwrap_or("").to_string();
            emit(cli.json, v, &human);
            Ok(())
        }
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

/// A replay, its beatmap and whatever the osu! API (or a mirror) knows about both.
#[derive(Clone)]
pub struct Loaded {
    pub map: Beatmap,
    pub replay: Replay,
    pub online: fetch::api::Online,
    /// How the beatmap was found: "flag", "cache", "api", "mirror", "score" or "filename".
    pub map_source: &'static str,
}

/// Load a replay and its beatmap: `--beatmap`, else looked up by the replay's
/// beatmap hash (cache → osu! API → mirrors), else the score's beatmap, else the
/// ID in a lazer filename. Lookup failures are warnings, not errors.
pub fn load(replay_path: &Path, beatmap: Option<&Path>, offline: bool) -> Result<Loaded> {
    if !replay_path.exists() {
        return Err(anyhow::anyhow!(
            "replay not found: {}",
            replay_path.display()
        ))
        .map_err(coded(2));
    }
    let replay = Replay::load(replay_path).map_err(coded(2))?;
    let warn = |what: &str, e: anyhow::Error| eprintln!("warning: {what}: {e:#}");

    let found = if beatmap.is_some() {
        None
    } else {
        fetch::api::beatmap_by_checksum(&replay.beatmap_md5, offline).unwrap_or_else(|e| {
            warn("beatmap lookup", e);
            None
        })
    };
    let score_id = replay
        .online_id
        .or_else(|| fetch::score_id_from_filename(replay_path));
    let score = score_id
        .and_then(|id| {
            fetch::api::score(id, offline).unwrap_or_else(|e| {
                warn("score lookup", e);
                None
            })
        })
        // A score for another version of the map is not this play.
        .filter(|s| {
            s["beatmap"]["checksum"]
                .as_str()
                .is_none_or(|c| c == replay.beatmap_md5)
        });
    let mut online = fetch::api::Online::from_values(found.as_ref().map(|f| &f.0), score.as_ref());
    online.player_rank = fetch::api::player_rank(online.user_id, &replay.player, offline)
        .unwrap_or_else(|e| {
            warn("player lookup", e);
            None
        });

    let (map_path, map_source) = match beatmap {
        Some(p) => (p.to_path_buf(), "flag"),
        None => {
            let (id, source) = match (
                &found,
                score.as_ref().and_then(|s| s["beatmap_id"].as_u64()),
            ) {
                (Some((v, src)), _) => (v["id"].as_u64(), src.as_str()),
                (None, Some(id)) => (Some(id), "score"),
                (None, None) => (
                    fetch::beatmap_id_from_filename(replay_path).map(u64::from),
                    "filename",
                ),
            };
            let id = id
                .and_then(|id| u32::try_from(id).ok())
                .context(
                    "could not identify the beatmap (no API or mirror match for its hash, no ID in the filename); pass --beatmap <file.osu>",
                )
                .map_err(coded(2))?;
            (fetch::osu_file(id, offline).map_err(coded(3))?, source)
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
    Ok(Loaded {
        map,
        replay,
        online,
        map_source,
    })
}

fn inspect(path: &Path, json: bool, offline: bool) -> Result<()> {
    let Loaded {
        map,
        replay: r,
        online,
        map_source,
    } = load(path, None, offline)?;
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
        "online": online,
        "map": {
            "found_by": map_source,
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
        None,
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

/// `(set, valid)`: credentials found, and osu! accepted them (`None` = not checked).
fn api_auth(offline: bool) -> (bool, Option<Result<(), String>>) {
    let set = config::credentials().is_some();
    if !set || offline {
        return (set, None);
    }
    let check = fetch::api::check_auth()
        .map(|_| ())
        .map_err(|e| format!("{e:#}"));
    (set, Some(check))
}

fn auth_status(json: bool, offline: bool) -> Result<()> {
    let (set, check) = api_auth(offline);
    let files = config::credential_files();
    let valid = check.as_ref().map(|c| c.is_ok());
    let value = json!({
        "ok": set && valid != Some(false),
        "credentials_set": set,
        "valid": valid,
        "error": check.and_then(|c| c.err()),
        "files": files,
        "env": ["OSU_CLIENT_ID", "OSU_CLIENT_SECRET"],
    });
    let human = match (set, valid) {
        (false, _) => format!(
            "no osu! API credentials: set OSU_CLIENT_ID and OSU_CLIENT_SECRET in {} (or {})",
            files[0].display(),
            files[1].display()
        ),
        (true, None) => "credentials set (not checked: --offline)".into(),
        (true, Some(true)) => "osu! API: ok".into(),
        (true, Some(false)) => format!("osu! API: rejected ({})", value["error"]),
    };
    emit(json, value, &human);
    Ok(())
}

fn doctor(json: bool) -> Result<()> {
    let (api_set, api_check) = api_auth(false);
    let api = match &api_check {
        None => "no credentials (maps found by mirror hash lookup or filename)".to_string(),
        Some(Ok(())) => "ok".into(),
        Some(Err(e)) => format!("rejected: {e}"),
    };
    let ffmpeg = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output();
    let (ffmpeg_ok, vt, x264) = match &ffmpeg {
        Ok(o) if o.status.success() => {
            let encoders = String::from_utf8_lossy(&o.stdout);
            (
                true,
                encoders.contains("h264_videotoolbox"),
                encoders.split_whitespace().any(|word| word == "libx264"),
            )
        }
        _ => (false, false, false),
    };
    let gpu = render::Renderer::new(render::Options {
        width: 64,
        height: 64,
        blur_samples: 1,
        background: None,
        skin_atlas: None,
        overlay: None,
        nv12: false,
    })
    .map(|r| r.adapter_info);
    let value = json!({
        "ok": (vt || x264) && gpu.is_ok(),
        "ffmpeg": ffmpeg_ok,
        "h264_videotoolbox": vt,
        "gpu": gpu.as_ref().map_err(|e| e.to_string()),
        "osu_api": { "credentials_set": api_set, "valid": api_check.as_ref().map(|c| c.is_ok()) },
        "home": config::home(),
        "out_dir": config::out_dir(),
        "debug_dir": config::debug_dir(),
        "skins_dir": config::skins_dir(),
        "config_dir": config::config_dir(),
        "cache_dir": config::cache_dir(),
    });
    let human = format!(
        "ffmpeg: {}\nh264_videotoolbox: {}\nGPU: {}\nosu! API: {api}\nhome: {}",
        if ffmpeg_ok { "ok" } else { "MISSING" },
        if vt {
            "ok"
        } else if x264 {
            "missing (will fall back to libx264)"
        } else {
            "missing (libx264 also missing)"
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
            let loaded = skin::Skin::load(&path, false)?;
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
