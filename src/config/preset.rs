//! Render presets: TOML files in `~/.config/osr-render/presets/<name>.toml`, plus the
//! built-in tiers `preview`, `default` and `final`. A preset may `extends` another;
//! every field is optional and falls back to the parent, then to the built-in default.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Video {
    /// "16:9" or "9:16". When set it fixes the shape and the shorter of
    /// width/height sets the size; unset keeps width × height as given.
    pub aspect: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub blur_samples: Option<u32>,
    pub bitrate: Option<String>,
    /// Render at most this many times faster than the video plays (0 = as fast
    /// as possible). Lower runs cooler and quieter, and takes longer.
    pub max_realtime: Option<f64>,
    /// Run at background priority (macOS utility QoS, nice 10) so the machine
    /// stays responsive and its fans calmer.
    pub low_priority: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct LookCfg {
    /// Skin name under `skins/`, a path, or "none" for the built-in look.
    pub skin: Option<String>,
    pub background: Option<bool>,
    pub background_dim: Option<f32>,
    /// Gaussian blur of the background, in px at 1080p (0 = sharp).
    pub background_blur: Option<f32>,
    /// Background moves against the cursor by this fraction of the screen (0 = off).
    pub parallax: Option<f32>,
    /// Playfield size, 0.5 to 1 (1 = osu!'s size; below = zoomed out).
    pub playfield_zoom: Option<f32>,
    /// Cursor and trail size (1 = osu!'s size next to the circles, 0 = hidden).
    pub cursor_size: Option<f32>,
    pub beatmap_colors: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum ProgressMode {
    #[default]
    Off,
    Pie,
    Bar,
}

/// Where hitsounds come from.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum HitsoundSource {
    /// The skin's samples only, like osu!'s "ignore beatmap hitsounds".
    #[default]
    Skin,
    /// The beatmap's custom samples first, then the skin's.
    Map,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum ProgressTime {
    #[default]
    Off,
    Left,
    Elapsed,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct HudCfg {
    pub progress: Option<ProgressMode>,
    pub progress_time: Option<ProgressTime>,
    pub combo: Option<bool>,
    pub accuracy: Option<bool>,
    pub pp: Option<bool>,
    pub judgements: Option<bool>,
    pub show_300: Option<bool>,
    /// Size of the 300/100/50/miss popups (1 = skin size at osu! scale).
    pub judgement_size: Option<f32>,
    /// Lazer total score above the accuracy.
    pub score: Option<bool>,
    /// Key overlay: press bars, counts and tapping BPM.
    pub keys: Option<bool>,
    /// Hit error bar with unstable rate.
    pub hit_error: Option<bool>,
    /// 16:9: a small map card (title, difficulty, stars, mods, mapper)
    /// bottom-right, under the 300/100/50/miss row. Portrait has its own
    /// title block.
    pub map_card: Option<bool>,
    /// `top-center` (default), `top-left` (player badge under it) or
    /// `bottom-right` (under the 300/100/50/miss row).
    pub map_card_pos: Option<crate::sim::layout::MapCardPos>,
    /// 16:9: soft dark gradients along the top and bottom edges behind the HUD.
    pub edge_shade: Option<bool>,
    /// 9:16: the app whose buttons the HUD avoids, `tiktok` or `youtube`.
    pub safe_area: Option<crate::sim::layout::SafeArea>,
    /// Animated map-stats intro before gameplay.
    pub intro_screen: Option<bool>,
    pub intro_seconds: Option<f32>,
    /// Animated result screen after the replay.
    pub result_screen: Option<bool>,
    pub result_seconds: Option<f32>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AudioCfg {
    pub music: Option<bool>,
    pub music_volume: Option<f32>,
    pub hitsounds: Option<bool>,
    pub hitsound_volume: Option<f32>,
    /// `skin` (default) or `map` (the beatmap's custom samples first).
    pub hitsound_source: Option<HitsoundSource>,
    /// Shift the music (ms); positive plays it later relative to the picture.
    pub offset_ms: Option<f64>,
    /// Loudness-normalize the final mix to -14 LUFS, -1 dBTP peak.
    pub normalize: Option<bool>,
}

/// Short-form editing on top of the render.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct EditCfg {
    /// Zoom-and-flash cut in at the start, zoom-and-fade out at the end,
    /// with the music faded to match.
    pub transitions: Option<bool>,
    /// Volume of the synthesized whoosh on each transition (0 = silent).
    pub transition_sound: Option<f32>,
    /// Big pp / accuracy / FC / mods / stars text over the first ~2 s.
    pub hook_text: Option<bool>,
    /// Small playfield zoom bump on every beat during kiai sections.
    pub beat_pulse: Option<bool>,
}

/// The hand/face cam recording (`--facecam`).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct FacecamCfg {
    /// Mix in the recording's second audio track (the mic), when it has one.
    pub mic: Option<bool>,
    /// 1 = levelled to sit a little under the music.
    pub mic_volume: Option<f32>,
    /// How late (ms) the camera's picture is behind the recorded sound.
    pub delay_ms: Option<f64>,
    /// Part of the cam to show: `[x, y, w, h]` as fractions of its picture.
    pub crop: Option<[f32; 4]>,
    /// Brightens (above 1) a dark cam.
    pub gamma: Option<f32>,
    /// The box's width over its height.
    pub shape: Option<f32>,
    /// Corner radius as a fraction of the box's height (0 = square, 0.5 = round ends).
    pub corners: Option<f32>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Preset {
    pub extends: Option<String>,
    pub description: Option<String>,
    pub video: Video,
    pub look: LookCfg,
    pub hud: HudCfg,
    pub audio: AudioCfg,
    pub edit: EditCfg,
    pub facecam: FacecamCfg,
}

macro_rules! merge_fields {
    ($child:expr, $parent:expr, $($f:ident),*) => {
        $( if $child.$f.is_none() { $child.$f = $parent.$f.clone(); } )*
    };
}

impl Preset {
    /// Fill every unset field from `parent`.
    pub fn inherit(mut self, parent: &Preset) -> Preset {
        merge_fields!(
            self.video,
            parent.video,
            aspect,
            width,
            height,
            fps,
            blur_samples,
            bitrate,
            max_realtime,
            low_priority
        );
        merge_fields!(
            self.look,
            parent.look,
            skin,
            background,
            background_dim,
            background_blur,
            parallax,
            playfield_zoom,
            cursor_size,
            beatmap_colors
        );
        merge_fields!(
            self.hud,
            parent.hud,
            progress,
            progress_time,
            combo,
            accuracy,
            pp,
            judgements,
            show_300,
            judgement_size,
            score,
            keys,
            hit_error,
            map_card,
            map_card_pos,
            edge_shade,
            safe_area,
            intro_screen,
            intro_seconds,
            result_screen,
            result_seconds
        );
        merge_fields!(
            self.audio,
            parent.audio,
            music,
            music_volume,
            hitsounds,
            hitsound_volume,
            hitsound_source,
            offset_ms,
            normalize
        );
        merge_fields!(
            self.edit,
            parent.edit,
            transitions,
            transition_sound,
            hook_text,
            beat_pulse
        );
        merge_fields!(
            self.facecam,
            parent.facecam,
            mic,
            mic_volume,
            delay_ms,
            crop,
            gamma,
            shape,
            corners
        );
        if self.description.is_none() {
            self.description = parent.description.clone();
        }
        self
    }
}

/// Every field set: the base all presets inherit from.
pub fn builtin_default() -> Preset {
    Preset {
        extends: None,
        description: Some("1080p60, 8x motion blur, built-in look".into()),
        video: Video {
            aspect: None,
            width: Some(1920),
            height: Some(1080),
            fps: Some(60),
            blur_samples: Some(8),
            bitrate: Some("20M".into()),
            max_realtime: Some(2.0),
            low_priority: Some(true),
        },
        look: LookCfg {
            skin: Some("none".into()),
            background: Some(true),
            background_dim: Some(0.78),
            background_blur: Some(12.0),
            parallax: Some(0.1),
            playfield_zoom: Some(1.0),
            cursor_size: Some(crate::sim::Look::default().cursor_size),
            beatmap_colors: Some(false),
        },
        hud: HudCfg {
            progress: Some(ProgressMode::Off),
            progress_time: Some(ProgressTime::Left),
            combo: Some(true),
            accuracy: Some(true),
            pp: Some(true),
            judgements: Some(true),
            show_300: Some(true),
            judgement_size: Some(crate::sim::Look::default().judgement_size),
            score: Some(true),
            keys: Some(true),
            hit_error: Some(true),
            map_card: Some(true),
            map_card_pos: Some(Default::default()),
            edge_shade: Some(true),
            safe_area: Some(crate::sim::layout::SafeArea::Tiktok),
            intro_screen: Some(true),
            intro_seconds: Some(5.0),
            result_screen: Some(true),
            result_seconds: Some(7.0),
        },
        audio: AudioCfg {
            music: Some(true),
            music_volume: Some(0.7),
            hitsounds: Some(true),
            hitsound_volume: Some(0.45),
            hitsound_source: Some(HitsoundSource::Skin),
            offset_ms: Some(0.0),
            normalize: Some(false),
        },
        edit: EditCfg {
            transitions: Some(false),
            transition_sound: Some(0.5),
            hook_text: Some(false),
            beat_pulse: Some(false),
        },
        facecam: FacecamCfg {
            mic: Some(true),
            mic_volume: Some(1.0),
            delay_ms: Some(0.0),
            crop: None,
            gamma: Some(1.0),
            shape: Some(1.5),
            corners: Some(0.2),
        },
    }
}

/// `[audio] normalize = true`, for the upload presets.
fn normalized() -> AudioCfg {
    AudioCfg {
        normalize: Some(true),
        ..Default::default()
    }
}

/// 9:16 presets: a smaller playfield, so circles stay off the screen's edges.
fn zoomed_out() -> LookCfg {
    LookCfg {
        playfield_zoom: Some(0.9),
        ..Default::default()
    }
}

fn builtin(name: &str) -> Option<Preset> {
    match name {
        "default" => Some(builtin_default()),
        "preview" => Some(Preset {
            description: Some("fast check: 720p30, no blur".into()),
            video: Video {
                aspect: None,
                width: Some(1280),
                height: Some(720),
                fps: Some(30),
                blur_samples: Some(1),
                bitrate: Some("6M".into()),
                ..Default::default()
            },
            ..Default::default()
        }),
        "final" => Some(Preset {
            description: Some(
                "upload quality: 1080p60, 8x blur, 40 Mbit/s, loudness-normalized audio".into(),
            ),
            video: Video {
                blur_samples: Some(8),
                bitrate: Some("40M".into()),
                ..Default::default()
            },
            audio: normalized(),
            ..Default::default()
        }),
        "tiktok" => Some(Preset {
            description: Some("TikTok / shorts: 1080x1920 60 fps, 9:16 phone layout".into()),
            video: Video {
                aspect: Some("9:16".into()),
                width: Some(1080),
                height: Some(1920),
                ..Default::default()
            },
            look: zoomed_out(),
            audio: normalized(),
            ..Default::default()
        }),
        "yt-short" => Some(Preset {
            description: Some(
                "YouTube Shorts: 1080x1920 60 fps, no intro or result screen, transitions, hook text"
                    .into(),
            ),
            video: Video {
                aspect: Some("9:16".into()),
                width: Some(1080),
                height: Some(1920),
                blur_samples: Some(8),
                bitrate: Some("40M".into()),
                ..Default::default()
            },
            hud: HudCfg {
                intro_screen: Some(false),
                result_screen: Some(false),
                safe_area: Some(crate::sim::layout::SafeArea::Youtube),
                ..Default::default()
            },
            look: zoomed_out(),
            audio: normalized(),
            edit: EditCfg {
                transitions: Some(true),
                hook_text: Some(true),
                beat_pulse: Some(false),
                ..Default::default()
            },
            ..Default::default()
        }),
        _ => None,
    }
}

pub const BUILTINS: [&str; 5] = ["preview", "default", "final", "tiktok", "yt-short"];

/// Aspect ratios with a hand-made layout (`sim::layout`).
pub const ASPECTS: [&str; 2] = ["16:9", "9:16"];

/// Output size for `aspect` with the short edge `short` (rounded to even, for H.264).
pub fn aspect_size(aspect: &str, short: u32) -> Result<(u32, u32)> {
    let long = ((short as f64 * 16.0 / 9.0 / 2.0).round() as u32) * 2;
    let short = short / 2 * 2;
    match aspect.trim() {
        "16:9" => Ok((long, short)),
        "9:16" => Ok((short, long)),
        other => bail!(
            "aspect {other:?} is not supported (supported: {})",
            ASPECTS.join(", ")
        ),
    }
}

impl Video {
    /// Apply `aspect` (if set) to width/height.
    pub fn apply_aspect(&mut self) -> Result<()> {
        if let (Some(a), Some(w), Some(h)) = (&self.aspect, self.width, self.height) {
            let (w, h) = aspect_size(a, w.min(h))?;
            self.width = Some(w);
            self.height = Some(h);
        }
        Ok(())
    }
}

/// `config.toml`: which preset to use when the render command names none.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub default_preset: Option<String>,
    /// Mod acronym → preset, e.g. `DT = "dt"`. Checked in the order the mods appear.
    pub mod_presets: BTreeMap<String, String>,
    /// `[caption]`: how `short` writes the post text and hashtags.
    pub caption: crate::caption::Template,
    /// `[youtube]`: the title, description and tags of YouTube uploads.
    pub youtube: crate::caption::youtube::Template,
}

pub fn presets_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("presets")
}

