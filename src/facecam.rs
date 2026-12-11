//! Face cam: sync a recording of the player to the map and place it in the
//! video. The sync matches the cam's audio against the song, or its mic
//! against the replay's key presses (`audio::sync`); `--facecam-offset` skips that.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

use crate::audio::sync;
use crate::config::preset::FacecamCfg;
use crate::encode::{FaceCam, Mic};
use crate::parser::replay::Replay;
use crate::sim::Scene;
use crate::sim::keys::Keys;

/// The replay's save time is this close (s) to when the play really ended.
const TIME_SLACK_S: f64 = 30.0;
/// The mic's loudness in the mix: audible key taps and voice, under the music.
const MIC_LUFS: f64 = -22.0;

/// How the cam lines up with the map.
#[derive(Clone, Copy, Debug)]
pub struct Synced {
    /// Seconds into the cam where the song's audio position 0 plays.
    pub offset_s: f64,
    /// Peak height of the audio match (`None` when given by hand).
    pub confidence: Option<f64>,
    /// What lined it up: `audio` (the song), `taps` (key presses) or `manual`.
    pub source: &'static str,
    /// The recording has a second audio track (the mic).
    pub has_mic: bool,
    /// Brings the mic to `MIC_LUFS`.
    pub mic_gain: f64,
}

impl Synced {
    pub fn json(&self, rect: [f32; 4]) -> Value {
        json!({
            "offset_s": (self.offset_s * 1000.0).round() / 1000.0,
            "confidence": self.confidence.map(|c| (c * 10.0).round() / 10.0),
            "source": self.source,
            "mic": self.has_mic,
            "rect": rect,
        })
    }
}

/// How many audio tracks a recording has.
fn audio_tracks(path: &Path) -> Result<usize> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a"])
        .args(["-show_entries", "stream=index", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .context("running ffprobe on the face cam")?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text.lines().filter(|l| !l.trim().is_empty()).count())
}

/// The gain that brings audio track `track` to `MIC_LUFS`; 1 if unmeasurable.
fn levelled(path: &Path, track: usize) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-map", &format!("0:a:{track}")])
        .args(["-af", "ebur128", "-f", "null", "-"])
        .output();
    out.ok()
        .and_then(|o| gain_for(&String::from_utf8_lossy(&o.stderr)))
        .unwrap_or(1.0)
}

/// The gain from ebur128's summary (`I: -41.5 LUFS`, its last such line).
fn gain_for(log: &str) -> Option<f64> {
    let line = log.lines().rfind(|l| l.trim_start().starts_with("I:"))?;
    let lufs: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    // -70 is silence.
    (lufs > -65.0).then(|| 10f64.powf((MIC_LUFS - lufs).clamp(-20.0, 30.0) / 20.0))
}

/// When a recording started, from OBS's file name (`2026-12-10 17-08-08.mp4`,
/// local time), in Unix seconds.
fn recording_start(cam: &Path) -> Option<f64> {
    let stem = cam.file_stem()?.to_str()?;
    chrono::NaiveDateTime::parse_from_str(stem.get(..19)?, "%Y-%m-%d %H-%M-%S")
        .ok()?
        .and_local_timezone(chrono::Local)
        .earliest()
        .map(|t| t.timestamp() as f64)
}

/// Seconds into the recording where the song's audio position 0 should be:
/// the replay was saved (`played_at`) when map time `end_ms` was reached.
fn expected_offset(rec_start: f64, played_at: &str, end_ms: f64, rate: f64) -> Option<f64> {
    let ended = chrono::DateTime::parse_from_rfc3339(played_at).ok()?;
    Some(ended.timestamp_millis() as f64 / 1000.0 - rec_start - end_ms / 1000.0 / rate)
}

