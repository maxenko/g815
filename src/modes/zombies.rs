//! The zombie chase: one survivor, more and more zombies, and bullets that appear
//! where the user presses a key.
use super::bullets::{Bullets, Target};
use crate::board::Board;
use crate::random::Random;
use crate::values::{BLACK, Rgb, mix};
use std::time::Duration;

/// Steps between new zombies: at first, less for every kill, and at least.
const SPAWN: [usize; 3] = [50, 2, 12];
/// Bullets that can lie around, and that the survivor can carry.
const LYING: usize = 5;
const CARRIED: usize = 3;
/// How far the survivor shoots, in key widths. Waiting for that wastes no bullets.
const RANGE: f64 = 9.0;
/// Steps between shots.
const RELOAD: usize = 3;
/// Key widths a shot flies in one step.
const SHOT: f64 = 2.0;
const DEATH: Duration = Duration::from_millis(1000);

/// Keys are numbered as on the [`Board`] everywhere in this file.
struct Zombie {
    id: u32,
    at: usize,
}

/// The end of a chase: the infection spreads from where the survivor was caught.
struct Caught {
    /// How many steps each key is from there.
    distance: Vec<usize>,
    /// Steps since then.
    steps: usize,
}

pub struct Zombies {
    /// The survivor.
    runner: usize,
    zombies: Vec<Zombie>,
    /// Zombies so far, which also numbers them.
    born: u32,
    /// Steps until the next one.
    next: usize,
    kills: usize,
    caught: Option<Caught>,
    /// Bullets lying around, and how many the survivor carries.
    bullets: Vec<usize>,
    ammo: usize,
    /// Steps until the survivor can shoot again.
    reload: usize,
    shots: Bullets,
    /// Where zombies are hit, and when.
    dying: Vec<(usize, Duration)>,
    /// How long a step takes.
    period: Duration,
}

/// Blink, blink, fade: how bright a zombie is this long after it was hit.
fn death(age: Duration) -> f64 {
    match age.as_millis() {
        0..90 | 200..290 => 0.0,
        90..200 | 290..400 => 1.0,
        // Squared: eyes see half the light as most of it.
        ms => (1.0 - (ms - 400) as f64 / 600.0).max(0.0).powi(2),
    }
}

impl Zombies {
    pub fn new(board: &Board, random: &mut Random, period: Duration) -> Self {
        let runner = random.below(board.keys.len());
        let steps = board.steps_from(&[runner]);
        let first = (0..steps.len()).max_by_key(|&i| steps[i]).unwrap_or(0);
        Self {
            runner,
            zombies: vec![Zombie { id: 0, at: first }],
            born: 1,
            next: SPAWN[0],
            kills: 0,
            caught: None,
            bullets: Vec::new(),
            ammo: 0,
            reload: 0,
            shots: Bullets::new(SHOT / period.as_secs_f64()),
            dying: Vec::new(),
            period,
        }
    }

    fn zombie_on(&self, key: usize) -> bool {
        self.zombies.iter().any(|z| z.at == key)
    }

    /// The user pressed a key: a bullet appears there, or beside a zombie on it.
    pub fn press(&mut self, board: &Board, key: usize) {
        if self.caught.is_some() {
            return;
        }
        let mut places = [key].into_iter().chain(board.near[key].iter().copied());
        let Some(key) = places.find(|&k| !self.zombie_on(k)) else {
            return;
        };
        if key == self.runner {
            self.ammo = (self.ammo + 1).min(CARRIED);
        } else if !self.bullets.contains(&key) {
            if self.bullets.len() == LYING {
                self.bullets.remove(0);
            }
            self.bullets.push(key);
        }
    }

    /// Play one step, which starts at `now`. `speed` is how likely a zombie is to
    /// move in it; the survivor always can.
    pub fn step(&mut self, board: &Board, random: &mut Random, speed: f64, now: Duration) {
        self.dying
            .retain(|(_, died)| now.saturating_sub(*died) < DEATH);
        if let Some(caught) = &mut self.caught {
            caught.steps += 1;
            // Everyone is infected; linger, then start over.
            if caught.steps > caught.distance.iter().max().unwrap_or(&0) + 12 {
                *self = Self::new(board, random, self.period);
            }
            return;
        }
        self.run(board, random, speed);
        self.chase(board, random, speed);
        if self.zombie_on(self.runner) {
            self.caught = Some(Caught {
                distance: board.steps_from(&[self.runner]),
                steps: 0,
            });
            return;
        }
        self.shoot(board, now);
    }

