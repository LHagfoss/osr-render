//! Transition sounds, synthesized (no sample files, so nothing of anyone
//! else's for Content ID to match): filtered noise swept through a band-pass.
//! Stereo interleaved f32 at `SAMPLE_RATE`, peak 1.0; the caller sets the gain.

use super::{CHANNELS, SAMPLE_RATE};

/// Tiny deterministic noise source (xorshift32), so renders are repeatable.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Noise through a state-variable band-pass whose centre is `freq(progress
/// 0..1)` Hz, shaped by `env(progress)` and panned from `pan0` to `pan1`
/// (-1 left .. 1 right).
fn sweep(
    dur_s: f64,
    freq: impl Fn(f64) -> f64,
    pan: (f32, f32),
    env: impl Fn(f64) -> f64,
) -> Vec<f32> {
    let n = (dur_s * SAMPLE_RATE as f64) as usize;
    let mut noise = Noise(0x9e37_79b9);
    let (mut low, mut band) = (0f32, 0f32);
    let damp = 0.7f32;
    let mut out = Vec::with_capacity(n * CHANNELS);
    for i in 0..n {
        let p = i as f64 / n as f64;
        let fc = freq(p);
        let f = (2.0 * (std::f64::consts::PI * fc / SAMPLE_RATE as f64).sin()) as f32;
        let high = noise.next() - low - damp * band;
        band += f * high;
        low += f * band;
        let v = band * env(p) as f32;
        let pan = pan.0 + (pan.1 - pan.0) * p as f32;
        out.push(v * (1.0 - pan).min(1.0));
        out.push(v * (1.0 + pan).min(1.0));
    }
    normalize(out)
}

fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let peak = v.iter().fold(0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        v.iter_mut().for_each(|s| *s /= peak);
    }
    v
}

/// Exponential glide from `a` to `b` Hz over progress 0..1.
fn glide(a: f64, b: f64, p: f64) -> f64 {
    a * (b / a).powf(p)
}

/// Length of the cut-in swoosh (s).
pub const IN_SOUND_S: f64 = 0.85;

/// The cut in: a swoosh passing by, rising to a peak just after the first
/// frame and falling away, panned left to right.
pub fn whoosh_in() -> Vec<f32> {
    // Peak at 22% (~0.19 s): pitch rises into it and falls after.
    const PEAK: f64 = 0.22;
    sweep(
        IN_SOUND_S,
        |p| {
            if p < PEAK {
                glide(700.0, 2400.0, p / PEAK)
            } else {
                glide(2400.0, 450.0, (p - PEAK) / (1.0 - PEAK))
            }
        },
        (-0.4, 0.4),
        |p| {
            if p < PEAK {
                (p / PEAK).powf(1.5)
            } else {
                (1.0 - (p - PEAK) / (1.0 - PEAK)).powf(2.2)
            }
        },
    )
}

/// The fade out: a low-to-high swell that rises and stops on the last frame.
pub fn whoosh_out(dur_s: f64) -> Vec<f32> {
    let release = 0.05 / dur_s;
    sweep(
        dur_s,
        |p| glide(380.0, 2600.0, p),
        (-0.25, 0.25),
        move |p| p.powi(2) * ((1.0 - p) / release).min(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_have_their_length_and_peak() {
        let a = whoosh_in();
        assert_eq!(
            a.len(),
            (IN_SOUND_S * SAMPLE_RATE as f64) as usize * CHANNELS
        );
        let peak = a.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((peak - 1.0).abs() < 1e-6);
        let b = whoosh_out(0.6);
        assert_eq!(b.len(), (0.6 * SAMPLE_RATE as f64) as usize * CHANNELS);
        // Rises: the last tenth is louder than the first tenth.
        let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
        let tenth = b.len() / 10;
        assert!(energy(&b[b.len() - 2 * tenth..b.len() - tenth]) > energy(&b[..tenth]) * 10.0);
    }

    #[test]
    fn whoosh_in_swells_then_fades_away() {
        let a = whoosh_in();
        let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
        let tenth = a.len() / 10 / CHANNELS * CHANNELS;
        let tenths: Vec<f32> = (0..10)
            .map(|k| energy(&a[k * tenth..(k + 1) * tenth]))
            .collect();
        // Loudest around the peak, quiet at both ends.
        let loudest = tenths
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(y.1))
            .unwrap()
            .0;
        assert!((1..=3).contains(&loudest), "{tenths:?}");
        assert!(tenths[0] < tenths[loudest] * 0.5);
        let tail = &a[a.len() - a.len() / 20..];
        assert!(tail.iter().all(|s| s.abs() < 0.05));
    }
}
