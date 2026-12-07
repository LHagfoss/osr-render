//! Hit error bar (bottom centre): the 300/100/50 windows as coloured bands, a tick
//! per hit at its timing offset (fading over a few seconds), a marker at the
//! recent average, and the unstable rate (UR) above it.
//!
//! Offsets and UR are in real milliseconds (map offset / clock rate), as lazer shows.

use super::judge::{EventKind, Hit, Judgements, Windows};
use super::keys::shape;
use super::text::{self, Style};
use super::{Scene, Sprite};
use crate::parser::{HitObject, ObjectKind};

/// How long a tick stays visible (real ms).
const TICK_MS: f64 = 6000.0;
/// Hits averaged for the marker.
const MARKER_HITS: usize = 20;

#[derive(Clone, Debug, Default)]
pub struct HitErrors {
    /// (map time of the hit, offset in real ms, result), in time order.
    pub hits: Vec<(f64, f64, Hit)>,
    /// Just the hit times (for rolling the UR readout).
    hits_t: Vec<f64>,
    /// Prefix sums of offset and offset² for O(1) UR.
    sum: Vec<f64>,
    sum_sq: Vec<f64>,
}

impl HitErrors {
    pub fn new(objects: &[HitObject], j: &Judgements, rate: f64) -> Self {
        let hits: Vec<(f64, f64, Hit)> = j
            .events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::Object(h)
                    if h != Hit::Miss
                        && matches!(
                            objects[e.obj].kind,
                            ObjectKind::Circle | ObjectKind::Slider { .. }
                        ) =>
                {
                    Some((e.t, (e.t - objects[e.obj].t) / rate, h))
                }
                _ => None,
            })
            .collect();
        let (mut sum, mut sum_sq) = (vec![0.0], vec![0.0]);
        for &(_, o, _) in &hits {
            sum.push(sum.last().unwrap() + o);
            sum_sq.push(sum_sq.last().unwrap() + o * o);
        }
        let hits_t = hits.iter().map(|h| h.0).collect();
        Self {
            hits,
            hits_t,
            sum,
            sum_sq,
        }
    }

    /// Number of hits at or before `t`.
    fn count(&self, t: f64) -> usize {
        self.hits.partition_point(|h| h.0 <= t)
    }

    /// Unstable rate after the first `n` hits: 10 × standard deviation (real ms).
    pub fn ur(&self, n: usize) -> f64 {
        if n < 2 {
            return 0.0;
        }
        let mean = self.sum[n] / n as f64;
        let var = (self.sum_sq[n] / n as f64 - mean * mean).max(0.0);
        var.sqrt() * 10.0
    }
}

pub fn hit_color(h: Hit) -> [f32; 3] {
    match h {
        Hit::Great => [0.4, 0.75, 1.0],
        Hit::Ok => [0.5, 0.88, 0.35],
        Hit::Meh => [0.95, 0.75, 0.3],
        Hit::Miss => [1.0, 0.3, 0.3],
    }
}

impl Scene {
    pub(super) fn draw_hit_error(&self, out: &mut Vec<Sprite>, t: f64, alpha: f32) {
        if !self.look.hit_error || alpha <= 0.0 {
            return;
        }
        let ui = self.ui;
        let rate = self.mods.clock_rate;
        let w = Windows::new(self.map.od);
        let half_w = 150.0 * ui;
        let per_ms = half_w / (w.meh / rate) as f32;
        let cx = self.width / 2.0;
        let cy = self.height - 26.0 * ui;
        let a = |x: f32| x * alpha;
        for (win, h) in [(w.meh, Hit::Meh), (w.ok, Hit::Ok), (w.great, Hit::Great)] {
            let c = hit_color(h);
            let hw = (win / rate) as f32 * per_ms;
            out.push(shape(
                [cx, cy],
                [hw, 3.0 * ui],
                3.0 * ui,
                0.0,
                [c[0], c[1], c[2], a(0.6)],
            ));
        }
        let e = &self.hit_errors;
        let n = e.count(t);
        let first = e.hits[..n].partition_point(|h| h.0 < t - TICK_MS * rate);
        for &(ht, off, h) in &e.hits[first..n] {
            let age = ((t - ht) / rate / TICK_MS) as f32;
            let c = hit_color(h);
            out.push(shape(
                [cx + off as f32 * per_ms, cy],
                [1.3 * ui, 11.0 * ui],
                1.0 * ui,
                0.0,
                [c[0], c[1], c[2], a(0.9 * (1.0 - age))],
            ));
        }
        out.push(shape(
            [cx, cy],
            [1.0 * ui, 14.0 * ui],
            1.0 * ui,
            0.0,
            [1.0, 1.0, 1.0, a(0.9)],
        ));
        if n > 0 {
            let k = n.saturating_sub(MARKER_HITS);
            let mean = (e.sum[n] - e.sum[k]) / (n - k) as f64;
            let mut m = shape(
                [cx + mean as f32 * per_ms, cy + 17.0 * ui],
                [4.0 * ui, 4.0 * ui],
                1.0 * ui,
                0.0,
                [1.0, 1.0, 1.0, a(0.95)],
            );
            m.rot = std::f32::consts::FRAC_PI_4;
            out.push(m);
        }
        // UR above the bar, rolling when it changes.
        let (_, cur, p) = text::roll_state(&e.hits_t, t, text::ROLL_MS * rate);
        let ur_now = e.ur(cur.map_or(0, |c| c + 1));
        let ur_prev = e.ur(cur.unwrap_or(0));
        text::push_rolling(
            out,
            &format!("{ur_prev:.0}"),
            &format!("{ur_now:.0}"),
            p,
            [cx, cy - 30.0 * ui],
            Style::new(20.0 * ui, [1.0, 1.0, 1.0, a(0.95)], 0),
        );
        text::push(
            out,
            "UR",
            [cx, cy - 47.0 * ui],
            Style::new(10.0 * ui, [1.0, 1.0, 1.0, a(0.6)], 0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstable_rate_is_ten_times_std_dev() {
        let mut e = HitErrors {
            hits: vec![
                (0.0, -10.0, Hit::Great),
                (1.0, 10.0, Hit::Great),
                (2.0, -10.0, Hit::Great),
                (3.0, 10.0, Hit::Great),
            ],
            ..HitErrors::default()
        };
        e.sum = vec![0.0, -10.0, 0.0, -10.0, 0.0];
        e.sum_sq = vec![0.0, 100.0, 200.0, 300.0, 400.0];
        assert!((e.ur(4) - 100.0).abs() < 1e-9);
        assert_eq!(e.ur(1), 0.0);
    }
}
