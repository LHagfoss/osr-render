//! osu! skins: `skin.ini`, textures (packed into one atlas) and hitsound files.
//! Skins live in `skins/<name>/` in the repo; `.osk` archives are extracted there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use image::RgbaImage;

/// Texture slots the renderer knows about, in atlas order.
pub mod tex {
    pub const HITCIRCLE: usize = 0;
    pub const HITCIRCLE_OVERLAY: usize = 1;
    pub const SLIDERSTART: usize = 2;
    pub const SLIDERSTART_OVERLAY: usize = 3;
    pub const APPROACH: usize = 4;
    pub const SLIDER_BALL: usize = 5;
    pub const FOLLOW: usize = 6;
    pub const REVERSE: usize = 7;
    pub const TICK: usize = 8;
    pub const CURSOR: usize = 9;
    pub const TRAIL: usize = 10;
    pub const CURSOR_MIDDLE: usize = 11;
    pub const HIT0: usize = 12;
    pub const HIT50: usize = 13;
    pub const HIT100: usize = 14;
    pub const HIT300: usize = 15;
    pub const SPINNER_CIRCLE: usize = 16;
    pub const SPINNER_APPROACH: usize = 17;
    /// `default-0` .. `default-9` follow at `DIGITS + n`.
    pub const DIGITS: usize = 18;
    pub const RANKS: usize = 28;
    pub const RANK_NAMES: [&str; 8] = ["X", "XH", "S", "SH", "A", "B", "C", "D"];
    pub const SCORE: usize = RANKS + RANK_NAMES.len();
    pub const SCORE_GLYPHS: &str = "0123456789:-/";
    pub const COUNT: usize = SCORE + SCORE_GLYPHS.len();
}

/// Names tried for each slot (first hit wins; `@2x` is preferred automatically).
/// Judgements try the first animation frame first: like osu!, a skin with
/// `hit100-0.png` uses its animation, and its `hit100.png` may be a blank.
fn candidates(slot: usize, ini: &Ini) -> Vec<String> {
    use tex::*;
    let v = |names: &[&str]| names.iter().map(|s| s.to_string()).collect();
    match slot {
        HITCIRCLE => v(&["hitcircle"]),
        HITCIRCLE_OVERLAY => v(&["hitcircleoverlay", "hitcircleoverlay-0"]),
        SLIDERSTART => v(&["sliderstartcircle"]),
        SLIDERSTART_OVERLAY => v(&["sliderstartcircleoverlay", "sliderstartcircleoverlay-0"]),
        APPROACH => v(&["approachcircle"]),
        SLIDER_BALL => v(&["sliderb", "sliderb0"]),
        FOLLOW => v(&["sliderfollowcircle", "sliderfollowcircle-0"]),
        REVERSE => v(&["reversearrow"]),
        TICK => v(&["sliderscorepoint"]),
        CURSOR => v(&["cursor"]),
        TRAIL => v(&["cursortrail"]),
        CURSOR_MIDDLE => v(&["cursormiddle"]),
        HIT0 => v(&["hit0-0", "hit0"]),
        HIT50 => v(&["hit50-0", "hit50"]),
        HIT100 => v(&["hit100-0", "hit100"]),
        HIT300 => v(&["hit300-0", "hit300"]),
        SPINNER_CIRCLE => v(&["spinner-circle"]),
        SPINNER_APPROACH => v(&["spinner-approachcircle"]),
        n if (DIGITS..DIGITS + 10).contains(&n) => {
            vec![format!("{}-{}", ini.hitcircle_prefix, n - DIGITS)]
        }
        n if (RANKS..SCORE).contains(&n) => {
            vec![format!("ranking-{}-small", RANK_NAMES[n - RANKS])]
        }
        n if (SCORE..COUNT).contains(&n) => {
            let suffix = match SCORE_GLYPHS.as_bytes()[n - SCORE] {
                b':' => "colon".to_string(),
                b'-' => "minus".to_string(),
                b'/' => "slash".to_string(),
                digit => char::from(digit).to_string(),
            };
            vec![format!("{}-{suffix}", ini.score_prefix)]
        }
        _ => Vec::new(),
    }
}

