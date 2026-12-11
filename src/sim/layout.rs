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

/// Whose app the 9:16 HUD has to stay clear of (preset `[hud] safe_area`).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SafeArea {
    /// TikTok: tall phones crop the sides; tabs, caption and buttons cover the rest.
    #[default]
    Tiktok,
    /// YouTube Shorts: also watched uncropped on computers, so the stats under
    /// the playfield sit in one centred block.
    Youtube,
}

/// How far `[look] playfield_zoom` may go.
pub const ZOOM_RANGE: [f32; 2] = [0.5, 1.0];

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
        Self::with(width, height, SafeArea::default(), 1.0)
    }

    /// `zoom` scales the playfield about its centre (below 1 = zoomed out).
    pub fn with(width: u32, height: u32, safe: SafeArea, zoom: f32) -> Self {
        let zoom = zoom.clamp(ZOOM_RANGE[0], ZOOM_RANGE[1]);
        match Aspect::of(width, height) {
            Aspect::Landscape => {
                let mut l = Self::landscape(width, height);
                l.pf = l.pf.zoomed(zoom);
                l
            }
            Aspect::Portrait => Self::portrait(width, height, safe, zoom),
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

    /// Phone layout. Everything stays inside [`SAFE`]: TikTok zooms 9:16
    /// to fill taller phones (cutting the sides) and covers the top tabs, the
    /// caption and a right-hand column of buttons, so stats sit just outside
    /// the playfield and above the caption area.
    fn portrait(width: u32, height: u32, safe: SafeArea, zoom: f32) -> Self {
        let (w, h) = (width as f32, height as f32);
        let ui = w / 640.0;
        let m = 14.0 * ui;
        // Side margin: inside the zoom crop, plus the usual gap.
        let mx = w * SAFE.side + m;
        // 512 osu! px plus room for circles on the edges.
        let scale = w / 576.0 * zoom;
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
        // Right-hand stats end before the button column.
        let right = w * BUTTONS_X - m;
        let (left, top) = match safe {
            SafeArea::Tiktok => (mx, h * SAFE.top),
            SafeArea::Youtube => (w - right, h * YT_TOP),
        };
        Self {
            aspect: Aspect::Portrait,
            pf,
            ui,
            hit_error: [w / 2.0, row(0.0)],
            combo: [left, row(1.0)],
            counts: [right, row(1.0)],
            keys: [right, row(2.0)],
            stats: [w - mx, top],
            info: Some([mx, top]),
            map_card: None,
            dim_outside: Some([pf_top, pf_bottom]),
            facecam: None,
        }
    }

    /// Make room for a face cam `shape` times as wide as tall. Portrait: the top-left corner, from
    /// below TikTok's tabs to where circles on the playfield's top edge can
    /// reach; the map info moves right of it. Landscape: the empty column
    /// left of the playfield, a little above the middle.
    pub fn with_facecam(mut self, width: u32, height: u32, shape: f32) -> Self {
        let (w, h) = (width as f32, height as f32);
        let m = 14.0 * self.ui;
        let even = |v: f32| (v / 2.0).floor() * 2.0;
        let [x, y, cw, ch] = match self.aspect {
            Aspect::Portrait => {
                let top = h * SAFE.top;
                let bottom = self.pf.offset.y - 40.0 * self.pf.scale;
                let ch = even(bottom - top);
                [w * SAFE.side + m, top, even(ch * shape), ch]
            }
            Aspect::Landscape => {
                // A little into the playfield, whose very edge is rarely used.
                let cw = even((self.pf.offset.x - m + 10.0 * self.pf.scale).min(w * 0.25));
                let ch = even(cw / shape);
                [m, h * 0.42 - ch / 2.0, cw, ch]
            }
        };
        let (x, y) = (x.ceil(), y.ceil());
        self.facecam = Some([x, y, cw, ch]);
        if let Some(info) = &mut self.info {
            info[0] = x + cw + m;
        }
        self
    }
}

/// What TikTok hides of a 9:16 video, as fractions of its width/height.
/// Measured on an iPhone 16 Pro Max (2026-12-09): the feed zooms the video
/// to fill the area above the tab bar, cutting ~5% off each side; the tabs
/// reach ~11% down, the caption starts at ~85%, and the button column
/// starts at ~85% of the width between 40% and 85% of the height.
pub struct Safe {
    pub side: f32,
    pub top: f32,
    pub caption: f32,
}

pub const SAFE: Safe = Safe {
    side: 0.06,
    top: 0.12,
    caption: 0.82,
};

/// Top of the HUD on a YouTube Short: YouTube has no tab row, only small icons
/// in the corner, so it starts higher than on TikTok.
pub const YT_TOP: f32 = 0.09;

/// TikTok's button column starts at this fraction of the width (9:16 video,
/// zoom crop included).
pub const BUTTONS_X: f32 = 0.83;

/// Areas TikTok's own UI covers on a 9:16 video, `[x, y, w, h]` in output px:
/// the zoom crop on both sides, the top tabs, the caption and music bar, and
/// the right-hand button column. Used by `--safe-zones` to check a layout.
pub fn tiktok_covered(width: u32, height: u32) -> [[f32; 4]; 5] {
    let (w, h) = (width as f32, height as f32);
    [
        [0.0, 0.0, w * SAFE.side, h],
        [w * (1.0 - SAFE.side), 0.0, w * SAFE.side, h],
        [0.0, 0.0, w, h * SAFE.top],
        [0.0, h * SAFE.caption, w, h * (1.0 - SAFE.caption)],
        [w * BUTTONS_X, h * 0.4, w * (1.0 - BUTTONS_X), h * 0.45],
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
        assert!(l.hit_error[1] > bottom && l.keys[1] < 1920.0 * SAFE.caption);
        // Right-hand stats stay left of the button column.
        assert!(l.counts[0] < 1080.0 * BUTTONS_X && l.keys[0] < 1080.0 * BUTTONS_X);
        // Nothing in the zoom crop or under the tabs.
        let (left, right) = (1080.0 * SAFE.side, 1080.0 * (1.0 - SAFE.side));
        assert!(l.combo[0] > left && l.info.unwrap()[0] > left && l.stats[0] < right);
        assert!(l.stats[1] >= 1920.0 * SAFE.top && l.info.unwrap()[1] >= 1920.0 * SAFE.top);
    }

    #[test]
    fn zoom_shrinks_the_playfield_about_its_centre() {
        for (w, h) in [(1080, 1920), (1920, 1080)] {
            let (a, b) = (
                Layout::new(w, h).pf,
                Layout::with(w, h, SafeArea::Tiktok, 0.9).pf,
            );
            assert!((b.scale - a.scale * 0.9).abs() < 1e-4);
            let mid = Vec2::new(256.0, 192.0);
            let (pa, pb) = (a.to_screen(mid), b.to_screen(mid));
            assert!((pa.x - pb.x).abs() < 0.1 && (pa.y - pb.y).abs() < 0.1);
        }
        // Out of range values are clamped.
        assert_eq!(
            Layout::with(1920, 1080, SafeArea::Tiktok, 3.0).pf,
            Playfield::new(1920, 1080)
        );
    }

    #[test]
    fn youtube_stats_are_centred() {
        let l = Layout::with(1080, 1920, SafeArea::Youtube, 0.9);
        assert!((l.combo[0] - (1080.0 - l.keys[0])).abs() < 0.1);
        assert!(l.keys[0] < 1080.0 * BUTTONS_X);
        assert!(l.info.unwrap()[1] < 1920.0 * SAFE.top);
    }

    #[test]
    fn facecam_fits_beside_the_info_and_above_the_circles() {
        let l = Layout::new(1080, 1920).with_facecam(1080, 1920, 1.5);
        let [x, y, w, h] = l.facecam.unwrap();
        assert!(y >= 1920.0 * SAFE.top, "under TikTok's tabs");
        assert!(x >= 1080.0 * SAFE.side, "inside the zoom crop");
        assert!(y + h <= l.pf.offset.y - 40.0 * l.pf.scale + 1.0);
        assert!(h >= 150.0 && w % 2.0 == 0.0 && h % 2.0 == 0.0);
        assert!((w / h - 1.5).abs() < 0.02);
        assert!(l.info.unwrap()[0] > x + w);
        let land = Layout::new(1920, 1080).with_facecam(1920, 1080, 1.5);
        let [x, _, w, _] = land.facecam.unwrap();
        assert!(
            x + w < land.pf.offset.x + 12.0 * land.pf.scale,
            "left of the playfield"
        );
    }
}
