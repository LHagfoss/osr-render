//! `library`: which template folders in `out/` are out of date, and re-render
//! them. Each folder's post.json says what made it (`render`: version, commit,
//! look and input hashes) and how (`source`: replay, template and flags); a
//! folder is stale when the look version went up or an input hash differs.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Value, json};

use crate::parser::Replay;
use crate::short::{self, Kind};
use crate::version::{self, LOOK};
use crate::{RenderArgs, config, job};

/// What `args` (already a template's, see `short::kind_args`) renders with, and
/// fingerprints of the inputs, for post.json's `render`.
pub fn stamp(args: &RenderArgs, mods: &[String], replay: &Path) -> Value {
    let mut v = version::build();
    if let Ok((preset, p)) = job::prepare::settings(args, mods) {
        let skin = p.look.skin.clone().unwrap_or_default();
        let skin_hash = job::prepare::skin_dir(&skin).and_then(|d| version::dir_hash(&d));
        v["preset"] = json!(preset);
        v["preset_hash"] = json!(version::value_hash(&(&preset, &p)));
        v["skin"] = json!(skin);
        v["skin_hash"] = json!(skin_hash);
    }
    v["replay_hash"] = json!(version::file_hash(replay));
    v
}

/// post.json's `source`: enough to make the same folder again.
pub fn source(replay: &Path, kind: Kind, args: &RenderArgs) -> Value {
    let replay = std::fs::canonicalize(replay).unwrap_or_else(|_| replay.to_path_buf());
    json!({ "replay": replay, "template": kind.out_dir(), "args": args })
}

/// Statuses that mean the video left this machine: never re-rendered.
fn published(status: &str) -> bool {
    matches!(status, "uploaded" | "drafted" | "posted")
}

struct Entry {
    dir: PathBuf,
    kind: Kind,
    status: String,
    reasons: Vec<String>,
    made_with: Value,
    replay: Option<PathBuf>,
    args: RenderArgs,
}

impl Entry {
    fn state(&self) -> &'static str {
        if self.made_with.is_null() {
            "unknown"
        } else if self.reasons.is_empty() {
            "current"
        } else {
            "stale"
        }
    }

    fn can_rerender(&self) -> bool {
        self.state() != "current" && !published(&self.status) && self.replay.is_some()
    }
}