/// The parts of `skin.ini` the renderer uses.
#[derive(Clone, Debug)]
pub struct Ini {
    pub name: String,
    pub combo_colors: Vec<[u8; 3]>,
    pub slider_border: [u8; 3],
    pub slider_track: Option<[u8; 3]>,
    pub hitcircle_prefix: String,
    pub score_prefix: String,
    pub score_overlap: f32,
    /// Pixels (@1x) the combo digits overlap by.
    pub hitcircle_overlap: f32,
    pub overlay_above_number: bool,
    pub allow_ball_tint: bool,
    pub cursor_expand: bool,
}

impl Default for Ini {
    fn default() -> Self {
        Self {
            name: String::new(),
            combo_colors: Vec::new(),
            slider_border: [255, 255, 255],
            slider_track: None,
            score_prefix: "score".into(),
            score_overlap: 0.0,
            hitcircle_prefix: "default".into(),
            hitcircle_overlap: -2.0,
            overlay_above_number: true,
            allow_ball_tint: false,
            cursor_expand: true,
        }
    }
}

fn parse_rgb(v: &str) -> Option<[u8; 3]> {
    let p: Vec<u8> = v
        .split(',')
        .filter_map(|x| x.trim().parse::<f32>().ok())
        .map(|x| x.clamp(0.0, 255.0) as u8)
        .collect();
    (p.len() >= 3).then(|| [p[0], p[1], p[2]])
}

impl Ini {
    pub fn parse(text: &str) -> Self {
        let mut ini = Self::default();
        let mut combos: Vec<(u32, [u8; 3])> = Vec::new();
        let mut section = String::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with("//") || line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                section = line.trim_matches(['[', ']']).to_ascii_lowercase();
                continue;
            }
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            let flag = v.trim() != "0";
            match (section.as_str(), k.as_str()) {
                ("general", "name") => ini.name = v.to_string(),
                ("general", "hitcircleoverlayabovenumber" | "hitcircleoverlayabovenumer") => {
                    ini.overlay_above_number = flag
                }
                ("general", "allowsliderballtint") => ini.allow_ball_tint = flag,
                ("general", "cursorexpand") => ini.cursor_expand = flag,
                ("colours", "sliderborder") => {
                    if let Some(c) = parse_rgb(v) {
                        ini.slider_border = c
                    }
                }
                ("colours", "slidertrackoverride") => ini.slider_track = parse_rgb(v),
                ("colours", k) if k.starts_with("combo") => {
                    if let (Ok(n), Some(c)) = (k[5..].parse::<u32>(), parse_rgb(v)) {
                        combos.push((n, c));
                    }
                }
                ("fonts", "hitcircleprefix") => {
                    ini.hitcircle_prefix = v.replace('\\', "/").to_string()
                }
                ("fonts", "scoreprefix") => ini.score_prefix = v.replace('\\', "/"),
                ("fonts", "scoreoverlap") => {
                    ini.score_overlap = v
                        .parse::<f32>()
                        .ok()
                        .filter(|x| x.is_finite())
                        .unwrap_or(0.0)
                }
                ("fonts", "hitcircleoverlap") => ini.hitcircle_overlap = v.parse().unwrap_or(-2.0),
                _ => {}
            }
        }
        combos.sort_by_key(|c| c.0);
        ini.combo_colors = combos.into_iter().map(|c| c.1).collect();
        ini
    }
}

/// Where a texture sits in the atlas and how big it is at @1x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    /// u0, v0, u1, v1.
    pub uv: [f32; 4],
    /// Size in @1x pixels.
    pub size: [f32; 2],
}

