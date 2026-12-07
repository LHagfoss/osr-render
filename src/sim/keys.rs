//! Key overlay: one lane per key (K1/K2; mouse buttons count as the same keys,
//! lazer replays only store those). Each press is a bar that scrolls left from
//! the key box; the box shows the press count and lights up while held. Above the
//! lanes: the current tapping speed in BPM (1/4 notes).

use super::text::{self, Style};
use super::{Scene, Sprite, kind};
use crate::parser::Frame;

/// Real milliseconds of history shown in a lane.
const HISTORY_MS: f64 = 900.0;
/// Window for the BPM readout (real ms).
const BPM_WINDOW_MS: f64 = 1000.0;

#[derive(Clone, Debug, Default)]
pub struct Lane {
    pub label: &'static str,
    /// (down, up) in map time; `up` is +inf while still held at the end.
    pub presses: Vec<(f64, f64)>,
    /// Press start times (for rolling the counter).
    pub downs: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Keys {
    pub lanes: Vec<Lane>,
    /// Every press of any lane, sorted (map time).
    pub all_downs: Vec<f64>,
}

impl Keys {
    pub fn from_frames(frames: &[Frame]) -> Self {
        // K1 = key 1 or mouse 1 (bits 4|1), K2 = key 2 or mouse 2 (bits 8|2).
        let masks: [(&'static str, u32); 2] = [("K1", 0b0101), ("K2", 0b1010)];
        let lanes: Vec<Lane> = masks
            .iter()
            .map(|&(label, mask)| {
                let mut presses = Vec::new();
                let mut down: Option<f64> = None;
                for f in frames {
                    let held = f.keys & mask != 0;
                    match (held, down) {
                        (true, None) => down = Some(f.t),
                        (false, Some(d)) => {
                            presses.push((d, f.t));
                            down = None;
                        }
                        _ => {}
                    }
                }
                if let Some(d) = down {
                    presses.push((d, f64::INFINITY));
                }
                let downs = presses.iter().map(|p| p.0).collect();
                Lane {
                    label,
                    presses,
                    downs,
                }
            })
            .collect();
        let mut all_downs: Vec<f64> = lanes
            .iter()
            .flat_map(|l| l.presses.iter().map(|p| p.0))
            .collect();
        all_downs.sort_by(f64::total_cmp);
        Self { lanes, all_downs }
    }

    /// Presses so far in `lane` (by map time).
    #[cfg(test)]
    pub fn count(&self, lane: usize, t: f64) -> usize {
        self.lanes[lane].presses.partition_point(|p| p.0 <= t)
    }

    /// Tapping speed as BPM of 1/4 notes over the last second (real time).
    pub fn bpm(&self, t: f64, rate: f64) -> u32 {
        let from = t - BPM_WINDOW_MS * rate;
        let a = self.all_downs.partition_point(|&d| d <= from);
        let b = self.all_downs.partition_point(|&d| d <= t);
        ((b - a) as f64 * 60_000.0 / BPM_WINDOW_MS / 4.0).round() as u32
    }
}

pub fn shape(
    center: [f32; 2],
    half: [f32; 2],
    radius: f32,
    outline: f32,
    color: [f32; 4],
) -> Sprite {
    Sprite {
        center,
        half,
        color,
        params: [radius, outline, 0.0, 0.0],
        kind: kind::SHAPE,
        rot: 0.0,
        _pad: [0; 2],
    }
}

impl Scene {
    pub(super) fn draw_keys(&self, out: &mut Vec<Sprite>, t: f64, alpha: f32) {
        if !self.look.keys || alpha <= 0.0 {
            return;
        }
        let ui = self.ui;
        let rate = self.mods.clock_rate;
        let box_s = 46.0 * ui;
        let gap = 8.0 * ui;
        let lane_w = 230.0 * ui;
        let right = self.width - 14.0 * ui;
        let box_cx = right - box_s / 2.0;
        let n = self.keys.lanes.len() as f32;
        let top = self.height / 2.0 - (n * box_s + (n - 1.0) * gap) / 2.0;
        let a = |x: f32| x * alpha;

        // Tapping speed above the lanes.
        let bpm = self.keys.bpm(t, rate);
        let bpm_s = Style::new(18.0 * ui, [1.0, 1.0, 1.0, a(0.85)], 1);
        let changes = &self.keys.all_downs;
        let (_, _, p) = text::roll_state(changes, t, text::ROLL_MS * rate);
        let prev = self.keys.bpm(t - text::ROLL_MS * rate * p as f64, rate);
        text::push_rolling(
            out,
            &format!("{prev}bpm"),
            &format!("{bpm}bpm"),
            p,
            [right, top - 18.0 * ui],
            bpm_s,
        );

        for (i, lane) in self.keys.lanes.iter().enumerate() {
            let cy = top + box_s / 2.0 + i as f32 * (box_s + gap);
            let held = lane.presses.iter().any(|&(d, u)| d <= t && t < u);
            // Bars: x = how long ago (real ms) mapped onto the lane, newest at the box.
            let x_of = |mt: f64| {
                let ago = ((t - mt) / rate).clamp(0.0, HISTORY_MS) as f32;
                box_cx - box_s / 2.0 - gap - ago / HISTORY_MS as f32 * lane_w
            };
            let first = lane
                .presses
                .partition_point(|p| p.1 < t - HISTORY_MS * rate);
            for &(d, u) in &lane.presses[first..] {
                if d > t {
                    break;
                }
                let (x0, x1) = (x_of(u.min(t)), x_of(d));
                let w = (x1 - x0).max(3.0 * ui);
                let mid = (x0 + x1) / 2.0;
                // Fade out toward the far end of the lane.
                let fade = 1.0 - ((box_cx - mid) / (lane_w + box_s)).clamp(0.0, 1.0);
                out.push(shape(
                    [mid, cy],
                    [w / 2.0, box_s * 0.36],
                    4.0 * ui,
                    0.0,
                    [0.55, 0.75, 1.0, a(0.75 * fade)],
                ));
            }
            // Key box.
            let fill = if held { 0.9 } else { 0.18 };
            out.push(shape(
                [box_cx, cy],
                [box_s / 2.0, box_s / 2.0],
                9.0 * ui,
                0.0,
                [0.55, 0.75, 1.0, a(fill)],
            ));
            out.push(shape(
                [box_cx, cy],
                [box_s / 2.0, box_s / 2.0],
                9.0 * ui,
                1.5 * ui,
                [1.0, 1.0, 1.0, a(0.5)],
            ));
            let (_, cur, p) = text::roll_state(&lane.downs, t, text::ROLL_MS * rate);
            let count = cur.map_or(0, |c| c + 1);
            let prev = count.saturating_sub(1);
            let ink = if held {
                [0.05, 0.08, 0.15, a(1.0)]
            } else {
                [1.0, 1.0, 1.0, a(0.95)]
            };
            let h = if count >= 1000 { 13.0 } else { 16.0 } * ui;
            text::push_rolling(
                out,
                &prev.to_string(),
                &count.to_string(),
                p,
                [box_cx, cy + 3.0 * ui],
                Style::new(h, ink, 0),
            );
            text::push(
                out,
                lane.label,
                [box_cx, cy - box_s * 0.3],
                Style::new(9.0 * ui, [ink[0], ink[1], ink[2], ink[3] * 0.7], 0),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Vec2;

    fn f(t: f64, keys: u32) -> Frame {
        Frame {
            t,
            pos: Vec2 { x: 0.0, y: 0.0 },
            keys,
        }
    }

    #[test]
    fn presses_per_lane_and_bpm() {
        // K1 (key bit 4 + mouse bit 1) twice, then mouse 2 once and held to the end.
        let frames = [
            f(0.0, 0),
            f(100.0, 5),
            f(150.0, 0),
            f(200.0, 1),
            f(250.0, 0),
            f(300.0, 2),
        ];
        let k = Keys::from_frames(&frames);
        assert_eq!(k.lanes[0].presses, vec![(100.0, 150.0), (200.0, 250.0)]);
        assert_eq!(k.lanes[1].presses, vec![(300.0, f64::INFINITY)]);
        assert_eq!(k.count(0, 199.0), 1);
        assert_eq!(k.count(0, 200.0), 2);
        // 3 presses within the last second → 3 per second → 45 BPM of 1/4 notes.
        assert_eq!(k.bpm(400.0, 1.0), 45);
    }
}
