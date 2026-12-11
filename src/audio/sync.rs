//! Face cam sync: find where the map's song plays in the face cam recording
//! by cross-correlating onset envelopes (rises in high-passed loudness, every
//! 10 ms). A cam without the game sound matches the mic's key taps against the
//! replay's presses instead (`tap_envelope`).

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Envelope resolution: one value per 10 ms.
pub const HOP_S: f64 = 0.01;
const DECODE_RATE: u32 = 8000;
const HOP: usize = (DECODE_RATE as f64 * HOP_S) as usize;
/// Coarse search step, in hops (50 ms).
const COARSE: usize = 5;
/// Coarse peaks refined at full resolution.
const CANDIDATES: usize = 12;
/// Below this ratio of the peak to the best lag more than 1 s away, the
/// match is a guess and the caller should ask for `--facecam-offset`.
pub const MIN_CONFIDENCE: f64 = 1.25;

/// Onset envelope of `seconds` of audio track `track` of `path` from `from_s`: decoded mono at
/// 8 kHz, high-passed (beats and hitsounds, not bass or voice), sped up by
/// `rate` (DT/HT) so it matches how the game played it.
pub fn envelope(
    path: &Path,
    track: usize,
    from_s: f64,
    seconds: Option<f64>,
    rate: f64,
) -> Result<Vec<f32>> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error"]);
    if from_s > 0.0 {
        cmd.args(["-ss", &format!("{from_s:.3}")]);
    }
    if let Some(s) = seconds {
        cmd.args(["-t", &format!("{s:.3}")]);
    }
    let mut filters = crate::encode::atempo_chain(rate);
    filters.push("highpass=f=1500".into());
    let out = cmd
        .arg("-i")
        .arg(path)
        .args(["-map", &format!("0:a:{track}")])
        .args(["-vn", "-af", &filters.join(",")])
        .args([
            "-ac",
            "1",
            "-ar",
            &DECODE_RATE.to_string(),
            "-f",
            "f32le",
            "-",
        ])
        .output()
        .context("running ffmpeg to decode audio for face cam sync")?;
    if !out.status.success() {
        bail!(
            "decoding {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let samples: Vec<f32> = out
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    Ok(onsets(&samples))
}

/// The onset envelope key presses at these real times (s) would make; its
/// first hop is the first press.
pub fn tap_envelope(presses: &[f64]) -> Vec<f32> {
    let Some(first) = presses.iter().copied().reduce(f64::min) else {
        return Vec::new();
    };
    let last = presses.iter().copied().fold(first, f64::max);
    let mut v = vec![0.0; ((last - first) / HOP_S).round() as usize + 1];
    for p in presses {
        v[((p - first) / HOP_S).round() as usize] = 1.0;
    }
    normalise(v)
}

/// Whether an envelope is of digital silence (or steady sound): no onsets.
pub fn is_flat(envelope: &[f32]) -> bool {
    envelope.iter().all(|&v| v == envelope[0])
}

/// Per hop: how much the log energy rose since the previous hop (0 if it
/// fell), then normalised to mean 0 and standard deviation 1.
pub fn onsets(samples: &[f32]) -> Vec<f32> {
    let energy: Vec<f32> = samples
        .chunks(HOP)
        .map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32 + 1e-9).ln())
        .collect();
    let rise: Vec<f32> = std::iter::once(0.0)
        .chain(energy.windows(2).map(|w| (w[1] - w[0]).max(0.0)))
        .collect();
    normalise(rise)
}

fn normalise(mut v: Vec<f32>) -> Vec<f32> {
    if v.is_empty() {
        return v;
    }
    let n = v.len() as f32;
    let mean = v.iter().sum::<f32>() / n;
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt();
    let sd = if sd > 1e-6 { sd } else { 1.0 };
    for x in &mut v {
        *x = (*x - mean) / sd;
    }
    v
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    /// Seconds into the cam where the reference's first hop plays.
    pub lag_s: f64,
    /// Peak score over the best score more than 1 s from it.
    pub confidence: f64,
}

/// Sum of `cam[i + lag] * reference[i]` over the overlap.
fn score(cam: &[f32], reference: &[f32], lag: isize) -> f32 {
    let from = (-lag).max(0) as usize;
    let to = reference
        .len()
        .min((cam.len() as isize - lag).max(0) as usize);
    (from..to)
        .map(|i| cam[(i as isize + lag) as usize] * reference[i])
        .sum()
}

/// Keep every `k`-th hop as the max of its group, so a 10 ms onset still
/// lands in the coarse grid.
fn pool(v: &[f32], k: usize) -> Vec<f32> {
    v.chunks(k)
        .map(|c| c.iter().copied().fold(f32::MIN, f32::max))
        .collect()
}

