//! Hitsounds: turn judgement events into one mixed PCM track (f32 WAV) that ffmpeg
//! mixes with the music. Samples come from the beatmap folder (custom indexes), then
//! the skin; each file is decoded once with ffmpeg.

pub mod sfx;
pub mod sync;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::parser::{Beatmap, ObjectKind, Sample};
use crate::sim::judge::{EventKind, Hit, Judgements};
use crate::skin::Skin;

pub const SAMPLE_RATE: u32 = 44_100;
const CHANNELS: usize = 2;

/// A temporary WAV that is deleted when dropped.
pub struct TempWav(pub PathBuf);

impl Drop for TempWav {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub struct Sources<'a> {
    pub skin: Option<&'a Skin>,
    pub set_dir: Option<&'a Path>,
    /// Use the beatmap's custom samples; off plays the skin's only.
    pub map_samples: bool,
}

impl Sources<'_> {
    fn find_in_set(&self, file: &str) -> Option<PathBuf> {
        let dir = self.set_dir?;
        let want = file.to_lowercase();
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().to_lowercase() == want)
            .map(|e| e.path())
    }

    /// `{bank}-{name}`: beatmap folder for custom indexes (map samples on),
    /// then the skin.
    fn resolve(&self, s: &Sample) -> Option<PathBuf> {
        if s.file {
            if self.map_samples {
                return self.find_in_set(&s.name);
            }
            // A custom file replaces the normal hit; the skin's stands in.
            return self.skin?.sample(&format!("{}-hitnormal", s.bank.as_str()));
        }
        let stem = format!("{}-{}", s.bank.as_str(), s.name);
        if self.map_samples && s.index >= 1 {
            let suffix = if s.index > 1 {
                s.index.to_string()
            } else {
                String::new()
            };
            for ext in ["wav", "ogg", "mp3"] {
                if let Some(p) = self.find_in_set(&format!("{stem}{suffix}.{ext}")) {
                    return Some(p);
                }
            }
        }
        self.skin?.sample(&stem)
    }
}

