//! Asteroids that plays itself: a ship dodges the rocks that drift in from every side
//! and shoots them, big ones into two small ones.
use super::bullets::{Bullets, FIELD, FRAME, Point, Target, covered, minus, plus, towards};
use crate::board::Board;
use crate::random::Random;
use crate::values::{BLACK, Rgb, mix};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::time::Duration;

/// The least time between shots.
const RELOAD: Duration = Duration::from_secs(1);
/// The ship stays over the letters, where no gap between keys can hide it.
const ROOM: [(f64, f64); 2] = [(2.5, 15.5), (2.5, 6.8)];
/// The middle of the G key.
const HOME: Point = (7.75, 5.0);
/// How wide rocks are, in keys.
const BIG: f64 = 2.0;
const SMALL: f64 = 1.0;
/// Speeds as a multiple of the usual speed of a rock.
const SHIP: f64 = 1.8;
const SHOT: f64 = 5.0;
/// How much faster new rocks are for every hit.
const FASTER: f64 = 0.005;
/// Time between new rocks in seconds: at first, less for every hit, and at least.
const ARRIVALS: [f64; 3] = [1.2, 0.003, 0.8];
const BURST: Duration = Duration::from_millis(500);
/// From losing the ship until the next one.
const PAUSE: Duration = Duration::from_millis(2500);
/// Brightness steps. Fewer changes to send keep the rocks moving smoothly.
const LEVELS: f64 = 8.0;

struct Rock {
    id: u32,
    at: Point,
    speed: Point,
    size: f64,
    /// When it can be seen. A half only after its rock has visibly broken.
    from: Duration,
}

/// Something breaking up.
struct Burst {
    at: Point,
    /// A moment ahead, until the shot is seen to arrive.
    when: Duration,
    /// The width of what broke, and of the burst when it ends.
    size: f64,
    end: f64,
    ship: bool,
}

pub struct Asteroids {
    ship: Point,
    speed: Point,
    /// Where the nose points, in radians.
    heading: f64,
    /// When the ship was hit.
    lost: Option<Duration>,
    /// When it last shot.
    fired: Option<Duration>,
    rocks: Vec<Rock>,
    shots: Bullets,
    bursts: Vec<Burst>,
    /// Seconds until the next rock.
    next: f64,
    hits: u32,
    /// Rocks so far, which also numbers them.
    born: u32,
    /// The usual speed of a rock, in keys a second.
    pace: f64,
}

impl Rock {
    fn target(&self) -> Target {
        Target {
            id: self.id,
            at: self.at,
            speed: self.speed,
            size: (self.size, self.size),
        }
    }
}

impl Asteroids {
    pub fn new(pace: f64) -> Self {
        Self {
            ship: HOME,
            speed: (0.0, 0.0),
            heading: -FRAC_PI_2,
            lost: None,
            fired: None,
            rocks: Vec::new(),
            shots: Bullets::new(pace * SHOT),
            bursts: Vec::new(),
            next: 0.0,
            hits: 0,
            born: 0,
            pace,
        }
    }

    /// Play one [`FRAME`].
    pub fn step(&mut self, random: &mut Random, now: Duration) {
        let dt = FRAME.as_secs_f64();
        self.bursts
            .retain(|b| now.saturating_sub(b.when) < BURST * 2);
        for rock in &mut self.rocks {
            rock.at = plus(rock.at, rock.speed, dt);
        }
        // Gone once it is off the board and not on its way in.
        self.rocks.retain(|r| {
            let out = |p: f64, v: f64, end: f64| {
                (p < -r.size / 2.0 && v <= 0.0) || (p > end + r.size / 2.0 && v >= 0.0)
            };
            !out(r.at.0, r.speed.0, FIELD.0) && !out(r.at.1, r.speed.1, FIELD.1)
        });
        self.next -= dt;
        if self.next <= 0.0 {
            self.next = (ARRIVALS[0] - ARRIVALS[1] * f64::from(self.hits)).max(ARRIVALS[2]);
            self.arrive(random, now);
        }
        self.break_rocks(random, now);
        if let Some(lost) = self.lost {
            if now.saturating_sub(lost) > PAUSE {
                // Rocks that are still around stay, but not where the ship appears.
                self.rocks.retain(|r| r.target().gap(HOME) > 4.0);
                let (rocks, born) = (std::mem::take(&mut self.rocks), self.born);
                *self = Self {
                    rocks,
                    born,
                    next: ARRIVALS[0],
                    ..Self::new(self.pace)
                };
            }
            return;
        }
        self.steer(dt);
        self.aim(now, dt);
        if self.rocks.iter().any(|r| r.target().gap(self.ship) < 0.25) {
            self.lost = Some(now);
            self.bursts.push(Burst {
                at: self.ship,
                when: now,
                size: 0.0,
                end: 7.0,
                ship: true,
            });
        }
    }

