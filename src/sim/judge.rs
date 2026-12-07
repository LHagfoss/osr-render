//! Replays the player's input against the map the way osu!lazer judges it
//! (non-classic): hit windows, note lock, slider tracking, ticks and tails.
//! Produces a time-ordered list of judgement events and the running score.

use crate::parser::{Frame, HitObject, ObjectKind, Vec2};

use super::cursor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Great,
    Ok,
    Meh,
    Miss,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// A circle, slider head or spinner result.
    Object(Hit),
    /// Slider tick (`repeat: false`) or repeat; `hit` = tracked.
    Tick { hit: bool, repeat: bool },
    /// Slider tail; `hit` = tracked at the tail check time.
    Tail { hit: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// Map time the judgement happened (a hit's press time, a miss's deadline).
    pub t: f64,
    pub obj: usize,
    pub kind: EventKind,
    /// Where the judgement is shown (osu! px).
    pub pos: Vec2,
}

/// Running score after an event.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub combo: u32,
    pub max_combo: u32,
    pub n300: u32,
    pub n100: u32,
    pub n50: u32,
    pub misses: u32,
    pub ticks_hit: u32,
    pub ticks_total: u32,
    pub tails_hit: u32,
    pub tails_total: u32,
}

impl State {
    pub(crate) fn apply(&mut self, k: EventKind) {
        let bump = |s: &mut Self, ok: bool| {
            if ok {
                s.combo += 1;
                s.max_combo = s.max_combo.max(s.combo);
            } else {
                s.combo = 0;
            }
        };
        match k {
            EventKind::Object(h) => {
                match h {
                    Hit::Great => self.n300 += 1,
                    Hit::Ok => self.n100 += 1,
                    Hit::Meh => self.n50 += 1,
                    Hit::Miss => self.misses += 1,
                }
                bump(self, h != Hit::Miss);
            }
            EventKind::Tick { hit, .. } => {
                self.ticks_total += 1;
                if hit {
                    self.ticks_hit += 1;
                }
                bump(self, hit);
            }
            EventKind::Tail { hit } => {
                self.tails_total += 1;
                // Lazer: a missed tail is `IgnoreMiss` (no combo break), a hit adds combo.
                if hit {
                    self.tails_hit += 1;
                    bump(self, true);
                }
            }
        }
    }

    /// Lazer accuracy (0..=1): 300/100/50 plus slider ticks (30) and tails (150).
    pub fn accuracy(&self, lazer: bool) -> f64 {
        let objs = self.n300 + self.n100 + self.n50 + self.misses;
        let mut num = 300.0 * self.n300 as f64 + 100.0 * self.n100 as f64 + 50.0 * self.n50 as f64;
        let mut den = 300.0 * objs as f64;
        if lazer {
            num += 30.0 * self.ticks_hit as f64 + 150.0 * self.tails_hit as f64;
            den += 30.0 * self.ticks_total as f64 + 150.0 * self.tails_total as f64;
        }
        if den == 0.0 { 1.0 } else { num / den }
    }
}

/// Lazer `OsuHitWindows` for an OD (map time, ms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Windows {
    pub great: f64,
    pub ok: f64,
    pub meh: f64,
    pub miss: f64,
}

impl Windows {
    pub fn new(od: f32) -> Self {
        let od = od as f64;
        Self {
            great: 80.0 - 6.0 * od,
            ok: 140.0 - 8.0 * od,
            meh: 200.0 - 10.0 * od,
            miss: 400.0,
        }
    }

    /// `None` when the press is too early to count at all. Replay frame times are
    /// rounded to whole ms, so a press exactly on a window edge can go either way.
    pub fn result_for(&self, offset: f64) -> Option<Hit> {
        let o = offset.abs();
        if o <= self.great {
            Some(Hit::Great)
        } else if o <= self.ok {
            Some(Hit::Ok)
        } else if o <= self.meh {
            Some(Hit::Meh)
        } else if o <= self.miss {
            Some(Hit::Miss)
        } else {
            None
        }
    }
}