/// Line the cam up with the play: by the song in its game sound or the key
/// taps its mic heard, whichever matches more clearly. With an OBS file name, the replay's time picks
/// between tries of the same map.
pub fn sync(
    cam: &Path,
    offset: Option<f64>,
    song: Option<&Path>,
    scene: &Scene,
    rep: &Replay,
) -> Result<Synced> {
    let tracks = audio_tracks(cam)?;
    let has_mic = tracks > 1;
    let mic_gain = if has_mic { levelled(cam, 1) } else { 1.0 };
    if let Some(offset_s) = offset {
        return Ok(Synced {
            offset_s,
            confidence: None,
            source: "manual",
            has_mic,
            mic_gain,
        });
    }
    if tracks == 0 {
        return Err(anyhow!(
            "the face cam has no sound to sync by; pass --facecam-offset <seconds>"
        ));
    }
    let rate = scene.mods.clock_rate;
    let first = scene.map.objects.first().map_or(0.0, |o| o.t);
    let last = scene
        .map
        .objects
        .iter()
        .map(|o| o.end_t)
        .fold(0.0, f64::max);
    // A failed play ends at its last frame, before the map does.
    let end = rep.frames.last().map_or(last, |f| f.t.min(last));
    let near =
        recording_start(cam).and_then(|start| expected_offset(start, &rep.timestamp, end, rate));

    // (recording, reference, real time (s) of the reference's start, source)
    let mut ways = Vec::new();
    let game = sync::envelope(cam, 0, 0.0, None, 1.0).context("reading the face cam's audio")?;
    if let Some(song) = song.filter(|_| !sync::is_flat(&game)) {
        // The played part of the song, as the game played it (DT/HT applied).
        let from_ms = (first - 1000.0).max(0.0);
        let seconds = (last - from_ms) / 1000.0 + 1.0;
        let reference = sync::envelope(song, 0, from_ms / 1000.0, Some(seconds), rate)
            .context("reading the song for face cam sync")?;
        ways.push((game.clone(), reference, from_ms / 1000.0 / rate, "audio"));
    }
    let presses: Vec<f64> = Keys::from_frames(&rep.frames)
        .lanes
        .iter()
        .flat_map(|l| l.downs.iter().map(|d| d / 1000.0 / rate))
        .collect();
    if let Some(first_press) = presses.iter().copied().reduce(f64::min) {
        let mic = if has_mic {
            sync::envelope(cam, tracks - 1, 0.0, None, 1.0).context("reading the face cam's mic")?
        } else {
            game
        };
        ways.push((mic, sync::tap_envelope(&presses), first_press, "taps"));
    }

    let mut best = 0.0f64;
    // Near the time the play was set first, then anywhere.
    for timed in [true, false] {
        if timed && near.is_none() {
            continue;
        }
        // The clearest way wins: a stray sound on the game track can match the
        // song by chance while the mic's taps match the play for real.
        let found = ways
            .iter()
            .filter_map(|(recording, reference, lead, source)| {
                let within = near
                    .filter(|_| timed)
                    .map(|o| (o + lead - TIME_SLACK_S, o + lead + TIME_SLACK_S));
                let m = sync::find(recording, reference, within)?;
                Some((m, *lead, *source))
            })
            .max_by(|a, b| a.0.confidence.total_cmp(&b.0.confidence));
        let Some((m, lead, source)) = found else {
            continue;
        };
        best = best.max(m.confidence);
        if m.confidence >= sync::MIN_CONFIDENCE {
            if near.is_some() && !timed {
                eprintln!(
                    "warning: this play is not in the recording at the time it was set; \
                     matched elsewhere in it"
                );
            }
            return Ok(Synced {
                offset_s: m.lag_s - lead,
                confidence: Some(m.confidence),
                source,
                has_mic,
                mic_gain,
            });
        }
    }
    Err(anyhow!(
        "could not find this play's song or key taps in the face cam's audio (match {best:.2}, \
         need {:.2}); pass --facecam-offset <seconds>",
        sync::MIN_CONFIDENCE
    ))
}

/// Where the cam shows in a video, in seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown {
    /// The hook before the video proper.
    pub hook_s: f64,
    /// The intro card after it, which hides the cam and mutes the mic.
    pub intro_s: f64,
    /// When the result screen hides the cam (after the hook).
    pub result_s: Option<f64>,
}

