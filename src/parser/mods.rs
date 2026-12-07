//! Mods that change what is rendered: positions (HR), difficulty (HR/EZ) and clock rate (DT/HT).

use rosu_replay::Mod;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mods {
    pub bits: u32,
    pub hard_rock: bool,
    pub easy: bool,
    pub hidden: bool,
    pub flashlight: bool,
    /// Playback speed: 1.5 for DT/NC, 0.75 for HT, or a lazer custom rate.
    pub clock_rate: f64,
    /// Mod acronyms for display, e.g. "HDDT".
    pub acronyms: String,
}

impl Mods {
    pub fn from_legacy(bits: u32) -> Self {
        let m = Mod(bits);
        let dt = m.contains(Mod::DOUBLE_TIME) || m.contains(Mod::NIGHTCORE);
        let ht = m.contains(Mod::HALF_TIME);
        let clock_rate = if dt {
            1.5
        } else if ht {
            0.75
        } else {
            1.0
        };
        let names = [
            (Mod::EASY, "EZ"),
            (Mod::NO_FAIL, "NF"),
            (Mod::HALF_TIME, "HT"),
            (Mod::HIDDEN, "HD"),
            (Mod::HARD_ROCK, "HR"),
            (Mod::NIGHTCORE, "NC"),
            (Mod::DOUBLE_TIME, "DT"),
            (Mod::FLASHLIGHT, "FL"),
            (Mod::SUDDEN_DEATH, "SD"),
            (Mod::PERFECT, "PF"),
            (Mod::SPUN_OUT, "SO"),
            (Mod::RELAX, "RX"),
            (Mod::AUTOPILOT, "AP"),
            (Mod::TOUCH_DEVICE, "TD"),
            (Mod::SCORE_V2, "V2"),
        ];
        let mut acronyms = String::new();
        for (flag, name) in names {
            if m.contains(flag) {
                if name == "DT" && m.contains(Mod::NIGHTCORE) {
                    continue;
                }
                if name == "SD" && m.contains(Mod::PERFECT) {
                    continue;
                }
                acronyms.push_str(name);
            }
        }
        Self {
            bits,
            hard_rock: m.contains(Mod::HARD_ROCK),
            easy: m.contains(Mod::EASY),
            hidden: m.contains(Mod::HIDDEN),
            flashlight: m.contains(Mod::FLASHLIGHT),
            clock_rate,
            acronyms,
        }
    }

    /// CS after HR (x1.3, max 10) / EZ (x0.5).
    pub fn cs(&self, cs: f32) -> f32 {
        self.scale(cs, 1.3)
    }

    /// AR or OD after HR (x1.4, max 10) / EZ (x0.5).
    pub fn ar_od(&self, v: f32) -> f32 {
        self.scale(v, 1.4)
    }

    fn scale(&self, v: f32, hr: f32) -> f32 {
        if self.hard_rock {
            (v * hr).min(10.0)
        } else if self.easy {
            v * 0.5
        } else {
            v
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hr_dt() {
        let m = Mods::from_legacy(Mod::HARD_ROCK.0 | Mod::DOUBLE_TIME.0 | Mod::HIDDEN.0);
        assert_eq!(m.acronyms, "HDHRDT");
        assert_eq!(m.clock_rate, 1.5);
        assert_eq!(m.cs(4.0), 5.2);
        assert_eq!(m.ar_od(9.0), 10.0);
    }

    #[test]
    fn nc_hides_dt() {
        let m = Mods::from_legacy(Mod::NIGHTCORE.0 | Mod::DOUBLE_TIME.0);
        assert_eq!(m.acronyms, "NC");
        assert_eq!(m.clock_rate, 1.5);
    }

    #[test]
    fn ez_ht() {
        let m = Mods::from_legacy(Mod::EASY.0 | Mod::HALF_TIME.0);
        assert_eq!(m.clock_rate, 0.75);
        assert_eq!(m.ar_od(8.0), 4.0);
    }
}
