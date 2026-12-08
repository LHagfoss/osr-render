//! `.osu` → plain hit objects with evaluated slider paths.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rosu_map::section::general::GameMode;
use rosu_map::section::hit_objects::hit_samples::{
    HitSampleDefaultName, HitSampleInfo, HitSampleInfoName, SampleBank,
};
use rosu_map::section::hit_objects::{CurveBuffers, HitObjectKind};

use super::{Mods, Vec2};

#[derive(Clone, Debug)]
pub struct SliderPath {
    /// Absolute playfield positions along the evaluated curve.
    pub points: Vec<Vec2>,
    /// Cumulative length at each point; `lengths.last()` is the slider's pixel length.
    pub lengths: Vec<f32>,
}

impl SliderPath {
    pub fn length(&self) -> f32 {
        self.lengths.last().copied().unwrap_or(0.0)
    }

    /// Position at `progress` in 0..=1 along the path (one span, no repeats).
    pub fn position_at(&self, progress: f32) -> Vec2 {
        let Some(&first) = self.points.first() else {
            return Vec2::default();
        };
        let d = progress.clamp(0.0, 1.0) * self.length();
        let i = self.lengths.partition_point(|&l| l < d);
        if i == 0 {
            return first;
        }
        if i >= self.points.len() {
            return *self.points.last().unwrap();
        }
        let (l0, l1) = (self.lengths[i - 1], self.lengths[i]);
        let w = if l1 > l0 { (d - l0) / (l1 - l0) } else { 0.0 };
        self.points[i - 1].lerp(self.points[i], w)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bank {
    Normal,
    Soft,
    Drum,
}

impl Bank {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Soft => "soft",
            Self::Drum => "drum",
        }
    }

    fn from_rosu(b: SampleBank) -> Self {
        match b {
            SampleBank::Soft => Self::Soft,
            SampleBank::Drum => Self::Drum,
            _ => Self::Normal,
        }
    }
}

/// One hitsound to play: `{bank}-{name}{index}` (index 0 = skin sample, 1 = beatmap
/// sample without a number, 2+ = beatmap sample with that number), or a custom file.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub bank: Bank,
    /// `hitnormal`, `hitwhistle`, `hitfinish`, `hitclap`, `slidertick`, or a filename
    /// from the beatmap folder when `file` is true.
    pub name: String,
    pub file: bool,
    pub index: u32,
    /// 0..=100.
    pub volume: u8,
}

impl Sample {
    fn from_rosu(s: &HitSampleInfo) -> Self {
        let (name, file) = match &s.name {
            HitSampleInfoName::Default(n) => (
                match n {
                    HitSampleDefaultName::Normal => "hitnormal",
                    HitSampleDefaultName::Whistle => "hitwhistle",
                    HitSampleDefaultName::Finish => "hitfinish",
                    HitSampleDefaultName::Clap => "hitclap",
                }
                .to_string(),
                false,
            ),
            HitSampleInfoName::File(f) => (f.clone(), true),
        };
        Self {
            bank: Bank::from_rosu(s.bank),
            name,
            file,
            index: s.custom_sample_bank.max(0) as u32,
            volume: s.volume.clamp(0, 100) as u8,
        }
    }
}

/// A scoring point inside a slider, after the head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    pub t: f64,
    /// Repeat (reverse arrow) rather than a plain tick.
    pub repeat: bool,
    /// Span the point belongs to (repeats: the span that ends there).
    pub span: u32,
}

#[derive(Clone, Debug)]
pub enum ObjectKind {
    Circle,
    Slider {
        path: SliderPath,
        spans: u32,
        /// Ticks and repeats in time order.
        ticks: Vec<Tick>,
        /// When the tail is judged (lazer: 36 ms before the end, at least half way).
        tail_t: f64,
        /// Samples for the head, each repeat and the tail.
        node_samples: Vec<Vec<Sample>>,
    },
    Spinner,
}

/// Lazer's `SliderEventGenerator`: tick and repeat times for one slider.
pub fn slider_ticks(
    t: f64,
    span_dur: f64,
    spans: u32,
    length: f64,
    tick_distance: f64,
    velocity: f64,
) -> Vec<Tick> {
    let mut out = Vec::new();
    let length = length.min(100_000.0);
    let tick_distance = tick_distance.clamp(0.0, length);
    let min_from_end = velocity * 10.0;
    for span in 0..spans {
        let span_start = t + span as f64 * span_dur;
        let reversed = span % 2 == 1;
        let mut ticks = Vec::new();
        if tick_distance > 0.0 {
            let mut d = tick_distance;
            while d <= length {
                if d >= length - min_from_end {
                    break;
                }
                let progress = d / length;
                let time_progress = if reversed { 1.0 - progress } else { progress };
                ticks.push(Tick {
                    t: span_start + time_progress * span_dur,
                    repeat: false,
                    span,
                });
                d += tick_distance;
            }
        }
        if reversed {
            ticks.reverse();
        }
        out.extend(ticks);
        if span + 1 < spans {
            out.push(Tick {
                t: span_start + span_dur,
                repeat: true,
                span,
            });
        }
    }
    out
}