/// The overlay for a video that starts (after its hook) at map time
/// `start_ms`. One video second is one cam second (both run in real time).
pub fn overlay(
    path: PathBuf,
    rect: [f32; 4],
    s: Synced,
    start_ms: f64,
    rate: f64,
    shown: Shown,
    cfg: &FacecamCfg,
) -> FaceCam {
    let cam_at_start = s.offset_s + start_ms / 1000.0 / rate + shown.intro_s;
    // A cam that starts after the video's start appears later.
    let wait_s = shown.intro_s + (-cam_at_start).max(0.0);
    FaceCam {
        path,
        rect: rect.map(|v| v.max(0.0) as u32),
        start_s: cam_at_start.max(0.0),
        delay_s: shown.hook_s + wait_s,
        end_s: shown.result_s.map(|r| shown.hook_s + r),
        crop: cfg.crop,
        corner: (rect[3] * cfg.corners.unwrap_or(0.2).clamp(0.0, 0.5)) as u32,
        gamma: cfg.gamma.unwrap_or(1.0),
        late_s: cfg.delay_ms.unwrap_or(0.0) / 1000.0,
        mic: (s.has_mic && cfg.mic.unwrap_or(true)).then(|| Mic {
            volume: cfg.mic_volume.unwrap_or(1.0) as f64 * s.mic_gain,
            delay_s: wait_s,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(offset_s: f64) -> Synced {
        Synced {
            offset_s,
            confidence: None,
            source: "manual",
            has_mic: true,
            mic_gain: 1.0,
        }
    }

    #[test]
    fn a_quiet_mic_is_brought_up() {
        let log = "  I: -20.0 LUFS\n  Summary:\n    I:         -42.0 LUFS\n    LRA: 6.0 LU";
        assert!((gain_for(log).unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(gain_for("    I:         -70.0 LUFS"), None);
        assert_eq!(gain_for("nothing"), None);
    }

    #[test]
    fn the_replay_time_places_the_song() {
        // Recording from 17:08:08 UTC; a DT play of a 90 s map (60 s real)
        // saved at 17:10:08 began its song 60 s in.
        let start = chrono::DateTime::parse_from_rfc3339("2026-12-10T17:08:08Z")
            .unwrap()
            .timestamp() as f64;
        let o = expected_offset(start, "2026-12-10T17:10:08+00:00", 90_000.0, 1.5);
        assert_eq!(o, Some(60.0));
        assert!(recording_start(Path::new("a/2026-12-10 17-08-08.mp4")).is_some());
        assert!(recording_start(Path::new("a/cam.mp4")).is_none());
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
            Shown {
                hook_s: 1.0,
                ..Default::default()
            },
            &FacecamCfg::default(),
        );
        assert!((f.start_s - 14.0).abs() < 1e-9);
        assert_eq!(f.delay_s, 1.0);
        assert_eq!(f.rect, [1, 2, 4, 3]);
    }

    #[test]
    fn a_late_cam_appears_later() {
        // The cam began 2 s after the song: it shows up 2 s into the video.
        let f = overlay(
            "c.mp4".into(),
            [0.0; 4],
            at(-2.0),
            0.0,
            1.0,
            Shown {
                hook_s: 1.0,
                ..Default::default()
            },
            &FacecamCfg::default(),
        );
        assert_eq!((f.start_s, f.delay_s), (0.0, 3.0));
        // The whole mix waits for the hook, so the mic only waits for the cam.
        assert_eq!(f.mic.map(|m| m.delay_s), Some(2.0));
        let off = FacecamCfg {
            mic: Some(false),
            ..Default::default()
        };
        let f = overlay(
            "c.mp4".into(),
            [0.0; 4],
            at(0.0),
            0.0,
            1.0,
            Shown::default(),
            &off,
        );
        assert!(f.mic.is_none());
    }

    #[test]
    fn the_intro_and_result_screen_hide_the_cam() {
        let shown = Shown {
            hook_s: 1.0,
            intro_s: 5.0,
            result_s: Some(60.0),
        };
        let cfg = FacecamCfg::default();
        let f = overlay(
            "c.mp4".into(),
            [0.0; 4],
            at(10.0),
            -7000.0,
            1.0,
            shown,
            &cfg,
        );
        assert_eq!((f.start_s, f.delay_s, f.end_s), (8.0, 6.0, Some(61.0)));
        assert_eq!(f.mic.map(|m| m.delay_s), Some(5.0));
    }
}
