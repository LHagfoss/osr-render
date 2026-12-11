//! osu! API v2 with the client credentials grant (read-only public data), plus
//! public mirrors that can look a beatmap up by hash without a key.
//!
//! Every answer is cached under `cache/api/` and reused, so a replay costs at
//! most one token, one beatmap and one score request, ever. The token is cached
//! in `cache/api/token.json` (git-ignored) until it expires; it is never printed.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use reqwest::StatusCode;
use reqwest::blocking::Client;
use serde_json::{Value, json};

use crate::config::{self, Credentials};

const API: &str = "https://osu.ppy.sh/api/v2";
const TOKEN_URL: &str = "https://osu.ppy.sh/oauth/token";
/// Response format version (score objects in the lazer shape).
const API_VERSION: &str = "20240529";
/// Mirrors answering `GET <base>/<md5>` with an API-v2-shaped beatmap.
const MD5_MIRRORS: &[&str] = &[
    "https://osu.direct/api/v2/md5",
    "https://catboy.best/api/v2/md5",
];

fn api_dir() -> PathBuf {
    config::cache_dir().join("api")
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("osr-render/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()?)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write_json(path: &Path, v: &Value) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, serde_json::to_vec(v)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// A bearer token, from the cache while it has over a minute left, else a new one.
fn token(http: &Client, creds: &Credentials) -> Result<String> {
    let path = api_dir().join("token.json");
    if let Some(t) = read_json(&path)
        && t["client_id"].as_str() == Some(creds.client_id.as_str())
        && t["expires_at"].as_u64().unwrap_or(0) > now() + 60
        && let Some(tok) = t["access_token"].as_str()
    {
        return Ok(tok.to_string());
    }
    let resp = http
        .post(TOKEN_URL)
        .json(&json!({
            "client_id": creds.client_id,
            "client_secret": creds.client_secret,
            "grant_type": "client_credentials",
            "scope": "public",
        }))
        .send()
        .context("requesting an osu! API token")?;
    let status = resp.status();
    if !status.is_success() {
        bail!(
            "osu! rejected the API credentials ({status}); check OSU_CLIENT_ID / OSU_CLIENT_SECRET"
        );
    }
    let body: Value = resp.json()?;
    let tok = body["access_token"]
        .as_str()
        .context("token response has no access_token")?
        .to_string();
    let expires_at = now() + body["expires_in"].as_u64().unwrap_or(3600);
    write_json(
        &path,
        &json!({ "client_id": creds.client_id, "access_token": tok, "expires_at": expires_at }),
    )?;
    Ok(tok)
}

/// GET an API path; `Ok(None)` on 404.
fn get(http: &Client, creds: &Credentials, path_and_query: &str) -> Result<Option<Value>> {
    let tok = token(http, creds)?;
    let url = format!("{API}{path_and_query}");
    let resp = http
        .get(&url)
        .bearer_auth(tok)
        .header("x-api-version", API_VERSION)
        .send()
        .with_context(|| format!("GET {url}"))?;
    match resp.status() {
        StatusCode::NOT_FOUND => Ok(None),
        s if s.is_success() => Ok(Some(resp.json()?)),
        s => bail!("GET {url} returned {s}"),
    }
}

/// Whether credentials are set and osu! accepts them (gets or reuses a token).
pub fn check_auth() -> Result<bool> {
    let Some(creds) = config::credentials() else {
        return Ok(false);
    };
    token(&client()?, &creds)?;
    Ok(true)
}

/// Official difficulty attributes (`star_rating`, `max_combo`) of a beatmap
/// with `mods` at `clock_rate` (needs credentials). Cached per map, mods and
/// rate. `Ok(None)` without credentials or when osu! does not know the map.
pub fn attributes(
    beatmap_id: u64,
    mods: &[String],
    clock_rate: f64,
    offline: bool,
) -> Result<Option<Value>> {
    let key = format!("{beatmap_id}-{}-{clock_rate:.3}", mods.concat());
    let path = api_dir().join("attributes").join(format!("{key}.json"));
    if let Some(v) = read_json(&path) {
        return Ok(Some(v));
    }
    if offline {
        return Ok(None);
    }
    let Some(creds) = config::credentials() else {
        return Ok(None);
    };
    let speed = |m: &str| matches!(m, "DT" | "NC" | "HT" | "DC");
    let mods: Vec<Value> = mods
        .iter()
        .map(|m| {
            let default = if matches!(m.as_str(), "HT" | "DC") {
                0.75
            } else {
                1.5
            };
            if speed(m) && (clock_rate - default).abs() > 1e-6 {
                json!({ "acronym": m, "settings": { "speed_change": clock_rate } })
            } else {
                json!({ "acronym": m })
            }
        })
        .collect();
    let http = client()?;
    let url = format!("{API}/beatmaps/{beatmap_id}/attributes");
    let resp = http
        .post(&url)
        .bearer_auth(token(&http, &creds)?)
        .header("x-api-version", API_VERSION)
        .json(&json!({ "mods": mods, "ruleset": "osu" }))
        .send()
        .with_context(|| format!("POST {url}"))?;
    match resp.status() {
        StatusCode::NOT_FOUND => Ok(None),
        s if s.is_success() => {
            let v: Value = resp.json()?;
            let v = v["attributes"].clone();
            write_json(&path, &v)?;
            Ok(Some(v))
        }
        s => bail!("POST {url} returned {s}"),
    }
}

/// Where a lookup came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Cache,
    Api,
    Mirror,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Cache => "cache",
            Source::Api => "api",
            Source::Mirror => "mirror",
        }
    }
}