pub fn load_config(config_dir: &Path) -> Result<Config> {
    let path = config_dir.join("config.toml");
    if !path.exists() {
        return Ok(Config::default());
    }
    let text = std::fs::read_to_string(&path)?;
    toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// Load a preset by name with its `extends` chain resolved and all fields filled.
pub fn resolve(config_dir: &Path, name: &str) -> Result<Preset> {
    let mut chain = Vec::new();
    let mut next = Some(name.to_string());
    while let Some(n) = next {
        if chain.len() > 16 || chain.iter().any(|(c, _): &(String, Preset)| c == &n) {
            bail!("preset {name:?}: `extends` loop at {n:?}");
        }
        let p = load_one(config_dir, &n)?;
        next = p
            .extends
            .clone()
            .or_else(|| (n != "default").then(|| "default".into()));
        chain.push((n, p));
    }
    let mut out = builtin_default();
    for (_, p) in chain.into_iter().rev() {
        out = p.inherit(&out);
    }
    out.extends = None;
    Ok(out)
}

fn load_one(config_dir: &Path, name: &str) -> Result<Preset> {
    let path = presets_dir(config_dir).join(format!("{name}.toml"));
    if path.exists() {
        let text = std::fs::read_to_string(&path)?;
        return toml::from_str(&text).with_context(|| format!("parsing {}", path.display()));
    }
    builtin(name).with_context(|| {
        format!(
            "no preset {name:?} (looked in {}; built-ins: {})",
            presets_dir(config_dir).display(),
            BUILTINS.join(", ")
        )
    })
}

/// Names of user presets plus the built-ins.
pub fn list(config_dir: &Path) -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = BUILTINS.iter().map(|b| (b.to_string(), true)).collect();
    for e in std::fs::read_dir(presets_dir(config_dir))
        .into_iter()
        .flatten()
        .flatten()
    {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "toml")
            && let Some(stem) = p.file_stem()
        {
            let n = stem.to_string_lossy().to_string();
            v.retain(|(b, _)| b != &n);
            v.push((n, false));
        }
    }
    v.sort();
    v
}