pub struct Params {
    /// Circle radius (osu! px).
    pub radius: f32,
    pub od: f32,
    pub preempt: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Judgements {
    /// In time order.
    pub events: Vec<Event>,
    /// Score after each event.
    pub states: Vec<State>,
    /// Per object: its circle/head/spinner result.
    pub result: Vec<Hit>,
    /// Per object: when that result was decided.
    pub judged_t: Vec<f64>,
}

impl Judgements {
    /// Score after every event up to `t`.
    pub fn state_at(&self, t: f64) -> State {
        let i = self.events.partition_point(|e| e.t <= t);
        i.checked_sub(1)
            .map_or_else(State::default, |j| self.states[j])
    }

    /// Map times of misses and combo breaks (slider ticks/repeats dropped).
    pub fn miss_times(&self) -> Vec<f64> {
        let mut prev = 0;
        let mut out = Vec::new();
        for (e, s) in self.events.iter().zip(&self.states) {
            if matches!(e.kind, EventKind::Object(Hit::Miss)) || (s.combo == 0 && prev > 0) {
                out.push(e.t);
            }
            prev = s.combo;
        }
        out.dedup();
        out
    }
}

const FOLLOW_RADIUS: f32 = 2.4;
const TRACK_STEP_MS: f64 = 1.0;

pub fn judge(objects: &[HitObject], frames: &[Frame], p: &Params) -> Judgements {
    let w = Windows::new(p.od);
    let n = objects.len();
    let mut events = Vec::new();
    let mut result = vec![Hit::Miss; n];
    let mut judged = vec![false; n];
    let is_head = |o: &HitObject| !matches!(o.kind, ObjectKind::Spinner);
    let heads: Vec<usize> = (0..n).filter(|&i| is_head(&objects[i])).collect();
    // Previous head for each head index, for note lock.
    let mut prev_head = vec![None; n];
    for pair in heads.windows(2) {
        prev_head[pair[1]] = Some(pair[0]);
    }

    let mut first_open = 0; // index into `heads` of the first unjudged head
    let mut prev_keys = 0u32;
    let miss_head = |i: usize, events: &mut Vec<Event>, judged: &mut [bool]| {
        judged[i] = true;
        events.push(Event {
            t: objects[i].t + w.meh,
            obj: i,
            kind: EventKind::Object(Hit::Miss),
            pos: objects[i].pos,
        });
    };

    for f in frames {
        // Heads whose window closed before this frame are missed.
        while first_open < heads.len() {
            let i = heads[first_open];
            if judged[i] {
                first_open += 1;
                continue;
            }
            if f.t > objects[i].t + w.meh {
                miss_head(i, &mut events, &mut judged);
                first_open += 1;
            } else {
                break;
            }
        }
        let keys = f.keys;
        let mut presses = 0;
        for bit in [1u32, 2] {
            if keys & bit != 0 && prev_keys & bit == 0 {
                presses += 1;
            }
        }
        prev_keys = keys;
        for _ in 0..presses {
            for &i in &heads[first_open..] {
                let o = &objects[i];
                if f.t < o.t - p.preempt {
                    break;
                }
                if judged[i] || f.pos.dist(o.pos) > p.radius {
                    continue;
                }
                let Some(hit) = w.result_for(f.t - o.t) else {
                    continue;
                };
                // Note lock: an earlier head must be judged or already due.
                if let Some(b) = prev_head[i]
                    && !judged[b]
                    && f.t < objects[b].t
                {
                    continue;
                }
                // Hitting an object misses every earlier unjudged one, first (lazer
                // breaks the combo before the hit counts; the sort below is stable).
                for &j in &heads[first_open..] {
                    if j >= i {
                        break;
                    }
                    if !judged[j] {
                        judged[j] = true;
                        events.push(Event {
                            t: f.t,
                            obj: j,
                            kind: EventKind::Object(Hit::Miss),
                            pos: objects[j].pos,
                        });
                    }
                }
                judged[i] = true;
                result[i] = hit;
                events.push(Event {
                    t: f.t,
                    obj: i,
                    kind: EventKind::Object(hit),
                    pos: o.pos,
                });
                break;
            }
        }
    }
    for &i in &heads[first_open..] {
        if !judged[i] {
            miss_head(i, &mut events, &mut judged);
        }
    }

    for (i, o) in objects.iter().enumerate() {
        match &o.kind {
            ObjectKind::Slider { ticks, tail_t, .. } => {
                slider_events(i, o, ticks, *tail_t, frames, p.radius, &mut events);
            }
            ObjectKind::Spinner => {
                let hit = spinner_result(o, frames, p.od);
                result[i] = hit;
                events.push(Event {
                    t: o.end_t,
                    obj: i,
                    kind: EventKind::Object(hit),
                    pos: Vec2::new(256.0, 192.0),
                });
            }
            ObjectKind::Circle => {}
        }
    }
    for e in &events {
        if let EventKind::Object(h) = e.kind
            && is_head(&objects[e.obj])
        {
            result[e.obj] = h;
        }
    }

    events.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut judged_t: Vec<f64> = objects.iter().map(|o| o.end_t).collect();
    for e in &events {
        if let EventKind::Object(_) = e.kind {
            judged_t[e.obj] = e.t;
        }
    }
    let mut s = State::default();
    let states = events
        .iter()
        .map(|e| {
            s.apply(e.kind);
            s
        })
        .collect();
    Judgements {
        events,
        states,
        result,
        judged_t,
    }
}

/// Track the ball (key held, cursor within the ball, then within 2.4 radii while
/// tracking) and judge each tick, repeat and the tail.
fn slider_events(
    i: usize,
    o: &HitObject,
    ticks: &[crate::parser::beatmap::Tick],
    tail_t: f64,
    frames: &[Frame],
    radius: f32,
    events: &mut Vec<Event>,
) {
    let mut checks: Vec<(f64, Option<bool>)> =
        ticks.iter().map(|t| (t.t, Some(t.repeat))).collect();
    checks.push((tail_t, None));
    checks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut tracking = false;
    let mut t = o.t;
    let mut next = 0;
    while next < checks.len() {
        let (ct, kind) = checks[next];
        let step_to = ct.min(t + TRACK_STEP_MS);
        let down = cursor::keys_at(frames, step_to) & 0b11 != 0;
        let ball = o.slider_ball(step_to).unwrap_or(o.pos);
        let r = if tracking {
            radius * FOLLOW_RADIUS
        } else {
            radius
        };
        tracking = down && cursor::position_at(frames, step_to).dist(ball) <= r;
        t = step_to;
        if t >= ct {
            let pos = o.slider_ball(ct).unwrap_or(o.pos);
            let kind = match kind {
                Some(repeat) => EventKind::Tick {
                    hit: tracking,
                    repeat,
                },
                None => EventKind::Tail { hit: tracking },
            };
            events.push(Event {
                t: ct,
                obj: i,
                kind,
                pos,
            });
            next += 1;
        }
    }
}

/// Spins needed: lazer `DifficultyRange(od, 1.5, 2.5, 3.75)` rotations per second.
fn spinner_result(o: &HitObject, frames: &[Frame], od: f32) -> Hit {
    let od = od as f64;
    let rps = if od < 5.0 {
        2.5 - 1.0 * (5.0 - od) / 5.0
    } else {
        2.5 + 1.25 * (od - 5.0) / 5.0
    };
    let required = ((o.end_t - o.t) / 1000.0 * rps).floor();
    let center = Vec2::new(256.0, 192.0);
    let mut total = 0.0f64;
    let mut last: Option<f64> = None;
    for f in frames.iter().filter(|f| f.t >= o.t && f.t <= o.end_t) {
        if f.keys & 0b11 == 0 {
            last = None;
            continue;
        }
        let a = ((f.pos.y - center.y) as f64).atan2((f.pos.x - center.x) as f64);
        if let Some(prev) = last {
            let mut d = a - prev;
            while d > std::f64::consts::PI {
                d -= std::f64::consts::TAU;
            }
            while d < -std::f64::consts::PI {
                d += std::f64::consts::TAU;
            }
            total += d;
        }
        last = Some(a);
    }
    let spins = total.abs() / std::f64::consts::TAU;
    let progress = if required <= 0.0 {
        1.0
    } else {
        spins / required
    };
    if progress >= 1.0 {
        Hit::Great
    } else if progress > 0.9 {
        Hit::Ok
    } else if progress > 0.75 {
        Hit::Meh
    } else {
        Hit::Miss
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(t: f64, x: f32) -> HitObject {
        HitObject {
            t,
            end_t: t,
            pos: Vec2::new(x, 100.0),
            kind: ObjectKind::Circle,
            combo_number: 1,
            combo_index: 0,
            samples: Vec::new(),
        }
    }

    fn frame(t: f64, x: f32, keys: u32) -> Frame {
        Frame {
            t,
            pos: Vec2::new(x, 100.0),
            keys,
        }
    }

    const P: Params = Params {
        radius: 30.0,
        od: 8.0,
        preempt: 600.0,
    };

    #[test]
    fn windows_od8() {
        let w = Windows::new(8.0);
        assert_eq!((w.great, w.ok, w.meh), (32.0, 76.0, 120.0));
        assert_eq!(w.result_for(-30.0), Some(Hit::Great));
        assert_eq!(w.result_for(50.0), Some(Hit::Ok));
        assert_eq!(w.result_for(-119.0), Some(Hit::Meh));
        assert_eq!(w.result_for(32.0), Some(Hit::Great));
        assert_eq!(w.result_for(-300.0), Some(Hit::Miss));
        assert_eq!(w.result_for(-401.0), None);
    }

    #[test]
    fn hits_and_misses() {
        let objs = [circle(1000.0, 100.0), circle(2000.0, 300.0)];
        // First: pressed 50 ms late on the circle (100). Second: never pressed.
        let frames = [
            frame(900.0, 100.0, 0),
            frame(1050.0, 100.0, 1),
            frame(1100.0, 100.0, 0),
            frame(3000.0, 300.0, 0),
        ];
        let j = judge(&objs, &frames, &P);
        assert_eq!(j.result, vec![Hit::Ok, Hit::Miss]);
        let s = j.state_at(5000.0);
        assert_eq!((s.n100, s.misses, s.max_combo, s.combo), (1, 1, 1, 0));
        assert_eq!(j.judged_t[0], 1050.0);
    }

    #[test]
    fn note_lock_blocks_later_object() {
        // Both circles overlap; a press before the first's time can only hit the first.
        let objs = [circle(1000.0, 100.0), circle(1100.0, 100.0)];
        let frames = [
            frame(990.0, 100.0, 1),
            frame(1000.0, 100.0, 0),
            frame(1095.0, 100.0, 2),
            frame(1200.0, 100.0, 0),
        ];
        let j = judge(&objs, &frames, &P);
        assert_eq!(j.result, vec![Hit::Great, Hit::Great]);
        assert_eq!(j.state_at(2000.0).max_combo, 2);
    }

    #[test]
    fn early_hit_breaks_combo_before_counting() {
        // The first circle is skipped; hitting the second while the first's
        // window is still open misses the first, then the hit keeps combo 1.
        let objs = [circle(1000.0, 100.0), circle(1050.0, 300.0)];
        let frames = [frame(1040.0, 300.0, 1), frame(1100.0, 300.0, 0)];
        let j = judge(&objs, &frames, &P);
        assert_eq!(j.result, vec![Hit::Miss, Hit::Great]);
        let s = j.state_at(2000.0);
        assert_eq!((s.misses, s.combo, s.max_combo), (1, 1, 1));
    }

    #[test]
    fn miss_times_include_misses_and_breaks() {
        let ev = |t: f64, kind: EventKind| Event {
            t,
            obj: 0,
            kind,
            pos: Vec2::new(0.0, 0.0),
        };
        let st = |combo: u32| State {
            combo,
            ..State::default()
        };
        let j = Judgements {
            events: vec![
                ev(100.0, EventKind::Object(Hit::Miss)),
                ev(200.0, EventKind::Object(Hit::Great)),
                ev(
                    300.0,
                    EventKind::Tick {
                        hit: false,
                        repeat: false,
                    },
                ),
                ev(400.0, EventKind::Object(Hit::Great)),
            ],
            states: vec![st(0), st(1), st(0), st(1)],
            ..Judgements::default()
        };
        assert_eq!(j.miss_times(), vec![100.0, 300.0]);
    }
}
