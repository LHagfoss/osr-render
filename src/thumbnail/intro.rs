//! Map-only intro card shown before gameplay starts: beatmap artwork banner,
//! status and star rating badges, song/difficulty/mapper title, effective map
//! stats (CS, AR, OD, HP, BPM, length), total plays, and active mods.
//! Contains no play performance data (no player, score, acc, rank, or pp).

use super::assets::Assets;
use super::canvas::{Canvas, Color};
use super::{chip, dim, fit, mods};
use crate::sim::result::Part;
use crate::sim::text::grouped;

const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

/// Everything shown on the map intro card (map metadata + mod-adjusted stats).
pub struct IntroInfo<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub version: &'a str,
    pub creator: &'a str,
    pub status: Option<&'a str>,
    pub stars: Option<f64>,
    pub playcount: Option<u64>,
    pub cs: f32,
    pub ar: f64,
    pub od: f64,
    pub hp: f32,
    pub bpm: f64,
    pub length_ms: f64,
    pub objects: usize,
    pub mods: &'a str,
    pub clock_rate: f64,
    pub background: Option<&'a image::DynamicImage>,
    pub assets: &'a Assets,
}

/// Logical rect `[x, y, w, h]` of each intro layer (in 1280×720 coordinates).
pub fn rect(part: Part) -> [f32; 4] {
    match part {
        Part::IntroBanner => [84.0, 76.0, 1112.0, 276.0],
        Part::IntroTitle => [84.0, 356.0, 1112.0, 162.0],
        Part::IntroStats => [84.0, 522.0, 1112.0, 120.0],
        Part::IntroMeta => [84.0, 642.0, 1112.0, 68.0],
        _ => [0.0, 0.0, 1.0, 1.0],
    }
}

pub(super) fn portrait_rect(part: Part) -> [f32; 4] {
    match part {
        Part::IntroBanner => [0.0, 0.0, 720.0, 460.0],
        Part::IntroTitle => [0.0, 478.0, 720.0, 222.0],
        Part::IntroStats => [0.0, 710.0, 720.0, 216.0],
        Part::IntroMeta => [0.0, 940.0, 720.0, 112.0],
        _ => unreachable!(),
    }
}

/// osu!-inspired colour for a star rating.
fn star_color(stars: f64) -> (Color, Color) {
    let dark = [0.05, 0.06, 0.10, 1.0];
    let gold = [1.0, 0.85, 0.40, 1.0];
    if stars < 2.0 {
        ([0.31, 0.75, 1.0, 0.95], dark)
    } else if stars < 3.0 {
        ([0.49, 0.90, 0.35, 0.95], dark)
    } else if stars < 4.5 {
        ([0.97, 0.80, 0.25, 0.95], dark)
    } else if stars < 5.5 {
        ([1.0, 0.48, 0.38, 0.95], dark)
    } else if stars < 6.5 {
        ([0.96, 0.31, 0.56, 0.95], WHITE)
    } else if stars < 7.5 {
        ([0.55, 0.30, 0.88, 0.95], WHITE)
    } else {
        ([0.14, 0.13, 0.28, 0.96], gold)
    }
}

/// osu! beatmap status badge colour.
fn status_color(status: &str) -> Color {
    match status.to_ascii_lowercase().as_str() {
        "ranked" => [0.28, 0.76, 1.0, 0.92],
        "approved" => [0.46, 0.88, 0.36, 0.92],
        "qualified" => [0.26, 0.84, 0.68, 0.92],
        "loved" => [1.0, 0.38, 0.68, 0.92],
        _ => [0.45, 0.48, 0.56, 0.85],
    }
}

fn fmt_stat(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-4 {
        format!("{:.0}", r.round())
    } else {
        format!("{r:.1}")
    }
}

