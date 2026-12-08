//! TikTok: log in (OAuth with PKCE, desktop flavour) and upload a video to the
//! user's drafts through the Content Posting API's inbox endpoint. TikTok then
//! notifies the user in the app, where they add the caption and post.
//!
//! The token lives in `cache/tiktok/token.json` (git-ignored, mode 600) and is
//! refreshed when it is about to expire; it is never printed.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::oauth::{self, random_string, unix_now, wait_for_code};
use crate::config::{self, TiktokApp};

const AUTHORIZE_URL: &str = "https://www.tiktok.com/v2/auth/authorize/";
const TOKEN_URL: &str = "https://open.tiktokapis.com/v2/oauth/token/";
const INBOX_INIT_URL: &str = "https://open.tiktokapis.com/v2/post/publish/inbox/video/init/";
const STATUS_URL: &str = "https://open.tiktokapis.com/v2/post/publish/status/fetch/";
const SCOPES: &str = "user.info.basic,video.upload";
/// Must match a redirect URI registered on the TikTok developer app.
pub const REDIRECT_PORT: u16 = 8723;
/// TikTok takes one chunk up to 64 MB; above that, chunks of 5–64 MB.
const SINGLE_CHUNK_MAX: u64 = 64 * 1024 * 1024;
const CHUNK: u64 = 32 * 1024 * 1024;
const POLL_EVERY: Duration = Duration::from_secs(3);
/// TikTok often takes 10+ minutes; `publish tiktok --status` checks later.
const POLL_FOR: Duration = Duration::from_secs(60);

fn redirect_uri() -> String {
    format!("http://localhost:{REDIRECT_PORT}/callback")
}

fn tiktok_dir() -> PathBuf {
    config::cache_dir().join("tiktok")
}

fn token_path() -> PathBuf {
    tiktok_dir().join("token.json")
}

fn client(timeout: Duration) -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent("osr-render")
        .timeout(timeout)
        .build()?)
}

fn app() -> Result<TiktokApp> {
    config::tiktok_app().ok_or_else(|| {
        anyhow!("TIKTOK_CLIENT_KEY / TIKTOK_CLIENT_SECRET are not set (environment, credentials.env or .env)")
    })
}

#[derive(Serialize, Deserialize)]
struct Token {
    access_token: String,
    refresh_token: String,
    /// Unix seconds.
    expires_at: u64,
    refresh_expires_at: u64,
    open_id: String,
    scope: String,
}

/// What `auth tiktok --check` reports: no secrets.
pub fn token_status() -> Value {
    match load_token() {
        Some(t) => json!({
            "logged_in": t.refresh_expires_at > unix_now(),
            "scope": t.scope,
            "access_expires_at": t.expires_at,
            "refresh_expires_at": t.refresh_expires_at,
        }),
        None => json!({ "logged_in": false }),
    }
}

fn load_token() -> Option<Token> {
    oauth::load_token(&token_path())
}

fn save_token(t: &Token) -> Result<()> {
    oauth::save_token(&token_path(), t)
}

