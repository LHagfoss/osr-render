//! osu! pixels (512x384) → output pixels, stable-style layout.

use crate::parser::Vec2;

/// Stable shifts the playfield down by 8 osu! pixels from centre.
const Y_SHIFT_OSU_PX: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playfield {
    pub scale: f32,
    pub offset: Vec2,
}

impl Playfield {
    /// Playfield height is 80% of the screen height (osu! pixel = height / 480).
    pub fn new(width: u32, height: u32) -> Self {
        let scale = height as f32 / 480.0;
        let offset = Vec2::new(
            (width as f32 - 512.0 * scale) / 2.0,
            (height as f32 - 384.0 * scale) / 2.0 + Y_SHIFT_OSU_PX * scale,
        );
        Self { scale, offset }
    }

    /// Scaled by `zoom` about the playfield's centre.
    pub fn zoomed(self, zoom: f32) -> Self {
        let c = self.to_screen(Vec2::new(256.0, 192.0));
        let scale = self.scale * zoom;
        Self {
            scale,
            offset: Vec2::new(c.x - 256.0 * scale, c.y - 192.0 * scale),
        }
    }

    pub fn to_screen(self, p: Vec2) -> Vec2 {
        Vec2::new(
            self.offset.x + p.x * self.scale,
            self.offset.y + p.y * self.scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_hd() {
        let pf = Playfield::new(1920, 1080);
        assert_eq!(pf.scale, 2.25);
        assert_eq!(pf.to_screen(Vec2::new(0.0, 0.0)), Vec2::new(384.0, 126.0));
        assert_eq!(
            pf.to_screen(Vec2::new(512.0, 384.0)),
            Vec2::new(1536.0, 990.0)
        );
        assert_eq!(
            pf.to_screen(Vec2::new(256.0, 192.0)),
            Vec2::new(960.0, 558.0)
        );
    }

    #[test]
    fn hd720() {
        let pf = Playfield::new(1280, 720);
        assert_eq!(pf.scale, 1.5);
        assert_eq!(
            pf.to_screen(Vec2::new(256.0, 192.0)),
            Vec2::new(640.0, 372.0)
        );
    }
}
