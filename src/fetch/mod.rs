//! The only module that touches the network. Every download is cached under `cache/`.

pub mod api;
pub mod tiktok;

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use md5::{Digest, Md5};

pub fn md5_hex(bytes: &[u8]) -> String {
    Md5::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Beatmap ID from a lazer export name like `solo-replay-osu_749274_4130219782.osr`.
pub fn beatmap_id_from_filename(path: &Path) -> Option<u32> {
    let stem = path.file_stem()?.to_str()?;
    let rest = stem.split("osu_").nth(1)?;
    rest.split('_').next()?.parse().ok()
}

/// Score ID from a lazer export name (the number after the beatmap ID).
pub fn score_id_from_filename(path: &Path) -> Option<u64> {
    let stem = path.file_stem()?.to_str()?;
    let rest = stem.split("osu_").nth(1)?;
    rest.split('_').nth(1)?.parse().ok()
}

fn client() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent("osr-render")
        .timeout(Duration::from_secs(30))
        .build()?)
}

/// Download (or reuse) `cache/osu/<id>.osu` and return its path.
pub fn osu_file(beatmap_id: u32, offline: bool) -> Result<PathBuf> {
    let dir = crate::config::cache_dir().join("osu");
    let path = dir.join(format!("{beatmap_id}.osu"));
    if path.exists() {
        return Ok(path);
    }
    if offline {
        bail!("beatmap {beatmap_id} is not cached and --offline is set");
    }
    let url = format!("https://osu.ppy.sh/osu/{beatmap_id}");
    let resp = client()?
        .get(&url)
        .send()
        .with_context(|| format!("GET {url}"))?;
    if !resp.status().is_success() {
        bail!("GET {url} returned {}", resp.status());
    }
    let bytes = resp.bytes()?;
    if bytes.is_empty() {
        bail!("GET {url} returned an empty file (map deleted or not ranked/loved?)");
    }
    std::fs::create_dir_all(&dir)?;
    let tmp = path.with_extension("osu.part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Public mirrors serving `.osz` by beatmapset ID, tried in order.
const OSZ_MIRRORS: &[&str] = &[
    "https://osu.direct/api/d/{id}",
    "https://beatconnect.io/b/{id}",
    "https://catboy.best/d/{id}",
    "https://api.nerinyan.moe/d/{id}",
];

/// Download (or reuse) the beatmapset and extract it to `cache/sets/<id>/`.
pub fn beatmapset(set_id: i32, offline: bool) -> Result<PathBuf> {
    let dir = crate::config::cache_dir()
        .join("sets")
        .join(set_id.to_string());
    if dir.join(".complete").exists() {
        return Ok(dir);
    }
    if offline {
        bail!("beatmapset {set_id} is not cached and --offline is set");
    }
    if set_id <= 0 {
        bail!("beatmap has no beatmapset ID; pass --audio");
    }
    let client = reqwest::blocking::Client::builder()
        .user_agent("osr-render")
        .timeout(Duration::from_secs(300))
        .build()?;
    let mut errors = Vec::new();
    for tpl in OSZ_MIRRORS {
        let url = tpl.replace("{id}", &set_id.to_string());
        match client.get(&url).send() {
            Ok(r) if r.status().is_success() => {
                let bytes = r.bytes()?;
                if bytes.len() < 4 || &bytes[..2] != b"PK" {
                    errors.push(format!("{url}: not a zip ({} bytes)", bytes.len()));
                    continue;
                }
                extract(&bytes, &dir)?;
                std::fs::write(dir.join(".complete"), &url)?;
                return Ok(dir);
            }
            Ok(r) => errors.push(format!("{url}: {}", r.status())),
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    bail!(
        "no mirror had beatmapset {set_id}:\n  {}",
        errors.join("\n  ")
    )
}

fn extract(bytes: &[u8], dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    std::fs::create_dir_all(dir)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let path = dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut f = std::fs::File::create(&path)?;
        std::io::copy(&mut entry, &mut f)?;
    }
    Ok(())
}

/// Find a file in an extracted set, ignoring case (maps written on Windows).
pub fn find_in_set(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    let want = name.replace('\\', "/").to_lowercase();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_lowercase() == want)
        })
}

/// osu!'s own assets (mod icons and such), CC-BY-NC 4.0 by ppy. Downloaded and
/// cached on use, never committed.
const OSU_RESOURCES: &str =
    "https://raw.githubusercontent.com/ppy/osu-resources/master/osu.Game.Resources";

/// A file from osu-resources, e.g. `Textures/Icons/Mods/mod-hidden.png`.
pub fn osu_resource(rel: &str, offline: bool) -> Result<PathBuf> {
    download(&format!("{OSU_RESOURCES}/{rel}"), offline)
}

fn ui_font_url(weight: u16) -> String {
    format!("https://cdn.jsdelivr.net/fontsource/fonts/nunito@5.3.1/latin-{weight}-normal.ttf")
}

/// The UI font: Nunito (OFL, rounded), latin subset, at `weight` (200-1000).
pub fn ui_font(weight: u16, offline: bool) -> Result<PathBuf> {
    download(&ui_font_url(weight), offline)
}

/// The UI font if it is already cached (no network).
pub fn ui_font_cached(weight: u16) -> Option<PathBuf> {
    Some(cached_path(&ui_font_url(weight))).filter(|p| p.exists())
}

fn cached_path(url: &str) -> PathBuf {
    crate::config::cache_dir()
        .join("img")
        .join(md5_hex(url.as_bytes()))
}

/// Download (or reuse) a file such as a cover, avatar, icon or font into
/// `cache/img/`, named by the hash of its URL.
pub fn download(url: &str, offline: bool) -> Result<PathBuf> {
    let path = cached_path(url);
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    if path.exists() {
        return Ok(path);
    }
    if offline {
        bail!("{url} is not cached and --offline is set");
    }
    let resp = client()?
        .get(url)
        .send()
        .with_context(|| format!("GET {url}"))?;
    if !resp.status().is_success() {
        bail!("GET {url} returned {}", resp.status());
    }
    let bytes = resp.bytes()?;
    std::fs::create_dir_all(&dir)?;
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_lazer_filename() {
        let p = Path::new("solo-replay-osu_749274_4130219782.osr");
        assert_eq!(beatmap_id_from_filename(p), Some(749274));
        assert_eq!(score_id_from_filename(p), Some(4130219782));
        assert_eq!(score_id_from_filename(Path::new("Player - song.osr")), None);
    }
}

mod oauth;
pub mod youtube;
