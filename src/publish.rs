//! `publish tiktok <folder>`: upload a short folder's `video.mp4` to the
//! user's TikTok drafts and mark `post.json` as `"drafted"`. The user adds the
//! caption (printed here, also in `caption.txt`) and posts from the app.
//! Every upload is appended to `cache/tiktok/ledger.jsonl`.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use clap::Subcommand;
use serde_json::{Value, json};

use crate::{coded, config, fetch};

#[derive(Subcommand)]
pub enum AuthCmd {
    /// Whether credentials are set and osu! accepts them (never prints them).
    Status,
    /// Log in to TikTok in the browser (blocks up to 5 min for the redirect to
    /// localhost:8723) and store the token in cache/tiktok/ (never printed).
    Tiktok {
        /// Only report whether a TikTok login is stored; no browser, no network.
        #[arg(long)]
        check: bool,
        /// Print the login URL instead of opening the browser.
        #[arg(long)]
        no_open: bool,
    },
    /// Sign in to YouTube and cache the upload token.
    Youtube {
        /// Report stored login without contacting Google.
        #[arg(long)]
        check: bool,
        /// Print the authorization URL for manual browser login.
        #[arg(long)]
        no_open: bool,
    },
}

#[derive(Subcommand)]
pub enum PublishCmd {
    /// Upload short folders' video.mp4 to your TikTok drafts (inbox); post.json
    /// becomes "uploaded", then "drafted" once TikTok has it (often 10+ min).
    /// Prints the caption to paste in the app.
    Tiktok {
        #[arg(required = true)]
        folders: Vec<PathBuf>,
        /// Upload again even if post.json says "uploaded", "drafted" or "posted".
        #[arg(long)]
        force: bool,
        /// Don't upload: ask TikTok how earlier uploads are doing and update post.json.
        #[arg(long, conflicts_with = "force")]
        status: bool,
    },
    /// Upload short folders to YouTube as private videos.
    Youtube {
        #[arg(required = true)]
        folders: Vec<PathBuf>,
        /// Upload again if the folder already has a YouTube video ID.
        #[arg(long)]
        force: bool,
        /// Don't set cover.jpg as the thumbnail.
        #[arg(long, conflicts_with = "cover_only")]
        no_cover: bool,
        /// Don't upload: set cover.jpg as the thumbnail of the folder's
        /// already uploaded video.
        #[arg(long, conflicts_with = "force")]
        cover_only: bool,
        /// Don't upload: print the title, description and tags it would use.
        #[arg(long, conflicts_with_all = ["force", "cover_only"])]
        dry_run: bool,
        /// Don't upload: rewrite the title, description and tags of the
        /// folder's already uploaded video with the current `[youtube]` text.
        #[arg(long, conflicts_with_all = ["force", "cover_only", "dry_run"])]
        update_text: bool,
    },
}

fn output(json: bool, value: Value) {
    let human = value["human"].as_str().unwrap_or("").to_owned();
    crate::emit(json, value, &human);
}

pub fn auth(cmd: AuthCmd, json: bool) -> Result<()> {
    let value = match cmd {
        AuthCmd::Status => unreachable!("osu! auth status is handled by the main CLI"),
        AuthCmd::Tiktok { check, no_open } => login(check, !no_open)?,
        AuthCmd::Youtube { check, no_open } => {
            if !check {
                fetch::youtube::login(&youtube_app()?, !no_open).map_err(coded(3))?;
            }
            let mut value = fetch::youtube::token_status();
            value["human"] = if value["logged_in"] == true {
                json!("YouTube: logged in (private upload allowed)")
            } else {
                json!("YouTube: run `osr-render auth youtube` to sign in")
            };
            value
        }
    };
    output(json, value);
    Ok(())
}