/// TikTok's desktop PKCE wants the SHA-256 of the verifier as lower-case hex,
/// not base64url as RFC 7636 says.
fn code_challenge(verifier: &str) -> String {
    Sha256::digest(verifier.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The token endpoint answers `{access_token, …}` or `{error, error_description}`.
fn token_request(form: &[(&str, &str)]) -> Result<Token> {
    let resp = client(Duration::from_secs(30))?
        .post(TOKEN_URL)
        .form(form)
        .send()
        .context("POST TikTok token")?;
    let v: Value = resp.json().context("TikTok token answer is not JSON")?;
    if let Some(err) = v["error"].as_str().filter(|e| !e.is_empty()) {
        bail!(
            "TikTok token request failed: {err}: {}",
            v["error_description"].as_str().unwrap_or("")
        );
    }
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let now = unix_now();
    let t = Token {
        access_token: s("access_token"),
        refresh_token: s("refresh_token"),
        expires_at: now + v["expires_in"].as_u64().unwrap_or(0),
        refresh_expires_at: now + v["refresh_expires_in"].as_u64().unwrap_or(0),
        open_id: s("open_id"),
        scope: s("scope"),
    };
    if t.access_token.is_empty() {
        bail!("TikTok token answer has no access_token");
    }
    Ok(t)
}

/// Log in in the browser and store the token. Blocks until the redirect
/// arrives or 5 minutes pass. `open_browser = false` only prints the URL.
pub fn login(open_browser: bool) -> Result<Value> {
    let app = app()?;
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT))
        .with_context(|| format!("port {REDIRECT_PORT} is busy"))?;
    let verifier = random_string(64)?;
    let state = random_string(24)?;
    let url = Url::parse_with_params(
        AUTHORIZE_URL,
        &[
            ("client_key", app.client_key.as_str()),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("redirect_uri", &redirect_uri()),
            ("state", &state),
            ("code_challenge", &code_challenge(&verifier)),
            ("code_challenge_method", "S256"),
        ],
    )?;
    eprintln!("Log in to TikTok in the browser:\n{url}");
    if open_browser {
        let _ = std::process::Command::new("open")
            .arg(url.as_str())
            .status();
    }
    let code = wait_for_code(&listener, &state, "TikTok", None)?;
    let token = token_request(&[
        ("client_key", &app.client_key),
        ("client_secret", &app.client_secret),
        ("code", &code),
        ("grant_type", "authorization_code"),
        ("redirect_uri", &redirect_uri()),
        ("code_verifier", &verifier),
    ])?;
    if !token.scope.contains("video.upload") {
        bail!(
            "TikTok granted `{}` without video.upload; add the Content Posting API to the app",
            token.scope
        );
    }
    save_token(&token)?;
    Ok(token_status())
}

/// A valid access token, refreshed (and saved) when it expires within a minute.
fn access_token() -> Result<String> {
    let t = load_token().ok_or_else(|| anyhow!("not logged in; run `osr-render auth tiktok`"))?;
    let now = unix_now();
    if t.expires_at > now + 60 {
        return Ok(t.access_token);
    }
    if t.refresh_expires_at <= now {
        bail!("the TikTok login expired; run `osr-render auth tiktok`");
    }
    let app = app()?;
    let fresh = token_request(&[
        ("client_key", &app.client_key),
        ("client_secret", &app.client_secret),
        ("grant_type", "refresh_token"),
        ("refresh_token", &t.refresh_token),
    ])?;
    save_token(&fresh)?;
    Ok(fresh.access_token)
}

/// `data` of a Content Posting API answer, or its `error`.
fn api_data(resp: reqwest::blocking::Response, what: &str) -> Result<Value> {
    let status = resp.status();
    let v: Value = resp
        .json()
        .with_context(|| format!("{what}: answer is not JSON ({status})"))?;
    let code = v["error"]["code"].as_str().unwrap_or("");
    if !status.is_success() || (!code.is_empty() && code != "ok") {
        bail!(
            "{what} failed ({status}): {code}: {}",
            v["error"]["message"].as_str().unwrap_or("")
        );
    }
    Ok(v["data"].clone())
}

/// `(chunk_size, total_chunk_count)`: the last chunk takes the remainder.
fn chunks(size: u64) -> (u64, u64) {
    if size <= SINGLE_CHUNK_MAX {
        (size, 1)
    } else {
        (CHUNK, size / CHUNK)
    }
}

/// What happened to an upload.
pub struct Upload {
    pub publish_id: String,
    /// TikTok's last status: `SEND_TO_USER_INBOX` once it is in drafts.
    pub status: String,
    pub bytes: u64,
}

