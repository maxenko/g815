//! Ready-made shows played by this program: waves, chaos, a battle, zombies,
//! a bouncing key and asteroids.
use crate::Result;
use crate::asteroids::Asteroids;
use crate::bullets::FRAME;
use crate::layout::{self, Key};
use crate::look::{Rgb, led, number, rgb};
use crate::timeline::mix;
use crate::zombies::Zombies;
use std::collections::BTreeMap;
use std::time::Duration;
use toml::{Table, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Waves,
    Chaos,
    Battle,
    Zombies,
    Bounce,
    Asteroids,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Up,
    Down,
    /// From the middle row towards both edges.
    Both,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub kind: Kind,
    /// Wave colors, the two armies, the survivor and the zombies, the
    /// bouncing key and the rest, or the ship and the rocks.
    pub colors: [Rgb; 2],
    /// Zombies and asteroids: bullets and shots.
    pub bullet: Rgb,
    /// Zombies: how fast they are next to the survivor, 0 to 1.
    pub zombie_speed: f64,
    /// One full wave, the average time between changes of a chaos key, how long an
    /// asteroid takes to cross a key, or one step
    /// of anything else.
    pub period: Duration,
    pub direction: Direction,
    /// Chaos: one random color for the whole keyboard.
    pub whole: bool,
    scale: f64,
}

pub(crate) const BLACK: Rgb = [0; 3];
/// Color steps between the two wave colors. Few, so rows change one at a time.
const WAVE_STEPS: f64 = 8.0;
/// Chaos redraws its fading keys this often. With every key on its own, a quarter
/// of them fading is as much as the keyboard can take in that time.
const CHAOS_STEP: Duration = Duration::from_millis(60);
const FADING: f64 = 0.25;
/// One color for the whole keyboard is cheap to send, so it can fade for longer.
const WHOLE_STEP: Duration = Duration::from_millis(30);
const WHOLE_FADING: f64 = 0.6;
/// The shortest time between changes that still looks soft.
const SOFTEST: [Duration; 2] = [Duration::from_millis(2500), Duration::from_millis(1500)];

impl Mode {
    pub(crate) fn parse(t: &Table, scale: f64) -> Result<Self> {
        let text = |name: &str| t.get(name).and_then(Value::as_str);
        let (kind, colors, period) = match text("kind") {
            Some("waves") => (Kind::Waves, ["ff2000", "0040ff"], 3000),
            Some("chaos") => (Kind::Chaos, ["ffffff", "ffffff"], 4000),
            Some("battle") => (Kind::Battle, ["0050ff", "ff3000"], 80),
            Some("zombies") => (Kind::Zombies, ["ffffff", "ff0000"], 140),
            Some("bounce") => (Kind::Bounce, ["e5ff00", "2000a0"], 70),
            Some("asteroids") => (Kind::Asteroids, ["ffffff", "c07800"], 350),
            other => return Err(format!("unknown mode {:?}", other.unwrap_or(""))),
        };
        let color = |name, default: &str| rgb(t.get(name).unwrap_or(&default.into()), scale);
        Ok(Self {
            kind,
            colors: [color("color1", colors[0])?, color("color2", colors[1])?],
            bullet: color(
                "color3",
                if kind == Kind::Asteroids {
                    "0050ff"
                } else {
                    "ffa000"
                },
            )?,
            zombie_speed: number(t, "zombie_speed", 25)?.clamp(5, 100) as f64 / 100.0,
            period: Duration::from_millis(number(t, "period_ms", period)?.clamp(20, 60_000) as u64),
            direction: match text("direction") {
                None | Some("up") => Direction::Up,
                Some("down") => Direction::Down,
                Some("both") => Direction::Both,
                Some(other) => return Err(format!("unknown direction {other:?}")),
            },
            whole: t.get("whole").and_then(Value::as_bool).unwrap_or(false),
            scale,
        })
    }
}

/// Small xorshift generator: fast, and the same seed replays the same show.
pub(crate) struct Random(u64);

impl Random {
    #[cfg(test)]
    pub(crate) fn from(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// Different every time.
    pub(crate) fn new() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Self(now.map_or(1, |d| d.as_nanos() as u64) | 1)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n.max(1) as u64) as usize
    }

    pub(crate) fn chance(&mut self, p: f64) -> bool {
        (self.below(10_000) as f64) < p * 10_000.0
    }

    fn vivid(&mut self, scale: f64) -> Rgb {
        let hue = self.below(1536);
        let (part, up) = (hue / 256, (hue % 256) as u8);
        let down = 255 - up;
        [
            [255, up, 0],
            [down, 255, 0],
            [0, 255, up],
            [0, down, 255],
            [up, 0, 255],
            [255, 0, down],
        ][part]
            .map(|c| (f64::from(c) * scale).round() as u8)
    }
}

