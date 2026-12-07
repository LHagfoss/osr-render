//! Beatmap (.osu) and replay (.osr) loading, normalized to map time in ms and osu! pixels.

pub mod beatmap;
pub mod mods;
pub mod replay;

pub use beatmap::{Beatmap, HitObject, ObjectKind, Sample};
pub use mods::Mods;
pub use replay::{Frame, Replay};

/// A point in osu! pixels (playfield is 512x384).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    pub fn dist(self, other: Self) -> f32 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}
