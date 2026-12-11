//! ffmpeg child fed raw RGBA over stdin from a writer thread, with optional music track.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;

use anyhow::{Context, Result};

/// Frames buffered between the renderer and ffmpeg.
const QUEUE: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    VideoToolbox,
    X264,
}

impl Codec {
    /// Prefer the hardware encoder when ffmpeg has it.
    pub fn detect() -> Result<Self> {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-encoders"])
            .output()
            .context("ffmpeg not found on PATH")?;
        Ok(
            if String::from_utf8_lossy(&out.stdout).contains("h264_videotoolbox") {
                Self::VideoToolbox
            } else {
                Self::X264
            },
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::VideoToolbox => "h264_videotoolbox",
            Self::X264 => "libx264",
        }
    }
}

pub struct IntroAudio {
    /// Length of the intro in real video seconds.
    pub duration_s: f64,
    /// Position in the audio file (ms) to play muffled during the intro.
    pub preview_ms: f64,
}

pub struct Audio {
    pub path: PathBuf,
    /// Map time (ms) where gameplay audio starts (at video t=0, or at t=intro.duration_s).
    pub start_ms: f64,
    /// Clock rate from mods (1.5 for DT).
    pub rate: f64,
    pub volume: f64,
    /// Optional muffled song-preview snippet played during the intro card.
    pub intro: Option<IntroAudio>,
}

/// A face cam video laid over the frames.
pub struct FaceCam {
    pub path: PathBuf,
    /// Box in output px `[x, y, w, h]`; the cam is centre-cropped to its shape.
    pub rect: [u32; 4],
    /// Part of the cam to show, `[x, y, w, h]` as fractions of its picture.
    pub crop: Option<[f32; 4]>,
    /// Brightens (> 1) the cam's picture.
    pub gamma: f32,
    /// Corner radius in output px.
    pub corner: u32,
    /// Seconds into the cam video shown when it first appears.
    pub start_s: f64,
    /// Output seconds at which it appears (after the hook).
    pub delay_s: f64,
    /// Output seconds from which it is hidden again (the result screen).
    pub end_s: Option<f64>,
    /// Seconds the picture lags the recording's sound: it is shown earlier.
    pub late_s: f64,
    pub mic: Option<Mic>,
}

/// The player's voice: the face cam recording's second audio track.
pub struct Mic {
    pub volume: f64,
    /// Seconds after the start of the gameplay audio at which it starts.
    pub delay_s: f64,
}

pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: Codec,
    pub bitrate: String,
    pub audio: Option<Audio>,
    /// Pre-mixed hitsound track starting at the first video frame (exactly video length).
    pub hitsounds: Option<PathBuf>,
    /// Where ffmpeg's log goes while encoding (deleted on success).
    pub log_dir: PathBuf,
    /// Silence (seconds) before all audio: video frames shown before the
    /// audio's start, like the result hook.
    pub lead_s: f64,
    pub facecam: Option<FaceCam>,
    /// Video length (s) when the `[edit]` transitions are on: the music fades
    /// in briefly at the start and out over `edit::OUT_S` at the end.
    pub transitions: Option<f64>,
    /// Normalize the final mix to `LOUDNESS_LUFS` with a `TRUE_PEAK_DB` ceiling.
    pub normalize: bool,
    /// Frames arrive as NV12 (converted on the GPU) instead of RGBA.
    pub nv12: bool,
}

/// Integrated loudness target of `normalize` (what YouTube and TikTok play at).
pub const LOUDNESS_LUFS: f64 = -14.0;
/// True peak ceiling of `normalize` (dBTP).
pub const TRUE_PEAK_DB: f64 = -1.0;

pub struct Encoder {
    tx: Option<SyncSender<Vec<u8>>>,
    writer: Option<JoinHandle<std::io::Result<()>>>,
    child: Child,
    log: PathBuf,
}

