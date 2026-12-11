//! Playfield transform, AR/CS math, stacking, judging, visibility and HUD.
//! Pure CPU: `Scene::draw(t)` returns sprites in output pixels, back to front.

pub mod cursor;
pub mod difficulty;
pub mod highlight;
mod hiterror;
pub mod hook;
mod hud;
pub mod intro;
pub mod judge;
pub mod keys;
pub mod layout;
mod objects;
pub mod playfield;
pub mod pp;
mod progress;
pub mod pulse;
pub mod result;
pub mod score;
pub mod stacking;
pub mod text;

use bytemuck::{Pod, Zeroable};

use crate::parser::{Beatmap, Frame, HitObject, Mods, ObjectKind, Vec2};
use crate::skin::{Ini, Region};
use difficulty::FADE_OUT;
use judge::Judgements;
use playfield::Playfield;

pub mod kind {
    pub const CIRCLE: u32 = 1;
    pub const APPROACH: u32 = 2;
    pub const CURSOR: u32 = 3;
    pub const TRAIL: u32 = 4;
    pub const SLIDER_BALL: u32 = 7;
    pub const SPINNER: u32 = 8;
    pub const GLYPH: u32 = 9;
    /// Blend the slider layer onto the frame; `color.a` is the slider's alpha.
    pub const COMPOSITE: u32 = 10;
    /// Reverse arrow; `params.xy` is the direction it points.
    pub const REVERSE: u32 = 11;
    /// Full-screen beatmap background; `color.rgb` is the brightness.
    pub const BACKGROUND: u32 = 12;
    /// Slider body disc drawn as a depth cone into the slider layer;
    /// `color.rgb` is the track colour, `params.rgb` the border colour.
    pub const SLIDER_BODY: u32 = 13;
    /// Skin texture: `params` is the atlas UV rect, `color` a multiplicative tint.
    pub const TEXTURE: u32 = 14;
    /// Rounded rectangle (or disc when the radius is half the size): `params.x` corner
    /// radius, `params.y` outline width (0 = filled).
    pub const SHAPE: u32 = 15;
    /// Result-card layer: `params` is the UV rect in the overlay texture
    /// (premultiplied), `color.a` its opacity.
    pub const OVERLAY: u32 = 16;
    /// Disc sector starting at twelve o’clock; params.x is the filled fraction.
    pub const SECTOR: u32 = 17;
}

/// How a frame's sprites are grouped into GPU passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawOp {
    /// Draw these sprites onto the frame.
    Sprites { start: u32, end: u32 },
    /// Draw body sprites `start..end` into the slider layer, then the composite sprite.
    Slider {
        start: u32,
        end: u32,
        composite: u32,
    },
}

#[derive(Clone, Debug, Default)]
pub struct DrawList {
    pub sprites: Vec<Sprite>,
    pub ops: Vec<DrawOp>,
}

impl DrawList {
    fn mark_sprites(&mut self, from: usize) {
        let end = self.sprites.len() as u32;
        let start = from as u32;
        if start == end {
            return;
        }
        if let Some(DrawOp::Sprites { end: e, .. }) = self.ops.last_mut()
            && *e == start
        {
            *e = end;
            return;
        }
        self.ops.push(DrawOp::Sprites { start, end });
    }
}

/// One SDF-shaded (or atlas-sampled) quad, in output pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Sprite {
    pub center: [f32; 2],
    /// Half extents; circular kinds use `half[0]` as the radius.
    pub half: [f32; 2],
    /// Straight (non-premultiplied) RGBA.
    pub color: [f32; 4],
    /// Kind-specific parameters (GLYPH: x = cell index, yz = clip band).
    pub params: [f32; 4],
    pub kind: u32,
    /// Rotation in radians (textures only).
    pub rot: f32,
    pub _pad: [u32; 2],
}

impl Sprite {
    pub fn circle(kind: u32, center: [f32; 2], r: f32, color: [f32; 4]) -> Self {
        Self {
            center,
            half: [r, r],
            color,
            params: [0.0; 4],
            kind,
            rot: 0.0,
            _pad: [0; 2],
        }
    }

    pub fn with_params(mut self, params: [f32; 4]) -> Self {
        self.params = params;
        self
    }
}

/// Append glyph sprites for `text` with height `h`. `align`: -1 left edge at `x`,
/// 0 centred on `x`, 1 right edge at `x`.
pub fn push_text_aligned(
    out: &mut Vec<Sprite>,
    text: &str,
    at: [f32; 2],
    h: f32,
    color: [f32; 4],
    align: i32,
) {
    text::push(out, text, at, text::Style::new(h, color, align));
}