pub struct Skin {
    pub ini: Ini,
    /// Premultiplied RGBA atlas holding every found texture.
    pub atlas: RgbaImage,
    pub regions: Vec<Option<Region>>,
    /// Lower-case file name → path, for hitsound lookup.
    files: HashMap<String, PathBuf>,
}

const ATLAS_WIDTH: u32 = 4096;
const PAD: u32 = 2;

impl Skin {
    pub fn load(dir: &Path, score_font: bool) -> Result<Self> {
        let mut files = HashMap::new();
        for e in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let e = e?;
            if e.file_type()?.is_file() {
                files.insert(e.file_name().to_string_lossy().to_lowercase(), e.path());
            }
        }
        let ini = files
            .get("skin.ini")
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| Ini::parse(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();

        let count = if score_font { tex::COUNT } else { tex::SCORE };
        let mut images: Vec<Option<(RgbaImage, f32)>> = Vec::with_capacity(count);
        for slot in 0..count {
            let found = candidates(slot, &ini).iter().find_map(|name| {
                let lookup = |n: &str| -> Option<&PathBuf> {
                    if n.contains('/') {
                        None
                    } else {
                        files.get(&n.to_lowercase())
                    }
                };
                let sub = |n: &str| dir.join(n);
                [
                    (format!("{name}@2x.png"), 2.0),
                    (format!("{name}.png"), 1.0),
                ]
                .into_iter()
                .find_map(|(f, s)| {
                    let path = lookup(&f).cloned().or_else(|| {
                        let p = sub(&f);
                        p.is_file().then_some(p)
                    })?;
                    let img = image::open(&path).ok()?.to_rgba8();
                    Some((img, s))
                })
            });
            // A blank texture (some skins ship a 1x1 transparent follow
            // circle to hide it) counts as missing, so the fallback draws.
            let blank = |img: &RgbaImage| img.pixels().all(|p| p.0[3] < 8);
            images.push(found.filter(|(img, _)| slot != tex::FOLLOW || !blank(img)));
        }
        let (atlas, regions) = pack(&images)?;
        Ok(Self {
            ini,
            atlas,
            regions,
            files,
        })
    }

    /// A hitsound file in the skin (`normal-hitclap` → `normal-hitclap.wav`/`.ogg`/`.mp3`).
    pub fn sample(&self, stem: &str) -> Option<PathBuf> {
        ["wav", "ogg", "mp3"].iter().find_map(|ext| {
            self.files
                .get(&format!("{stem}.{ext}").to_lowercase())
                .cloned()
        })
    }
}

/// Shelf-pack the images into one premultiplied atlas.
fn pack(images: &[Option<(RgbaImage, f32)>]) -> Result<(RgbaImage, Vec<Option<Region>>)> {
    let mut order: Vec<usize> = (0..images.len()).filter(|&i| images[i].is_some()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(images[i].as_ref().unwrap().0.height()));
    let mut pos = vec![(0u32, 0u32); images.len()];
    let (mut x, mut y, mut shelf) = (PAD, PAD, 0u32);
    for &i in &order {
        let img = &images[i].as_ref().unwrap().0;
        let (w, h) = (img.width().min(ATLAS_WIDTH - 2 * PAD), img.height());
        if x + w + PAD > ATLAS_WIDTH {
            x = PAD;
            y += shelf + PAD;
            shelf = 0;
        }
        pos[i] = (x, y);
        x += w + PAD;
        shelf = shelf.max(h);
    }
    let height = (y + shelf + PAD).max(1);
    if height > 8192 {
        bail!("skin textures do not fit in an 4096x8192 atlas");
    }
    let mut atlas = RgbaImage::new(ATLAS_WIDTH, height);
    let mut regions = vec![None; images.len()];
    for &i in &order {
        let (img, scale) = images[i].as_ref().unwrap();
        let (px, py) = pos[i];
        for (x, y, p) in img.enumerate_pixels() {
            if px + x >= ATLAS_WIDTH - PAD {
                continue;
            }
            let a = p[3] as u32;
            let pm = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            atlas.put_pixel(
                px + x,
                py + y,
                image::Rgba([pm(p[0]), pm(p[1]), pm(p[2]), p[3]]),
            );
        }
        let (w, h) = (img.width() as f32, img.height() as f32);
        let (aw, ah) = (ATLAS_WIDTH as f32, height as f32);
        regions[i] = Some(Region {
            uv: [
                px as f32 / aw,
                py as f32 / ah,
                (px as f32 + w) / aw,
                (py as f32 + h) / ah,
            ],
            size: [w / scale, h / scale],
        });
    }
    Ok((atlas, regions))
}