/// Every `post.json` under `root`, up to three folders deep.
fn post_files(root: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for e in rd.flatten() {
        let path = e.path();
        if path.is_dir() && depth > 0 {
            post_files(&path, depth - 1, out);
        } else if path.file_name().is_some_and(|n| n == "post.json") {
            out.push(path);
        }
    }
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// Compare one folder's post.json with what a render would use now. `fallback`
/// is the args for folders made before versioning (no saved flags).
fn check(post_path: &Path, fallback: &RenderArgs) -> Option<Entry> {
    let dir = post_path.parent()?.to_path_buf();
    let post = read_json(post_path);
    let src = &post["source"];
    let kind = src["template"]
        .as_str()
        .and_then(Kind::from_dir)
        .or_else(|| Kind::from_dir(dir.file_name()?.to_str()?))?;
    let status = post["status"].as_str().unwrap_or("ready").to_string();
    let replay = src["replay"]
        .as_str()
        .map(PathBuf::from)
        .or_else(|| {
            let id = post["score_id"].as_u64()?;
            Some(
                config::cache_dir()
                    .join("replays")
                    .join(format!("{id}.osr")),
            )
        })
        .filter(|p| p.is_file());
    let args: RenderArgs = match serde_json::from_value(src["args"].clone()) {
        Ok(a) if !src["args"].is_null() => a,
        _ => {
            let mut a = fallback.clone();
            // Old folders still say which skin they used.
            if a.skin.is_none() {
                a.skin = read_json(&dir.join("video.json"))["render"]["skin"]
                    .as_str()
                    .map(String::from);
            }
            a
        }
    };
    let made = &post["render"];
    let mut reasons = Vec::new();
    if made.is_null() {
        reasons.push("made before versioning".into());
    } else if made["look"].as_u64().unwrap_or(0) < LOOK as u64 {
        reasons.push(format!("look {} < {LOOK}", made["look"]));
    }
    match &replay {
        None => reasons.push("replay not found".into()),
        Some(r) if !made.is_null() => {
            let mods = Replay::load(r)
                .map(|rep| job::prepare::mod_list(&rep.mods.acronyms))
                .unwrap_or_default();
            let now = stamp(
                &short::kind_args(kind, &args, &dir.join("video.mp4")),
                &mods,
                r,
            );
            for (key, what) in [
                ("preset_hash", "preset settings changed"),
                ("skin_hash", "skin files changed"),
                ("replay_hash", "replay file changed"),
            ] {
                if made[key] != now[key] {
                    reasons.push(what.into());
                }
            }
        }
        Some(_) => {}
    }
    let made_with = if made.is_null() {
        Value::Null
    } else {
        json!({ "version": made["version"], "commit": made["commit"], "look": made["look"] })
    };
    Some(Entry {
        dir,
        kind,
        status,
        reasons,
        made_with,
        replay,
        args,
    })
}

pub fn run(
    stale_only: bool,
    rerender: bool,
    fallback: &RenderArgs,
    json: bool,
    offline: bool,
) -> Result<Value> {
    let mut posts = Vec::new();
    post_files(&config::out_dir(), 3, &mut posts);
    posts.sort();
    let entries: Vec<Entry> = posts.iter().filter_map(|p| check(p, fallback)).collect();

    let mut lines = Vec::new();
    let mut videos = Vec::new();
    let mut rerendered = Vec::new();
    for e in &entries {
        let state = e.state();
        if stale_only && state == "current" {
            continue;
        }
        let rel = e.dir.strip_prefix(config::out_dir()).unwrap_or(&e.dir);
        let why = if e.reasons.is_empty() {
            String::new()
        } else {
            format!("  ({})", e.reasons.join(", "))
        };
        lines.push(format!("{state:<8} {:<9} {}{why}", e.status, rel.display()));
        videos.push(json!({
            "folder": e.dir, "template": e.kind.out_dir(), "status": e.status,
            "state": state, "reasons": e.reasons, "made_with": e.made_with,
            "replay": e.replay, "can_rerender": e.can_rerender(),
        }));
    }
    if rerender {
        for e in entries.iter().filter(|e| e.can_rerender()) {
            let mut a = e.args.clone();
            a.output = Some(e.dir.clone());
            let replay = e.replay.as_ref().expect("can_rerender checked");
            let v = short::make(replay, &a, json, offline, e.kind)?;
            if let Some(h) = v["human"].as_str() {
                lines.push(h.to_string());
            }
            rerendered.push(v);
        }
    }
    let count = |s: &str| entries.iter().filter(|e| e.state() == s).count();
    let (current, stale, unknown) = (count("current"), count("stale"), count("unknown"));
    lines.push(format!(
        "{} videos: {current} current, {stale} stale, {unknown} made before versioning (osr-render {}, look {LOOK})",
        entries.len(),
        version::LONG,
    ));
    let blocked = entries
        .iter()
        .filter(|e| e.state() != "current" && !e.can_rerender())
        .count();
    if blocked > 0 {
        lines.push(format!(
            "{blocked} out of date but kept: already uploaded, or the replay is missing"
        ));
    }
    Ok(json!({
        "ok": true, "version": version::VERSION, "commit": version::COMMIT, "look": LOOK,
        "counts": { "current": current, "stale": stale, "unknown": unknown },
        "videos": videos, "rerendered": rerendered, "human": lines.join("\n"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_videos_are_never_rerendered() {
        let e = |status: &str, made: Value| Entry {
            dir: PathBuf::new(),
            kind: Kind::TikTok,
            status: status.into(),
            reasons: vec!["look 0 < 1".into()],
            made_with: made,
            replay: Some(PathBuf::from("x.osr")),
            args: RenderArgs::default(),
        };
        assert!(e("ready", json!({ "look": 0 })).can_rerender());
        assert!(e("ready", Value::Null).can_rerender());
        for s in ["uploaded", "drafted", "posted"] {
            assert!(!e(s, json!({ "look": 0 })).can_rerender(), "{s}");
        }
        let mut current = e("ready", json!({ "look": LOOK }));
        current.reasons.clear();
        assert_eq!(current.state(), "current");
        assert!(!current.can_rerender());
    }

    #[test]
    fn render_args_round_trip_through_post_json() {
        let a = RenderArgs {
            skin: Some("dinglekito".into()),
            judgement_size: Some(1.2),
            ..Default::default()
        };
        let back: RenderArgs = serde_json::from_value(json!(a)).unwrap();
        assert_eq!(back.skin.as_deref(), Some("dinglekito"));
        assert_eq!(back.judgement_size, Some(1.2));
        // Flags added later default instead of failing old post.json files.
        let old: RenderArgs = serde_json::from_value(json!({ "skin": "x" })).unwrap();
        assert_eq!(old.skin.as_deref(), Some("x"));
    }
}