/// The keys as a board: where they are and which touch.
pub(crate) struct Board {
    pub leds: Vec<u8>,
    pub keys: Vec<Key>,
    pub near: Vec<Vec<usize>>,
}

impl Board {
    pub fn new() -> Self {
        let keys = layout::keys();
        // Gaps between key blocks count as touching; 1.0 would skip a row.
        let gap = |p: f64, l: f64, q: f64, m: f64| (q - p - l).max(p - q - m);
        let near = keys.iter().enumerate().map(|(i, a)| {
            let touches = |b: &Key| {
                let (dx, dy) = (gap(a.x, a.w, b.x, b.w), gap(a.y, a.h, b.y, b.h));
                dx < 0.9 && dy < 0.5 && (dx < 0.0 || dy < 0.0)
            };
            (0..keys.len())
                .filter(|&j| j != i && touches(&keys[j]))
                .collect()
        });
        let near: Vec<Vec<usize>> = near.collect();
        let leds = keys
            .iter()
            .map(|k| led(k.name).expect("layout names are lights"))
            .collect();
        let mut board = Self { leds, keys, near };
        board.join_islands();
        board
    }

    pub fn center(&self, key: usize) -> (f64, f64) {
        let k = &self.keys[key];
        (k.x + k.w / 2.0, k.y + k.h / 2.0)
    }

    /// The key at a point, or the closest one to it.
    pub fn closest(&self, (x, y): (f64, f64)) -> usize {
        let off = |p: f64, start: f64, size: f64| (start - p).max(p - start - size).max(0.0);
        let distance = |k: &Key| off(x, k.x, k.w).hypot(off(y, k.y, k.h));
        let order =
            |a: &usize, b: &usize| distance(&self.keys[*a]).total_cmp(&distance(&self.keys[*b]));
        (0..self.keys.len()).min_by(order).unwrap_or(0)
    }

    /// Lone keys such as the logo get a path to their nearest neighbour.
    fn join_islands(&mut self) {
        let center = |k: &Key| (k.x + k.w / 2.0, k.y + k.h / 2.0);
        let main = self
            .keys
            .iter()
            .position(|k| k.name == "space")
            .unwrap_or(0);
        loop {
            let steps = self.steps_from(&[main]);
            let mut best: Option<(f64, usize, usize)> = None;
            for i in (0..steps.len()).filter(|&i| steps[i] == usize::MAX) {
                for j in (0..steps.len()).filter(|&j| steps[j] != usize::MAX) {
                    let ((ax, ay), (bx, by)) = (center(&self.keys[i]), center(&self.keys[j]));
                    let d = (ax - bx).hypot(ay - by);
                    if best.is_none_or(|b| d < b.0) {
                        best = Some((d, i, j));
                    }
                }
            }
            let Some((_, i, j)) = best else { return };
            self.near[i].push(j);
            self.near[j].push(i);
        }
    }

    /// Steps from the closest of `starts` to every key; `usize::MAX` if cut off.
    pub fn steps_from(&self, starts: &[usize]) -> Vec<usize> {
        let mut steps = vec![usize::MAX; self.keys.len()];
        let mut line: std::collections::VecDeque<usize> = starts.iter().copied().collect();
        starts.iter().for_each(|&s| steps[s] = 0);
        while let Some(i) = line.pop_front() {
            for &j in &self.near[i] {
                if steps[j] == usize::MAX {
                    steps[j] = steps[i] + 1;
                    line.push_back(j);
                }
            }
        }
        steps
    }
}

enum Scene {
    Waves,
    Chaos(Vec<Fader>),
    Battle(Battle),
    Zombies(Zombies),
    Bounce(Ball),
    Asteroids(Asteroids),
}

/// A point flying over the keyboard; the key under it lights up.
struct Ball {
    at: [f64; 2],
    speed: [f64; 2],
}

impl Ball {
    /// The middles of the outer keys, leaving out the sparse top row.
    const EDGES: [(f64, f64); 2] = [(0.5, 23.5), (1.75, 7.0)];