    fn add(&mut self, at: Point, speed: Point, size: f64, from: Duration) {
        let id = self.born;
        self.born += 1;
        self.rocks.push(Rock {
            id,
            at,
            speed,
            size,
            from,
        });
    }

    /// A rock just outside one of the sides, flying in at any angle.
    fn arrive(&mut self, random: &mut Random, now: Duration) {
        let mut part = || random.below(1001) as f64 / 1000.0;
        let size = if part() < 0.65 { BIG } else { SMALL };
        let (along, turn, fast) = (part(), (part() - 0.5) * 2.2, 0.6 + 0.8 * part());
        let off = size / 2.0;
        let harder = 1.0 + FASTER * f64::from(self.hits);
        let quarter = FRAC_PI_2;
        // The long sides see as many as the short ones.
        let (at, inward) = match random.below(4) {
            0 => ((-off, along * FIELD.1), 0.0),
            1 => ((FIELD.0 + off, along * FIELD.1), 2.0 * quarter),
            2 => ((along * FIELD.0, -off), quarter),
            _ => ((along * FIELD.0, FIELD.1 + off), 3.0 * quarter),
        };
        let speed = towards(inward + turn, self.pace * fast * harder);
        self.add(at, speed, size, now);
    }

    /// Move the shots, and break what they hit.
    fn break_rocks(&mut self, random: &mut Random, now: Duration) {
        let targets = self.rocks.iter().map(Rock::target).collect();
        for (id, when) in self.shots.fly(targets, now, FRAME) {
            let Some(hit) = self.rocks.iter().position(|r| r.id == id) else {
                continue;
            };
            let rock = self.rocks.swap_remove(hit);
            self.hits += 1;
            self.bursts.push(Burst {
                at: rock.at,
                when,
                size: rock.size,
                end: rock.size + 2.0,
                ship: false,
            });
            if rock.size == BIG {
                // Two halves fly apart to either side of its old course.
                let angle = rock.speed.1.atan2(rock.speed.0);
                let fast = rock.speed.0.hypot(rock.speed.1) * 1.2;
                for side in [-1.0, 1.0] {
                    let turn = side * (0.5 + random.below(70) as f64 / 100.0);
                    let speed = towards(angle + turn, fast);
                    self.add(plus(rock.at, speed, 0.5 / fast), speed, SMALL, when);
                }
            }
        }
    }

    /// Imagine going in every direction, and take the one that stays clear of rocks.
    fn steer(&mut self, dt: f64) {
        let ship = (self.ship, self.speed);
        let push = self.pace * SHIP * 3.0;
        let around = (0..16).map(|i| towards(f64::from(i) * TAU / 16.0, push));
        let ways = around.chain([(0.0, 0.0)]).map(|way| (self.worth(way), way));
        let best = ways.max_by(|a, b| a.0.total_cmp(&b.0));
        let way = best.map_or((0.0, 0.0), |(_, way)| way);
        (self.ship, self.speed) = glide(ship, way, self.pace * SHIP, dt);
    }

    /// How good it is to keep pushing this way, for as long as a usual rock takes to
    /// cross six keys: clear of rocks first, then close to home, then at rest.
    fn worth(&self, thrust: Point) -> f64 {
        let mut ship = (self.ship, self.speed);
        let mut clear = f64::MAX;
        for i in 1..=15 {
            ship = glide(ship, thrust, self.pace * SHIP, 0.4 / self.pace);
            let after = f64::from(i) * 0.4 / self.pace;
            for rock in &self.rocks {
                let at = plus(rock.at, rock.speed, after);
                let space = Target {
                    at,
                    ..rock.target()
                }
                .gap(ship.0)
                    - 0.25;
                // What is near in time matters more.
                clear = clear.min(space + f64::from(i) * 0.08);
            }
        }
        let home = minus(ship.0, HOME);
        clear.min(2.0) * 10.0 - home.0.hypot(home.1) * 0.5 - thrust.0.hypot(thrust.1) * 0.02
    }