    /// Move the survivor along a safe way to a bullet, or to the safest place.
    fn run(&mut self, board: &Board, random: &mut Random, speed: f64) {
        let places: Vec<usize> = self.zombies.iter().map(|z| z.at).collect();
        let danger = board.steps_from(&places);
        // Every key it can get to before a zombie might be there, and the first
        // step of the way: how it slips past instead of ending up in a corner.
        // Right next to a zombie is too close, as they move in the same step.
        let safe = |key: usize, steps: usize| danger[key] as f64 > steps as f64 * speed + 1.0;
        let mut ways = vec![None; board.keys.len()];
        ways[self.runner] = Some((0, self.runner));
        let mut line = std::collections::VecDeque::from([self.runner]);
        while let Some(key) = line.pop_front() {
            let (steps, first) = ways[key].expect("in line");
            for &next in &board.near[key] {
                if ways[next].is_none() && safe(next, steps + 1) {
                    ways[next] = Some((steps + 1, if steps == 0 { next } else { first }));
                    line.push_back(next);
                }
            }
        }
        let bullets = self.bullets.iter().filter_map(|&b| ways[b]);
        let fetch = bullets.min().filter(|_| self.ammo < CARRIED);
        let mut refuge = || {
            let worth = |(key, way): (usize, &Option<(usize, usize)>)| {
                let (steps, first) = (*way)?;
                // Far from zombies and with ways out, but not a long walk.
                let exits = board.near[key].len().min(5);
                let good = danger[key].min(12) * 4 + exits * 4 + random.below(4);
                let caught = if danger[key] < 2 { 100 } else { 0 };
                Some((good as i64 - steps as i64 - caught, first))
            };
            ways.iter().enumerate().filter_map(worth).max()
        };
        if let Some((_, first)) = fetch.or_else(|| refuge().map(|(_, first)| (0, first))) {
            self.runner = first;
        }
        if danger[self.runner] < 2 {
            // No safe way out: take whatever is furthest from them.
            let around = board.near[self.runner].iter().copied();
            self.runner = around
                .chain([self.runner])
                .max_by_key(|&i| danger[i])
                .unwrap_or(0);
        }
        if let Some(found) = self.bullets.iter().position(|&b| b == self.runner)
            && self.ammo < CARRIED
        {
            self.bullets.remove(found);
            self.ammo += 1;
        }
    }

    /// Move the zombies closer, and let new ones appear.
    fn chase(&mut self, board: &Board, random: &mut Random, speed: f64) {
        let scent = board.steps_from(&[self.runner]);
        for z in 0..self.zombies.len() {
            if !random.chance(speed) {
                continue;
            }
            let near = board.near[self.zombies[z].at].iter().copied();
            let free = near.filter(|&i| !self.zombie_on(i));
            if let Some(next) = free.min_by_key(|&i| (scent[i] * 2 + random.below(3), i)) {
                self.zombies[z].at = next;
            }
        }
        // The infection spreads, never right next to the survivor.
        self.next = self.next.saturating_sub(1);
        if self.next == 0 {
            self.next = SPAWN[0].saturating_sub(SPAWN[1] * self.kills).max(SPAWN[2]);
            let far: Vec<usize> = (0..scent.len())
                .filter(|&i| (4..usize::MAX).contains(&scent[i]) && !self.zombie_on(i))
                .collect();
            if let Some(&at) = far.get(random.below(far.len())) {
                let id = self.born;
                self.zombies.push(Zombie { id, at });
                self.born += 1;
            }
        }
    }

    /// Fire at the closest zombie, and move the shots that are in the air.
    fn shoot(&mut self, board: &Board, now: Duration) {
        let targets: Vec<Target> = self
            .zombies
            .iter()
            .map(|z| {
                let key = &board.keys[z.at];
                Target {
                    id: z.id,
                    at: board.center(z.at),
                    speed: (0.0, 0.0),
                    size: (key.w, key.h),
                }
            })
            .collect();
        self.reload = self.reload.saturating_sub(1);
        if self.ammo > 0 && self.reload == 0 {
            let from = board.center(self.runner);
            let aim = self
                .shots
                .aim(from, &targets)
                .filter(|a| a.distance <= RANGE);
            if let Some(aim) = aim {
                self.ammo -= 1;
                self.reload = RELOAD;
                self.shots.fire(from, &aim);
            }
        }
        for (id, when) in self.shots.fly(targets, now, self.period) {
            if let Some(hit) = self.zombies.iter().position(|z| z.id == id) {
                self.dying.push((self.zombies.remove(hit).at, when));
                self.kills += 1;
            }
        }
    }

    /// Whether something moves or fades between steps.
    pub fn is_lively(&self) -> bool {
        self.caught.is_none() && (!self.dying.is_empty() || self.shots.is_lit())
    }