/// Sample bank and volume in effect at a time (from the timing points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplePoint {
    pub t: f64,
    pub bank: Bank,
    pub volume: u8,
    pub index: u32,
}

/// An uninherited (red) timing point: beats fall every `beat_len` ms from `t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatPoint {
    pub t: f64,
    pub beat_len: f64,
}

#[derive(Clone, Debug)]
pub struct HitObject {
    pub t: f64,
    pub end_t: f64,
    pub pos: Vec2,
    pub kind: ObjectKind,
    /// 1-based number shown on the circle.
    pub combo_number: u32,
    /// Index into the combo colour list.
    pub combo_index: u32,
    /// Hitsounds for a circle (or a spinner's end).
    pub samples: Vec<Sample>,
}

impl HitObject {
    /// Ball position at map time `t` (clamped to the slider's duration).
    pub fn slider_ball(&self, t: f64) -> Option<Vec2> {
        let ObjectKind::Slider { path, spans, .. } = &self.kind else {
            return None;
        };
        let dur = (self.end_t - self.t).max(1.0);
        let p = ((t - self.t) / dur).clamp(0.0, 1.0) * *spans as f64;
        let span = (p.floor() as u32).min(spans - 1);
        let local = (p - span as f64) as f32;
        let along = if span.is_multiple_of(2) {
            local
        } else {
            1.0 - local
        };
        Some(path.position_at(along))
    }

