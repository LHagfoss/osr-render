//! `short`: one replay → a TikTok-ready folder in `out/shorts/<id>/`:
//! `video.mp4` (9:16, `tiktok` preset), `video.json` (sidecar), `cover.jpg`
//! (a frame of the 9:16 result screen), `caption.txt` and `post.json`.
//! A play longer than TikTok allows is cut to its best stretch, and the video
//! opens with a 1 s hook of the result screen.
//! Nothing here posts anything; `post.json` starts as `"status": "ready"`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::parser::replay::Replay;
use crate::{RenderArgs, coded, config, encode, job};

/// Without a hook, the cover is taken this many seconds before the end: 4.5 s
/// into the 7 s result screen, after every layer has slid in.
const COVER_FROM_END_S: f64 = 2.5;

/// TikTok's upload limit until S6 reads `max_video_post_duration_sec`.
const MAX_SECONDS: f64 = 600.0;

/// The result screen shown first, as the hook.
const HOOK_SECONDS: f64 = 1.0;

const HASHTAGS: [&str; 3] = ["osu", "osugame", "rhythmgame"];

/// Folder name: the online score ID, else the replay file name.
fn folder_id(online_id: Option<u64>, replay: &Path) -> String {
    if let Some(id) = online_id {
        return id.to_string();
    }
    let stem = replay
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "replay".into());
    stem.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// "FC", "1 miss", "3 misses", or "212/224x" for a miss-free sliderbreak.
fn result_word(play: &Value) -> String {
    let misses = play["counts"]["miss"].as_u64().unwrap_or(0);
    let combo = play["max_combo"].as_u64().unwrap_or(0);
    let max = play["map_max_combo"].as_u64().unwrap_or(0);
    match misses {
        0 if max == 0 || combo >= max => "FC".into(),
        0 => format!("{combo}/{max}x"),
        1 => "1 miss".into(),
        n => format!("{n} misses"),
    }
}

/// The post text from the sidecar JSON. Line 1 is the hook (map + result),
/// line 2 the details, line 3 the hashtags.
pub fn caption(sidecar: &Value) -> String {
    let (map, play, player) = (&sidecar["map"], &sidecar["play"], &sidecar["player"]);
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mods = s(&play["mods"]);
    let mods = if mods.is_empty() {
        String::new()
    } else {
        format!(" +{mods}")
    };
    let pp = play["pp_official"]
        .as_f64()
        .or(play["pp"].as_f64())
        .map(|p| format!(" {p:.0}pp"))
        .unwrap_or_default();
    let acc = play["accuracy"].as_f64().unwrap_or(0.0);
    let hook = format!(
        "{} [{}]{mods} | {acc:.2}% {}{pp}",
        s(&map["title"]),
        s(&map["version"]),
        result_word(play),
    );
    let mut details = vec![format!("played by {}", s(&player["name"]))];
    if let Some(stars) = map["stars"].as_f64() {
        details.push(format!("{stars:.2}★"));
    }
    if let Some(rank) = play["map_rank"].as_u64() {
        details.push(format!("#{rank} on the map"));
    }
    details.push(format!(
        "{} - {}, mapped by {}",
        s(&map["artist"]),
        s(&map["title"]),
        s(&map["creator"])
    ));
    let tags: Vec<String> = HASHTAGS.iter().map(|t| format!("#{t}")).collect();
    format!("{hook}\n{}\n{}", details.join(" · "), tags.join(" "))
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn short(replay: &Path, args: &RenderArgs, json: bool, offline: bool) -> Result<Value> {
    if args.around_miss.is_some() || args.debug_frame.is_some() {
        return Err(anyhow::anyhow!(
            "short makes one full video; use render for --around-miss or --debug-frame"
        ))
        .map_err(coded(1));
    }
    if !replay.exists() {
        return Err(anyhow::anyhow!("replay not found: {}", replay.display())).map_err(coded(2));
    }
    let rep = Replay::load(replay).map_err(coded(2))?;
    let dir: PathBuf = args.output.clone().unwrap_or_else(|| {
        config::out_dir()
            .join("shorts")
            .join(folder_id(rep.online_id, replay))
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
    let mut a = args.clone();
    a.preset.get_or_insert_with(|| "tiktok".into());
    a.output = Some(video.clone());
    a.no_sidecar = false;
    a.no_thumbnail = true;
    if a.start.is_none() && a.end.is_none() {
        a.max_seconds.get_or_insert(MAX_SECONDS);
    }
    a.hook.get_or_insert(HOOK_SECONDS);
    let r = job::render(replay, &a, json, offline)?;

    let sidecar_path = dir.join("video.json");
    let sidecar: Value = serde_json::from_str(
        &std::fs::read_to_string(&sidecar_path)
            .with_context(|| format!("reading {}", sidecar_path.display()))?,
    )?;
    let duration = r["video_seconds"].as_f64().unwrap_or(0.0);
    let cover = dir.join("cover.jpg");
    // The hook is the finished result screen; without one, take it from the end.
    let hook = r["hook_seconds"].as_f64().unwrap_or(0.0);
    let cover_at = if hook > 0.0 {
        hook / 2.0
    } else {
        (duration - COVER_FROM_END_S).max(0.0)
    };
    encode::frame_at(&video, cover_at, &cover).map_err(coded(4))?;
    let text = caption(&sidecar);
    std::fs::write(dir.join("caption.txt"), format!("{text}\n"))?;

    let render = &sidecar["render"];
    let post = json!({
        "platform": "tiktok",
        "status": "ready",
        "created_unix": unix_now(),
        "video": video,
        "cover": cover,
        "caption": text,
        "hashtags": HASHTAGS,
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
    });
    std::fs::write(&post_path, serde_json::to_vec_pretty(&post)?)
        .with_context(|| format!("writing {}", post_path.display()))?;

    let human = format!(
        "wrote {} (video.mp4 {duration:.1}s, cover.jpg, caption.txt, post.json)",
        dir.display()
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

    fn sidecar(misses: u64, combo: u64, rank: Option<u64>) -> Value {
        json!({
            "map": { "artist": "Krewella", "title": "Say Goodbye", "version": "Extra",
                     "creator": "ArMiN", "stars": 7.912 },
            "player": { "name": "Lagos" },
            "play": { "mods": "DTHD", "accuracy": 95.87, "pp": 318.4, "pp_official": null,
                      "max_combo": combo, "map_max_combo": 368, "map_rank": rank,
                      "counts": { "miss": misses } },
        })
    }

    #[test]
    fn caption_lines() {
        let c = caption(&sidecar(0, 368, Some(385)));
        let lines: Vec<&str> = c.lines().collect();
        assert_eq!(lines[0], "Say Goodbye [Extra] +DTHD | 95.87% FC 318pp");
        assert_eq!(
            lines[1],
            "played by Lagos · 7.91★ · #385 on the map · Krewella - Say Goodbye, mapped by ArMiN"
        );
        assert_eq!(lines[2], "#osu #osugame #rhythmgame");
    }

    #[test]
    fn result_words() {
        for (misses, combo, want) in [
            (0, 368, "FC"),
            (0, 212, "212/368x"),
            (1, 100, "1 miss"),
            (5, 171, "5 misses"),
        ] {
            assert_eq!(result_word(&sidecar(misses, combo, None)["play"]), want);
        }
    }

    #[test]
    fn folder_falls_back_to_a_safe_file_name() {
        assert_eq!(folder_id(Some(42), Path::new("/x/a.osr")), "42");
        assert_eq!(
            folder_id(None, Path::new("/x/my replay (1).osr")),
            "my_replay__1_"
        );
    }
}