    /// The color of a key. `colors` are the survivor and the zombies.
    pub fn color(
        &self,
        board: &Board,
        i: usize,
        colors: &[Rgb; 2],
        bullet: Rgb,
        now: Duration,
    ) -> Rgb {
        if let Some(caught) = &self.caught {
            let infected = caught.distance[i] <= caught.steps || self.zombie_on(i);
            return if infected { colors[1] } else { BLACK };
        }
        if i == self.runner {
            return match self.ammo {
                0 => colors[0],
                _ => mix(colors[0], bullet, 0.5), // armed
            };
        }
        let died = self.dying.iter().rev().find(|d| d.0 == i);
        // It stands until the shot has visibly got there.
        if self.zombie_on(i) || died.is_some_and(|d| d.1 > now) {
            return colors[1];
        }
        if self.bullets.contains(&i) {
            return bullet;
        }
        let under = died.map_or(BLACK, |d| mix(BLACK, colors[1], death(now - d.1)));
        mix(under, bullet, self.shots.light(&board.keys[i], now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modes::bullets::FRAME;

    const STEP: Duration = Duration::from_millis(140);
    const COLORS: [Rgb; 2] = [[255; 3], [255, 0, 0]];
    const GOLD: Rgb = [255, 160, 0];

    #[test]
    fn a_dying_zombie_blinks_twice_and_fades() {
        let shown: Vec<f64> = (0..26).map(|i| death(FRAME * i)).collect();
        let flips = shown.windows(2).filter(|w| (w[0] - w[1]).abs() == 1.0);
        assert_eq!(flips.count(), 3, "{shown:?}"); // dark, lit, dark, lit
        assert!(shown[10..].windows(2).all(|w| w[1] <= w[0]));
        assert_eq!(death(DEATH), 0.0);
    }

    #[test]
    fn pressed_keys_arm_the_survivor_and_every_shot_kills() {
        let board = Board::new();
        let (mut with, mut without, mut kills, mut total) = (0, 0, 0, 0);
        for seed in 1..40 {
            for armed in [false, true] {
                let mut random = Random::from(seed * 7919);
                let mut z = Zombies::new(&board, &mut random, STEP);
                let (mut fired, mut died, mut steps) = (0, 0, 0);
                while z.caught.is_none() && steps < 3000 {
                    steps += 1;
                    if armed && steps % 20 == 0 {
                        z.press(&board, random.below(board.keys.len()));
                    }
                    let (ammo, alive, born) = (z.ammo, z.zombies.len(), z.born);
                    z.step(&board, &mut random, 0.25, STEP * steps);
                    fired += usize::from(z.reload == RELOAD);
                    died += alive + (z.born - born) as usize - z.zombies.len();
                    assert!(armed || (ammo, fired) == (0, 0));
                }
                total += fired;
                kills += died;
                *(if armed { &mut with } else { &mut without }) += steps;
            }
        }
        println!(
            "{kills} kills, {} steps armed, {} unarmed",
            with / 39,
            without / 39
        );
        assert!(kills > 39 * 5 && with > without, "{kills} {with} {without}");
        // Some are still flying when the chase ends.
        assert!(kills * 100 >= total * 95, "{kills} of {total} shots hit");
    }

    #[test]
    fn a_bullet_lies_where_the_key_was_pressed() {
        let board = Board::new();
        let mut z = Zombies::new(&board, &mut Random::from(5), STEP);
        let (zombie, free) = (
            z.zombies[0].at,
            (0..board.keys.len())
                .find(|&i| i != z.runner && !z.zombie_on(i))
                .unwrap(),
        );
        z.press(&board, free);
        assert_eq!(z.color(&board, free, &COLORS, GOLD, STEP), GOLD);
        z.press(&board, zombie); // beside it, not under it
        assert_eq!(z.bullets.len(), 2);
        assert_eq!(z.color(&board, zombie, &COLORS, GOLD, STEP), COLORS[1]);
        z.press(&board, z.runner);
        assert_eq!(z.ammo, 1);
        (0..board.keys.len()).for_each(|k| z.press(&board, k));
        assert_eq!((z.bullets.len(), z.ammo), (LYING, 2));
    }

    #[test]
    fn a_zombie_stands_until_the_shot_arrives() {
        let board = Board::new();
        let find = |name: &str| board.keys.iter().position(|k| k.name == name).unwrap();
        let (mut z, r) = (Zombies::new(&board, &mut Random::from(1), STEP), find("r"));
        (z.runner, z.zombies[0].at, z.ammo) = (find("q"), r, 1);
        z.shoot(&board, Duration::ZERO);
        z.shoot(&board, STEP);
        assert!(z.zombies.is_empty());
        let hit = z.dying[0].1;
        let color = |now| z.color(&board, r, &COLORS, GOLD, now);
        assert_eq!(color(hit - Duration::from_millis(5)), COLORS[1]);
        assert_ne!(color(hit), COLORS[1]);
        assert!(hit > STEP && z.is_lively());
    }
}
