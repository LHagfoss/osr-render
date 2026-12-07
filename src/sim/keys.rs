//! Key overlay on the right edge: per key (K1/K2; mouse buttons count as the
//! same keys, lazer replays only store those) a rounded line that turns white
//! while held, with its press count. Presses scroll left as rounded shapes as
//! tall as the key: a tap is a thin line, a hold stretches into a wider bar.

use super::text::{self, Style};
use super::{Scene, Sprite, kind};
use crate::parser::Frame;

/// Real milliseconds of history shown in a lane.
const HISTORY_MS: f64 = 900.0;

#[derive(Clone, Debug, Default)]
pub struct Lane {
    /// (down, up) in map time; `up` is +inf while still held at the end.
    pub presses: Vec<(f64, f64)>,
    /// Press start times (for the counter).
    pub downs: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Keys {
    pub lanes: Vec<Lane>,
}

impl Keys {
    pub fn from_frames(frames: &[Frame]) -> Self {
        // K1 = key 1 or mouse 1 (bits 4|1), K2 = key 2 or mouse 2 (bits 8|2).
        let lanes = [0b0101u32, 0b1010]
            .iter()
            .map(|&mask| {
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
                Lane { presses, downs }
            })
            .collect();
        Self { lanes }
    }

    /// Presses so far in `lane` (by map time).
    pub fn count(&self, lane: usize, t: f64) -> usize {
        self.lanes[lane].downs.partition_point(|&d| d <= t)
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
        let right = self.width - 14.0 * ui;
        // Columns, right to left: key line, count (right-aligned), press history.
        let half_w = 2.5 * ui;
        let half_h = 12.0 * ui;
        let line_x = right - half_w;
        let count_x = right - 14.0 * ui;
        let bars_end = right - 50.0 * ui;
        let lane_w = 200.0 * ui;
        let pitch = 34.0 * ui;
        let n = self.keys.lanes.len() as f32;
        let top = self.height / 2.0 - n * pitch / 2.0;
        let a = |x: f32| x * alpha;

        for (i, lane) in self.keys.lanes.iter().enumerate() {
            let cy = top + pitch / 2.0 + i as f32 * pitch;
            let held = lane.presses.iter().any(|&(d, u)| d <= t && t < u);
            // x = how long ago (real ms) mapped onto the lane, newest at the right.
            let x_of = |mt: f64| {
                let ago = ((t - mt) / rate).clamp(0.0, HISTORY_MS) as f32;
                bars_end - ago / HISTORY_MS as f32 * lane_w
            };
            let first = lane
                .presses
                .partition_point(|p| p.1 < t - HISTORY_MS * rate);
            for &(d, u) in &lane.presses[first..] {
                if d > t {
                    break;
                }
                // A tap is a line like the key; holding stretches it into a bar.
                // The left edge follows the press time from the first frame, so
                // a new press scrolls at once instead of waiting for the release.
                let left = x_of(d);
                let right_edge = x_of(u.min(t)).max(left + 2.0 * half_w);
                let w = right_edge - left;
                let mid = (left + right_edge) / 2.0;
                let fade = 1.0 - ((bars_end - mid) / lane_w).clamp(0.0, 1.0);
                out.push(shape(
                    [mid, cy],
                    [w / 2.0, half_h],
                    half_w,
                    0.0,
                    [1.0, 1.0, 1.0, a(0.85 * fade)],
                ));
            }
            out.push(shape(
                [line_x, cy],
                [half_w, half_h],
                half_w,
                0.0,
                [1.0, 1.0, 1.0, a(if held { 1.0 } else { 0.3 })],
            ));
            text::push(
                out,
                &self.keys.count(i, t).to_string(),
                [count_x, cy],
                Style::new(
                    13.0 * ui,
                    [1.0, 1.0, 1.0, a(if held { 1.0 } else { 0.75 })],
                    1,
                ),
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
    fn presses_per_lane() {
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
        assert_eq!(k.count(1, 400.0), 1);
    }
}
