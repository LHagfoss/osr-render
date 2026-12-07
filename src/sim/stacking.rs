//! Stable/lazer stacking (beatmap version >= 6): nearby objects close in time are
//! offset up-left by `radius / 10` per stack level.

use crate::parser::{HitObject, ObjectKind, Vec2};

const STACK_DISTANCE: f32 = 3.0;

/// Returns the stack height for each object.
pub fn stack_heights(objects: &[HitObject], preempt: f64, leniency: f32) -> Vec<i32> {
    let threshold = preempt * leniency as f64;
    let mut stack = vec![0i32; objects.len()];
    let is_spinner = |o: &HitObject| matches!(o.kind, ObjectKind::Spinner);
    let end_pos: Vec<Vec2> = objects.iter().map(HitObject::end_pos).collect();

    for i in (1..objects.len()).rev() {
        if stack[i] != 0 || is_spinner(&objects[i]) {
            continue;
        }
        let mut cur = i;
        let mut n = i;
        match objects[i].kind {
            ObjectKind::Circle => {
                while n > 0 {
                    n -= 1;
                    let on = &objects[n];
                    if is_spinner(on) {
                        continue;
                    }
                    if objects[cur].t - on.end_t > threshold {
                        break;
                    }
                    if matches!(on.kind, ObjectKind::Slider { .. })
                        && end_pos[n].dist(objects[cur].pos) < STACK_DISTANCE
                    {
                        let offset = stack[cur] - stack[n] + 1;
                        for j in n + 1..=i {
                            if end_pos[n].dist(objects[j].pos) < STACK_DISTANCE {
                                stack[j] -= offset;
                            }
                        }
                        break;
                    }
                    if on.pos.dist(objects[cur].pos) < STACK_DISTANCE {
                        stack[n] = stack[cur] + 1;
                        cur = n;
                    }
                }
            }
            ObjectKind::Slider { .. } => {
                while n > 0 {
                    n -= 1;
                    let on = &objects[n];
                    if is_spinner(on) {
                        continue;
                    }
                    if objects[cur].t - on.t > threshold {
                        break;
                    }
                    if end_pos[n].dist(objects[cur].pos) < STACK_DISTANCE {
                        stack[n] = stack[cur] + 1;
                        cur = n;
                    }
                }
            }
            ObjectKind::Spinner => {}
        }
    }
    stack
}

/// Move objects (and slider paths) by their stack offset.
pub fn apply(objects: &mut [HitObject], heights: &[i32], radius: f32) {
    for (o, &h) in objects.iter_mut().zip(heights) {
        if h == 0 {
            continue;
        }
        let d = -(h as f32) * radius / 10.0;
        o.pos = Vec2::new(o.pos.x + d, o.pos.y + d);
        if let ObjectKind::Slider { path, .. } = &mut o.kind {
            for p in &mut path.points {
                *p = Vec2::new(p.x + d, p.y + d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(t: f64, x: f32, y: f32) -> HitObject {
        HitObject {
            t,
            end_t: t,
            pos: Vec2::new(x, y),
            kind: ObjectKind::Circle,
            combo_number: 1,
            combo_index: 0,
            samples: Vec::new(),
        }
    }

    #[test]
    fn three_stacked_circles() {
        let objs = vec![
            circle(0.0, 100.0, 100.0),
            circle(100.0, 100.0, 100.0),
            circle(200.0, 100.0, 100.0),
        ];
        assert_eq!(stack_heights(&objs, 600.0, 0.7), vec![2, 1, 0]);
    }

    #[test]
    fn far_apart_in_time_do_not_stack() {
        let objs = vec![circle(0.0, 100.0, 100.0), circle(5000.0, 100.0, 100.0)];
        assert_eq!(stack_heights(&objs, 600.0, 0.7), vec![0, 0]);
    }

    #[test]
    fn apply_moves_up_left() {
        let mut objs = vec![circle(0.0, 100.0, 100.0)];
        apply(&mut objs, &[2], 30.0);
        assert_eq!(objs[0].pos, Vec2::new(94.0, 94.0));
    }
}