pub fn dispatch(cmd: PublishCmd, json: bool) -> Result<()> {
    match cmd {
        PublishCmd::Tiktok {
            folders,
            force,
            status,
        } => {
            for dir in folders {
                let value = if status {
                    tiktok_status(&dir)?
                } else {
                    tiktok(&dir, force)?
                };
                output(json, value);
            }
        }
        PublishCmd::Youtube {
            folders,
            force,
            no_cover,
            cover_only,
            dry_run,
            update_text,
        } => {
            for dir in folders {
                let value = if dry_run {
                    youtube_preview(&dir)?
                } else if update_text {
                    youtube_update_text(&dir)?
                } else if cover_only {
                    youtube_cover(&dir)?
                } else {
                    youtube(&dir, force, !no_cover)?
                };
                output(json, value);
            }
        }
    }
    Ok(())
}

fn youtube_app() -> Result<config::Credentials> {
    config::youtube_app()
        .context("Set YOUTUBE_CLIENT_ID and YOUTUBE_CLIENT_SECRET in credentials.env")
        .map_err(coded(2))
}
/// Uploads a platform takes per rolling 24 h. Seen on 2026-12-08: YouTube
/// refused the channel's 11th (`uploadLimitExceeded`; the cap grows with the
/// channel's age), TikTok's inbox the 6th. Checked against the ledger before
/// the API is called; `--force` does not lift it.
const YOUTUBE_PER_DAY: usize = 10;
const TIKTOK_PER_DAY: usize = 5;
const DAY: u64 = 24 * 60 * 60;

/// When the next upload slot opens, or `None` while one is free: `cap`
/// uploads (`uploaded_at`, unix s) in the 24 h before `now` fill the day.
fn next_slot(ledger: &str, cap: usize, now: u64) -> Option<u64> {
    let mut times: Vec<u64> = ledger
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok()?["uploaded_at"].as_u64())
        .filter(|&t| t + DAY > now)
        .collect();
    if times.len() < cap {
        return None;
    }
    times.sort_unstable();
    Some(times[times.len() - cap] + DAY)
}