/// Append glyph sprites for `text` centred on `center` with height `h`.
pub fn push_text(out: &mut Vec<Sprite>, text: &str, center: [f32; 2], h: f32, color: [f32; 4]) {
    push_text_aligned(out, text, center, h, color, 0);
}

/// Skin data the scene draws with (textures live in the renderer's atlas).
#[derive(Clone, Debug)]
pub struct SkinView {
    pub regions: Vec<Option<Region>>,
    pub ini: Ini,
}

/// What to draw besides the objects.
#[derive(Clone, Debug)]
pub struct Look {
    pub progress: crate::config::preset::ProgressMode,
    pub progress_time: crate::config::preset::ProgressTime,
    pub combo: bool,
    pub accuracy: bool,
    pub pp: bool,
    /// 300/100/50/miss popups.
    pub judgements: bool,
    /// Also show 300s (many skins leave them blank anyway).
    pub show_300: bool,
    /// Popup size multiplier.
    pub judgement_size: f32,
    /// Lazer total score above the accuracy.
    pub score: bool,
    /// Key overlay (presses, counts, tapping BPM).
    pub keys: bool,
    /// Hit error bar with UR.
    pub hit_error: bool,
    /// 16:9 map card.
    pub map_card: bool,
    pub map_card_pos: layout::MapCardPos,
    /// 16:9 dark gradients along the top and bottom edges.
    pub edge_shade: bool,
    /// Length of the map-stats intro before gameplay (real ms); 0 = none.
    pub intro_ms: f64,
    /// Length of the result screen (real ms); 0 = none.
    pub result_ms: f64,
    pub cursor_size: f32,
    /// Prefer the beatmap's combo colours over the skin's.
    pub beatmap_colors: bool,
    /// Zoom bump on each beat during kiai (`[edit] beat_pulse`).
    pub beat_pulse: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            progress: Default::default(),
            progress_time: Default::default(),
            combo: true,
            accuracy: true,
            pp: true,
            judgements: true,
            show_300: true,
            judgement_size: 0.5,
            score: true,
            keys: true,
            hit_error: true,
            map_card: true,
            map_card_pos: Default::default(),
            edge_shade: true,
            intro_ms: 0.0,
            result_ms: 0.0,
            cursor_size: 0.5,
            beatmap_colors: false,
            beat_pulse: false,
        }
    }
}

pub struct Scene {
    pub map: Beatmap,
    pub frames: Vec<Frame>,
    progress_span: Option<progress::Span>,
    pub mods: Mods,
    pub pf: Playfield,
    /// Output height / 768: the scale of skin UI elements (cursor, HUD).
    ui: f32,
    layout: layout::Layout,
    width: f32,
    height: f32,
    radius_osu: f32,
    preempt: f64,
    fade_in: f64,
    /// Per object: resampled slider body points in osu! px (empty for non-sliders).
    body: Vec<Vec<Vec2>>,
    pub background_dim: f32,
    pub has_background: bool,
    /// Background parallax amount (fraction of the screen); 0 = off.
    pub parallax: f32,
    pub judgements: Judgements,
    pub pp: pp::Timeline,
    /// Times of `pp` entries (for rolling).
    pub pp_t: Vec<f64>,
    /// Lazer score after each judgement event.
    pub score: Vec<u64>,
    /// Times of the judgement events (for rolling).
    event_t: Vec<f64>,
    keys: keys::Keys,
    hit_errors: hiterror::HitErrors,
    /// Shown after the replay when set (and `look.result_ms` > 0).
    pub result: Option<result::Summary>,
    /// Star rating with mods (shown in the portrait top band).
    pub stars: Option<f64>,
    /// pp for an SS on this map with these mods (the 16:9 map card).
    pub ss_pp: Option<f64>,
    /// Pre-drawn result card layers (empty = no card).
    pub card: Vec<result::CardPart>,
    /// Big headline numbers over the first seconds (`[edit] hook_text`).
    pub hook: Option<hook::HookText>,
    /// Lazer scoring (accuracy includes slider ticks and tails).
    pub lazer: bool,
    pub skin: Option<SkinView>,
    pub look: Look,
    colors: Vec<[f32; 3]>,
}

