//! Map-relative HUD timing. Clip bounds and replay padding do not affect it.

use super::{Scene, Sprite, keys::shape, kind, layout::Aspect, text::Style};
use crate::{
    config::preset::{ProgressMode, ProgressTime},
    font,
    parser::HitObject,
    skin::tex,
};

#[derive(Clone, Copy)]
pub(super) struct Span {
    start: f64,
    end: f64,
}

impl Span {
    pub(super) fn from_objects(objects: &[HitObject]) -> Option<Self> {
        let start = objects.first()?.t;
        let end = objects.iter().map(|o| o.end_t).fold(start, f64::max);
        Some(Self { start, end })
    }

    fn sample(self, t: f64, rate: f64) -> (f32, f64, f64) {
        let total = (self.end - self.start) / (1000.0 * rate);
        let elapsed = (t.clamp(self.start, self.end) - self.start) / (1000.0 * rate);
        let fraction = if total > 0.0 {
            (elapsed / total) as f32
        } else if t >= self.start {
            1.0
        } else {
            0.0
        };
        (fraction, elapsed, total)
    }
}

fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Scene {
    pub(super) fn draw_progress(
        &self,
        out: &mut Vec<Sprite>,
        t: f64,
        alpha: f32,
        stats_y: f32,
        accuracy_pie: Option<[f32; 2]>,
    ) {
        let mode = self.look.progress;
        if mode == ProgressMode::Off {
            return;
        }
        let Some(span) = self.progress_span else {
            return;
        };
        let (fraction, elapsed, total) = span.sample(t, self.mods.clock_rate);
        let label = match self.look.progress_time {
            ProgressTime::Off => None,
            ProgressTime::Left => Some(format!("-{}", clock((total - elapsed).ceil()))),
            ProgressTime::Elapsed => Some(format!("{} / {}", clock(elapsed), clock(total))),
        };
        let [r, g, b] = self
            .skin
            .as_ref()
            .and_then(|skin| skin.ini.combo_colors.first())
            .copied()
            .unwrap_or([255, 255, 255])
            .map(|c| f32::from(c) / 255.0);
        let fill = [r, g, b, alpha];
        let track = [0.45, 0.45, 0.45, 0.75 * alpha];
        let ui = self.ui;
        let label_at = match mode {
            ProgressMode::Off => return,
            ProgressMode::Pie => {
                let radius = 7.0 * ui;
                let center =
                    accuracy_pie.unwrap_or([self.layout.stats[0] - radius, stats_y + 10.0 * ui]);
                out.push(shape(center, [radius; 2], radius, 0.0, track));
                if fraction > 0.0 {
                    out.push(
                        Sprite::circle(kind::SECTOR, center, radius, fill)
                            .with_params([fraction, 0.0, 0.0, 0.0]),
                    );
                }
                [center[0] - radius - 6.0 * ui, center[1]]
            }
            ProgressMode::Bar => {
                let portrait = self.layout.aspect == Aspect::Portrait;
                let y = if portrait {
                    self.height * 0.797
                } else {
                    self.height - 5.0 * ui
                };
                let end = if portrait {
                    self.layout.counts[0]
                } else {
                    self.layout.stats[0]
                };
                let start = self.layout.combo[0];
                let width = end - start;
                let radius = 2.0 * ui;
                out.push(shape(
                    [start + width / 2.0, y],
                    [width / 2.0, radius],
                    radius,
                    0.0,
                    track,
                ));
                let filled = width * fraction / 2.0;
                if filled > 0.0 {
                    out.push(shape(
                        [start + filled, y],
                        [filled, radius],
                        radius,
                        0.0,
                        fill,
                    ));
                }
                let label_x = self.width * if portrait { 0.35 } else { 0.72 };
                [label_x, y - 10.0 * ui]
            }
        };
        if let Some(label) = label {
            self.progress_label(out, &label, label_at, alpha);
        }
    }

    fn progress_label(&self, out: &mut Vec<Sprite>, label: &str, [mut x, y]: [f32; 2], alpha: f32) {
        let label_style = Style::new(14.0, [1.0, 1.0, 1.0, alpha], 1);
        let Some(skin) = self.skin.as_ref() else {
            self.hud_text(out, label, [x, y], label_style);
            return;
        };
        let height = 14.0 * self.ui;
        let digit_height = (tex::SCORE..tex::SCORE + 10)
            .filter_map(|slot| self.region(slot).map(|r| r.size[1]))
            .fold(0.0, f32::max);
        if digit_height <= 0.0 {
            self.hud_text(out, label, [x, y], label_style);
            return;
        }
        let scale = height / digit_height;
        // Many skins omit time punctuation. Use the HUD font for missing glyphs.
        for glyph in label.chars().rev() {
            let region = tex::SCORE_GLYPHS
                .find(glyph)
                .and_then(|i| self.region(tex::SCORE + i).map(|r| (tex::SCORE + i, r)));
            if let Some((slot, region)) = region {
                let width = region.size[0] * scale;
                let cy = y + (height - region.size[1] * scale) / 2.0;
                out.extend(self.tex(
                    slot,
                    [x - width / 2.0, cy],
                    scale,
                    [1.0, 1.0, 1.0, alpha],
                    0.0,
                ));
                x -= (width - skin.ini.score_overlap * scale).max(width * 0.25);
            } else {
                let mut buffer = [0; 4];
                let text = glyph.encode_utf8(&mut buffer);
                self.hud_text(out, text, [x, y], label_style);
                x -= font::get().width(text, height);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_uses_map_bounds_and_real_seconds() {
        let span = Span {
            start: 2000.0,
            end: 14000.0,
        };
        for (t, rate, expected) in [
            (0.0, 1.0, (0.0, 0.0, 12.0)),
            (8000.0, 1.0, (0.5, 6.0, 12.0)),
            (14000.0, 1.0, (1.0, 12.0, 12.0)),
            (16000.0, 1.0, (1.0, 12.0, 12.0)),
            (8000.0, 1.5, (0.5, 4.0, 8.0)),
        ] {
            assert_eq!(span.sample(t, rate), expected);
        }
        let point = Span {
            start: 2000.0,
            end: 2000.0,
        };
        assert_eq!(point.sample(1999.0, 1.0), (0.0, 0.0, 0.0));
        assert_eq!(point.sample(2000.0, 1.0), (1.0, 0.0, 0.0));
    }
}