    /// Turn to where a rock will be when a shot gets there, and fire.
    fn aim(&mut self, now: Duration, dt: f64) {
        let targets: Vec<Target> = self.rocks.iter().map(Rock::target).collect();
        let Some(aim) = self.shots.aim(self.ship, &targets) else {
            return;
        };
        let off = (aim.angle - self.heading + PI).rem_euclid(TAU) - PI;
        let turn = 7.0 * dt;
        self.heading += off.clamp(-turn, turn);
        if off.abs() <= turn && self.fired.is_none_or(|f| now - f >= RELOAD) {
            self.fired = Some(now);
            self.shots.fire(self.ship, &aim);
        }
    }

    /// The color of every key. `colors` are the ship and the rocks.
    pub fn colors(&self, board: &Board, colors: &[Rgb; 2], shot: Rgb, now: Duration) -> Vec<Rgb> {
        let step = |level: f64| (level * LEVELS).round() / LEVELS;
        let mut all = vec![BLACK; board.keys.len()];
        let mut draw = |levels: Vec<f64>, color: Rgb| {
            for (key, level) in all.iter_mut().zip(levels) {
                *key = mix(*key, color, step(level));
            }
        };
        for r in self.rocks.iter().filter(|r| r.from <= now) {
            draw(solid(board, r.at, r.size), colors[1]);
        }
        for b in &self.bursts {
            if b.when > now {
                // The shot is still on its way, so the rock is still whole.
                draw(solid(board, b.at, b.size), colors[1]);
                continue;
            }
            let length = if b.ship { BURST * 2 } else { BURST };
            let along = ((now - b.when).as_secs_f64() / length.as_secs_f64()).min(1.0);
            // Rocks break with a flash of the shot's color.
            let light = if b.ship {
                colors[0]
            } else {
                mix(shot, colors[1], along)
            };
            let mut levels = solid(board, b.at, 1.0 + (b.end - 1.0) * along);
            levels.iter_mut().for_each(|l| *l *= (1.0 - along).powi(2));
            draw(levels, light);
        }
        let shots = board.keys.iter().map(|k| self.shots.light(k, now));
        draw(shots.collect(), shot);
        if self.lost.is_none() {
            // Always one whole key, with nothing blended.
            all[board.closest(self.ship)] = colors[0];
        }
        all
    }
}

/// Where a ship is, and how fast it goes, after pushing one way for a while. `top` is
/// its top speed. It slows down by itself and stops at the edges of its room.
fn glide((at, speed): (Point, Point), thrust: Point, top: f64, dt: f64) -> (Point, Point) {
    let mut speed = plus((speed.0 * (1.0 - dt), speed.1 * (1.0 - dt)), thrust, dt);
    let fast = speed.0.hypot(speed.1);
    if fast > top {
        speed = (speed.0 * top / fast, speed.1 * top / fast);
    }
    let mut at = plus(at, speed, dt);
    for (place, speed, (low, high)) in [
        (&mut at.0, &mut speed.0, ROOM[0]),
        (&mut at.1, &mut speed.1, ROOM[1]),
    ] {
        if *place < low || *place > high {
            *place = place.clamp(low, high);
            *speed = 0.0;
        }
    }
    (at, speed)
}