/// Where `reference` (the map's song) sits in `cam`. Lags let at least half
/// the reference overlap the cam, so a recording that starts late still works.
/// `within` limits the search to lags between two times (seconds), for a
/// recording that holds several tries of the same map.
pub fn find(cam: &[f32], reference: &[f32], within: Option<(f64, f64)>) -> Option<Match> {
    if is_flat(cam) || is_flat(reference) {
        return None;
    }
    if cam.len() < 2 * COARSE || reference.len() < 2 * COARSE {
        return None;
    }
    let (c, r) = (
        normalise(pool(cam, COARSE)),
        normalise(pool(reference, COARSE)),
    );
    let mut lo = -(r.len() as isize / 2);
    let mut hi = c.len() as isize - r.len() as isize / 2;
    if let Some((from, to)) = within {
        let step = HOP_S * COARSE as f64;
        lo = lo.max((from / step).floor() as isize);
        hi = hi.min((to / step).ceil() as isize);
    }
    let scores: Vec<(isize, f32)> = (lo..=hi).map(|l| (l, score(&c, &r, l))).collect();
    // The best coarse lags, each at least a second from the others (a steady
    // beat makes every bar-aligned lag score well), refined at full
    // resolution, where only the true alignment lines up every onset.
    let away = (1.0 / HOP_S / COARSE as f64) as isize;
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|&a, &b| scores[b].1.total_cmp(&scores[a].1));
    let mut picked: Vec<isize> = Vec::new();
    for i in order {
        if picked.len() == CANDIDATES {
            break;
        }
        let l = scores[i].0;
        if picked.iter().all(|p| (p - l).abs() > away) {
            picked.push(l);
        }
    }
    // A second to each side: on a steady beat the coarse grid can peak a beat
    // off, hiding the true lag from the candidates.
    let second = (1.0 / HOP_S) as isize;
    let mut refined: Vec<(isize, f32)> = picked
        .iter()
        .filter_map(|&l| {
            let centre = l * COARSE as isize;
            (centre - second..=centre + second)
                .map(|f| (f, score(cam, reference, f)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
        })
        .collect();
    refined.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (lag, peak) = *refined.first()?;
    let rival = refined.iter().find(|(l, _)| (l - lag).abs() > second);
    let confidence = match rival {
        Some(&(_, r)) if r > 0.0 => (peak / r) as f64,
        _ => f64::INFINITY,
    };
    Some(Match {
        lag_s: lag as f64 * HOP_S,
        confidence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pseudo-random click track: `n` hops, a click on about 1 in 6.
    fn clicks(n: usize, seed: u64) -> Vec<f32> {
        let mut x = seed;
        (0..n)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                if (x >> 33).is_multiple_of(6) {
                    1.0
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[test]
    fn finds_a_delayed_song() {
        let song = clicks(6000, 7);
        // The cam starts 12.34 s before the song, and keeps going after.
        let mut cam = vec![0.0; 1234];
        cam.extend(&song);
        cam.extend(clicks(2000, 99));
        let m = find(&normalise(cam), &normalise(song), None).unwrap();
        assert!((m.lag_s - 12.34).abs() < 1e-9, "{m:?}");
        assert!(m.confidence > MIN_CONFIDENCE, "{m:?}");
    }

    #[test]
    fn finds_a_song_that_started_before_the_cam() {
        let song = clicks(6000, 3);
        let cam = song[1500..].to_vec();
        let m = find(&normalise(cam), &normalise(song), None).unwrap();
        assert!((m.lag_s + 15.0).abs() < 1e-9, "{m:?}");
    }

    #[test]
    fn unrelated_audio_has_low_confidence() {
        let m = find(
            &normalise(clicks(8000, 1)),
            &normalise(clicks(6000, 2)),
            None,
        )
        .unwrap();
        assert!(m.confidence < MIN_CONFIDENCE, "{m:?}");
    }

    #[test]
    fn two_tries_of_a_map_need_the_time() {
        // The same song twice in one recording, at 10 s and 90 s.
        let song = clicks(6000, 7);
        let mut cam = vec![0.0; 1000];
        cam.extend(&song);
        cam.extend(vec![0.0; 2000]);
        cam.extend(&song);
        let (cam, song) = (normalise(cam), normalise(song));
        assert!(find(&cam, &song, None).unwrap().confidence < MIN_CONFIDENCE);
        let m = find(&cam, &song, Some((65.0, 125.0))).unwrap();
        assert!((m.lag_s - 90.0).abs() < 1e-9, "{m:?}");
        assert!(m.confidence > MIN_CONFIDENCE, "{m:?}");
        // A time outside the recording finds nothing.
        assert!(find(&cam, &song, Some((900.0, 960.0))).is_none());
    }

    #[test]
    fn key_taps_find_the_play_and_silence_does_not() {
        let cam = clicks(9000, 5);
        // The player pressed at every click from 20 s to 80 s in.
        let presses: Vec<f64> = (2000..8000)
            .filter(|&i| cam[i] > 0.0)
            .map(|i| i as f64 * HOP_S - 13.0)
            .collect();
        let m = find(&normalise(cam), &tap_envelope(&presses), None).unwrap();
        assert!((m.lag_s - (presses[0] + 13.0)).abs() < 0.011, "{m:?}");
        assert!(m.confidence > MIN_CONFIDENCE, "{m:?}");
        assert_eq!(
            find(&onsets(&[0.0; 80_000]), &tap_envelope(&presses), None),
            None
        );
        assert!(tap_envelope(&[]).is_empty());
    }

    #[test]
    fn onsets_mark_rises_only() {
        // Quiet, loud, loud, quiet, loud: rises at hops 1 and 4.
        let mut s = Vec::new();
        for amp in [0.01f32, 1.0, 1.0, 0.01, 1.0] {
            s.extend(std::iter::repeat_n(amp, HOP));
        }
        let o = onsets(&s);
        assert!(o[1] > 0.0 && o[4] > 0.0);
        assert!(o[0] < 0.0 && o[2] < 0.0 && o[3] < 0.0);
    }
}