/// Decode any audio file to interleaved stereo f32 at 44.1 kHz.
fn decode(path: &Path) -> Result<Vec<f32>> {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ac", "2", "-ar", "44100", "-"])
        .output()
        .context("running ffmpeg to decode a hitsound")?;
    if !out.status.success() {
        bail!(
            "decoding {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

/// One sound to place on the timeline.
struct Hitsound {
    t: f64,
    sample: Sample,
}

/// Collect every sound the replay triggers (map time).
fn hitsounds(map: &Beatmap, j: &Judgements) -> Vec<Hitsound> {
    let mut out = Vec::new();
    let mut combo_before = 0u32;
    for (e, s) in j.events.iter().zip(&j.states) {
        let o = &map.objects[e.obj];
        let push_all = |out: &mut Vec<Hitsound>, t: f64, samples: &[Sample]| {
            out.extend(samples.iter().map(|s| Hitsound {
                t,
                sample: s.clone(),
            }));
        };
        match (&o.kind, e.kind) {
            (ObjectKind::Circle | ObjectKind::Spinner, EventKind::Object(h)) if h != Hit::Miss => {
                push_all(&mut out, e.t, &o.samples)
            }
            (ObjectKind::Slider { node_samples, .. }, EventKind::Object(h)) if h != Hit::Miss => {
                push_all(&mut out, e.t, node_samples.first().map_or(&[], |v| v))
            }
            (
                ObjectKind::Slider { node_samples, .. },
                EventKind::Tick {
                    hit: true,
                    repeat: true,
                },
            ) => {
                // Repeat k (0-based) plays the samples of node k + 1.
                let k = repeat_index(o, e.t);
                push_all(&mut out, e.t, node_samples.get(k + 1).map_or(&[], |v| v));
            }
            (
                ObjectKind::Slider { .. },
                EventKind::Tick {
                    hit: true,
                    repeat: false,
                },
            ) => {
                let base = o
                    .samples
                    .iter()
                    .find(|s| s.name == "hitnormal")
                    .or(o.samples.first());
                if let Some(b) = base {
                    let point = map.sample_point_at(e.t);
                    out.push(Hitsound {
                        t: e.t,
                        sample: Sample {
                            name: "slidertick".into(),
                            file: false,
                            volume: point.volume,
                            ..b.clone()
                        },
                    });
                }
            }
            (ObjectKind::Slider { node_samples, .. }, EventKind::Tail { hit: true }) => {
                push_all(&mut out, o.end_t, node_samples.last().map_or(&[], |v| v))
            }
            _ => {}
        }
        if combo_before >= 20 && s.combo == 0 {
            out.push(Hitsound {
                t: e.t,
                sample: Sample {
                    bank: crate::parser::beatmap::Bank::Normal,
                    name: "combobreak".into(),
                    file: false,
                    index: 0,
                    volume: 100,
                },
            });
        }
        combo_before = s.combo;
    }
    out
}

fn repeat_index(o: &crate::parser::HitObject, t: f64) -> usize {
    let ObjectKind::Slider { spans, .. } = &o.kind else {
        return 0;
    };
    let span_dur = (o.end_t - o.t) / *spans as f64;
    (((t - o.t) / span_dur).round() as usize).saturating_sub(1)
}

pub struct MixParams {
    /// Map time of the first video frame.
    pub start_ms: f64,
    pub clock_rate: f64,
    pub duration_s: f64,
    pub volume: f32,
    /// Extra sounds (transition whooshes): video seconds, interleaved PCM, gain.
    pub sfx: Vec<(f64, Vec<f32>, f32)>,
}

/// Mix all hitsounds into a WAV at `out`. Returns how many sounds were placed and
/// how many sample names had no file.
pub fn render_track(
    map: &Beatmap,
    j: &Judgements,
    src: &Sources<'_>,
    p: &MixParams,
    out: &Path,
) -> Result<(TempWav, usize, Vec<String>)> {
    let frames = (p.duration_s * SAMPLE_RATE as f64).ceil() as usize;
    let mut buf = vec![0f32; frames * CHANNELS];
    let mut cache: HashMap<PathBuf, Vec<f32>> = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    let mut placed = 0;
    for h in hitsounds(map, j) {
        // The combo break sound is skin-only.
        let path = if h.sample.name == "combobreak" {
            src.skin.and_then(|s| s.sample("combobreak"))
        } else {
            src.resolve(&h.sample)
        };
        let Some(path) = path else {
            let name = format!("{}-{}", h.sample.bank.as_str(), h.sample.name);
            if !missing.contains(&name) {
                missing.push(name);
            }
            continue;
        };
        if !cache.contains_key(&path) {
            let pcm = decode(&path).unwrap_or_default();
            cache.insert(path.clone(), pcm);
        }
        let pcm = &cache[&path];
        let secs = (h.t - p.start_ms) / p.clock_rate / 1000.0;
        if secs < 0.0 || pcm.is_empty() {
            continue;
        }
        let at = (secs * SAMPLE_RATE as f64) as usize * CHANNELS;
        if at >= buf.len() {
            continue;
        }
        let gain = h.sample.volume as f32 / 100.0 * p.volume;
        for (d, s) in buf[at..].iter_mut().zip(pcm) {
            *d += s * gain;
        }
        placed += 1;
    }
    for (secs, pcm, gain) in &p.sfx {
        let at = (secs.max(0.0) * SAMPLE_RATE as f64) as usize * CHANNELS;
        if let Some(dst) = buf.get_mut(at..) {
            for (d, s) in dst.iter_mut().zip(pcm) {
                *d += s * gain;
            }
        }
    }
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let wav = TempWav(out.to_path_buf());
    write_wav(out, &buf)?;
    Ok((wav, placed, missing))
}

/// 32-bit float stereo WAV.
fn write_wav(path: &Path, pcm: &[f32]) -> Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let data_len = (pcm.len() * 4) as u32;
    let byte_rate = SAMPLE_RATE * CHANNELS as u32 * 4;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&3u16.to_le_bytes())?; // IEEE float
    f.write_all(&(CHANNELS as u16).to_le_bytes())?;
    f.write_all(&SAMPLE_RATE.to_le_bytes())?;
    f.write_all(&byte_rate.to_le_bytes())?;
    f.write_all(&((CHANNELS * 4) as u16).to_le_bytes())?;
    f.write_all(&32u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for s in pcm {
        f.write_all(&s.to_le_bytes())?;
    }
    f.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_float_stereo() {
        let p = std::env::temp_dir().join(format!("osr-render-wav-{}.wav", std::process::id()));
        write_wav(&p, &[0.0, 0.5, -0.5, 1.0]).unwrap();
        let b = std::fs::read(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([b[20], b[21]]), 3);
        assert_eq!(u16::from_le_bytes([b[22], b[23]]), 2);
        assert_eq!(u32::from_le_bytes([b[40], b[41], b[42], b[43]]), 16);
        assert_eq!(b.len(), 44 + 16);
    }

    #[test]
    fn skin_source_ignores_the_maps_samples() {
        let dir = std::env::temp_dir().join(format!("osr-hs-src-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("soft-hitclap.wav"), b"").unwrap();
        std::fs::write(dir.join("boom.wav"), b"").unwrap();
        let custom = Sample {
            bank: crate::parser::beatmap::Bank::Soft,
            name: "hitclap".into(),
            file: false,
            index: 1,
            volume: 100,
        };
        let file = Sample {
            name: "boom.wav".into(),
            file: true,
            index: 0,
            ..custom.clone()
        };
        let src = |map_samples| Sources {
            skin: None,
            set_dir: Some(&dir),
            map_samples,
        };
        assert_eq!(
            src(true).resolve(&custom),
            Some(dir.join("soft-hitclap.wav"))
        );
        assert_eq!(src(true).resolve(&file), Some(dir.join("boom.wav")));
        // No skin loaded: nothing at all, never the map's files.
        assert_eq!(src(false).resolve(&custom), None);
        assert_eq!(src(false).resolve(&file), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
