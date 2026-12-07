//! Face cam: sync a recording of the player to the map and place it in the
//! video. The sync matches the cam's audio against the song
//! (`audio::sync`); `--facecam-offset` skips that.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

use crate::audio::sync;
use crate::encode::FaceCam;
use crate::sim::Scene;

/// How the cam lines up with the map.
#[derive(Clone, Copy, Debug)]
pub struct Synced {
    /// Seconds into the cam where the song's audio position 0 plays.
    pub offset_s: f64,
    /// Peak height of the audio match (`None` when given by hand).
    pub confidence: Option<f64>,
}

impl Synced {
    pub fn json(&self, rect: [f32; 4]) -> Value {
        json!({
            "offset_s": (self.offset_s * 1000.0).round() / 1000.0,
            "confidence": self.confidence.map(|c| (c * 10.0).round() / 10.0),
            "source": if self.confidence.is_some() { "audio" } else { "manual" },
            "rect": rect,
        })
    }
}

/// Find where the song plays in the cam. `song` is the map's audio file.
pub fn sync(cam: &Path, offset: Option<f64>, song: Option<&Path>, scene: &Scene) -> Result<Synced> {
    if let Some(offset_s) = offset {
        return Ok(Synced {
            offset_s,
            confidence: None,
        });
    }
    let song = song.ok_or_else(|| {
        anyhow!("face cam sync needs the map's song; pass --facecam-offset <seconds> instead")
    })?;
    let rate = scene.mods.clock_rate;
    // The played part of the song, as the game played it (DT/HT applied).
    let first = scene.map.objects.first().map_or(0.0, |o| o.t);
    let last = scene
        .map
        .objects
        .iter()
        .map(|o| o.end_t)
        .fold(0.0, f64::max);
    let from_ms = (first - 1000.0).max(0.0);
    let seconds = (last - from_ms) / 1000.0 + 1.0;
    let reference = sync::envelope(song, from_ms / 1000.0, Some(seconds), rate)
        .context("reading the song for face cam sync")?;
    let recording = sync::envelope(cam, 0.0, None, 1.0).context("reading the face cam's audio")?;
    let m = sync::find(&recording, &reference)
        .ok_or_else(|| anyhow!("face cam or song too short to sync"))?;
    if m.confidence < sync::MIN_CONFIDENCE {
        return Err(anyhow!(
            "could not find the song in the face cam's audio (match {:.2}, need {:.2}); \
             record the game sound with the cam, or pass --facecam-offset <seconds>",
            m.confidence,
            sync::MIN_CONFIDENCE
        ));
    }
    Ok(Synced {
        // The reference starts at file position from_ms, heard after from_ms / rate.
        offset_s: m.lag_s - from_ms / 1000.0 / rate,
        confidence: Some(m.confidence),
    })
}

/// The overlay for a video whose first gameplay frame shows map time
/// `start_ms`, after `hook_s` seconds of hook. One video second is one cam
/// second (both run in real time).
pub fn overlay(
    path: PathBuf,
    rect: [f32; 4],
    s: Synced,
    start_ms: f64,
    rate: f64,
    hook_s: f64,
) -> FaceCam {
    let cam_at_start = s.offset_s + start_ms / 1000.0 / rate;
    FaceCam {
        path,
        rect: rect.map(|v| v.max(0.0) as u32),
        start_s: cam_at_start.max(0.0),
        // A cam that starts after the video's start appears later.
        delay_s: hook_s + (-cam_at_start).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(offset_s: f64) -> Synced {
        Synced {
            offset_s,
            confidence: None,
        }
    }

    #[test]
    fn overlay_seeks_into_the_cam() {
        // Song starts 10 s into the cam; the video starts at map 4 s on DT.
        let f = overlay(
            "c.mp4".into(),
            [1.0, 2.0, 4.0, 3.0],
            at(10.0),
            6000.0,
            1.5,
            1.0,
        );
        assert!((f.start_s - 14.0).abs() < 1e-9);
        assert_eq!(f.delay_s, 1.0);
        assert_eq!(f.rect, [1, 2, 4, 3]);
    }

    #[test]
    fn a_late_cam_appears_later() {
        // The cam began 2 s after the song: it shows up 2 s into the video.
        let f = overlay("c.mp4".into(), [0.0; 4], at(-2.0), 0.0, 1.0, 0.0);
        assert_eq!((f.start_s, f.delay_s), (0.0, 2.0));
    }
}
