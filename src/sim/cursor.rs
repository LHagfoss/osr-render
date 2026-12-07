//! Cursor position at any time, interpolated between replay frames.

use crate::parser::{Frame, Vec2};

pub fn position_at(frames: &[Frame], t: f64) -> Vec2 {
    let i = frames.partition_point(|f| f.t <= t);
    match (i.checked_sub(1).and_then(|j| frames.get(j)), frames.get(i)) {
        (Some(a), Some(b)) if b.t > a.t => {
            let w = ((t - a.t) / (b.t - a.t)) as f32;
            a.pos.lerp(b.pos, w)
        }
        (Some(a), _) => a.pos,
        (None, Some(b)) => b.pos,
        (None, None) => Vec2::new(256.0, 192.0),
    }
}

pub fn keys_at(frames: &[Frame], t: f64) -> u32 {
    let i = frames.partition_point(|f| f.t <= t);
    i.checked_sub(1).map_or(0, |j| frames[j].keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(t: f64, x: f32) -> Frame {
        Frame {
            t,
            pos: Vec2::new(x, 0.0),
            keys: 0,
        }
    }

    #[test]
    fn interpolates_and_clamps() {
        let frames = [f(0.0, 0.0), f(10.0, 100.0), f(20.0, 100.0)];
        assert_eq!(position_at(&frames, -5.0).x, 0.0);
        assert_eq!(position_at(&frames, 5.0).x, 50.0);
        assert_eq!(position_at(&frames, 15.0).x, 100.0);
        assert_eq!(position_at(&frames, 99.0).x, 100.0);
    }
}
