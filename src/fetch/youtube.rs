//! YouTube Desktop OAuth and private video uploads.

use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{
    Url,
    blocking::{Body, Client, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::oauth;
use crate::config::{self, Credentials};

/// Upload, plus `youtube.force-ssl` to rewrite the title and description of
/// videos already up (`videos.update`). A login from before only uploads.
const SCOPE: &str = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.force-ssl";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const UPLOAD_URL: &str =
    "https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status";

#[derive(Serialize, Deserialize)]
struct Token {
    access_token: String,
    refresh_token: String,
    expires_at: u64,
}

fn token_path() -> PathBuf {
    config::cache_dir().join("youtube/token.json")
}

pub fn token_status() -> Value {
    let token: Option<Token> = oauth::load_token(&token_path());
    match token {
        Some(t) => {
            json!({"logged_in": !t.refresh_token.is_empty(), "access_expires_at": t.expires_at})
        }
        None => json!({"logged_in": false}),
    }
}

fn client(timeout: u64) -> Result<Client> {
    Ok(Client::builder()
        .user_agent("osr-render")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(timeout))
        .build()?)
}

fn token_request(app: &Credentials, fields: &[(&str, &str)], old_refresh: &str) -> Result<Token> {
    let mut form = vec![
        ("client_id", app.client_id.as_str()),
        ("client_secret", app.client_secret.as_str()),
    ];
    form.extend_from_slice(fields);
    let response = client(30)?
        .post(TOKEN_URL)
        .form(&form)
        .send()
        .map_err(|_| anyhow!("YouTube token request failed"))?;
    if !response.status().is_success() {
        bail!(
            "YouTube token request returned HTTP {}. Run `osr-render auth youtube` to sign in again.",
            response.status()
        );
    }
    let value: Value = response
        .json()
        .map_err(|_| anyhow!("Invalid YouTube token response"))?;
    let required = |key: &str| value[key].as_str().filter(|s| !s.is_empty());
    let token = Token {
        access_token: required("access_token")
            .context("YouTube returned no access token")?
            .into(),
        refresh_token: required("refresh_token").unwrap_or(old_refresh).into(),
        expires_at: oauth::unix_now().saturating_add(value["expires_in"].as_u64().unwrap_or(0)),
    };
    if token.refresh_token.is_empty() {
        bail!("YouTube returned no refresh token");
    }
    oauth::save_token(&token_path(), &token)?;
    Ok(token)
}

pub fn login(app: &Credentials, open_browser: bool) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let redirect = format!(
        "http://127.0.0.1:{}/callback",
        listener.local_addr()?.port()
    );
    let verifier = oauth::random_string(64)?;
    let state = oauth::random_string(32)?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = Url::parse_with_params(
        "https://accounts.google.com/o/oauth2/v2/auth",
        &[
            ("client_id", app.client_id.as_str()),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            ("scope", SCOPE),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ],
    )
    .map_err(|_| anyhow!("Could not build YouTube authorization URL"))?;
    if open_browser {
        if !std::process::Command::new("open")
            .arg(url.as_str())
            .status()?
            .success()
        {
            bail!("Could not open the browser. Run `auth youtube --no-open` for a manual login.");
        }
    } else {
        eprintln!(
            "Open http://{}/start in your browser to sign in to YouTube.",
            listener.local_addr()?
        );
    }
    let code = oauth::wait_for_code(
        &listener,
        &state,
        "YouTube",
        (!open_browser).then_some(&url),
    )?;
    token_request(
        app,
        &[
            ("code", &code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ],
        "",
    )?;
    Ok(())
}

pub fn access_token(app: &Credentials) -> Result<String> {
    let t: Token =
        oauth::load_token(&token_path()).context("Run `osr-render auth youtube` first")?;
    if t.expires_at > oauth::unix_now() + 60 {
        return Ok(t.access_token);
    }
    Ok(token_request(
        app,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &t.refresh_token),
        ],
        &t.refresh_token,
    )?
    .access_token)
}

/// "HTTP 401 (youtubeSignupRequired: ...)": Google's reason, never a token.
fn api_error(response: Response) -> String {
    let status = response.status();
    let body: Value = response.json().unwrap_or(Value::Null);
    let reason = body["error"]["errors"][0]["reason"].as_str().unwrap_or("");
    let message = body["error"]["message"].as_str().unwrap_or("");
    match (reason, message) {
        ("", "") => format!("HTTP {status}"),
        ("", m) => format!("HTTP {status} ({m})"),
        (r, m) => format!("HTTP {status} ({r}: {m})"),
    }
}

