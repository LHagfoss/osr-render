//! One replay → one folder per play, `out/<Title> [<Diff>] +MODS - <player>
//! (<score id>)/`, with a subfolder per template:
//! - `short`: `tiktok/` (9:16 `tiktok` preset, 1 s result hook, intro and
//!   result screen; cut to its best stretch past 10 min);
//! - `yt-short`: `youtube-short/` (9:16 `yt-short` preset: straight into the
//!   best <= 58 s, no intro or result screen, transitions; reuses the TikTok
//!   cover when there is one);
//! - `video`: `youtube-video/` (16:9 `final`, full play with intro and result
//!   screen);
//! - `all`: the three in a row.
//!
//! Each folder has `video.mp4`, `video.json` (sidecar), a cover, `caption.txt`
//! and `post.json`. Nothing here posts anything; `post.json` starts as
//! `"status": "ready"`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::parser::beatmap::Beatmap;
use crate::parser::replay::Replay;
use crate::{RenderArgs, caption, coded, config, encode, job, library};

/// Without a hook, the cover is taken this many seconds before the end: 4.5 s
/// into the 7 s result screen, after every layer has slid in.
const COVER_FROM_END_S: f64 = 2.5;

/// TikTok's upload limit until S6 reads `max_video_post_duration_sec`.
const MAX_SECONDS: f64 = 600.0;

/// The result screen shown first, as the hook.
const HOOK_SECONDS: f64 = 1.0;

/// YouTube blocks Shorts over a minute with a Content ID claim; stay under.
const YT_SHORT_SECONDS: f64 = 58.0;

/// A YouTube Short's cover: this far into the video (mid-gameplay, HUD up).
const YT_COVER_AT: f64 = 0.4;

/// The play's folder: `<Title> [<Diff>] +MODS - <player> (<score id>)`; the
/// replay file name stands in for the ID of a local-only replay.
fn play_folder(map: &Beatmap, rep: &Replay, replay: &Path) -> String {
    let id = rep.online_id.map(|id| id.to_string()).unwrap_or_else(|| {
        replay
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "replay".into())
    });
    folder_name(
        &map.title,
        &map.version,
        &rep.mods.acronyms,
        &rep.player,
        &id,
    )
}

fn folder_name(title: &str, version: &str, mods: &str, player: &str, id: &str) -> String {
    let mods = if mods.is_empty() {
        String::new()
    } else {
        format!(" +{mods}")
    };
    let name = format!(
        "{} [{}]{mods} - {} ({id})",
        title.trim(),
        version.trim(),
        player.trim()
    );
    let safe: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // No trailing dots/spaces (Windows) and a sane length.
    safe.chars()
        .take(150)
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_string()
}

fn template() -> Result<caption::Template> {
    config::preset::load_config(&config::config_dir())
        .map(|c| c.caption)
        .map_err(coded(1))
}

/// `caption <folder>`: rewrite `caption.txt` and the caption in `post.json`
/// from `video.json` with the current template, without rendering again.
pub fn recaption(dir: &Path) -> Result<Value> {
    let sidecar_path = dir.join("video.json");
    let sidecar: Value = serde_json::from_str(
        &std::fs::read_to_string(&sidecar_path)
            .with_context(|| format!("reading {}", sidecar_path.display()))
            .map_err(coded(2))?,
    )?;
    let post_path = dir.join("post.json");
    let mut post: Value = std::fs::read_to_string(&post_path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}));
    if post["status"] == "posted" {
        return Err(anyhow::anyhow!(
            "{} is already posted; not changing its caption",
            dir.display()
        ))
        .map_err(coded(1));
    }
    let caption::Caption { text, hashtags } = caption::caption(&template()?, &sidecar);
    std::fs::write(dir.join("caption.txt"), format!("{text}\n"))?;
    if let Some(obj) = post.as_object_mut() {
        obj.insert("caption".into(), json!(text));
        obj.insert("hashtags".into(), json!(hashtags));
    }
    std::fs::write(&post_path, serde_json::to_vec_pretty(&post)?)
        .with_context(|| format!("writing {}", post_path.display()))?;
    let human = format!("{}\n{text}", dir.display());
    Ok(json!({ "ok": true, "folder": dir, "caption": text, "hashtags": hashtags, "human": human }))
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A folder template: what the video is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// 9:16 TikTok.
    TikTok,
    /// 9:16 YouTube Short.
    YtShort,
    /// 16:9 normal YouTube video of the full play.
    Long,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::TikTok, Kind::YtShort, Kind::Long];

    /// The template for a subfolder name (`tiktok`, `youtube-short`, `youtube-video`).
    pub fn from_dir(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.out_dir() == name)
    }

    /// Subfolder inside the play's folder.
    pub fn out_dir(self) -> &'static str {
        match self {
            Kind::TikTok => "tiktok",
            Kind::YtShort => "youtube-short",
            Kind::Long => "youtube-video",
        }
    }
}