/// How much something lights each key. Between keys its light is split, so it is
/// turned up there to stay easy to see.
fn solid(board: &Board, at: Point, size: f64) -> Vec<f64> {
    let mut levels: Vec<f64> = board.keys.iter().map(|k| covered(k, at, size)).collect();
    let most = levels.iter().copied().fold(0.0, f64::max);
    levels.iter_mut().for_each(|l| *l /= most.max(1.0 / 3.0));
    levels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ship_shoots_rocks_from_every_side_at_most_once_a_second() {
        let (mut fired, mut hits, mut lives, mut from) = (0, 0, Vec::new(), [0; 4]);
        for seed in 1..10 {
            for pace in [1.0, 2.9, 7.0] {
                let mut random = Random::from(seed * 7919);
                let mut game = Asteroids::new(pace);
                let (mut last, mut t) = (None::<Duration>, 0);
                while game.lost.is_none() && t < 7500 {
                    t += 1;
                    let (shot_at, rocks) = (game.fired, game.rocks.len());
                    let before = game.hits;
                    game.step(&mut random, FRAME * t);
                    if game.fired != shot_at {
                        fired += 1;
                        assert!(last.is_none_or(|l| FRAME * t - l >= RELOAD));
                        last = game.fired;
                    }
                    if game.rocks.len() == rocks + 1 && game.hits == before {
                        let r = game.rocks.last().unwrap();
                        let side = [
                            r.at.0 < 0.0,
                            r.at.0 > FIELD.0,
                            r.at.1 < 0.0,
                            r.at.1 > FIELD.1,
                        ];
                        from[side.iter().position(|s| *s).expect("starts outside")] += 1;
                    }
                    assert!(game.rocks.len() < 60);
                    let inside = |p: f64, r: (f64, f64)| (r.0..=r.1).contains(&p);
                    assert!(inside(game.ship.0, ROOM[0]) && inside(game.ship.1, ROOM[1]));
                }
                hits += game.hits;
                lives.push((pace, FRAME * t, game.hits));
            }
        }
        for pace in [1.0, 2.9, 7.0] {
            let mut of: Vec<_> = lives
                .iter()
                .filter(|l| l.0 == pace)
                .map(|l| (l.1, l.2))
                .collect();
            of.sort();
            println!("pace {pace}: median {:?}, best {:?}", of[4], of[8]);
        }
        println!("{fired} shots, {hits} hits, from {from:?}");
        assert!(f64::from(hits) > f64::from(fired) * 0.8 && from.iter().all(|f| *f > 20));
    }

    #[test]
    fn the_ship_is_always_one_whole_key() {
        let board = Board::new();
        let mut game = Asteroids::new(2.9);
        for (x, y) in (0..=65).flat_map(|x| (0..=21).map(move |y| (x, y))) {
            game.ship = (
                ROOM[0].0 + f64::from(x) / 5.0,
                ROOM[1].0 + f64::from(y) / 5.0,
            );
            // Even with a rock, a burst and a shot right on top of it.
            game.rocks.clear();
            game.add(game.ship, (1.0, 0.0), BIG, Duration::ZERO);
            game.bursts = vec![Burst {
                at: game.ship,
                when: Duration::ZERO,
                size: BIG,
                end: 4.0,
                ship: false,
            }];
            let aim = game.shots.aim((0.0, 0.0), &[game.rocks[0].target()]);
            game.shots = Bullets::new(10.0);
            game.shots.fire(game.ship, &aim.unwrap());
            game.shots.fly(Vec::new(), Duration::ZERO, FRAME);
            let all = game.colors(&board, &[[255; 3], [192, 120, 0]], [0, 80, 255], FRAME);
            assert_eq!(all.iter().filter(|c| **c == [255; 3]).count(), 1);
            assert!(all.iter().filter(|c| **c != BLACK).count() > 1);
        }
    }

    #[test]
    fn a_rock_stays_whole_until_the_shot_arrives() {
        let board = Board::new();
        let mut game = Asteroids::new(2.9);
        game.lost = Some(Duration::ZERO); // no ship in the way
        game.add((12.0, 4.0), (0.0, 0.0), BIG, Duration::ZERO);
        let aim = game.shots.aim((8.0, 4.0), &[game.rocks[0].target()]);
        game.shots.fire((8.0, 4.0), &aim.unwrap());
        let (brown, mut step) = ([192, 120, 0], 0);
        while game.hits == 0 {
            game.break_rocks(&mut Random::from(1), FRAME * step);
            step += 1;
        }
        let hit = game.bursts[0].when;
        let under = board.closest((12.0, 4.0));
        let color = |now| game.colors(&board, &[[255; 3], brown], [0, 80, 255], now)[under];
        assert!(hit > FRAME * (step - 1) && game.rocks.len() == 2);
        // Brown, with a little of the shot that is about to hit; then a blue flash.
        let before = color(hit - Duration::from_millis(1));
        assert!(before[0] > 150 && before[2] < 60, "{before:?}");
        assert!(color(hit)[2] > 150, "{:?}", color(hit));
    }

    #[test]
    fn rocks_fly_in_many_directions() {
        let (mut game, mut random) = (Asteroids::new(1.0), Random::from(7));
        (0..400).for_each(|_| game.arrive(&mut random, Duration::ZERO));
        let eighth = |r: &Rock| (r.speed.1.atan2(r.speed.0).rem_euclid(TAU) / TAU * 8.0) as usize;
        for part in 0..8 {
            assert!(game.rocks.iter().filter(|r| eighth(r) == part).count() > 20);
        }
    }
}
