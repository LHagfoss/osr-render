//! Where everything goes on screen, per aspect ratio. Each ratio is hand-placed:
//! landscape is the classic osu! layout, portrait (phone shorts) fits the
//! playfield to the width and puts stats in bands above and below it.

use super::playfield::Playfield;
use crate::parser::Vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aspect {
    Landscape,
    Portrait,
}

impl Aspect {
    pub fn of(width: u32, height: u32) -> Self {
        if height > width {
            Self::Portrait
        } else {
            Self::Landscape
        }
    }
}

/// Anchors in output pixels. `ui` is the HUD scale (1.0 = 768 px tall stable UI).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub aspect: Aspect,
    pub pf: Playfield,
    pub ui: f32,
    /// Combo text: left edge, vertical centre.
    pub combo: [f32; 2],
    /// Score / accuracy / pp column: right edge, top.
    pub stats: [f32; 2],
    /// 300/100/50/miss row: right edge, vertical centre.
    pub counts: [f32; 2],
    /// Hit error bar centre.
    pub hit_error: [f32; 2],
    /// Key overlay: right edge, vertical centre.
    pub keys: [f32; 2],
    /// Map title block (portrait only): left edge, top.
    pub info: Option<[f32; 2]>,
    /// Map card (landscape only): right edge, bottom.
    pub map_card: Option<[f32; 2]>,
    /// Portrait only: darken outside this vertical span (playfield top, bottom).
    pub dim_outside: Option<[f32; 2]>,
    /// Face cam box `[x, y, w, h]` (4:3, even px) when one is shown.
    pub facecam: Option<[f32; 4]>,
}

impl Layout {
    pub fn new(width: u32, height: u32) -> Self {
        match Aspect::of(width, height) {
            Aspect::Landscape => Self::landscape(width, height),
            Aspect::Portrait => Self::portrait(width, height),
        }
    }

    fn landscape(width: u32, height: u32) -> Self {
        let (w, h) = (width as f32, height as f32);
        let ui = h / 768.0;
        let m = 14.0 * ui;
        Self {
            aspect: Aspect::Landscape,
            pf: Playfield::new(width, height),
            ui,
            combo: [m, h - m - 44.0 * ui / 2.0],
            stats: [w - m, m],
            counts: [w - m, h - m - 17.0 * ui / 2.0],
            hit_error: [w / 2.0, h - 26.0 * ui],
            keys: [w - m, h / 2.0],
            info: None,
            map_card: Some([w - m, h - m]),
            dim_outside: None,
            facecam: None,
        }
    }

    /// Phone layout. TikTok covers roughly the top 7%, the bottom 20% (caption)
    /// and a right-hand column of buttons, so stats sit just outside the
    /// playfield and above the caption area.
    fn portrait(width: u32, height: u32) -> Self {
        let (w, h) = (width as f32, height as f32);
        let ui = w / 640.0;
        let m = 14.0 * ui;
        // 512 osu! px plus room for circles on the edges.
        let scale = w / 576.0;
        let pf_h = 384.0 * scale;
        let pf_top = h * 0.43 - pf_h / 2.0;
        let pf_bottom = pf_top + pf_h;
        let pf = Playfield {
            scale,
            offset: Vec2::new((w - 512.0 * scale) / 2.0, pf_top),
        };
        // Circles reach past the playfield edge by their radius (~40 osu! px
        // at CS 3-4), so the stat rows start below that.
        let below = pf_bottom + 40.0 * scale;
        let row = |n: f32| below + (30.0 + 46.0 * n) * ui;
        Self {
            aspect: Aspect::Portrait,
            pf,
            ui,
            hit_error: [w / 2.0, row(0.0)],
            combo: [m, row(1.0)],
            // Right-hand stats end before TikTok's button column.
            counts: [w * BUTTONS_X - m, row(1.0)],
            keys: [w * BUTTONS_X - m, row(2.0)],
            stats: [w - m, h * 0.075],
            info: Some([m, h * 0.075]),
            map_card: None,
            dim_outside: Some([pf_top, pf_bottom]),
            facecam: None,
        }
    }