    fn new(random: &mut Random) -> Self {
        let mut start =
            |(low, high): (f64, f64)| low + (high - low) * random.below(100) as f64 / 100.0;
        let at = Self::EDGES.map(&mut start);
        let speed = [1.0, 0.6].map(|s| if random.chance(0.5) { s } else { -s });
        Self { at, speed }
    }

    fn step(&mut self, random: &mut Random) {
        for (axis, (low, high)) in Self::EDGES.into_iter().enumerate() {
            let next = self.at[axis] + self.speed[axis];
            self.at[axis] = if next < low {
                2.0 * low - next
            } else if next > high {
                2.0 * high - next
            } else {
                next
            };
            if next < low || next > high {
                self.speed[axis] = -self.speed[axis];
                // A new angle each time, so it never settles into a loop.
                let steep = 0.35 + random.below(51) as f64 / 100.0;
                self.speed[1] = steep.copysign(self.speed[1]);
            }
        }
    }

    fn key(&self, board: &Board) -> usize {
        board.closest((self.at[0], self.at[1]))
    }
}

/// A chaos key: holds a color, fades out, and fades back in with the next one.
struct Fader {
    now: Rgb,
    next: Rgb,
    /// When the fade starts, in seconds of play.
    fade: f64,
}

impl Fader {
    fn at(&mut self, time: f64, cycle: f64, fading: f64, random: &mut Random, scale: f64) -> Rgb {
        let length = cycle * fading;
        if time - self.fade > cycle * 10.0 {
            self.fade = time; // the PC was asleep
        }
        while time >= self.fade + length {
            self.now = std::mem::replace(&mut self.next, random.vivid(scale));
            let rest = (cycle - length) * (0.5 + random.below(1001) as f64 / 1000.0);
            self.fade += length + rest;
        }
        let along = ((time - self.fade) / length).max(0.0);
        let level = (1.0 - 2.0 * along).abs();
        // Eased at both ends, then squared: eyes see half the light as most of it.
        let level = (level * level * (3.0 - 2.0 * level)).powi(2);
        mix(BLACK, if along < 0.5 { self.now } else { self.next }, level)
    }
}

/// A mode being played.
pub struct Show {
    mode: Mode,
    board: Board,
    random: Random,
    scene: Scene,
    steps: u128,
}

#[derive(Default)]
struct Battle {
    /// 0 is nobody's yet.
    owner: Vec<u8>,
    /// Steps each key still flashes for.
    flash: Vec<u8>,
    marched: f64,
    momentum: f64,
    fought: u32,
    won: u32,
}

impl Battle {
    fn new(board: &Board) -> Self {
        let none = vec![0; board.keys.len()];
        Self {
            owner: none.clone(),
            flash: none,
            ..Self::default()
        }
    }

    fn step(&mut self, board: &Board, random: &mut Random) {
        self.flash.iter_mut().for_each(|f| *f = f.saturating_sub(1));
        if self.won > 0 {
            self.won += 1;
            if self.won > 24 {
                *self = Self::new(board);
            }
            return;
        }
        if self.owner.contains(&0) {
            self.marched += 0.5;
            let width = board.keys.iter().map(|k| k.x + k.w).fold(0.0, f64::max);
            for (i, k) in board.keys.iter().enumerate() {
                if self.owner[i] == 0 {
                    // Ragged lines: some soldiers run ahead.
                    let reach = self.marched + random.below(3) as f64 * 0.5;
                    let middle = k.x + k.w / 2.0;
                    if middle <= reach.min(width / 2.0) {
                        self.owner[i] = 1;
                    } else if width - middle <= reach.min(width / 2.0) {
                        self.owner[i] = 2;
                    }
                }
            }
            return;
        }
        // Luck swings back and forth, but a long war favors the bigger army.
        self.fought += 1;
        let first = self.owner.iter().filter(|o| **o == 1).count() as f64;
        let lead = first / self.owner.len() as f64 - 0.5;
        self.momentum =
            (self.momentum + (random.below(201) as f64 - 100.0) / 400.0).clamp(-1.0, 1.0);
        let odds = 0.5 + 0.3 * self.momentum + lead * f64::from(self.fought) / 300.0;
        for _ in 0..3 {
            let attacker = if random.chance(odds) { 1 } else { 2 };
            let allies = |i: usize| {
                board.near[i]
                    .iter()
                    .filter(|&&j| self.owner[j] == attacker)
                    .count()
            };
            let front: Vec<usize> = (0..self.owner.len())
                .filter(|&i| self.owner[i] != attacker && allies(i) > 0)
                .collect();
            let Some(&a) = front.get(random.below(front.len())) else {
                continue;
            };
            let b = front[random.below(front.len())];
            let taken = if allies(a) >= allies(b) { a } else { b };
            self.owner[taken] = attacker;
            self.flash[taken] = 2;
        }
        if self.owner.iter().all(|o| *o == self.owner[0]) {
            self.won = 1;
        }
    }