    pub fn end_pos(&self) -> Vec2 {
        match &self.kind {
            ObjectKind::Slider { .. } => self.slider_ball(self.end_t).unwrap_or(self.pos),
            _ => self.pos,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Beatmap {
    /// The .osu file this was loaded from (for difficulty calculation).
    pub source: PathBuf,
    pub artist: String,
    pub title: String,
    pub version: String,
    pub creator: String,
    pub beatmap_id: i32,
    pub beatmap_set_id: i32,
    pub md5: String,
    pub audio_file: String,
    pub background_file: String,
    /// Mapper's audio preview point in ms (negative if unset).
    pub preview_time: i32,
    /// Dominant BPM of the beatmap (before clock-rate mods).
    pub bpm: f64,
    pub stack_leniency: f32,
    pub cs: f32,
    pub ar: f32,
    pub od: f32,
    pub hp: f32,
    pub combo_colors: Vec<[u8; 3]>,
    pub objects: Vec<HitObject>,
    pub sample_points: Vec<SamplePoint>,
    /// Uninherited timing points, by time (for the beat pulse).
    pub beats: Vec<BeatPoint>,
    /// Kiai sections as `[start, end)` map times, by time.
    pub kiai: Vec<[f64; 2]>,
}

impl Beatmap {
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let md5 = crate::fetch::md5_hex(&bytes);
        let map = rosu_map::Beatmap::from_bytes(&bytes)
            .with_context(|| format!("parsing {}", path.display()))?;
        if map.mode != GameMode::Osu {
            bail!("only osu!standard maps are supported (got {:?})", map.mode);
        }
        let mut bufs = CurveBuffers::default();
        let mut objects = Vec::with_capacity(map.hit_objects.len());
        let mut combo_number = 0;
        let mut combo_index: u32 = 0;
        let mut after_spinner = false;
        for (i, ho) in map.hit_objects.iter().enumerate() {
            let mut ho = ho.clone();
            let end_t = ho.end_time_with_bufs(&mut bufs);
            let (pos, new_combo, offset, kind) = match &mut ho.kind {
                HitObjectKind::Circle(c) => {
                    (c.pos, c.new_combo, c.combo_offset, ObjectKind::Circle)
                }
                HitObjectKind::Slider(s) => {
                    let head = s.pos;
                    let spans = s.span_count().max(1) as u32;
                    let cp = &map.control_points;
                    let beat_len = cp
                        .timing_point_at(ho.start_time)
                        .or(cp.timing_points.first())
                        .map_or(1000.0, |p| p.beat_len);
                    let velocity = s.velocity;
                    let tick_distance = velocity * beat_len / map.slider_tick_rate.max(0.01);
                    let span_dur = (end_t - ho.start_time) / spans as f64;
                    let curve = s.path.curve_with_bufs(&mut bufs);
                    let points = curve
                        .path()
                        .iter()
                        .map(|p| Vec2::new(head.x + p.x, head.y + p.y))
                        .collect();
                    let lengths: Vec<f32> = curve.lengths().iter().map(|&l| l as f32).collect();
                    let length = lengths.last().copied().unwrap_or(0.0) as f64;
                    let ticks = slider_ticks(
                        ho.start_time,
                        span_dur,
                        spans,
                        length,
                        tick_distance,
                        velocity,
                    );
                    let total = end_t - ho.start_time;
                    let tail_t = (ho.start_time + total / 2.0).max(end_t - 36.0);
                    let node_samples = s
                        .node_samples
                        .iter()
                        .map(|v| v.iter().map(Sample::from_rosu).collect())
                        .collect();
                    (
                        head,
                        s.new_combo,
                        s.combo_offset,
                        ObjectKind::Slider {
                            path: SliderPath { points, lengths },
                            spans,
                            ticks,
                            tail_t,
                            node_samples,
                        },
                    )
                }
                HitObjectKind::Spinner(s) => (s.pos, true, 0, ObjectKind::Spinner),
                HitObjectKind::Hold(_) => continue,
            };
            let is_spinner = matches!(kind, ObjectKind::Spinner);
            let starts_combo = i == 0 || new_combo || after_spinner;
            if starts_combo {
                combo_number = 0;
                if i > 0 && !is_spinner {
                    combo_index += 1 + offset.max(0) as u32;
                }
            }
            after_spinner = is_spinner;
            combo_number += 1;
            objects.push(HitObject {
                t: ho.start_time,
                end_t,
                pos: Vec2::new(pos.x, pos.y),
                kind,
                combo_number,
                combo_index,
                samples: ho.samples.iter().map(Sample::from_rosu).collect(),
            });
        }
        let sample_points = map
            .control_points
            .sample_points
            .iter()
            .map(|p| SamplePoint {
                t: p.time,
                bank: Bank::from_rosu(p.sample_bank),
                volume: p.sample_volume.clamp(0, 100) as u8,
                index: p.custom_sample_bank.max(0) as u32,
            })
            .collect();
        let mut combo_colors: Vec<[u8; 3]> = map
            .custom_combo_colors
            .iter()
            .map(|c| [c.red(), c.green(), c.blue()])
            .collect();
        if combo_colors.is_empty() {
            combo_colors = vec![[255, 192, 0], [0, 202, 0], [18, 124, 255], [242, 24, 57]];
        }
        let last_t = objects.iter().map(|o| o.end_t).fold(0.0, f64::max);
        let bpm = dominant_bpm(&map.control_points.timing_points, last_t);
        let beats = map
            .control_points
            .timing_points
            .iter()
            .filter(|p| p.beat_len > 0.0)
            .map(|p| BeatPoint {
                t: p.time,
                beat_len: p.beat_len,
            })
            .collect();
        let effects: Vec<(f64, bool)> = map
            .control_points
            .effect_points
            .iter()
            .map(|e| (e.time, e.kiai))
            .collect();
        let kiai = kiai_ranges(&effects, last_t);
        Ok(Self {
            source: path.to_path_buf(),
            artist: map.artist,
            title: map.title,
            version: map.version,
            creator: map.creator,
            beatmap_id: map.beatmap_id,
            beatmap_set_id: map.beatmap_set_id,
            md5,
            audio_file: map.audio_file,
            background_file: map.background_file,
            preview_time: map.preview_time,
            bpm,
            stack_leniency: map.stack_leniency,
            cs: map.circle_size,
            ar: map.approach_rate,
            od: map.overall_difficulty,
            hp: map.hp_drain_rate,
            combo_colors,
            objects,
            sample_points,
            beats,
            kiai,
        })
    }

    /// Apply difficulty and position changes from mods (HR flips the map vertically).
    pub fn apply_mods(&mut self, mods: &Mods) {
        self.cs = mods.cs(self.cs);
        self.ar = mods.ar_od(self.ar);
        self.od = mods.ar_od(self.od);
        self.hp = mods.ar_od(self.hp);
        if mods.hard_rock {
            let flip = |p: &mut Vec2| p.y = 384.0 - p.y;
            for o in &mut self.objects {
                flip(&mut o.pos);
                if let ObjectKind::Slider { path, .. } = &mut o.kind {
                    path.points.iter_mut().for_each(flip);
                }
            }
        }
    }

    /// Sample bank/volume/index active at `t` (5 ms leniency, like osu!).
    pub fn sample_point_at(&self, t: f64) -> SamplePoint {
        let i = self.sample_points.partition_point(|p| p.t <= t + 5.0);
        i.checked_sub(1)
            .and_then(|j| self.sample_points.get(j))
            .or(self.sample_points.first())
            .copied()
            .unwrap_or(SamplePoint {
                t: 0.0,
                bank: Bank::Normal,
                volume: 100,
                index: 0,
            })
    }

    pub fn length_ms(&self) -> f64 {
        let first = self.objects.first().map_or(0.0, |o| o.t);
        let last = self.objects.iter().map(|o| o.end_t).fold(0.0, f64::max);
        last - first
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let mut c = (0, 0, 0);
        for o in &self.objects {
            match o.kind {
                ObjectKind::Circle => c.0 += 1,
                ObjectKind::Slider { .. } => c.1 += 1,
                ObjectKind::Spinner => c.2 += 1,
            }
        }
        c
    }
}

/// Kiai sections from effect points `(time, kiai)`: each runs from a point
/// that turns kiai on to the next that turns it off, or to `end`.
fn kiai_ranges(effects: &[(f64, bool)], end: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let mut open: Option<f64> = None;
    for &(t, kiai) in effects {
        match (open, kiai) {
            (None, true) => open = Some(t),
            (Some(start), false) => {
                if t > start {
                    out.push([start, t]);
                }
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open
        && end > start
    {
        out.push([start, end]);
    }
    out
}

/// Dominant BPM: the uninherited timing point covering the longest span of the map.
fn dominant_bpm(points: &[rosu_map::section::timing_points::TimingPoint], last_t: f64) -> f64 {
    if points.is_empty() {
        return 0.0;
    }
    let mut best_beat_len = points[0].beat_len;
    let mut best_dur = -1.0f64;
    for (i, p) in points.iter().enumerate() {
        if p.beat_len <= 0.0 {
            continue;
        }
        let end = points.get(i + 1).map_or(last_t.max(p.time), |n| n.time);
        let dur = (end - p.time).max(0.0);
        if dur > best_dur {
            best_dur = dur;
            best_beat_len = p.beat_len;
        }
    }
    if best_beat_len > 0.0 {
        60_000.0 / best_beat_len
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kiai_sections_from_effect_points() {
        type Case<'a> = (&'a [(f64, bool)], Vec<[f64; 2]>);
        let cases: [Case; 4] = [
            (&[], vec![]),
            (
                &[(0.0, false), (1000.0, true), (5000.0, false)],
                vec![[1000.0, 5000.0]],
            ),
            // Repeated "on" points keep one section; an open one ends at `end`.
            (
                &[
                    (1000.0, true),
                    (2000.0, true),
                    (3000.0, false),
                    (8000.0, true),
                ],
                vec![[1000.0, 3000.0], [8000.0, 9000.0]],
            ),
            (&[(9500.0, true)], vec![]),
        ];
        for (effects, want) in cases {
            assert_eq!(kiai_ranges(effects, 9000.0), want);
        }
    }

    fn line() -> SliderPath {
        SliderPath {
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(100.0, 0.0),
                Vec2::new(100.0, 100.0),
            ],
            lengths: vec![0.0, 100.0, 200.0],
        }
    }

    #[test]
    fn path_position() {
        let p = line();
        assert_eq!(p.position_at(0.0), Vec2::new(0.0, 0.0));
        assert_eq!(p.position_at(0.25), Vec2::new(50.0, 0.0));
        assert_eq!(p.position_at(0.75), Vec2::new(100.0, 50.0));
        assert_eq!(p.position_at(1.0), Vec2::new(100.0, 100.0));
    }

    #[test]
    fn ball_reverses_on_repeat() {
        let o = HitObject {
            t: 1000.0,
            end_t: 2000.0,
            pos: Vec2::default(),
            kind: ObjectKind::Slider {
                path: line(),
                spans: 2,
                ticks: Vec::new(),
                tail_t: 1964.0,
                node_samples: Vec::new(),
            },
            combo_number: 1,
            combo_index: 0,
            samples: Vec::new(),
        };
        assert_eq!(o.slider_ball(1250.0), Some(Vec2::new(100.0, 0.0)));
        assert_eq!(o.slider_ball(1500.0), Some(Vec2::new(100.0, 100.0)));
        assert_eq!(o.slider_ball(2000.0), Some(Vec2::new(0.0, 0.0)));
    }

    #[test]
    fn ticks_and_repeats() {
        // 200 px slider, ticks every 100 px, 2 spans of 500 ms: one tick per span, one repeat.
        let ticks = slider_ticks(0.0, 500.0, 2, 200.0, 100.0, 0.4);
        let times: Vec<(f64, bool)> = ticks.iter().map(|t| (t.t, t.repeat)).collect();
        assert_eq!(times, vec![(250.0, false), (500.0, true), (750.0, false)]);
    }

    #[test]
    fn no_tick_too_close_to_the_end() {
        // velocity 1 px/ms => ticks within 10 px of the end are dropped.
        let ticks = slider_ticks(0.0, 205.0, 1, 205.0, 100.0, 1.0);
        assert_eq!(ticks.len(), 1);
        assert_eq!(ticks[0].t, 100.0);
    }
}