    /// Make room for a 4:3 face cam. Portrait: the top-left corner, from
    /// below TikTok's tabs to where circles on the playfield's top edge can
    /// reach; the map info moves right of it. Landscape: the empty column
    /// left of the playfield, a little above the middle.
    pub fn with_facecam(mut self, width: u32, height: u32) -> Self {
        let (w, h) = (width as f32, height as f32);
        let m = 14.0 * self.ui;
        let even = |v: f32| (v / 2.0).floor() * 2.0;
        let [x, y, cw, ch] = match self.aspect {
            Aspect::Portrait => {
                let top = h * 0.075;
                let bottom = self.pf.offset.y - 40.0 * self.pf.scale;
                let ch = even(bottom - top);
                [m, top, even(ch * 4.0 / 3.0), ch]
            }
            Aspect::Landscape => {
                let cw = even((self.pf.offset.x - 2.0 * m).min(w * 0.25));
                let ch = even(cw * 3.0 / 4.0);
                [m, h * 0.42 - ch / 2.0, cw, ch]
            }
        };
        let (x, y) = (x.round(), y.round());
        self.facecam = Some([x, y, cw, ch]);
        if let Some(info) = &mut self.info {
            info[0] = x + cw + m;
        }
        self
    }
}

/// TikTok's button column starts at this fraction of the width (9:16).
pub const BUTTONS_X: f32 = 0.87;

/// Areas TikTok's own UI covers on a 9:16 video, `[x, y, w, h]` in output px:
/// the top tabs, the caption and music bar, and the right-hand button column.
/// Approximate; used by `--safe-zones` to check a layout by eye.
pub fn tiktok_covered(width: u32, height: u32) -> [[f32; 4]; 3] {
    let (w, h) = (width as f32, height as f32);
    [
        [0.0, 0.0, w, h * 0.07],
        [0.0, h * 0.8, w, h * 0.2],
        [w * BUTTONS_X, h * 0.4, w * (1.0 - BUTTONS_X), h * 0.4],
    ]
}

/// Where the 16:9 map card sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MapCardPos {
    /// Top centre, between the player badge and the score.
    #[default]
    TopCenter,
    /// Top-left, with the player badge under it.
    TopLeft,
    /// Bottom-right, under the 300/100/50/miss row.
    BottomRight,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landscape_keeps_the_classic_playfield() {
        let l = Layout::new(1920, 1080);
        assert_eq!(l.aspect, Aspect::Landscape);
        assert_eq!(l.pf, Playfield::new(1920, 1080));
        assert_eq!(l.ui, 1080.0 / 768.0);
    }

    #[test]
    fn portrait_fits_the_playfield_to_the_width() {
        let l = Layout::new(1080, 1920);
        assert_eq!(l.aspect, Aspect::Portrait);
        let right = l.pf.offset.x + 512.0 * l.pf.scale;
        assert!(l.pf.offset.x > 0.0 && right < 1080.0);
        let bottom = l.pf.offset.y + 384.0 * l.pf.scale;
        assert!(l.hit_error[1] > bottom && l.keys[1] < 1920.0 * 0.8);
        // Right-hand stats stay left of the button column.
        assert!(l.counts[0] < 1080.0 * BUTTONS_X && l.keys[0] < 1080.0 * BUTTONS_X);
    }

    #[test]
    fn facecam_fits_beside_the_info_and_above_the_circles() {
        let l = Layout::new(1080, 1920).with_facecam(1080, 1920);
        let [x, y, w, h] = l.facecam.unwrap();
        assert!(y >= 1920.0 * 0.07, "under TikTok's tabs");
        assert!(y + h <= l.pf.offset.y - 40.0 * l.pf.scale + 1.0);
        assert!(h >= 200.0 && w % 2.0 == 0.0 && h % 2.0 == 0.0);
        assert_eq!((w / h * 3.0).round(), 4.0);
        assert!(l.info.unwrap()[0] > x + w);
        let land = Layout::new(1920, 1080).with_facecam(1920, 1080);
        let [x, _, w, _] = land.facecam.unwrap();
        assert!(x + w < land.pf.offset.x, "left of the playfield");
    }
}