/// `all`: every template from one replay, in a row. `-o` would put all three
/// in one folder, so it is refused.
pub fn all(replay: &Path, args: &RenderArgs, json: bool, offline: bool) -> Result<Value> {
    if args.output.is_some() || args.preset.is_some() {
        return Err(anyhow::anyhow!(
            "all writes three folders with their own presets; drop -o/--preset"
        ))
        .map_err(coded(1));
    }
    if !replay.exists() {
        return Err(anyhow::anyhow!("replay not found: {}", replay.display())).map_err(coded(2));
    }
    // Parse and look up the play once; each template builds its own scene
    // (resolution, HUD and skin come from its preset).
    let loaded = crate::load(replay, args.beatmap.as_deref(), offline)?;
    let mut made = Vec::new();
    for kind in Kind::ALL {
        made.push(make_loaded(
            replay,
            Some(loaded.clone()),
            args,
            json,
            offline,
            kind,
        )?);
    }
    let human = made
        .iter()
        .filter_map(|v| v["human"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(json!({ "ok": true, "folders": made, "human": human }))
}

/// This template's args: its preset, length cap and hook on top of `args`,
/// writing to `video`. `library` uses it too, to see what a render would use now.
pub fn kind_args(kind: Kind, args: &RenderArgs, video: &Path) -> RenderArgs {
    let mut a = args.clone();
    a.output = Some(video.to_path_buf());
    a.no_sidecar = false;
    let cut = a.start.is_none() && a.end.is_none();
    match kind {
        Kind::Long => {
            a.preset.get_or_insert_with(|| "final".into());
            a.no_thumbnail = false;
        }
        Kind::TikTok => {
            a.preset.get_or_insert_with(|| "tiktok".into());
            a.no_thumbnail = true;
            if cut {
                a.max_seconds.get_or_insert(MAX_SECONDS);
            }
            a.hook.get_or_insert(HOOK_SECONDS);
        }
        Kind::YtShort => {
            a.preset.get_or_insert_with(|| "yt-short".into());
            a.no_thumbnail = true;
            if cut {
                a.max_seconds.get_or_insert(YT_SHORT_SECONDS);
            }
        }
    }
    a
}

pub fn make(
    replay: &Path,
    args: &RenderArgs,
    json: bool,
    offline: bool,
    kind: Kind,
) -> Result<Value> {
    make_loaded(replay, None, args, json, offline, kind)
}

/// `make` with the replay and map already loaded (else loaded here).
fn make_loaded(
    replay: &Path,
    loaded: Option<crate::Loaded>,
    args: &RenderArgs,
    json: bool,
    offline: bool,
    kind: Kind,
) -> Result<Value> {
    if args.around_miss.is_some() || args.debug_frame.is_some() {
        return Err(anyhow::anyhow!(
            "short/video make one full video; use render for --around-miss or --debug-frame"
        ))
        .map_err(coded(1));
    }
    if !replay.exists() {
        return Err(anyhow::anyhow!("replay not found: {}", replay.display())).map_err(coded(2));
    }
    let loaded = match loaded {
        Some(l) => l,
        None => crate::load(replay, args.beatmap.as_deref(), offline)?,
    };
    let dir: PathBuf = args.output.clone().unwrap_or_else(|| {
        config::out_dir()
            .join(play_folder(&loaded.map, &loaded.replay, replay))
            .join(kind.out_dir())
    });
    let post_path = dir.join("post.json");
    if let Ok(text) = std::fs::read_to_string(&post_path) {
        let old: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if old["status"] == "posted" {
            bail!("{} is already posted; not overwriting it", dir.display());
        }
    }
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    let video = dir.join("video.mp4");
    let a = kind_args(kind, args, &video);
    let mods = job::prepare::mod_list(&loaded.replay.mods.acronyms);
    let r = job::render_loaded(loaded, &a, json, offline)?;
    let stamp = library::stamp(&a, &mods, replay);

    let sidecar_path = dir.join("video.json");
    let sidecar: Value = serde_json::from_str(
        &std::fs::read_to_string(&sidecar_path)
            .with_context(|| format!("reading {}", sidecar_path.display()))?,
    )?;
    let duration = r["video_seconds"].as_f64().unwrap_or(0.0);
    let hook = r["hook_seconds"].as_f64().unwrap_or(0.0);
    let cover = if kind == Kind::Long {
        // The renderer's 16:9 play card (`video.jpg`) is the thumbnail.
        r["thumbnail"]
            .as_str()
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.join("video.jpg"))
    } else {
        // The hook is the finished result screen; without one, the end
        // (TikTok's result screen) or mid-gameplay (a YouTube Short has none).
        let cover = dir.join("cover.jpg");
        // A Short has no result screen of its own: reuse the TikTok's.
        let tiktok_cover = dir
            .parent()
            .map(|p| p.join(Kind::TikTok.out_dir()).join("cover.jpg"))
            .filter(|p| kind == Kind::YtShort && p.is_file());
        if let Some(src) = tiktok_cover {
            std::fs::copy(&src, &cover).with_context(|| format!("copying {}", src.display()))?;
        } else {
            let cover_at = if hook > 0.0 {
                hook / 2.0
            } else if kind == Kind::YtShort {
                duration * YT_COVER_AT
            } else {
                (duration - COVER_FROM_END_S).max(0.0)
            };
            encode::frame_at(&video, cover_at, &cover).map_err(coded(4))?;
        }
        cover
    };
    let caption::Caption { text, hashtags } = caption::caption(&template()?, &sidecar);
    std::fs::write(dir.join("caption.txt"), format!("{text}\n"))?;

    let render = &sidecar["render"];
    let post = json!({
        "platform": if kind == Kind::TikTok { "tiktok" } else { "youtube" },
        "format": if kind == Kind::Long { "long" } else { "short" },
        "status": "ready",
        "created_unix": unix_now(),
        "video": video,
        "cover": cover,
        "caption": text,
        "hashtags": hashtags,
        "duration_s": duration,
        "hook_seconds": hook,
        "highlight": r["highlight"],
        "facecam": r["facecam"],
        "width": render["width"],
        "height": render["height"],
        "score_id": sidecar["play"]["score_id"],
        "score_url": sidecar["play"]["score_url"],
        "beatmap_url": sidecar["map"]["url"],
        "music": {
            "artist": sidecar["map"]["artist"],
            "title": sidecar["map"]["title"],
            "note": "Check the song may be used: TikTok can mute or block copyrighted audio.",
        },
        "render": stamp,
        "source": library::source(replay, kind, args),
    });
    std::fs::write(&post_path, serde_json::to_vec_pretty(&post)?)
        .with_context(|| format!("writing {}", post_path.display()))?;

    let human = format!(
        "wrote {} (video.mp4 {duration:.1}s, {}, caption.txt, post.json)",
        dir.display(),
        cover.file_name().unwrap_or_default().to_string_lossy()
    );
    Ok(json!({
        "ok": true, "folder": dir, "video": video, "cover": cover,
        "caption": text, "post": post_path, "sidecar": sidecar_path,
        "video_seconds": duration, "frames": r["frames"], "realtime": r["realtime"],
        "preset": r["preset"], "skin": r["skin"], "score": r["score"], "human": human,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_folder_names_the_map_player_and_score() {
        assert_eq!(
            folder_name("flameflower", "Fatal (old)", "", "mrekk", "6802000933"),
            "flameflower [Fatal (old)] - mrekk (6802000933)"
        );
        assert_eq!(
            folder_name("A/B: C?", "Extra", "DTHD", "Lagos", "my replay"),
            "A_B_ C_ [Extra] +DTHD - Lagos (my replay)"
        );
    }
}