impl Scene {
    pub fn new(
        mut map: Beatmap,
        frames: Vec<Frame>,
        mods: Mods,
        lazer: bool,
        width: u32,
        height: u32,
    ) -> Self {
        let radius_osu = difficulty::radius(map.cs);
        let preempt = difficulty::preempt(map.ar);
        let heights = stacking::stack_heights(&map.objects, preempt, map.stack_leniency);
        stacking::apply(&mut map.objects, &heights, radius_osu);
        let spacing = (radius_osu * 0.2).max(1.0);
        let body = map
            .objects
            .iter()
            .map(|o| match &o.kind {
                ObjectKind::Slider { path, .. } => {
                    let n = (path.length() / spacing).ceil().max(1.0) as usize;
                    (0..=n)
                        .map(|i| path.position_at(i as f32 / n as f32))
                        .collect()
                }
                _ => Vec::new(),
            })
            .collect();
        let judgements = judge::judge(
            &map.objects,
            &frames,
            &judge::Params {
                radius: radius_osu,
                od: map.od,
                preempt,
            },
        );
        let mut scene = Self {
            preempt,
            fade_in: difficulty::fade_in(map.ar),
            radius_osu,
            body,
            pf: layout::Layout::new(width, height).pf,
            ui: layout::Layout::new(width, height).ui,
            layout: layout::Layout::new(width, height),
            width: width as f32,
            height: height as f32,
            progress_span: progress::Span::from_objects(&map.objects),
            map,
            frames,
            mods,
            background_dim: 0.8,
            has_background: false,
            parallax: 0.0,
            judgements,
            pp: Vec::new(),
            pp_t: Vec::new(),
            score: Vec::new(),
            event_t: Vec::new(),
            keys: keys::Keys::default(),
            hit_errors: hiterror::HitErrors::default(),
            result: None,
            stars: None,
            ss_pp: None,
            card: Vec::new(),
            hook: None,
            lazer,
            skin: None,
            look: Look::default(),
            colors: Vec::new(),
        };
        scene.event_t = scene.judgements.events.iter().map(|e| e.t).collect();
        scene.keys = keys::Keys::from_frames(&scene.frames);
        scene.hit_errors = hiterror::HitErrors::new(
            &scene.map.objects,
            &scene.judgements,
            mods_rate(&scene.mods),
        );
        scene.update_colors();
        scene
    }

    /// Use another layout (before `use_facecam`).
    pub fn set_layout(&mut self, layout: layout::Layout) {
        self.pf = layout.pf;
        self.ui = layout.ui;
        self.layout = layout;
    }

    pub fn layout(&self) -> &layout::Layout {
        &self.layout
    }

    /// Make room for a face cam; returns its box `[x, y, w, h]` in output px.
    pub fn use_facecam(&mut self, shape: f32) -> [f32; 4] {
        let (w, h) = (self.width as u32, self.height as u32);
        self.layout = self.layout.with_facecam(w, h, shape);
        self.layout.facecam.unwrap_or_default()
    }

    pub fn set_pp(&mut self, pp: pp::Timeline) {
        self.pp_t = pp.iter().map(|p| p.0).collect();
        self.pp = pp;
    }

    pub fn set_skin(&mut self, skin: Option<SkinView>, look: Look) {
        self.skin = skin;
        self.look = look;
        self.update_colors();
    }

    fn update_colors(&mut self) {
        let skin_colors = self
            .skin
            .as_ref()
            .map(|s| s.ini.combo_colors.clone())
            .filter(|c| !c.is_empty());
        let rgb = match skin_colors {
            Some(c) if !self.look.beatmap_colors => c,
            _ => self.map.combo_colors.clone(),
        };
        self.colors = rgb.iter().map(|c| rgb_f(*c)).collect();
    }

    /// First and last moments worth rendering (map time).
    pub fn time_range(&self) -> (f64, f64) {
        let start = self.intro_start().unwrap_or_else(|| self.gameplay_start());
        let last_obj = self.map.objects.iter().map(|o| o.end_t).fold(0.0, f64::max);
        let last_frame = self.frames.last().map_or(0.0, |f| f.t);
        let mut end = last_obj.max(last_frame) + 1000.0;
        if let (Some(rstart), true) = (self.result_start(), self.look.result_ms > 0.0) {
            end = rstart + self.look.result_ms * self.mods.clock_rate;
        }
        (start, end)
    }

    fn px(&self, p: Vec2) -> [f32; 2] {
        let s = self.pf.to_screen(p);
        [s.x, s.y]
    }