    fn color(&self, i: usize, colors: &[Rgb; 2], white: Rgb) -> Rgb {
        match self.owner[i] {
            0 => BLACK,
            _ if self.won == 0 && self.flash[i] > 0 => white,
            // The winners cheer.
            _ if self.won % 8 >= 5 => BLACK,
            n => colors[usize::from(n) - 1],
        }
    }
}

impl Show {
    pub(crate) fn new(mode: Mode, mut random: Random) -> Self {
        let board = Board::new();
        let scene = match mode.kind {
            Kind::Waves => Scene::Waves,
            Kind::Chaos => Scene::Chaos(Vec::new()),
            Kind::Battle => Scene::Battle(Battle::new(&board)),
            Kind::Zombies => Scene::Zombies(Zombies::new(&board, &mut random, mode.period)),
            Kind::Bounce => Scene::Bounce(Ball::new(&mut random)),
            Kind::Asteroids => Scene::Asteroids(Asteroids::new(1.0 / mode.period.as_secs_f64())),
        };
        Self {
            mode,
            board,
            random,
            scene,
            steps: 0,
        }
    }

    /// The user pressed the key with this light.
    pub fn press(&mut self, led: u8) {
        if let (Scene::Zombies(zombies), Some(key)) = (
            &mut self.scene,
            self.board.leds.iter().position(|l| *l == led),
        ) {
            zombies.press(&self.board, key);
        }
    }

    /// Whether key presses change anything.
    pub fn wants_presses(&self) -> bool {
        matches!(self.scene, Scene::Zombies(_))
    }