/// Beatmap (with `beatmapset`) for a `.osu` MD5: cache, then the API (if
/// credentials are set), then the hash mirrors. `Ok(None)` if nobody knows it.
pub fn beatmap_by_checksum(md5: &str, offline: bool) -> Result<Option<(Value, Source)>> {
    if md5.len() != 32 || !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    let path = api_dir().join("beatmaps").join(format!("{md5}.json"));
    if let Some(v) = read_json(&path) {
        return Ok(Some((v, Source::Cache)));
    }
    if offline {
        return Ok(None);
    }
    let http = client()?;
    let mut errors = Vec::new();
    if let Some(creds) = config::credentials() {
        match get(&http, &creds, &format!("/beatmaps/lookup?checksum={md5}")) {
            Ok(Some(v)) if v["id"].as_u64().is_some() => {
                write_json(&path, &v)?;
                return Ok(Some((v, Source::Api)));
            }
            Ok(_) => {}
            Err(e) => errors.push(format!("{e:#}")),
        }
    }
    for base in MD5_MIRRORS {
        let url = format!("{base}/{md5}");
        match http.get(&url).send() {
            Ok(r) if r.status().is_success() => {
                if let Ok(v) = r.json::<Value>()
                    && v["id"].as_u64().is_some()
                {
                    write_json(&path, &v)?;
                    return Ok(Some((v, Source::Mirror)));
                }
            }
            Ok(_) => {}
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    if errors.is_empty() {
        Ok(None)
    } else {
        bail!("beatmap lookup failed: {}", errors.join("; "))
    }
}

/// A score with its `user`, `beatmap` and `beatmapset` (needs credentials).
pub fn score(id: u64, offline: bool) -> Result<Option<Value>> {
    let path = api_dir().join("scores").join(format!("{id}.json"));
    if let Some(v) = read_json(&path) {
        return Ok(Some(v));
    }
    if offline {
        return Ok(None);
    }
    let Some(creds) = config::credentials() else {
        return Ok(None);
    };
    let v = get(&client()?, &creds, &format!("/scores/{id}"))?;
    if let Some(v) = &v {
        write_json(&path, v)?;
    }
    Ok(v)
}

/// How long a player's profile stays cached: their rank moves, but a batch of
/// renders should not ask once per replay.
const USER_TTL_S: u64 = 12 * 3600;

/// A player's current osu! standard global rank, by user ID or (without one)
/// username. Cached for 12 hours; `None` when unranked, unknown or offline
/// without a cached answer.
pub fn player_rank(user_id: Option<u64>, username: &str, offline: bool) -> Result<Option<u64>> {
    let key = match user_id {
        Some(id) => id.to_string(),
        None if !username.is_empty() => format!("@{username}"),
        None => return Ok(None),
    };
    let file: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let path = api_dir().join("users").join(format!("{file}.json"));
    let cached = read_json(&path);
    let fresh = cached
        .as_ref()
        .is_some_and(|v| v["fetched_at"].as_u64().unwrap_or(0) + USER_TTL_S > now());
    let rank = |v: &Value| v["user"]["statistics"]["global_rank"].as_u64();
    if fresh || offline {
        return Ok(cached.as_ref().and_then(rank));
    }
    let Some(creds) = config::credentials() else {
        return Ok(cached.as_ref().and_then(rank));
    };
    let key: String = key
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let Some(user) = get(&client()?, &creds, &format!("/users/{key}/osu"))? else {
        return Ok(None);
    };
    // Only the fields we use; the full profile is large.
    let v = json!({
        "fetched_at": now(),
        "user": { "id": user["id"], "username": user["username"],
                  "statistics": { "global_rank": user["statistics"]["global_rank"] } },
    });
    write_json(&path, &v)?;
    Ok(rank(&v))
}

/// The fields the rest of the program uses, from a score and/or beatmap answer.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Online {
    pub beatmap_id: Option<u64>,
    pub beatmapset_id: Option<u64>,
    pub status: Option<String>,
    pub stars: Option<f64>,
    pub playcount: Option<u64>,
    pub passcount: Option<u64>,
    pub mapper: Option<String>,
    pub cover_url: Option<String>,
    pub beatmap_url: Option<String>,
    pub score_id: Option<u64>,
    pub score_url: Option<String>,
    pub pp: Option<f64>,
    pub rank: Option<String>,
    pub global_rank: Option<u64>,
    pub ended_at: Option<String>,
    pub user_id: Option<u64>,
    pub username: Option<String>,
    pub country: Option<String>,
    pub avatar_url: Option<String>,
    /// The player's current global rank (filled after `from_values`).
    pub player_rank: Option<u64>,
}

impl Online {
    pub fn from_values(beatmap: Option<&Value>, score: Option<&Value>) -> Self {
        let s = |v: &Value| v.as_str().map(str::to_string);
        let bm = score
            .map(|sc| &sc["beatmap"])
            .filter(|v| v.is_object())
            .or(beatmap);
        let set = score
            .map(|sc| &sc["beatmapset"])
            .filter(|v| v.is_object())
            .or(beatmap.map(|b| &b["beatmapset"]));
        let mut o = Online::default();
        if let Some(b) = bm {
            o.beatmap_id = b["id"].as_u64();
            o.beatmapset_id = b["beatmapset_id"].as_u64();
            o.status = s(&b["status"]);
            o.stars = b["difficulty_rating"].as_f64();
            o.playcount = b["playcount"].as_u64();
            o.passcount = b["passcount"].as_u64();
            o.beatmap_url = o
                .beatmap_id
                .map(|id| format!("https://osu.ppy.sh/beatmaps/{id}"));
        }
        if let Some(st) = set {
            o.mapper = s(&st["creator"]);
            o.cover_url = s(&st["covers"]["cover@2x"]).or_else(|| s(&st["covers"]["cover"]));
            o.status = o.status.or_else(|| s(&st["status"]));
            o.playcount = o.playcount.or_else(|| st["play_count"].as_u64());
        }
        if let Some(sc) = score {
            o.score_id = sc["id"].as_u64();
            o.score_url = o
                .score_id
                .map(|id| format!("https://osu.ppy.sh/scores/{id}"));
            o.pp = sc["pp"].as_f64();
            o.rank = s(&sc["rank"]);
            o.global_rank = sc["rank_global"].as_u64().filter(|&r| r > 0);
            o.ended_at = s(&sc["ended_at"]);
            let u = &sc["user"];
            o.user_id = u["id"].as_u64().or(sc["user_id"].as_u64());
            o.username = s(&u["username"]);
            o.country = s(&u["country_code"]);
            o.avatar_url = s(&u["avatar_url"]);
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn online_prefers_score_fields() {
        let bm = json!({ "id": 1, "beatmapset_id": 2, "status": "ranked", "difficulty_rating": 5.5,
            "beatmapset": { "creator": "mapper", "covers": { "cover": "c.jpg" } } });
        let sc = json!({ "id": 9, "pp": 420.5, "rank": "SH", "user": { "id": 7, "username": "p",
            "country_code": "NO", "avatar_url": "a.png" } });
        let o = Online::from_values(Some(&bm), Some(&sc));
        assert_eq!(o.beatmap_id, Some(1));
        assert_eq!(o.mapper.as_deref(), Some("mapper"));
        assert_eq!(o.cover_url.as_deref(), Some("c.jpg"));
        assert_eq!(o.pp, Some(420.5));
        assert_eq!(o.country.as_deref(), Some("NO"));
        assert_eq!(o.score_url.as_deref(), Some("https://osu.ppy.sh/scores/9"));
        assert!(beatmap_by_checksum("not-a-hash", true).unwrap().is_none());
    }
}