/// Refuse (exit 1) when `platform`'s ledger already has `cap` uploads in 24 h.
fn check_daily_cap(platform: &str, cap: usize, tip: &str) -> Result<()> {
    let path = config::cache_dir().join(platform).join("ledger.jsonl");
    let ledger = std::fs::read_to_string(path).unwrap_or_default();
    let now = unix_now();
    match next_slot(&ledger, cap, now) {
        None => Ok(()),
        Some(at) => {
            let wait = at.saturating_sub(now);
            Err(anyhow!(
                "{platform} daily cap: {cap} uploads in the last 24 h; next slot in {}h{:02}m (unix {at}). {tip}",
                wait / 3600,
                wait % 3600 / 60
            ))
            .map_err(coded(1))
        }
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `auth tiktok`: report the stored login (`check`) or log in in the browser.
pub fn login(check: bool, open_browser: bool) -> Result<Value> {
    if !check {
        if config::tiktok_app().is_none() {
            return Err(anyhow!(
                "set TIKTOK_CLIENT_KEY and TIKTOK_CLIENT_SECRET (environment, credentials.env or .env)"
            ))
            .map_err(coded(2));
        }
        fetch::tiktok::login(open_browser).map_err(coded(3))?;
    }
    let mut v = fetch::tiktok::token_status();
    let logged_in = v["logged_in"] == true;
    v["ok"] = json!(logged_in || check);
    v["human"] = json!(if logged_in {
        "TikTok: logged in (drafts upload allowed)"
    } else {
        "TikTok: not logged in; run `osr-render auth tiktok`"
    });
    Ok(v)
}

// Serialize platform updates to the same post.json.
fn lock_post(dir: &Path) -> Result<std::fs::File> {
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(".publish.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn read_post(dir: &Path) -> Value {
    std::fs::read_to_string(dir.join("post.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}))
}

fn write_post(dir: &Path, post: &Value) -> Result<()> {
    let path = dir.join("post.json");
    std::fs::write(&path, serde_json::to_vec_pretty(post)?)
        .with_context(|| format!("writing {}", path.display()))
}

fn caption_of(dir: &Path, post: &Value) -> String {
    std::fs::read_to_string(dir.join("caption.txt"))
        .ok()
        .or_else(|| post["caption"].as_str().map(str::to_string))
        .unwrap_or_default()
        .trim_end()
        .to_string()
}

/// post.json's status for a TikTok state: `drafted` once it is in the inbox,
/// `uploaded` while TikTok processes it (minutes), `failed` if rejected.
fn post_status(tiktok_status: &str) -> &'static str {
    match tiktok_status {
        "SEND_TO_USER_INBOX" | "PUBLISH_COMPLETE" => "drafted",
        "FAILED" => "failed",
        _ => "uploaded",
    }
}

fn next_step(post_status: &str) -> &'static str {
    match post_status {
        "drafted" => {
            "In TikTok: open the upload notification (or Drafts), paste the caption and post."
        }
        "failed" => "TikTok rejected it; fix the reason and publish again.",
        _ => {
            "TikTok is still processing it (often 10+ minutes); check with `publish tiktok --status`."
        }
    }
}

/// Upload a short folder's video to TikTok drafts.
pub fn tiktok(dir: &Path, force: bool) -> Result<Value> {
    let video = dir.join("video.mp4");
    if !video.exists() {
        return Err(anyhow!("{} has no video.mp4", dir.display())).map_err(coded(2));
    }
    let _lock = lock_post(dir)?;
    let mut post = read_post(dir);
    let status = post["status"].as_str().unwrap_or("ready").to_string();
    if matches!(status.as_str(), "uploaded" | "drafted" | "posted") && !force {
        return Err(anyhow!(
            "{} is already {status}; pass --force to upload it again",
            dir.display()
        ))
        .map_err(coded(1));
    }
    check_daily_cap(
        "tiktok",
        TIKTOK_PER_DAY,
        "The cap is on API drafts: posting the video from the TikTok app is not limited by it.",
    )?;
    let up = fetch::tiktok::upload_draft(&video).map_err(coded(3))?;
    let new_status = post_status(&up.status);
    let record = json!({
        "publish_id": up.publish_id,
        "status": up.status,
        "uploaded_at": unix_now(),
        "bytes": up.bytes,
    });
    if let Some(obj) = post.as_object_mut() {
        obj.insert("status".into(), json!(new_status));
        obj.insert("tiktok".into(), record.clone());
    }
    write_post(dir, &post)?;
    let ledger_dir = config::cache_dir().join("tiktok");
    std::fs::create_dir_all(&ledger_dir)?;
    let mut ledger = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger_dir.join("ledger.jsonl"))?;
    let mut line = record;
    line["folder"] = json!(dir);
    writeln!(ledger, "{line}")?;
    let caption = caption_of(dir, &post);
    let human = format!(
        "Uploaded {} to TikTok ({}).\n{}\n\n{caption}",
        dir.display(),
        up.status,
        next_step(new_status)
    );
    Ok(json!({
        "ok": true,
        "folder": dir,
        "status": new_status,
        "publish_id": up.publish_id,
        "tiktok_status": up.status,
        "drafted": new_status == "drafted",
        "caption": caption,
        "human": human,
    }))
}

/// Ask TikTok how an earlier upload is doing and update post.json.
pub fn tiktok_status(dir: &Path) -> Result<Value> {
    let _lock = lock_post(dir)?;
    let mut post = read_post(dir);
    let publish_id = post["tiktok"]["publish_id"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("{} was never uploaded to TikTok", dir.display()))
        .map_err(coded(2))?;
    let st = fetch::tiktok::status(&publish_id).map_err(coded(3))?;
    // A post the user marked "posted" stays posted.
    let new_status = if post["status"] == "posted" {
        "posted"
    } else {
        post_status(&st.status)
    };
    post["status"] = json!(new_status);
    post["tiktok"]["status"] = json!(st.status);
    post["tiktok"]["fail_reason"] = json!(st.fail_reason);
    write_post(dir, &post)?;
    let human = format!(
        "{}: {} ({}).\n{}",
        dir.display(),
        new_status,
        st.status,
        next_step(new_status)
    );
    Ok(json!({
        "ok": true,
        "folder": dir,
        "status": new_status,
        "publish_id": publish_id,
        "tiktok_status": st.status,
        "fail_reason": st.fail_reason,
        "drafted": new_status == "drafted",
        "caption": caption_of(dir, &post),
        "human": human,
    }))
}

fn read_post_strict(path: &Path) -> Result<Value> {
    let post: Value = std::fs::read_to_string(path)
        .context("reading short's post.json")
        .and_then(|text| serde_json::from_str(&text).context("parsing short's post.json"))
        .map_err(coded(2))?;
    if !post.is_object() {
        return Err(anyhow!("post.json must be a JSON object")).map_err(coded(2));
    }
    Ok(post)
}

fn write_post_atomic(dir: &Path, post: &Value) -> Result<()> {
    let tmp = dir.join(".post.youtube.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(post)?)?;
    std::fs::rename(tmp, dir.join("post.json"))?;
    Ok(())
}

/// Sets cover.jpg as the thumbnail; a failure is reported, not fatal, since
/// the video itself is already up.
fn youtube_set_cover(dir: &Path, id: &str, token: &str, record: &mut Value) -> Option<String> {
    // Shorts: cover.jpg; long videos: the 16:9 play card video.jpg.
    let cover = ["cover.jpg", "video.jpg"]
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file());
    let Some(cover) = cover else {
        return Some("no cover.jpg or video.jpg".into());
    };
    match fetch::youtube::set_thumbnail(id, &cover, token) {
        Ok(()) => {
            record["cover_set_at"] = json!(unix_now());
            None
        }
        Err(e) => Some(format!("{e:#}")),
    }
}

fn youtube_cover(dir: &Path) -> Result<Value> {
    let _lock = lock_post(dir)?;
    let mut post = read_post_strict(&dir.join("post.json"))?;
    let id = post["youtube"]["video_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("{} has no YouTube video yet", dir.display()))
        .map_err(coded(2))?;
    let app = youtube_app()?;
    let token = fetch::youtube::access_token(&app).map_err(coded(3))?;
    let mut record = post["youtube"].clone();
    if let Some(err) = youtube_set_cover(dir, &id, &token, &mut record) {
        return Err(anyhow!("{}: {err}", dir.display())).map_err(coded(3));
    }
    post["youtube"] = record;
    write_post_atomic(dir, &post)?;
    Ok(json!({
        "ok": true, "folder": dir, "video_id": id, "cover": true,
        "human": format!("Set cover.jpg as the thumbnail of {id}"),
    }))
}

/// From the folder's `video.json` and `[youtube]` in config.toml; a folder
/// without a `video.json` falls back to its caption text.
fn youtube_metadata(dir: &Path, post: &Value) -> Result<crate::caption::Youtube> {
    let sidecar = std::fs::read_to_string(dir.join("video.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    Ok(match sidecar {
        Some(sidecar) => {
            let template = config::preset::load_config(&config::config_dir())
                .map_err(coded(1))?
                .youtube;
            crate::caption::youtube::metadata(&template, &sidecar, post)
        }
        None => crate::caption::youtube_from_caption(&caption_of(dir, post), post),
    })
}

fn youtube_update_text(dir: &Path) -> Result<Value> {
    let _lock = lock_post(dir)?;
    let mut post = read_post_strict(&dir.join("post.json"))?;
    let id = post["youtube"]["video_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("{} has no YouTube video yet", dir.display()))
        .map_err(coded(2))?;
    let m = youtube_metadata(dir, &post)?;
    let app = youtube_app()?;
    let token = fetch::youtube::access_token(&app).map_err(coded(3))?;
    fetch::youtube::update_text(&id, &token, &m).map_err(coded(3))?;
    post["youtube"]["title"] = json!(m.title);
    post["youtube"]["text_updated_at"] = json!(unix_now());
    write_post_atomic(dir, &post)?;
    Ok(json!({
        "ok": true, "folder": dir, "video_id": id, "title": m.title,
        "human": format!("Updated the text of {id}: {}", m.title),
    }))
}

fn youtube_preview(dir: &Path) -> Result<Value> {
    let post = read_post_strict(&dir.join("post.json"))?;
    let m = youtube_metadata(dir, &post)?;
    let human = format!(
        "{}\n\n{}\n\ntags: {}",
        m.title,
        m.description,
        m.tags.join(", ")
    );
    Ok(json!({
        "ok": true, "folder": dir, "dry_run": true, "title": m.title,
        "description": m.description, "tags": m.tags, "human": human,
    }))
}

fn youtube(dir: &Path, force: bool, cover: bool) -> Result<Value> {
    let video = dir.join("video.mp4");
    if !video.is_file() {
        return Err(anyhow!("{} has no video.mp4", dir.display())).map_err(coded(2));
    }

    let _lock = lock_post(dir)?;
    let path = dir.join("post.json");
    let mut post = read_post_strict(&path)?;
    if let Some(id) = post["youtube"]["video_id"].as_str()
        && !force
    {
        return Err(anyhow!(
            "{} already has YouTube video {id}; pass --force to upload again",
            dir.display()
        ))
        .map_err(coded(1));
    }

    let app = youtube_app()?;
    if fetch::youtube::token_status()["logged_in"] != true {
        return Err(anyhow!("Run `osr-render auth youtube` first")).map_err(coded(2));
    }
    check_daily_cap(
        "youtube",
        YOUTUBE_PER_DAY,
        "It counts every upload to the channel (Studio and app too); wait.",
    )?;
    let metadata = youtube_metadata(dir, &post)?;
    let ledger_dir = config::cache_dir().join("youtube");
    std::fs::create_dir_all(&ledger_dir)?;
    let mut ledger = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger_dir.join("ledger.jsonl"))?;

    let token = fetch::youtube::access_token(&app).map_err(coded(3))?;
    let id = fetch::youtube::upload(&video, &token, &metadata).map_err(coded(3))?;
    let url = if post["format"] == "long" {
        format!("https://www.youtube.com/watch?v={id}")
    } else {
        format!("https://www.youtube.com/shorts/{id}")
    };
    let mut record =
        json!({"video_id": id, "url": url, "privacy": "private", "uploaded_at": unix_now()});
    let cover_error = cover
        .then(|| youtube_set_cover(dir, &id, &token, &mut record))
        .flatten();
    post["youtube"] = record.clone();
    let mut line = record.clone();
    line["folder"] = json!(dir);

    let saved = write_post_atomic(dir, &post);
    let logged = writeln!(ledger, "{line}");
    saved
        .and_then(|()| Ok(logged?))
        .with_context(|| format!("YouTube uploaded {url}, but saving its local record failed"))?;
    let human = match &cover_error {
        Some(e) if cover => {
            format!("Uploaded private YouTube video {url} (thumbnail not set: {e})")
        }
        _ => format!("Uploaded private YouTube video {url}"),
    };
    Ok(json!({
        "ok": true, "folder": dir, "video_id": id, "url": url,
        "privacy": "private", "youtube": record, "cover_error": cover_error,
        "human": human,
    }))
}

#[cfg(test)]
mod tests {

    #[test]
    fn daily_cap_frees_a_slot_24h_after_the_oldest_counted_upload() {
        let ledger = |ts: &[u64]| {
            ts.iter()
                .map(|t| format!("{{\"uploaded_at\":{t}}}\n"))
                .collect::<String>()
        };
        let now = 10 * DAY;
        // Two of three within the day: a slot is free.
        assert_eq!(
            next_slot(&ledger(&[now - DAY - 5, now - 100, now - 50]), 3, now),
            None
        );
        // Three within the day: the oldest of them frees the next slot.
        let l = ledger(&[now - 300, now - 100, now - 200, now - DAY]);
        assert_eq!(next_slot(&l, 3, now), Some(now - 300 + DAY));
        // Four counted, cap 3: two must expire.
        let l = ledger(&[now - 400, now - 300, now - 200, now - 100]);
        assert_eq!(next_slot(&l, 3, now), Some(now - 300 + DAY));
        assert_eq!(next_slot("not json\n", 1, now), None);
    }
    use super::*;

    #[test]
    fn post_status_from_tiktok() {
        assert_eq!(post_status("PROCESSING_UPLOAD"), "uploaded");
        assert_eq!(post_status("SEND_TO_USER_INBOX"), "drafted");
        assert_eq!(post_status("FAILED"), "failed");
    }
}
