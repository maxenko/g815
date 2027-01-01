//! Shots, the same in every game: how they are aimed, fly, hit and light the keys.
//!
//! Everything is measured on the real keyboard, in key widths. Each key is lit by the
//! part of a shape that is over it, so diagonals blend instead of jumping from key to
//! key, and a wide key such as Space stays lit for as long as a shot is over it.
use crate::layout::Key;
use std::time::Duration;

/// A place or a speed (per second).
pub type Point = (f64, f64);

/// How often moving shapes are redrawn.
pub const FRAME: Duration = Duration::from_millis(40);
/// The right and bottom edges of the keys.
pub const FIELD: Point = (24.0, 7.5);
/// How long the fading light behind a shot is, in key widths.
const TRAIL: f64 = 3.5;
/// The distance between looks for a hit, and how close counts as one.
const LOOK: f64 = 0.25;
const TOUCH: f64 = 0.2;

pub fn plus(a: Point, b: Point, times: f64) -> Point {
    (a.0 + b.0 * times, a.1 + b.1 * times)
}

pub fn minus(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}

pub fn towards(angle: f64, length: f64) -> Point {
    (angle.cos() * length, angle.sin() * length)
}

/// How much of a key a square of this size covers, 0 to 1.
pub fn covered(key: &Key, (x, y): Point, size: f64) -> f64 {
    let half = size / 2.0;
    let shared = |p: f64, start: f64, size: f64| {
        let (from, to) = ((p - half).max(start), (p + half).min(start + size));
        (to - from).max(0.0)
    };
    (shared(x, key.x, key.w) * shared(y, key.y, key.h)).min(1.0)
}

/// Something to shoot at.
#[derive(Clone)]
pub struct Target {
    pub id: u32,
    /// Its middle.
    pub at: Point,
    pub speed: Point,
    /// Width and height.
    pub size: Point,
}

impl Target {
    /// How far its edge is from a point; less than 0 inside it.
    pub fn gap(&self, p: Point) -> f64 {
        let d = minus(self.at, p);
        (d.0.abs() - self.size.0 / 2.0).max(d.1.abs() - self.size.1 / 2.0)
    }

    /// How long a shot fired now takes to meet it, and where.
    fn meet(&self, from: Point, speed: f64) -> Option<(f64, Point)> {
        // |target + its speed * t| = speed * t
        let d = minus(self.at, from);
        let a = self.speed.0.powi(2) + self.speed.1.powi(2) - speed * speed;
        let b = d.0 * self.speed.0 + d.1 * self.speed.1;
        let c = d.0 * d.0 + d.1 * d.1;
        let t = (-b - (b * b - a * c).max(0.0).sqrt()) / a;
        (a < 0.0).then(|| (t, plus(self.at, self.speed, t)))
    }
}

struct Shot {
    at: Point,
    /// It follows what it was fired at, and flies straight on if that is gone.
    target: u32,
    course: f64,
}

pub struct Aim {
    pub target: u32,
    pub angle: f64,
    /// How far the shot has to fly.
    pub distance: f64,
}

/// The shots in the air, and the light they leave.
pub struct Bullets {
    /// How fast they fly.
    speed: f64,
    shots: Vec<Shot>,
    trail: Vec<(Point, Duration)>,
}

impl Bullets {
    pub fn new(speed: f64) -> Self {
        Self {
            speed,
            shots: Vec::new(),
            trail: Vec::new(),
        }
    }

    /// The target a shot would reach first, leaving out those already being shot at.
    pub fn aim(&self, from: Point, targets: &[Target]) -> Option<Aim> {
        let aims = targets.iter().filter_map(|t| {
            let (time, (x, y)) = t.meet(from, self.speed)?;
            let seen = (0.0..=FIELD.0).contains(&x) && (0.0..=FIELD.1).contains(&y);
            let free = self.shots.iter().all(|s| s.target != t.id);
            (seen && free).then(|| Aim {
                target: t.id,
                angle: (y - from.1).atan2(x - from.0),
                distance: time * self.speed,
            })
        });
        aims.min_by(|a, b| a.distance.total_cmp(&b.distance))
    }

    pub fn fire(&mut self, from: Point, aim: &Aim) {
        self.shots.push(Shot {
            at: from,
            target: aim.target,
            course: aim.angle,
        });
    }

    /// Fly for a while from `now`. Returns what was hit, and when.
    pub fn fly(
        &mut self,
        mut targets: Vec<Target>,
        now: Duration,
        time: Duration,
    ) -> Vec<(u32, Duration)> {
        let fade = self.fade();
        self.trail
            .retain(|(_, when)| now.saturating_sub(*when) < fade);
        let mut hits = Vec::new();
        let steps = (self.speed * time.as_secs_f64() / LOOK).ceil().max(1.0) as u32;
        let part = time / steps;
        for i in 1..=steps {
            let when = now + part * i;
            self.shots.retain_mut(|shot| {
                let aim = targets.iter().find(|t| t.id == shot.target);
                let length = self.speed * part.as_secs_f64();
                if let Some((_, to)) = aim.and_then(|t| t.meet(shot.at, self.speed)) {
                    let d = minus(to, shot.at);
                    if d.0.hypot(d.1) > length {
                        shot.course = d.1.atan2(d.0);
                    }
                }
                shot.at = plus(shot.at, towards(shot.course, length), 1.0);
                self.trail.push((shot.at, when));
                if let Some(hit) = targets.iter().position(|t| t.gap(shot.at) < TOUCH) {
                    hits.push((targets.swap_remove(hit).id, when));
                    return false;
                }
                let inside = |p: f64, end: f64| (-1.0..end + 1.0).contains(&p);
                inside(shot.at.0, FIELD.0) && inside(shot.at.1, FIELD.1)
            });
        }
        hits
    }