fn fmt_length(ms: f64) -> String {
    let secs = (ms / 1000.0).round().max(0.0) as u64;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Draw one intro layer onto `c` in logical 1280×720 coordinates.
fn draw_part(c: &mut Canvas, part: Part, info: &IntroInfo, portrait: bool) {
    let a = info.assets;
    let (left, width) = if portrait {
        (12.0, 696.0)
    } else {
        (96.0, 1088.0)
    };
    match part {
        Part::IntroBanner => {
            let (top, banner_h) = if portrait {
                (12.0, 436.0)
            } else {
                (88.0, 252.0)
            };
            let box_rect = [left, top, width, banner_h];
            match info.background {
                Some(bg) => c.rounded_image(bg, box_rect, 24.0),
                None => c.rounded_rect(box_rect, 24.0, [0.10, 0.11, 0.16, 0.85]),
            }
            // Status badge top-left inside the banner.
            if let Some(st) = info.status
                && !st.is_empty()
            {
                let label = st.to_ascii_uppercase();
                let col = status_color(st);
                let fg = if st.eq_ignore_ascii_case("loved") || st.eq_ignore_ascii_case("graveyard")
                {
                    WHITE
                } else {
                    [0.05, 0.06, 0.10, 1.0]
                };
                chip(
                    c,
                    &a.heavy,
                    &label,
                    [left + 22.0, top + 22.0, 38.0],
                    col,
                    fg,
                );
            }
            // Star rating badge top-right inside the banner.
            if let Some(st) = info.stars {
                let label = format!("\u{2605} {st:.2}");
                let (bg, fg) = star_color(st);
                let h = 44.0;
                let px = h * 0.56;
                let w = a.heavy.width(&label, px) + h * 0.75;
                let x = left + width - 22.0 - w;
                let y = top + 20.0;
                c.rounded_rect([x, y, w, h], h * 0.28, bg);
                c.text(
                    &a.heavy,
                    &label,
                    [x + w / 2.0, y + h * 0.5 + px * 0.36],
                    px,
                    fg,
                    0,
                );
            }
        }
        Part::IntroTitle => {
            let [artist_y, title_y, diff_y, mapper_y] = if portrait {
                [514.0, 586.0, 634.0, 678.0]
            } else {
                [394.0, 456.0, 498.0, 498.0]
            };
            let artist = fit(&a.body, info.artist, 28.0, width);
            c.shadowed(&a.body, &artist, [left, artist_y], 28.0, dim(0.76), -1);
            let title = fit(&a.heavy, info.title, 56.0, width);
            c.shadowed(&a.heavy, &title, [left, title_y], 56.0, WHITE, -1);
            let diff = format!("[{}]", info.version);
            let diff_fit = fit(
                &a.heavy,
                &diff,
                28.0,
                if portrait { width } else { width * 0.62 },
            );
            c.shadowed(&a.heavy, &diff_fit, [left, diff_y], 28.0, dim(0.92), -1);
            if !info.creator.is_empty() {
                let dx = if portrait {
                    left
                } else {
                    left + a.heavy.width(&diff_fit, 28.0) + 16.0
                };
                let rem = (left + width - dx).max(120.0);
                let mapper = fit(&a.body, &format!("mapped by {}", info.creator), 26.0, rem);
                c.shadowed(&a.body, &mapper, [dx, mapper_y], 26.0, dim(0.65), -1);
            }
        }
        Part::IntroStats => {
            let (x, y, h, columns) = if portrait {
                (left, 714.0, 208.0, 3)
            } else {
                (left, 528.0, 106.0, 6)
            };
            c.rounded_rect([x, y, width, h], 20.0, [0.03, 0.04, 0.07, 0.60]);
            // Subtle top highlight line.
            c.rounded_rect([x + 20.0, y + 1.0, width - 40.0, 1.5], 1.0, dim(0.12));

            let items: [(&str, String, Color); 6] = [
                ("CS", fmt_stat(info.cs as f64), [0.40, 0.80, 1.0, 0.95]),
                ("AR", fmt_stat(info.ar), [1.0, 0.78, 0.30, 0.95]),
                ("OD", fmt_stat(info.od), [0.48, 0.90, 0.54, 0.95]),
                ("HP", fmt_stat(info.hp as f64), [1.0, 0.45, 0.55, 0.95]),
                (
                    "BPM",
                    if info.bpm > 0.0 {
                        format!("{:.0}", info.bpm.round())
                    } else {
                        "-".into()
                    },
                    [0.72, 0.56, 1.0, 0.95],
                ),
                ("LENGTH", fmt_length(info.length_ms), dim(0.75)),
            ];
            let cell = width / columns as f32;
            if portrait {
                c.rounded_rect([x + 20.0, y + 104.0, width - 40.0, 1.5], 1.0, dim(0.12));
            }
            for (i, (label, val, accent)) in items.iter().enumerate() {
                let col = i % columns;
                let y = y + (i / columns) as f32 * 104.0;
                let cx = x + cell * (col as f32 + 0.5);
                c.text(&a.heavy, label, [cx, y + 34.0], 20.0, *accent, 0);
                c.shadowed(&a.heavy, val, [cx, y + 84.0], 40.0, WHITE, 0);
                if col > 0 {
                    let sx = x + cell * col as f32;
                    c.rounded_rect([sx - 0.75, y + 22.0, 1.5, 62.0], 1.0, dim(0.12));
                }
            }
        }
        Part::IntroMeta => {
            let (mut x, y, ch) = (left, if portrait { 946.0 } else { 650.0 }, 42.0);
            let pill_bg = [0.03, 0.04, 0.07, 0.55];
            if let Some(plays) = info.playcount {
                let label = format!("{} PLAYS", grouped(plays));
                x += chip(c, &a.heavy, &label, [x, y, ch], pill_bg, dim(0.92)) + 12.0;
            }
            if info.objects > 0 {
                let label = format!("{} OBJECTS", grouped(info.objects as u64));
                chip(c, &a.heavy, &label, [x, y, ch], pill_bg, dim(0.75));
            }
            // Active mods on the right, explaining any AR/BPM/star shift.
            let mlist = mods::split(info.mods);
            if !mlist.is_empty() {
                let mh = if portrait { 40.0 } else { 50.0 };
                let my = if portrait {
                    1002.0
                } else {
                    y + (ch - mh) / 2.0
                };
                // Measure total width by estimating each mod icon (~1.25 * mh + 6 gap; speed tab wider).
                let est = |m: &str| {
                    mh * if mods::extended(m, info.clock_rate).is_some() {
                        1.65
                    } else {
                        1.0
                    }
                };
                let total_w: f32 =
                    mlist.iter().map(|m| est(m)).sum::<f32>() + 6.0 * (mlist.len() - 1) as f32;
                let mut mx = if portrait {
                    left
                } else {
                    left + width - total_w
                };
                for m in &mlist {
                    mx += mods::draw(c, a, m, info.clock_rate, [mx, my], mh) + 6.0;
                }
            }
        }
        _ => {}
    }
}

/// Draw each intro layer onto its own transparent canvas at `k` output px per logical px.
pub fn layers(info: &IntroInfo, k: f32, portrait: bool) -> Vec<(Part, Canvas)> {
    Part::INTRO
        .iter()
        .map(|&part| {
            let mut c = Canvas::new(
                if portrait {
                    portrait_rect(part)
                } else {
                    rect(part)
                },
                k,
            );
            draw_part(&mut c, part, info, portrait);
            (part, c)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_stats_and_builds_layers() {
        assert_eq!(fmt_stat(4.0), "4");
        assert_eq!(fmt_stat(10.333), "10.3");
        assert_eq!(fmt_length(89_000.0), "1:29");
        assert_eq!(fmt_length(5_000.0), "0:05");
        let assets = Assets::system();
        let info = IntroInfo {
            artist: "Artist",
            title: "Title",
            version: "Extra",
            creator: "Mapper",
            status: Some("ranked"),
            stars: Some(7.84),
            playcount: Some(1_073_948),
            cs: 4.0,
            ar: 10.33,
            od: 9.78,
            hp: 6.0,
            bpm: 270.0,
            length_ms: 89_000.0,
            objects: 512,
            mods: "HDDT",
            clock_rate: 1.5,
            background: None,
            assets: &assets,
        };
        let l = layers(&info, 1.5, false);
        assert_eq!(l.len(), 4);
        assert_eq!(l[0].0, Part::IntroBanner);
    }
}