    fn combo_color(&self, o: &HitObject) -> [f32; 3] {
        self.colors[o.combo_index as usize % self.colors.len().max(1)]
    }

    fn region(&self, slot: usize) -> Option<Region> {
        self.skin.as_ref()?.regions.get(slot).copied().flatten()
    }

    /// A skin texture sprite: `scale` converts @1x pixels to output pixels.
    fn tex(
        &self,
        slot: usize,
        center: [f32; 2],
        scale: f32,
        tint: [f32; 4],
        rot: f32,
    ) -> Option<Sprite> {
        let r = self.region(slot)?;
        Some(Sprite {
            center,
            half: [r.size[0] * scale / 2.0, r.size[1] * scale / 2.0],
            color: tint,
            params: r.uv,
            kind: kind::TEXTURE,
            rot,
            _pad: [0; 2],
        })
    }

    /// Alpha from fade-in, Hidden and the fade-out after the object ends.
    fn object_alpha(&self, o: &HitObject, t: f64) -> f32 {
        if self.mods.hidden {
            return difficulty::hidden_alpha(t, o.t, self.preempt);
        }
        let fade_in = ((t - (o.t - self.preempt)) / self.fade_in).clamp(0.0, 1.0);
        let fade_out = if t > o.end_t {
            1.0 - ((t - o.end_t) / FADE_OUT).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (fade_in * fade_out) as f32
    }

    /// Background shift in screen px: it moves against a smoothed cursor, like
    /// lazer's ParallaxContainer (offset = -(cursor - centre) * amount, zoom 1 + amount).
    fn parallax_offset(&self, t: f64) -> [f32; 2] {
        if self.parallax <= 0.0 || self.frames.is_empty() {
            return [0.0, 0.0];
        }
        let p = smoothed_cursor(&self.frames, t);
        let c = self.px(p);
        [
            -(c[0] - self.width * 0.5) * self.parallax,
            -(c[1] - self.height * 0.5) * self.parallax,
        ]
    }

    pub fn draw(&self, t: f64) -> DrawList {
        self.draw_sub(t, t)
    }

    /// One motion-blur sub-frame at `t`; the HUD counters use `hud_t` (the
    /// output frame's time) so their digits are sharp instead of averaged.
    pub fn draw_sub(&self, t: f64, hud_t: f64) -> DrawList {
        let mut dl = DrawList::default();
        let mut from = 0;
        if self.has_background {
            let (b, off, zoom) = if let Some(ib) = self.intro_bg(t) {
                let p = self.parallax_offset(t);
                (
                    ib.brightness,
                    [p[0] * ib.parallax_mix, p[1] * ib.parallax_mix],
                    ib.zoom,
                )
            } else {
                (
                    1.0 - self.background_dim,
                    self.parallax_offset(t),
                    1.0 + self.parallax,
                )
            };
            let mut bg = Sprite::circle(kind::BACKGROUND, [0.0, 0.0], 0.0, [b, b, b, 1.0])
                .with_params([off[0], off[1], zoom, 0.0]);
            bg.half = [1.0e5, 1.0e5];
            dl.sprites.push(bg);
            self.draw_outside_dim(&mut dl.sprites, t);
        }
        let field_start = dl.sprites.len();
        // Later objects are drawn underneath earlier ones.
        for i in (0..self.map.objects.len()).rev() {
            self.draw_object(&mut dl, &mut from, i, t);
        }
        // The HUD fades in as the intro ends and fades out as the result screen comes in.
        let into_result = match (self.look.result_ms > 0.0, self.result_elapsed(t)) {
            (true, Some(r)) => r,
            _ => f64::MIN,
        };
        let result_hud = 1.0 - (into_result / 350.0).clamp(0.0, 1.0) as f32;
        let hud_alpha = self.intro_hud_alpha(hud_t) * result_hud;
        self.draw_judgements(&mut dl.sprites, t);
        let field_end = dl.sprites.len();
        self.draw_hit_error(&mut dl.sprites, t, hud_alpha);
        self.draw_keys(&mut dl.sprites, hud_t, hud_alpha);
        self.draw_hud(&mut dl.sprites, hud_t, hud_alpha);
        let cursor_start = dl.sprites.len();
        if hud_alpha > 0.0 {
            self.draw_cursor(&mut dl.sprites, t);
        }
        // Kiai beat pulse: objects, judgements and cursor, not the HUD.
        let z = self.beat_zoom(t);
        if z != 1.0 {
            let c = self.pulse_center();
            let cursor_end = dl.sprites.len();
            pulse::zoom(&mut dl.sprites[field_start..field_end], c, z);
            pulse::zoom(&mut dl.sprites[cursor_start..cursor_end], c, z);
        }
        self.draw_intro(&mut dl.sprites, t);
        if into_result >= 0.0 {
            self.draw_result(&mut dl.sprites, t);
        }
        self.draw_hook(&mut dl.sprites, hud_t);
        dl.mark_sprites(from);
        dl
    }
}

impl Scene {
    /// Portrait: darken the bands above and below the playfield (gameplay only),
    /// with a soft edge one circle radius past the playfield so objects on the
    /// border stay bright.
    fn draw_outside_dim(&self, out: &mut Vec<Sprite>, t: f64) {
        const DIM: f32 = 0.3;
        const STEPS: usize = 12;
        let Some([top, bottom]) = self.layout.dim_outside else {
            return;
        };
        let a = DIM * self.intro_hud_alpha(t);
        if a <= 0.0 {
            return;
        }
        let pad = self.radius_osu * self.pf.scale;
        let feather = 48.0 * self.ui;
        let (top, bottom) = (top - pad, bottom + pad);
        let w = self.width;
        let mut band = |y0: f32, y1: f32, alpha: f32| {
            if y1 > y0 {
                out.push(keys::shape(
                    [w / 2.0, (y0 + y1) / 2.0],
                    [w / 2.0 + 2.0, (y1 - y0) / 2.0],
                    0.0,
                    0.0,
                    [0.0, 0.0, 0.0, alpha],
                ));
            }
        };
        band(-2.0, top - feather, a);
        band(bottom + feather, self.height + 2.0, a);
        // Feather: thin strips whose combined coverage ramps from `a` to 0.
        let step = feather / STEPS as f32;
        for i in 0..STEPS {
            let cover = a * (1.0 - (i as f32 + 0.5) / STEPS as f32);
            let y = top - feather + i as f32 * step;
            band(y, y + step, cover);
            let y = bottom + feather - (i as f32 + 1.0) * step;
            band(y, y + step, cover);
        }
    }
}

fn mods_rate(m: &Mods) -> f64 {
    if m.clock_rate > 0.0 {
        m.clock_rate
    } else {
        1.0
    }
}

/// Time constant of the parallax smoothing (ms).
const PARALLAX_TAU_MS: f64 = 200.0;

/// Cursor position with exponential smoothing over the last second, so the
/// background drifts instead of jittering. Pure function of `t`: each frame (and
/// each motion-blur sub-frame) is computed independently.
fn smoothed_cursor(frames: &[Frame], t: f64) -> Vec2 {
    const STEP: f64 = 10.0;
    let (mut sx, mut sy, mut sw) = (0.0f64, 0.0f64, 0.0f64);
    for k in 0..100 {
        let age = k as f64 * STEP;
        let w = (-age / PARALLAX_TAU_MS).exp();
        let p = cursor::position_at(frames, t - age);
        sx += p.x as f64 * w;
        sy += p.y as f64 * w;
        sw += w;
    }
    Vec2 {
        x: (sx / sw) as f32,
        y: (sy / sw) as f32,
    }
}

pub fn rgb_f(c: [u8; 3]) -> [f32; 3] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(t: f64, x: f32, y: f32) -> Frame {
        Frame {
            t,
            pos: Vec2 { x, y },
            keys: 0,
        }
    }

    #[test]
    fn smoothed_cursor_settles_and_lags() {
        let still = [frame(0.0, 100.0, 50.0), frame(5000.0, 100.0, 50.0)];
        let p = smoothed_cursor(&still, 3000.0);
        assert!((p.x - 100.0).abs() < 1e-3 && (p.y - 50.0).abs() < 1e-3);
        // A jump from x=0 to x=400 at t=1000: right after, the smoothed cursor is
        // still near 0; a second later it is close to 400.
        let jump = [
            frame(0.0, 0.0, 0.0),
            frame(1000.0, 0.0, 0.0),
            frame(1000.1, 400.0, 0.0),
            frame(9000.0, 400.0, 0.0),
        ];
        assert!(smoothed_cursor(&jump, 1020.0).x < 100.0);
        assert!(smoothed_cursor(&jump, 2000.0).x > 390.0);
    }
}