/// Extract an `.osk` (zip) into `skins/<name>/`. Refuses to overwrite an existing skin.
pub fn install(osk: &Path, skins_dir: &Path, name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        bail!("invalid skin name {name:?}");
    }
    let dest = skins_dir.join(name);
    if dest.exists() {
        bail!("skin {name:?} already exists at {}", dest.display());
    }
    let file = std::fs::File::open(osk).with_context(|| format!("opening {}", osk.display()))?;
    let mut zip = zip::ZipArchive::new(file).context("not a valid .osk (zip) file")?;
    let tmp = skins_dir.join(format!(".{name}.part"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    zip.extract(&tmp).context("extracting skin")?;
    // Some archives wrap everything in one folder; use it as the skin root.
    let mut root = tmp.clone();
    let entries: Vec<_> = std::fs::read_dir(&tmp)?.filter_map(|e| e.ok()).collect();
    if entries.len() == 1 && entries[0].path().is_dir() {
        root = entries[0].path();
    }
    std::fs::rename(&root, &dest)?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(dest)
}

/// Skin folders under `skins/`.
pub fn list(skins_dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(skins_dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ini() {
        let ini = Ini::parse(
            "[General]\nName: Test\nHitCircleOverlayAboveNumber: 0\n[Colours]\nCombo2: 1,2,3\nCombo1: 255,0,0\nSliderBorder: 10, 20, 30\n[Fonts]\nHitCirclePrefix: fonts\\num\nHitCircleOverlap: 5\n",
        );
        assert_eq!(ini.name, "Test");
        assert!(!ini.overlay_above_number);
        assert_eq!(ini.combo_colors, vec![[255, 0, 0], [1, 2, 3]]);
        assert_eq!(ini.slider_border, [10, 20, 30]);
        assert_eq!(ini.hitcircle_prefix, "fonts/num");
        assert_eq!(ini.hitcircle_overlap, 5.0);
    }

    #[test]
    fn packs_with_2x_scale() {
        let imgs = vec![
            Some((RgbaImage::new(256, 256), 2.0)),
            None,
            Some((RgbaImage::new(10, 20), 1.0)),
        ];
        let (atlas, regions) = pack(&imgs).unwrap();
        assert_eq!(atlas.width(), ATLAS_WIDTH);
        assert_eq!(regions[0].unwrap().size, [128.0, 128.0]);
        assert!(regions[1].is_none());
        assert_eq!(regions[2].unwrap().size, [10.0, 20.0]);
    }

    #[test]
    fn judgements_prefer_the_animation() {
        let dir = std::env::temp_dir().join(format!("osr-skin-anim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A blank hit100.png beside a real first frame, as some skins ship it.
        RgbaImage::new(1, 1).save(dir.join("hit100.png")).unwrap();
        RgbaImage::from_pixel(40, 20, image::Rgba([0, 255, 0, 255]))
            .save(dir.join("hit100-0.png"))
            .unwrap();
        let skin = Skin::load(&dir, false).unwrap();
        assert_eq!(skin.regions[tex::HIT100].unwrap().size, [40.0, 20.0]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