    /// The colors after playing for `elapsed`, and how long until they change.
    pub fn at(&mut self, leds: &[u8], elapsed: Duration) -> (BTreeMap<u8, Rgb>, Duration) {
        let whole = self.mode.whole;
        let period = match self.mode.kind {
            Kind::Chaos if whole => WHOLE_STEP,
            Kind::Chaos => CHAOS_STEP,
            Kind::Asteroids => FRAME,
            _ => self.mode.period,
        };
        let due = elapsed.as_nanos() / period.as_nanos() + 1;
        // After a long pause, such as sleep, carry on instead of catching up.
        if due - self.steps.min(due) > 5 {
            self.steps = due - 1;
        }
        while self.steps < due {
            self.steps += 1;
            match &mut self.scene {
                Scene::Waves => {}
                Scene::Chaos(_) => {}
                Scene::Battle(battle) => battle.step(&self.board, &mut self.random),
                Scene::Zombies(zombies) => {
                    let now = period * (self.steps - 1) as u32;
                    let speed = self.mode.zombie_speed;
                    zombies.step(&self.board, &mut self.random, speed, now);
                }
                Scene::Bounce(ball) => ball.step(&mut self.random),
                Scene::Asteroids(game) => {
                    game.step(&mut self.random, period * (self.steps - 1) as u32);
                }
            }
        }
        if let Scene::Chaos(keys) = &mut self.scene {
            let (random, scale) = (&mut self.random, self.mode.scale);
            let cycle = self
                .mode
                .period
                .max(SOFTEST[usize::from(whole)])
                .as_secs_f64();
            let count = if whole { 1 } else { leds.len() };
            while keys.len() < count {
                // Starting at different times keeps them out of step.
                let fade = cycle * random.below(1000) as f64 / 1000.0;
                keys.push(Fader {
                    now: random.vivid(scale),
                    next: random.vivid(scale),
                    fade,
                });
            }
            let fading = if whole { WHOLE_FADING } else { FADING };
            let time = elapsed.as_secs_f64();
            let shown: Vec<Rgb> = keys
                .iter_mut()
                .map(|k| k.at(time, cycle, fading, random, scale))
                .collect();
            let colors = leds
                .iter()
                .enumerate()
                .map(|(i, &led)| (led, shown[i % count]))
                .collect();
            return (colors, period);
        }
        let wait = Duration::from_nanos((due * period.as_nanos() - elapsed.as_nanos()) as u64);
        let colors = &self.mode.colors;
        let white = [(255.0 * self.mode.scale).round() as u8; 3];
        let paint = |color: &dyn Fn(usize) -> Rgb| -> BTreeMap<u8, Rgb> {
            let mut all: BTreeMap<u8, Rgb> = leds.iter().map(|&l| (l, BLACK)).collect();
            for (i, led) in self.board.leds.iter().enumerate() {
                if let Some(c) = all.get_mut(led) {
                    *c = color(i);
                }
            }
            all
        };
        match &self.scene {
            Scene::Bounce(ball) => {
                let lit = self.board.leds[ball.key(&self.board)];
                let color = |led| if led == lit { colors[0] } else { colors[1] };
                (leds.iter().map(|&led| (led, color(led))).collect(), wait)
            }
            Scene::Chaos(_) => unreachable!("returned above"),
            Scene::Battle(b) => (paint(&|i| b.color(i, colors, white)), wait),
            Scene::Zombies(z) => {
                let color = |i| z.color(&self.board, i, colors, self.mode.bullet, elapsed);
                // Shots and dying zombies move faster than the chase.
                let wait = if z.is_lively() { wait.min(FRAME) } else { wait };
                (paint(&color), wait)
            }
            Scene::Asteroids(game) => {
                let all = game.colors(&self.board, colors, self.mode.bullet, elapsed);
                (paint(&|i| all[i]), wait)
            }
            Scene::Waves => {
                let height = self
                    .board
                    .keys
                    .iter()
                    .map(|k| k.y + 1.0)
                    .fold(0.0, f64::max);
                let time = elapsed.as_secs_f64() / period.as_secs_f64();
                let color = |i: usize| {
                    let y = self.board.keys[i].y / height;
                    let along = match self.mode.direction {
                        Direction::Up => -y,
                        Direction::Down => y,
                        Direction::Both => (y - (height - 1.0) / height / 2.0).abs() * 2.0,
                    };
                    let level = 0.5 - 0.5 * ((along - time) * std::f64::consts::TAU).cos();
                    mix(
                        colors[0],
                        colors[1],
                        (level * WAVE_STEPS).round() / WAVE_STEPS,
                    )
                };
                (paint(&color), Duration::from_millis(33))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(text: &str, seed: u64) -> Show {
        Show::new(
            Mode::parse(&text.parse().unwrap(), 1.0).unwrap(),
            Random(seed | 1),
        )
    }

    /// Plays `steps` steps and returns what was shown at each.
    fn play(text: &str, seed: u64, steps: u64) -> Vec<BTreeMap<u8, Rgb>> {
        let mut show = show(&format!("{text}\nperiod_ms=100"), seed);
        let leds = show.board.leds.clone();
        (0..steps)
            .map(|i| show.at(&leds, Duration::from_millis(i * 100)).0)
            .collect()
    }

    fn count(colors: &BTreeMap<u8, Rgb>, c: Rgb) -> usize {
        colors.values().filter(|v| **v == c).count()
    }

    #[test]
    fn the_board_is_connected() {
        let board = Board::new();
        assert!(board.steps_from(&[0]).iter().all(|s| *s < 40));
    }

    #[test]
    fn battles_start_at_the_edges_and_always_end() {
        for seed in 1..40 {
            let shown = play(
                "kind='battle'\ncolor1='0000ff'\ncolor2='ff0000'",
                seed * 7919,
                1500,
            );
            let (g1, num9) = (led("g1").unwrap(), led("num9").unwrap());
            assert!(shown[3][&g1] == [0, 0, 255] && shown[3][&num9] != [0, 0, 255]);
            let total = shown[0].len();
            assert!(
                shown
                    .iter()
                    .any(|s| count(s, [0, 0, 255]) == total || count(s, [255, 0, 0]) == total),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn zombies_multiply_until_the_runner_is_caught() {
        for seed in 1..40 {
            let shown = play("kind='zombies'", seed * 104_729, 4000);
            assert_eq!(
                (count(&shown[0], [255; 3]), count(&shown[0], [255, 0, 0])),
                (1, 1)
            );
            let caught = shown
                .iter()
                .position(|s| count(s, [255; 3]) == 0)
                .unwrap_or_else(|| panic!("seed {seed}: never caught"));
            assert!(
                caught > 10 && count(&shown[caught - 1], [255, 0, 0]) >= 1,
                "seed {seed}: {caught}"
            );
            assert!(
                shown[caught..]
                    .iter()
                    .any(|s| count(s, [255, 0, 0]) == s.len())
            );
            assert!(
                shown[caught..].iter().any(|s| count(s, [255; 3]) == 1),
                "starts again"
            );
        }
    }

    #[test]
    fn waves_move_the_right_way_and_chaos_can_be_uniform() {
        let text =
            |d: &str| format!("kind='waves'\ncolor1='000000'\ncolor2='ff0000'\ndirection='{d}'");
        // When each key is brightest during one wave: rows in the order they light.
        let peak = |d: &str, name: &str| {
            let mut s = show(&format!("{}\nperiod_ms=8000", text(d)), 1);
            let id = led(name).unwrap();
            let level = |ms| f64::from(s.at(&[id], Duration::from_millis(ms)).0[&id][0]);
            let (mut sin, mut cos) = (0.0, 0.0);
            for (i, v) in (0..8000).step_by(50).map(level).enumerate() {
                let angle = i as f64 / 160.0 * std::f64::consts::TAU;
                sin += v * angle.sin();
                cos += v * angle.cos();
            }
            sin.atan2(cos).rem_euclid(std::f64::consts::TAU)
        };
        let after =
            |a: f64, b: f64| (b - a).rem_euclid(std::f64::consts::TAU) < std::f64::consts::PI;
        assert!(
            after(peak("down", "q"), peak("down", "a")) && after(peak("up", "a"), peak("up", "q"))
        );
        assert!(
            after(peak("both", "q"), peak("both", "a"))
                && after(peak("both", "q"), peak("both", "2"))
        );
        for frame in play("kind='chaos'\nwhole=true", 5, 20) {
            assert!(frame.values().all(|c| Some(c) == frame.values().next()));
        }
    }

    #[test]
    fn chaos_keys_fade_softly_and_not_together() {
        for (text, steps) in [
            ("kind='chaos'\nperiod_ms=20", 60),
            ("kind='chaos'\nwhole=true\nperiod_ms=20", 30),
        ] {
            let mut show = show(text, 9);
            let leds = show.board.leds.clone();
            let shown: Vec<_> = (0..400)
                .map(|i| show.at(&leds, Duration::from_millis(i * steps)).0)
                .collect();
            let level = |f: &BTreeMap<u8, Rgb>, l: &u8| i32::from(*f[l].iter().max().unwrap());
            let (mut most, mut faded) = (0, 0);
            for pair in shown.windows(2) {
                let changed = leds.iter().filter(|l| pair[0][l] != pair[1][l]).count();
                most = most.max(changed);
                for led in &leds {
                    let (a, b) = (level(&pair[0], led), level(&pair[1], led));
                    assert!((a - b).abs() < 110, "jumped from {a} to {b}");
                    // A new hue only ever appears through the dark.
                    faded += usize::from(a < 40 && b >= 40);
                }
            }
            assert!(faded > leds.len() * 4, "{faded} fades");
            if steps == 60 {
                assert!(most < leds.len() / 2, "{most} keys at once");
            }
        }
    }

    #[test]
    fn one_key_bounces_everywhere_without_jumping() {
        for seed in 1..20 {
            let shown = play(
                "kind='bounce'\ncolor1='ffffff'\ncolor2='000010'",
                seed * 7919,
                1500,
            );
            let board = Board::new();
            let mut seen = std::collections::BTreeSet::new();
            let mut last: Option<&Key> = None;
            for frame in &shown {
                assert_eq!(
                    (count(frame, [255; 3]), count(frame, [0, 0, 16])),
                    (1, frame.len() - 1)
                );
                let lit = frame.iter().find(|(_, c)| **c == [255; 3]).unwrap().0;
                let key = &board.keys[board.leds.iter().position(|l| l == lit).unwrap()];
                if let Some(last) = last {
                    let gap = |p: f64, l: f64, q: f64, m: f64| (q - p - l).max(p - q - m);
                    assert!(
                        gap(key.x, key.w, last.x, last.w) < 2.0
                            && gap(key.y, key.h, last.y, last.h) < 1.6,
                        "{} to {}",
                        last.name,
                        key.name
                    );
                }
                last = Some(key);
                seen.insert(key.name);
            }
            assert!(seen.len() > 70, "seed {seed}: only {} keys", seen.len());
        }
    }
}
