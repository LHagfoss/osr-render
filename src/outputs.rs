//! What a render writes besides the video: clip ranges around misses, file
//! names, and the sidecar JSON with the play's details.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::fetch::{self, api::Online};
use crate::parser::{Beatmap, Replay};
use crate::sim::result::Summary;
use crate::video::Range;

/// Windows of `pad` map-ms around each miss, merged where they overlap and
/// clamped to `lo..hi`.
pub fn miss_ranges(times: &[f64], pad: f64, lo: f64, hi: f64) -> Vec<Range> {
    let mut out: Vec<Range> = Vec::new();
    for &t in times {
        let (start, end) = ((t - pad).max(lo), (t + pad).min(hi));
        if end <= start {
            continue;
        }
        match out.last_mut() {
            Some(last) if start <= last.end => last.end = last.end.max(end),
            _ => out.push(Range { start, end }),
        }
    }
    out
}

fn with_suffix(out: &Path, suffix: &str, ext: &str) -> PathBuf {
    let stem = out
        .file_stem()
        .map_or_else(|| "replay".into(), |s| s.to_string_lossy().into_owned());
    out.with_file_name(format!("{stem}{suffix}{ext}"))
}

/// `<name> - miss N.mp4` next to `out`.
pub fn clip_path(out: &Path, n: usize) -> PathBuf {
    let ext = out
        .extension()
        .map_or_else(|| ".mp4".into(), |e| format!(".{}", e.to_string_lossy()));
    with_suffix(out, &format!(" - miss {n}"), &ext)
}

/// The thumbnail/JSON next to `out` (`ext` like ".jpg"); clip runs use
/// `<name> - misses<ext>`. Not `with_extension`: titles can contain dots.
pub fn side_file(out: &Path, clips: bool, ext: &str) -> PathBuf {
    with_suffix(out, if clips { " - misses" } else { "" }, ext)
}

/// A cover or avatar from the osu! API, cached; `None` (with a warning) on failure.
pub fn online_image(url: Option<&str>, offline: bool) -> Option<image::DynamicImage> {
    let url = url?;
    match fetch::download(url, offline).and_then(|p| {
        Ok(image::ImageReader::open(p)?
            .with_guessed_format()?
            .decode()?)
    }) {
        Ok(img) => Some(img),
        Err(e) => {
            eprintln!("warning: thumbnail image {url}: {e:#}");
            None
        }
    }
}

pub struct SidecarIn<'a> {
    pub map: &'a Beatmap,
    pub replay: &'a Replay,
    pub summary: &'a Summary,
    pub online: &'a Online,
    /// Map times of misses and combo breaks.
    pub misses: &'a [f64],
    /// Map time of the first frame of the (first) video.
    pub video_start: f64,
    pub clips: bool,
    pub videos: &'a [Value],
    pub thumbnail: Option<&'a Path>,
    pub render: &'a Value,
}

fn round(x: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (x * k).round() / k
}

/// The sidecar JSON: everything an agent needs to title, describe or cut the video.
pub fn sidecar(i: &SidecarIn) -> Value {
    let (m, r, s, o) = (i.map, i.replay, i.summary, i.online);
    let rate = r.mods.clock_rate;
    // Miss times in video seconds (only meaningful for a full render).
    let misses: Vec<Value> = i
        .misses
        .iter()
        .map(|&t| {
            let mut v = json!({ "map_ms": t.round() });
            if !i.clips {
                v["video_s"] = json!(round((t - i.video_start) / rate / 1000.0, 2));
            }
            v
        })
        .collect();
    let videos = if i.clips {
        json!({ "clips": i.videos })
    } else {
        json!({ "video": i.videos.first() })
    };
    let mut doc = json!({
        "map": {
            "artist": m.artist,
            "title": m.title,
            "version": m.version,
            "creator": m.creator,
            "beatmap_id": o.beatmap_id.or((m.beatmap_id > 0).then_some(m.beatmap_id as u64)),
            "beatmapset_id": o.beatmapset_id.or((m.beatmap_set_id > 0).then_some(m.beatmap_set_id as u64)),
            "md5": m.md5,
            "status": o.status,
            "stars": s.stars.map(|x| round(x, 2)),
            "stars_nomod": o.stars,
            "url": o.beatmap_url,
            "cover_url": o.cover_url,
        },
        "player": {
            "name": r.player,
            "user_id": o.user_id,
            "country": o.country,
            "avatar_url": o.avatar_url,
        },
        "play": {
            "mods": r.mods.acronyms,
            "clock_rate": rate,
            "lazer": r.is_lazer,
            "played_at": o.ended_at.clone().unwrap_or_else(|| r.timestamp.clone()),
            "score": s.score,
            "accuracy": round(s.accuracy * 100.0, 2),
            "rank": s.rank,
            "max_combo": s.max_combo,
            "map_max_combo": s.map_max_combo,
            "pp": s.pp.map(|x| round(x, 1)),
            "pp_official": o.pp.map(|x| round(x, 1)),
            "counts": { "300": s.counts[0], "100": s.counts[1], "50": s.counts[2], "miss": s.counts[3] },
            "map_rank": o.global_rank,
            "score_id": o.score_id,
            "score_url": o.score_url,
        },
        "misses": misses,
        "thumbnail": i.thumbnail,
        "render": i.render,
    });
    if let (Some(obj), Value::Object(v)) = (doc.as_object_mut(), videos) {
        obj.extend(v);
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miss_windows_merge_and_clamp() {
        let r = miss_ranges(&[1000.0, 3000.0, 10_000.0], 1500.0, 0.0, 10_500.0);
        let got: Vec<_> = r.iter().map(|r| (r.start, r.end)).collect();
        assert_eq!(got, vec![(0.0, 4500.0), (8500.0, 10_500.0)]);
        assert!(miss_ranges(&[], 1000.0, 0.0, 1.0).is_empty());
    }

    #[test]
    fn clip_names() {
        let out = Path::new("out/a - b [c] +DT.mp4");
        assert_eq!(
            clip_path(out, 2),
            Path::new("out/a - b [c] +DT - miss 2.mp4")
        );
        assert_eq!(
            side_file(out, true, ".json"),
            Path::new("out/a - b [c] +DT - misses.json")
        );
        let dotted = Path::new("out/x (Sped Up Ver.) [y].mp4");
        assert_eq!(
            side_file(dotted, false, ".jpg"),
            Path::new("out/x (Sped Up Ver.) [y].jpg")
        );
    }
}
