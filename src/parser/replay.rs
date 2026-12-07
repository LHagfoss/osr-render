//! `.osr` → absolute-time cursor frames plus score header.

use std::path::Path;

use anyhow::{Context, Result, bail};
use rosu_replay::{GameMode, ReplayEvent};

use super::{Mods, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Map time in ms.
    pub t: f64,
    pub pos: Vec2,
    /// Bits: M1=1, M2=2, K1=4, K2=8, smoke=16.
    pub keys: u32,
}

#[derive(Clone, Debug)]
pub struct Replay {
    pub player: String,
    pub beatmap_md5: String,
    pub mods: Mods,
    pub is_lazer: bool,
    pub score: u32,
    /// Lazer: total score before the mod multiplier.
    pub score_without_mods: Option<u32>,
    /// Lazer: judgement statistics and their maxima, as stored (JSON).
    pub lazer_statistics: Option<serde_json::Value>,
    /// Online score ID (lazer `online_id`, else the legacy replay ID); `None` if offline.
    pub online_id: Option<u64>,
    pub max_combo: u16,
    pub perfect: bool,
    pub n300: u16,
    pub n100: u16,
    pub n50: u16,
    pub ngeki: u16,
    pub nkatu: u16,
    pub nmiss: u16,
    pub rank: Option<String>,
    pub timestamp: String,
    pub frames: Vec<Frame>,
}

impl Replay {
    pub fn load(path: &Path) -> Result<Self> {
        let r = rosu_replay::Replay::from_path(path)
            .map_err(|e| anyhow::anyhow!("{e}"))
            .with_context(|| format!("parsing {}", path.display()))?;
        if r.mode != GameMode::Std {
            bail!("only osu!standard replays are supported (got {:?})", r.mode);
        }
        let mut mods = Mods::from_legacy(r.mods.value());
        if let Some(info) = &r.lazer_score_info {
            if let Some(rate) = info.mods.clock_rate() {
                mods.clock_rate = rate;
            }
            // An empty lazer mod list displays as "NM"; keep it empty like stable.
            let acr = info.mods.to_string();
            mods.acronyms = if acr == "NM" { String::new() } else { acr };
        }
        let frames = absolute_frames(&r.replay_data);
        Ok(Self {
            player: r.username.clone(),
            beatmap_md5: r.beatmap_hash.clone(),
            is_lazer: r.is_lazer(),
            mods,
            score: r.score,
            score_without_mods: r
                .lazer_score_info
                .as_ref()
                .and_then(|i| i.total_score_without_mods),
            lazer_statistics: r.lazer_score_info.as_ref().map(|i| {
                serde_json::json!({
                    "statistics": i.statistics,
                    "maximum": i.maximum_statistics,
                })
            }),
            online_id: r
                .lazer_score_info
                .as_ref()
                .map_or(r.replay_id, |i| i.online_id)
                .try_into()
                .ok()
                .filter(|&id: &u64| id > 0),
            max_combo: r.max_combo,
            perfect: r.perfect,
            n300: r.count_300,
            n100: r.count_100,
            n50: r.count_50,
            ngeki: r.count_geki,
            nkatu: r.count_katu,
            nmiss: r.count_miss,
            rank: r.lazer_score_info.as_ref().map(|i| i.rank.clone()),
            timestamp: r.timestamp.to_rfc3339(),
            frames,
        })
    }

    /// Stable-style accuracy from the header counts, 0..=100.
    pub fn accuracy(&self) -> f64 {
        let total = self.n300 as f64 + self.n100 as f64 + self.n50 as f64 + self.nmiss as f64;
        if total == 0.0 {
            return 100.0;
        }
        (300.0 * self.n300 as f64 + 100.0 * self.n100 as f64 + 50.0 * self.n50 as f64)
            / (300.0 * total)
            * 100.0
    }
}

fn absolute_frames(events: &[ReplayEvent]) -> Vec<Frame> {
    let mut t = 0.0;
    let mut out = Vec::with_capacity(events.len());
    for e in events {
        let ReplayEvent::Osu(e) = e else { continue };
        if e.time_delta == -12345 {
            continue;
        }
        t += e.time_delta as f64;
        // Stable writes two warm-up frames (0ms at y=-500, then -1ms); they are not real input.
        if out.is_empty() && e.time_delta <= 0 && e.y < -100.0 {
            continue;
        }
        out.push(Frame {
            t,
            pos: Vec2::new(e.x, e.y),
            keys: e.keys.value(),
        });
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}