/// Pick a preset: explicit name, else the first mod with a mapping, else the default.
pub fn choose(cfg: &Config, explicit: Option<&str>, mod_acronyms: &[String]) -> String {
    if let Some(n) = explicit {
        return n.to_string();
    }
    for m in mod_acronyms {
        if let Some(p) = cfg.mod_presets.get(m) {
            return p.clone();
        }
    }
    cfg.default_preset
        .clone()
        .unwrap_or_else(|| "default".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("osr-render-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(presets_dir(&d)).unwrap();
        d
    }

    #[test]
    fn extends_chain_fills_fields() {
        let d = tmp("extends");
        std::fs::write(
            presets_dir(&d).join("base.toml"),
            "[look]\nskin = \"aristia\"\n[audio]\nhitsound_volume = 0.3\n",
        )
        .unwrap();
        std::fs::write(
            presets_dir(&d).join("dt.toml"),
            "extends = \"base\"\n[look]\nskin = \"rafis\"\n",
        )
        .unwrap();
        let p = resolve(&d, "dt").unwrap();
        assert_eq!(p.look.skin.as_deref(), Some("rafis"));
        assert_eq!(p.audio.hitsound_volume, Some(0.3));
        assert_eq!(p.video.width, Some(1920));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn builtin_tier_overrides_default() {
        let d = tmp("tier");
        let p = resolve(&d, "preview").unwrap();
        assert_eq!((p.video.height, p.video.blur_samples), (Some(720), Some(1)));
        assert_eq!(p.hud.pp, Some(true));
        assert_eq!(p.audio.normalize, Some(false));
        assert_eq!(resolve(&d, "final").unwrap().audio.normalize, Some(true));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn aspect_sizes() {
        for (aspect, short, want) in [
            ("16:9", 1080, (1920, 1080)),
            ("9:16", 1080, (1080, 1920)),
            ("9:16", 720, (720, 1280)),
            ("16:9", 721, (1282, 720)),
        ] {
            assert_eq!(
                aspect_size(aspect, short).unwrap(),
                want,
                "{aspect} {short}"
            );
        }
        assert!(aspect_size("4:3", 1080).is_err());
    }

    #[test]
    fn aspect_uses_the_short_edge() {
        let mut v = Video {
            aspect: Some("9:16".into()),
            width: Some(1920),
            height: Some(1080),
            ..Default::default()
        };
        v.apply_aspect().unwrap();
        assert_eq!((v.width, v.height), (Some(1080), Some(1920)));
        let mut unset = Video {
            width: Some(1080),
            height: Some(1920),
            ..Default::default()
        };
        unset.apply_aspect().unwrap();
        assert_eq!((unset.width, unset.height), (Some(1080), Some(1920)));
    }

    #[test]
    fn tiktok_preset_is_portrait() {
        let d = tmp("tiktok");
        let mut p = resolve(&d, "tiktok").unwrap();
        assert_eq!(p.hud.judgement_size, Some(0.5));
        p.video.apply_aspect().unwrap();
        assert_eq!((p.video.width, p.video.height), (Some(1080), Some(1920)));
        assert_eq!((p.video.fps, p.hud.intro_screen), (Some(60), Some(true)));
        assert_eq!(p.edit.transitions, Some(false));
        assert_eq!(
            (p.edit.hook_text, p.edit.beat_pulse),
            (Some(false), Some(false))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn yt_short_preset_goes_straight_in() {
        let d = tmp("yt-short");
        let p = resolve(&d, "yt-short").unwrap();
        assert_eq!((p.video.width, p.video.height), (Some(1080), Some(1920)));
        assert_eq!(
            (p.hud.intro_screen, p.hud.result_screen),
            (Some(false), Some(false))
        );
        assert_eq!(
            (p.edit.transitions, p.edit.transition_sound),
            (Some(true), Some(0.5))
        );
        assert_eq!(
            (p.edit.hook_text, p.edit.beat_pulse),
            (Some(true), Some(false))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn mod_mapping() {
        let mut cfg = Config {
            default_preset: Some("nomod".into()),
            ..Default::default()
        };
        cfg.mod_presets.insert("DT".into(), "dt".into());
        let m = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(choose(&cfg, None, &m(&["HD", "DT"])), "dt");
        assert_eq!(choose(&cfg, None, &m(&["HD"])), "nomod");
        assert_eq!(choose(&cfg, Some("x"), &m(&["DT"])), "x");
    }

    #[test]
    fn unknown_field_is_an_error() {
        let d = tmp("unknown");
        std::fs::write(presets_dir(&d).join("bad.toml"), "[video]\nwidht = 5\n").unwrap();
        assert!(resolve(&d, "bad").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