pub fn upload(video: &Path, token: &str, metadata: &crate::caption::Youtube) -> Result<String> {
    let mut file = File::open(video)?;
    let size = file.metadata()?.len();
    if size == 0 {
        bail!("video.mp4 is empty");
    }
    let api = client(300)?;
    let response = api.post(UPLOAD_URL)
        .bearer_auth(token)
        .header("X-Upload-Content-Type", "video/mp4")
        .header("X-Upload-Content-Length", size)
        .json(&json!({
            "snippet": {"title": metadata.title, "description": metadata.description, "tags": metadata.tags, "categoryId": "20"},
            "status": {"privacyStatus": "private", "selfDeclaredMadeForKids": false}
        }))
        .send().map_err(|_| anyhow!("YouTube upload initialization failed"))?;
    if !response.status().is_success() {
        bail!(
            "YouTube upload initialization returned {}",
            api_error(response)
        );
    }
    let url = response
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Url::parse(v).ok())
        .filter(|url| url.scheme() == "https" && url.host_str() == Some("www.googleapis.com"))
        .context("YouTube returned no valid upload session URL")?;

    let mut offset = 0;
    for attempt in 0..4 {
        file.seek(SeekFrom::Start(offset))?;
        let sent = api
            .put(url.clone())
            .bearer_auth(token)
            .header("Content-Type", "video/mp4")
            .header(
                "Content-Range",
                format!("bytes {offset}-{}/{size}", size - 1),
            )
            .body(Body::sized(file.try_clone()?, size - offset))
            .send();
        if let Ok(response) = sent {
            if response.status().is_success() {
                return video_id(response);
            }
            if !response.status().is_server_error() && response.status().as_u16() != 308 {
                bail!("YouTube upload returned {}", api_error(response));
            }
        }
        std::thread::sleep(Duration::from_secs(1 << attempt));
        let response = api
            .put(url.clone())
            .bearer_auth(token)
            .header("Content-Range", format!("bytes */{size}"))
            .header("Content-Length", 0)
            .send()
            .map_err(|_| anyhow!("YouTube upload status request failed"))?;
        if response.status().is_success() {
            return video_id(response);
        }
        if response.status().as_u16() != 308 {
            bail!("YouTube upload status returned HTTP {}", response.status());
        }
        offset = match response.headers().get("range") {
            Some(range) => range
                .to_str()
                .ok()
                .and_then(|s| s.strip_prefix("bytes=0-"))
                .and_then(|s| s.parse::<u64>().ok())
                .and_then(|n| n.checked_add(1))
                .filter(|&next| next >= offset && next < size)
                .context("YouTube returned an invalid upload range")?,
            None if offset == 0 => 0,
            None => bail!("YouTube omitted the upload range"),
        };
    }
    bail!("YouTube upload did not finish after four attempts")
}

/// Replaces an uploaded video's title, description and tags (`videos.update`
/// with part=snippet; the category is resent since the snippet is replaced).
pub fn update_text(video_id: &str, token: &str, metadata: &crate::caption::Youtube) -> Result<()> {
    let response = client(60)?
        .put("https://www.googleapis.com/youtube/v3/videos?part=snippet")
        .bearer_auth(token)
        .json(&json!({
            "id": video_id,
            "snippet": {"title": metadata.title, "description": metadata.description, "tags": metadata.tags, "categoryId": "20"},
        }))
        .send()
        .map_err(|_| anyhow!("YouTube video update request failed"))?;
    let status = response.status();
    if !status.is_success() {
        let error = api_error(response);
        if status.as_u16() == 403 && error.contains("insufficient") {
            bail!(
                "YouTube video update returned {error}. The stored login can only upload: run `osr-render auth youtube` again to allow editing."
            );
        }
        bail!("YouTube video update returned {error}");
    }
    Ok(())
}

/// Sets a JPEG as the video's thumbnail (`thumbnails.set`). YouTube refuses
/// custom thumbnails until the channel is phone-verified.
pub fn set_thumbnail(video_id: &str, image: &Path, token: &str) -> Result<()> {
    let mut url = Url::parse("https://www.googleapis.com/upload/youtube/v3/thumbnails/set")?;
    url.query_pairs_mut()
        .append_pair("videoId", video_id)
        .append_pair("uploadType", "media");
    let bytes = std::fs::read(image).with_context(|| format!("reading {}", image.display()))?;
    let response = client(120)?
        .post(url)
        .bearer_auth(token)
        .header("Content-Type", "image/jpeg")
        .body(bytes)
        .send()
        .map_err(|_| anyhow!("YouTube thumbnail request failed"))?;
    if !response.status().is_success() {
        bail!("YouTube thumbnail returned {}", api_error(response));
    }
    Ok(())
}

fn video_id(response: Response) -> Result<String> {
    let value: Value = response
        .json()
        .map_err(|_| anyhow!("Invalid YouTube upload response"))?;
    value["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .context("YouTube upload response has no video ID")
}