/// Upload `video` to the logged-in user's TikTok inbox (drafts) and wait up to
/// a minute for TikTok to put it in drafts (it may take longer).
pub fn upload_draft(video: &Path) -> Result<Upload> {
    let token = access_token()?;
    let data = std::fs::read(video).with_context(|| format!("reading {}", video.display()))?;
    let size = data.len() as u64;
    if size == 0 {
        bail!("{} is empty", video.display());
    }
    let (chunk_size, count) = chunks(size);
    let api = client(Duration::from_secs(30))?;
    let init = api_data(
        api.post(INBOX_INIT_URL)
            .bearer_auth(&token)
            .json(&json!({ "source_info": {
                "source": "FILE_UPLOAD",
                "video_size": size,
                "chunk_size": chunk_size,
                "total_chunk_count": count,
            }}))
            .send()
            .context("POST TikTok inbox init")?,
        "TikTok upload init",
    )?;
    let publish_id = init["publish_id"].as_str().unwrap_or("").to_string();
    let upload_url = init["upload_url"]
        .as_str()
        .ok_or_else(|| anyhow!("TikTok upload init returned no upload_url"))?;
    let uploader = client(Duration::from_secs(600))?;
    for i in 0..count {
        let first = i * chunk_size;
        let last = if i + 1 == count {
            size
        } else {
            first + chunk_size
        } - 1;
        let resp = uploader
            .put(upload_url)
            .header("Content-Type", "video/mp4")
            .header("Content-Range", format!("bytes {first}-{last}/{size}"))
            .body(data[first as usize..=last as usize].to_vec())
            .send()
            .with_context(|| format!("PUT chunk {}/{count}", i + 1))?;
        if !resp.status().is_success() {
            bail!(
                "TikTok chunk {}/{count} upload returned {}",
                i + 1,
                resp.status()
            );
        }
    }
    let deadline = Instant::now() + POLL_FOR;
    let mut state = Status {
        status: "PROCESSING_UPLOAD".into(),
        fail_reason: None,
    };
    while Instant::now() < deadline {
        state = fetch_status(&api, &token, &publish_id)?;
        if state.status == "FAILED" {
            bail!(
                "TikTok rejected the upload: {}",
                state.fail_reason.as_deref().unwrap_or("no reason given")
            );
        }
        if state.done() {
            break;
        }
        std::thread::sleep(POLL_EVERY);
    }
    Ok(Upload {
        publish_id,
        status: state.status,
        bytes: size,
    })
}

/// TikTok's processing state of one upload.
pub struct Status {
    /// `PROCESSING_UPLOAD`, `SEND_TO_USER_INBOX` (in drafts), `FAILED`, ...
    pub status: String,
    pub fail_reason: Option<String>,
}

impl Status {
    /// In the user's inbox/drafts (or posted).
    pub fn done(&self) -> bool {
        matches!(
            self.status.as_str(),
            "SEND_TO_USER_INBOX" | "PUBLISH_COMPLETE"
        )
    }
}

fn fetch_status(api: &reqwest::blocking::Client, token: &str, publish_id: &str) -> Result<Status> {
    let d = api_data(
        api.post(STATUS_URL)
            .bearer_auth(token)
            .json(&json!({ "publish_id": publish_id }))
            .send()
            .context("POST TikTok publish status")?,
        "TikTok publish status",
    )?;
    Ok(Status {
        status: d["status"].as_str().unwrap_or("").to_string(),
        fail_reason: d["fail_reason"]
            .as_str()
            .filter(|r| !r.is_empty())
            .map(str::to_string),
    })
}

/// The current state of an earlier upload.
pub fn status(publish_id: &str) -> Result<Status> {
    fetch_status(
        &client(Duration::from_secs(30))?,
        &access_token()?,
        publish_id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_is_hex_sha256() {
        assert_eq!(
            code_challenge("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn chunk_plan() {
        assert_eq!(chunks(3_000_000), (3_000_000, 1));
        assert_eq!(chunks(SINGLE_CHUNK_MAX), (SINGLE_CHUNK_MAX, 1));
        let big = SINGLE_CHUNK_MAX + 1;
        assert_eq!(chunks(big), (CHUNK, 2));
        // The last chunk (remainder included) stays under TikTok's 128 MB cap.
        assert!(big - CHUNK < 128 * 1024 * 1024);
    }

    #[test]
    fn verifier_alphabet() {
        let v = random_string(64).unwrap();
        assert_eq!(v.len(), 64);
        assert!(
            v.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c))
        );
    }
}