    /// How long their light takes to fade.
    fn fade(&self) -> Duration {
        Duration::from_secs_f64(TRAIL / self.speed)
    }

    /// Whether any light is left.
    pub fn is_lit(&self) -> bool {
        !self.trail.is_empty()
    }

    /// How much they light a key.
    pub fn light(&self, key: &Key, now: Duration) -> f64 {
        let fade = self.fade().as_secs_f64();
        let passed = self.trail.iter().filter(|p| p.1 <= now);
        let light = passed.map(|&(at, when)| {
            let left = 1.0 - (now - when).as_secs_f64() / fade;
            // Squared: eyes see half the light as most of it.
            covered(key, at, 1.0) * left.max(0.0).powi(2)
        });
        light.fold(0.0, f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout;

    const MS: Duration = Duration::from_millis(1);

    fn key(name: &str) -> Key {
        layout::keys().into_iter().find(|k| k.name == name).unwrap()
    }

    fn middle(name: &str) -> Point {
        let k = key(name);
        (k.x + k.w / 2.0, k.y + k.h / 2.0)
    }

    fn target(at: Point, speed: Point) -> Target {
        let size = (1.0, 1.0);
        Target {
            id: 1,
            at,
            speed,
            size,
        }
    }

    /// Light on the keys every 5 ms while one shot flies from a key to a target.
    fn watch(from: &str, mut to: Target, names: &[&str]) -> (Vec<Vec<f64>>, Option<Duration>) {
        let (mut b, mut hit, mut seen) = (Bullets::new(14.0), None, Vec::new());
        let aim = b.aim(middle(from), &[to.clone()]).unwrap();
        b.fire(middle(from), &aim);
        let keys: Vec<Key> = names.iter().map(|n| key(n)).collect();
        for i in 0..50 {
            let targets = if hit.is_none() {
                vec![to.clone()]
            } else {
                vec![]
            };
            hit = hit.or(b.fly(targets, FRAME * i, FRAME).first().map(|h| h.1));
            to.at = plus(to.at, to.speed, FRAME.as_secs_f64());
            for ms in (0..40).step_by(5) {
                let now = FRAME * i + MS * ms;
                seen.push(keys.iter().map(|k| b.light(k, now)).collect());
            }
        }
        (seen, hit)
    }

    #[test]
    fn the_field_ends_where_the_keys_do() {
        let keys = layout::keys();
        let right = keys.iter().map(|k| k.x + k.w).fold(0.0, f64::max);
        let bottom = keys.iter().map(|k| k.y + k.h).fold(0.0, f64::max);
        assert_eq!((right, bottom), FIELD);
    }

    #[test]
    fn wide_keys_stay_lit_for_as_long_as_a_shot_is_over_them() {
        let names = ["lalt", "space", "ralt", "q", "w"];
        let bright = |from: &str, to: &str, i: usize| {
            let (seen, hit) = watch(from, target(middle(to), (0.0, 0.0)), &names);
            assert!(hit.is_some());
            seen.iter().filter(|s| s[i] > 0.9).count() as f64 * 0.005
        };
        let (space, w) = (bright("lctrl", "right", 1), bright("tab", "p", 4));
        // 14 keys a second: the other 5.25 key widths of Space take 375 ms.
        assert!((space - w - 5.25 / 14.0).abs() < 0.04, "{space} {w}");
    }

    #[test]
    fn a_trail_fades_over_about_three_keys() {
        let names = ["q", "w", "e", "r", "t", "y", "u"];
        let (seen, _) = watch("tab", target(middle("p"), (0.0, 0.0)), &names);
        let over = seen.iter().find(|s| s[5] > 0.9).unwrap();
        assert!(over[..6].windows(2).all(|w| w[0] <= w[1]), "{over:?}");
        assert!(over[3] > 0.1 && over[0] < 0.01, "{over:?}");
    }

    #[test]
    fn a_diagonal_shot_blends_over_neighbours() {
        // Without the key it starts on, which lights up at once.
        let all = layout::keys().into_iter().map(|k| k.name);
        let all: Vec<&str> = all.filter(|k| *k != "lshift").collect();
        let (seen, hit) = watch("lshift", target(middle("f8"), (0.0, 0.0)), &all);
        assert!(hit.is_some());
        let partly = |s: &Vec<f64>| s.iter().filter(|l| (0.1..0.9).contains(*l)).count();
        assert!(seen.iter().map(partly).max().unwrap() >= 3);
        for pair in seen.windows(2) {
            let jump = pair[0].iter().zip(&pair[1]).map(|(a, b)| (a - b).abs());
            assert!(jump.fold(0.0, f64::max) < 0.4);
        }
    }

    #[test]
    fn moving_targets_are_hit() {
        for i in 0..40 {
            let speed = towards(f64::from(i) * 0.157, 5.0);
            let (_, hit) = watch("g", target((14.0, 4.0), speed), &[]);
            assert!(hit.is_some(), "{speed:?}");
        }
    }
}