/// `atempo` accepts 0.5..=2.0 per instance; chain for anything outside that.
pub(crate) fn atempo_chain(mut rate: f64) -> Vec<String> {
    let mut parts = Vec::new();
    while rate > 2.0 {
        parts.push("atempo=2.0".to_string());
        rate /= 2.0;
    }
    while rate < 0.5 {
        parts.push("atempo=0.5".to_string());
        rate /= 0.5;
    }
    if (rate - 1.0).abs() > 1e-6 {
        parts.push(format!("atempo={rate:.6}"));
    }
    parts
}

pub fn ffmpeg_args(out: &Path, s: &Settings) -> Vec<String> {
    let mut a: Vec<String> = [
        "-hide_banner",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        if s.nv12 { "nv12" } else { "rgba" },
        "-s",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push(format!("{}x{}", s.width, s.height));
    if s.nv12 {
        // Say what the GPU wrote, so ffmpeg passes the frames straight to the
        // encoder instead of converting an untagged input to the BT.709 output.
        a.extend(
            [
                "-color_range",
                "tv",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
            ]
            .map(String::from),
        );
    }
    a.extend([
        "-framerate".into(),
        s.fps.to_string(),
        "-i".into(),
        "-".into(),
    ]);
    let mut inputs = 1;
    let mut music_chain = None;
    if let Some(au) = &s.audio {
        if au.start_ms > 0.0 {
            a.extend(["-ss".into(), format!("{:.3}", au.start_ms / 1000.0)]);
        }
        a.extend(["-i".into(), au.path.display().to_string()]);
        let main_idx = inputs;
        inputs += 1;

        let mut filters = atempo_chain(au.rate);
        let intro_delay_ms = au
            .intro
            .as_ref()
            .filter(|i| i.duration_s > 0.0)
            .map_or(0.0, |i| i.duration_s * 1000.0);
        if intro_delay_ms > 0.0 {
            filters.push("afade=t=in:st=0:d=0.35".to_string());
        }
        let neg_delay_ms = if au.start_ms < 0.0 {
            -au.start_ms / au.rate
        } else {
            0.0
        };
        let total_delay_ms = (intro_delay_ms + neg_delay_ms).round() as i64;
        if total_delay_ms > 0 {
            filters.push(format!("adelay={total_delay_ms}:all=1"));
        }
        if (au.volume - 1.0).abs() > 1e-6 {
            filters.push(format!("volume={:.3}", au.volume));
        }
        // Pad with silence so the video, not the song, decides the length.
        filters.push("apad".to_string());

        if let Some(intro) = au.intro.as_ref().filter(|i| i.duration_s > 0.0) {
            if intro.preview_ms > 0.0 {
                a.extend(["-ss".into(), format!("{:.3}", intro.preview_ms / 1000.0)]);
            }
            a.extend(["-i".into(), au.path.display().to_string()]);
            let intro_idx = inputs;
            inputs += 1;

            let mut ifilters = atempo_chain(au.rate);
            let dur = intro.duration_s;
            let fade_in = (dur * 0.15).min(0.6);
            let fade_out = (dur * 0.22).min(0.9);
            let out_st = (dur - fade_out).max(0.0);
            ifilters.push(format!("atrim=duration={dur:.3}"));
            ifilters.push("asetpts=PTS-STARTPTS".to_string());
            ifilters.push("lowpass=f=600,lowpass=f=600".to_string());
            ifilters.push(format!(
                "afade=t=in:st=0:d={fade_in:.3},afade=t=out:st={out_st:.3}:d={fade_out:.3}"
            ));
            let intro_vol = au.volume * 0.9;
            if (intro_vol - 1.0).abs() > 1e-6 {
                ifilters.push(format!("volume={intro_vol:.3}"));
            }
            music_chain = Some(format!(
                "[{main_idx}:a]{}[m_main];[{intro_idx}:a]{}[m_intro];[m_intro][m_main]amix=inputs=2:normalize=0:duration=longest",
                filters.join(","),
                ifilters.join(","),
            ));
        } else {
            music_chain = Some(format!("[{main_idx}:a]{}", filters.join(",")));
        }
    }
    let hits_input = s.hitsounds.as_ref().map(|h| {
        a.extend(["-i".into(), h.display().to_string()]);
        inputs
    });
    let lead_ms = (s.lead_s * 1000.0).round() as i64;
    let lead = if lead_ms > 0 {
        format!(",adelay={lead_ms}:all=1")
    } else {
        String::new()
    };
    let fade = s.transitions.map_or(String::new(), |total| {
        let out = crate::edit::OUT_S;
        format!(
            ",afade=t=in:st=0:d=0.12,afade=t=out:st={:.3}:d={out:.3}",
            (total - out).max(0.0)
        )
    });
    let music_chain = music_chain.map(|m| format!("{m}{fade}"));
    // Single-pass (streaming) loudnorm on the final mix, before the hook's
    // leading silence; it works at 192 kHz, so resample back.
    let norm = if s.normalize {
        format!(",loudnorm=I={LOUDNESS_LUFS}:TP={TRUE_PEAK_DB}:LRA=11,aresample=48000")
    } else {
        String::new()
    };
    // The cam is the last input; its mic is the recording's second audio track.
    let cam_idx = inputs + usize::from(hits_input.is_some());
    let mic_chain = s.facecam.as_ref().and_then(|f| f.mic.as_ref()).map(|mic| {
        let delay_ms = (mic.delay_s * 1000.0).round() as i64;
        let delay = if delay_ms > 0 {
            format!("adelay={delay_ms}:all=1,")
        } else {
            String::new()
        };
        // Always stereo: ffmpeg's aac encoder can lock up on mono at 192k.
        format!(
            "[{cam_idx}:a:1]aformat=channel_layouts=stereo,{delay}volume={:.3},\
             alimiter=limit=0.7:level=0,apad{fade}",
            mic.volume
        )
    });
    let has_audio = music_chain.is_some() || hits_input.is_some() || mic_chain.is_some();
    let tail = format!("alimiter=limit=0.98:level=0{norm}{lead}[a]");
    let graph = match (music_chain, hits_input, mic_chain) {
        (Some(m), None, None) => Some(format!("{m}{norm}{lead}[a]")),
        (None, Some(h), None) => Some(format!("[{h}:a]{tail}")),
        (None, None, Some(mic)) => Some(format!("{mic},{tail}")),
        (None, None, None) => None,
        (music, hits, mic) => {
            let (mut chains, mut labels, mut n) = (String::new(), String::new(), 0);
            for (chain, name) in [(music, "m"), (mic, "mic")] {
                if let Some(c) = chain {
                    chains += &format!("{c}[{name}];");
                    labels += &format!("[{name}]");
                    n += 1;
                }
            }
            if let Some(h) = hits {
                labels += &format!("[{h}:a]");
                n += 1;
            }
            Some(format!(
                "{chains}{labels}amix=inputs={n}:normalize=0:duration=shortest,{tail}"
            ))
        }
    };
    let cam_chain = s.facecam.as_ref().map(|f| {
        if f.start_s > 0.0 {
            a.extend(["-ss".into(), format!("{:.3}", f.start_s)]);
        }
        a.extend(["-i".into(), f.path.display().to_string()]);
        let [x, y, w, h] = f.rect;
        let part = f.crop.map_or(String::new(), |[x, y, w, h]| {
            format!("crop=iw*{w}:ih*{h}:iw*{x}:ih*{y},")
        });
        let gamma = if f.gamma == 1.0 {
            String::new()
        } else {
            format!("eq=gamma={},", f.gamma)
        };
        let until = f
            .end_s
            .map_or(String::new(), |e| format!(":enable='lt(t,{e:.3})'"));
        // Rounded corners: a one-frame mask, held for the whole cam.
        let (mask, rounded) = if f.corner > 0 {
            let r = f.corner.min(w / 2).min(h / 2);
            (
                format!(
                    "color=black:s={w}x{h}:r=1:d=1,format=gray,geq=lum='255*clip({r}+0.5-\
                     hypot(max(abs(X+0.5-{w}/2)-({w}/2-{r}),0),\
                     max(abs(Y+0.5-{h}/2)-({h}/2-{r}),0)),0,1)'[mask];"
                ),
                "[sq];[sq][mask]alphamerge,",
            )
        } else {
            (String::new(), ",")
        };
        // Centre-crop to the box's shape, then scale; it appears at delay_s
        // and the last frame is dropped (not frozen) if the cam ends early.
        format!(
            "{mask}[{cam_idx}:v]{part}crop='min(iw,ih*{w}/{h})':'min(ih,iw*{h}/{w})',scale={w}:{h},{gamma}setsar=1,\
             setpts=PTS-STARTPTS{rounded}setpts=PTS+{:.3}/TB[cam];[0:v][cam]overlay={x}:{y}:eof_action=pass{until}[v]",
            f.delay_s - f.late_s
        )
    });
    let graph = [graph, cam_chain.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(";");
    if !graph.is_empty() {
        a.extend(["-filter_complex".into(), graph]);
    }
    let video_out = if cam_chain.is_some() { "[v]" } else { "0:v" };
    a.extend(["-map".into(), video_out.into()]);
    if has_audio {
        a.extend(["-map", "[a]", "-c:a", "aac", "-b:a", "192k", "-shortest"].map(String::from));
    }
    a.extend(["-c:v".into(), s.codec.name().into()]);
    match s.codec {
        Codec::VideoToolbox => a.extend([
            "-b:v".into(),
            s.bitrate.clone(),
            "-profile:v".into(),
            "high".into(),
        ]),
        Codec::X264 => a.extend(["-preset", "veryfast", "-crf", "18"].map(String::from)),
    }
    a.extend(
        [
            "-pix_fmt",
            // Same 4:2:0 either way; NV12 in, NV12 out skips a conversion.
            if s.nv12 { "nv12" } else { "yuv420p" },
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-movflags",
            "+faststart",
        ]
        .map(String::from),
    );
    a.push(out.display().to_string());
    a
}

/// Write the frame of `video` at `seconds` as a JPEG (covers, previews).
pub fn frame_at(video: &Path, seconds: f64, out: &Path) -> Result<()> {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-ss", &format!("{seconds:.3}"), "-i"])
        .arg(video)
        .args(["-frames:v", "1", "-q:v", "2"])
        .arg(out)
        .stdin(Stdio::null())
        .status()
        .context("starting ffmpeg")?;
    if !status.success() {
        anyhow::bail!("ffmpeg could not grab a frame from {}", video.display());
    }
    Ok(())
}

impl Encoder {
    pub fn spawn(out: &Path, s: &Settings) -> Result<Self> {
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::create_dir_all(&s.log_dir)?;
        let name = out
            .file_name()
            .map_or_else(|| "render".to_string(), |n| n.to_string_lossy().to_string());
        let log = s.log_dir.join(format!("{name}.ffmpeg.log"));
        let log_file = std::fs::File::create(&log)?;
        let mut child = Command::new("ffmpeg")
            .args(ffmpeg_args(out, s))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log_file))
            .spawn()
            .context("starting ffmpeg")?;
        let mut stdin = child.stdin.take().context("ffmpeg stdin")?;
        let (tx, rx) = sync_channel::<Vec<u8>>(QUEUE);
        let writer = std::thread::spawn(move || {
            for frame in rx {
                stdin.write_all(&frame)?;
            }
            stdin.flush()
        });
        Ok(Self {
            tx: Some(tx),
            writer: Some(writer),
            child,
            log,
        })
    }

    pub fn push(&mut self, frame: Vec<u8>) -> Result<()> {
        let tx = self.tx.as_ref().context("encoder already finished")?;
        if tx.send(frame).is_err() {
            return Err(self.failure("ffmpeg stopped accepting frames"));
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        drop(self.tx.take());
        let wrote = self.writer.take().map(|w| w.join());
        let status = self.child.wait()?;
        if !status.success() {
            return Err(self.failure(&format!("ffmpeg exited with {status}")));
        }
        if let Some(Ok(Err(e))) = wrote {
            return Err(self.failure(&format!("writing frames: {e}")));
        }
        let _ = std::fs::remove_file(&self.log);
        Ok(())
    }

    fn failure(&self, msg: &str) -> anyhow::Error {
        let tail = std::fs::read_to_string(&self.log).unwrap_or_default();
        let tail: Vec<&str> = tail.lines().rev().take(8).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        anyhow::anyhow!("{msg} (log: {}):\n{}", self.log.display(), tail.join("\n"))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        if self.tx.is_some() {
            drop(self.tx.take());
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atempo_ranges() {
        assert!(atempo_chain(1.0).is_empty());
        assert_eq!(atempo_chain(1.5), vec!["atempo=1.500000"]);
        assert_eq!(atempo_chain(3.0), vec!["atempo=2.0", "atempo=1.500000"]);
    }

    #[test]
    fn dt_audio_seeks_and_speeds_up() {
        let s = Settings {
            width: 1920,
            height: 1080,
            fps: 60,
            codec: Codec::VideoToolbox,
            bitrate: "20M".into(),
            audio: Some(Audio {
                path: "a.mp3".into(),
                start_ms: 1500.0,
                rate: 1.5,
                volume: 1.0,
                intro: None,
            }),
            hitsounds: None,
            log_dir: PathBuf::from("debug"),
            lead_s: 0.0,
            facecam: None,
            transitions: None,
            normalize: false,
            nv12: false,
        };
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(a.contains("-ss 1.500 -i a.mp3"), "{a}");
        assert!(a.contains("[1:a]atempo=1.500000,apad[a]"), "{a}");
        assert!(a.contains("-c:v h264_videotoolbox -b:v 20M"), "{a}");

        // With transitions the music fades in and out with the picture.
        let s = Settings {
            transitions: Some(50.0),
            ..s
        };
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(
            a.contains("apad,afade=t=in:st=0:d=0.12,afade=t=out:st=49.400:d=0.600[a]"),
            "{a}"
        );
    }

    #[test]
    fn hitsounds_are_mixed_with_music() {
        let s = Settings {
            width: 1280,
            height: 720,
            fps: 30,
            codec: Codec::X264,
            bitrate: "6M".into(),
            audio: Some(Audio {
                path: "a.mp3".into(),
                start_ms: 0.0,
                rate: 1.0,
                volume: 0.7,
                intro: None,
            }),
            hitsounds: Some("h.wav".into()),
            log_dir: PathBuf::from("debug"),
            lead_s: 0.0,
            facecam: None,
            transitions: None,
            normalize: false,
            nv12: false,
        };
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(a.contains("-i a.mp3 -i h.wav"), "{a}");
        assert!(a.contains("[1:a]volume=0.700,apad[m];[m][2:a]amix"), "{a}");
        assert!(a.contains("-map [a]"), "{a}");
        assert!(!a.contains("loudnorm"), "{a}");

        // Normalized: loudnorm on the final mix, then back to 48 kHz.
        let s = Settings {
            normalize: true,
            lead_s: 1.0,
            ..s
        };
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(
            a.contains(
                "alimiter=limit=0.98:level=0,loudnorm=I=-14:TP=-1:LRA=11,aresample=48000,adelay=1000:all=1[a]"
            ),
            "{a}"
        );
    }

    #[test]
    fn normalize_without_hitsounds_follows_the_music() {
        let s = Settings {
            width: 1280,
            height: 720,
            fps: 30,
            codec: Codec::X264,
            bitrate: "6M".into(),
            audio: Some(Audio {
                path: "a.mp3".into(),
                start_ms: 0.0,
                rate: 1.0,
                volume: 1.0,
                intro: None,
            }),
            hitsounds: None,
            log_dir: PathBuf::from("debug"),
            lead_s: 0.0,
            facecam: None,
            transitions: None,
            normalize: true,
            nv12: false,
        };
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(
            a.contains("[1:a]apad,loudnorm=I=-14:TP=-1:LRA=11,aresample=48000[a]"),
            "{a}"
        );
    }

    #[test]
    fn facecam_is_the_input_after_the_hitsounds() {
        let s = Settings {
            width: 1080,
            height: 1920,
            fps: 60,
            codec: Codec::X264,
            bitrate: "6M".into(),
            audio: Some(Audio {
                path: "a.mp3".into(),
                start_ms: 0.0,
                rate: 1.0,
                volume: 1.0,
                intro: None,
            }),
            hitsounds: Some("h.wav".into()),
            log_dir: PathBuf::from("debug"),
            lead_s: 1.0,
            facecam: Some(FaceCam {
                path: "cam.mp4".into(),
                rect: [24, 144, 328, 246],
                start_s: 12.5,
                crop: None,
                gamma: 1.0,
                corner: 0,
                delay_s: 1.0,
                end_s: None,
                late_s: 0.0,
                mic: None,
            }),
            transitions: None,
            normalize: false,
            nv12: false,
        };
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(a.contains("-i h.wav -ss 12.500 -i cam.mp4"), "{a}");
        assert!(a.contains("adelay=1000:all=1[a];[3:v]crop="), "{a}");
        assert!(a.contains("scale=328:246"), "{a}");
        assert!(
            a.contains("[0:v][cam]overlay=24:144:eof_action=pass[v]"),
            "{a}"
        );
        assert!(a.contains("-map [v] -map [a]"), "{a}");

        // With a mic: the second track joins the mix, and a late camera
        // picture moves earlier without moving the voice.
        let mut s = s;
        let cam = s.facecam.as_mut().unwrap();
        cam.late_s = 0.08;
        cam.end_s = Some(90.0);
        cam.crop = Some([0.4, 0.0, 0.5, 0.7]);
        cam.gamma = 1.5;
        cam.corner = 40;
        cam.mic = Some(Mic {
            volume: 1.5,
            delay_s: 0.0,
        });
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(
            a.contains("[3:a:1]aformat=channel_layouts=stereo,volume=1.500,alimiter=limit=0.7:level=0,apad[mic];[m][mic][2:a]amix=inputs=3"),
            "{a}"
        );
        assert!(
            a.contains("setpts=PTS-STARTPTS[sq];[sq][mask]alphamerge,setpts=PTS+0.920/TB"),
            "{a}"
        );
        assert!(
            a.contains("[mask];[3:v]crop=iw*0.5:ih*0.7:iw*0.4:ih*0,crop='min"),
            "{a}"
        );
        assert!(
            a.contains("overlay=24:144:eof_action=pass:enable='lt(t,90.000)'[v]"),
            "{a}"
        );
        assert!(a.contains("scale=328:246,eq=gamma=1.5,setsar"), "{a}");
    }

    #[test]
    fn intro_audio_lowpasses_preview_and_delays_main_music() {
        let s = Settings {
            width: 1920,
            height: 1080,
            fps: 60,
            codec: Codec::VideoToolbox,
            bitrate: "20M".into(),
            audio: Some(Audio {
                path: "a.mp3".into(),
                start_ms: 1000.0,
                rate: 1.5,
                volume: 0.7,
                intro: Some(IntroAudio {
                    duration_s: 5.0,
                    preview_ms: 45_000.0,
                }),
            }),
            hitsounds: Some("h.wav".into()),
            log_dir: PathBuf::from("debug"),
            lead_s: 0.0,
            facecam: None,
            transitions: None,
            normalize: false,
            nv12: false,
        };
        let a = ffmpeg_args(Path::new("o.mp4"), &s).join(" ");
        assert!(
            a.contains("-ss 1.000 -i a.mp3 -ss 45.000 -i a.mp3 -i h.wav"),
            "{a}"
        );
        assert!(a.contains("adelay=5000:all=1"), "{a}");
        assert!(a.contains("lowpass=f=600,lowpass=f=600"), "{a}");
        assert!(
            a.contains(
                "[m_intro][m_main]amix=inputs=2:normalize=0:duration=longest[m];[m][3:a]amix"
            ),
            "{a}"
        );
    }
}
