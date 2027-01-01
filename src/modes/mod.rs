//! Ready-made light shows. Each one has its own file here; this one reads the
//! settings and keeps the time.
//!
//! To add a show: write it in a file of its own, then add it to [`Kind`],
//! [`Mode::parse`], `Scene` and [`Show`]. The compiler points out what is missing in
//! this file. Then add it to `MODES` in the designer's `data.js`, with the same
//! default colors, and to `docs/AGENTS.md` and the README.
mod asteroids;
mod battle;
mod bombs;
mod bounce;
mod bullets;
mod chaos;
mod fireworks;
mod mirror;
mod waterfall;
mod waves;
mod zombies;

use crate::Result;
use crate::board::Board;
use crate::random::Random;
use crate::values::{BLACK, Rgb, flag, number, rgb};
use asteroids::Asteroids;
use battle::Battle;
use bombs::Bombs;
use bounce::Ball;
use bullets::FRAME;
use chaos::Chaos;
use fireworks::Fireworks;
use mirror::Mirror;
use std::collections::BTreeMap;
use std::time::Duration;
use toml::{Table, Value};
use waterfall::Waterfall;
use zombies::Zombies;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Waves,
    Chaos,
    Battle,
    Zombies,
    Bounce,
    Asteroids,
    Fireworks,
    Waterfall,
    Bombs,
    Screen,
}

/// Which way waves roll, or drops fall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Up,
    Down,
    /// From the middle row towards both edges.
    Both,
}

/// The settings of a show.
#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub kind: Kind,
    /// The two wave colors, the two armies, the survivor and the zombies, the
    /// bouncing key and the rest, the ship and the rocks, the drops and their trails,
    /// or the bombs and the explosions.
    pub colors: [Rgb; 2],
    /// The colors of fireworks. Empty for random ones.
    pub palette: Vec<Rgb>,
    /// The color of bullets and shots.
    pub bullet: Rgb,
    /// How likely a zombie is to move in each step, 0 to 1.
    pub zombie_speed: f64,
    /// The pace, which means something else to each show:
    /// - waves: how long one wave takes;
    /// - chaos: the average time between changes of a key;
    /// - asteroids: how long a rock takes to cross a key;
    /// - waterfall: how long a drop takes to cross a key;
    /// - fireworks and bombs: the average time between them;
    /// - screen: how long a change takes to come through;
    /// - the others: how long one step takes.
    pub period: Duration,
    pub direction: Direction,
    /// Bombs: random colors instead of those above.
    pub random: bool,
    /// Waterfall: how many keys long the trails are.
    pub trail: usize,
    /// Chaos: one random color for the whole keyboard.
    pub whole: bool,
    /// Brightness, 0 to 1. The colors above already include it.
    scale: f64,
}

/// How many colors fireworks can have.
const MOST_COLORS: usize = 12;
/// Longer than the keyboard is high.
const LONGEST_TRAIL: i64 = 8;
/// How often waves are redrawn.
const WAVE_FRAME: Duration = Duration::from_millis(33);
/// More missed steps than this, such as after the PC slept, are skipped.
const CATCH_UP: u128 = 5;

impl Mode {
    pub fn parse(t: &Table, scale: f64) -> Result<Self> {
        let text = |name: &str| t.get(name).and_then(Value::as_str);
        let (kind, colors, period) = match text("kind") {
            Some("waves") => (Kind::Waves, ["ff2000", "0040ff"], 3000),
            Some("chaos") => (Kind::Chaos, ["ffffff", "ffffff"], 4000),
            Some("battle") => (Kind::Battle, ["0050ff", "ff3000"], 80),
            Some("zombies") => (Kind::Zombies, ["ffffff", "ff0000"], 140),
            Some("bounce") => (Kind::Bounce, ["e5ff00", "2000a0"], 70),
            Some("asteroids") => (Kind::Asteroids, ["ffffff", "c07800"], 350),
            Some("fireworks") => (Kind::Fireworks, ["ffffff", "ffffff"], 700),
            Some("waterfall") => (Kind::Waterfall, ["c0f0ff", "0050ff"], 130),
            Some("bombs") => (Kind::Bombs, ["ffffff", "ff4000"], 900),
            Some("screen") => (Kind::Screen, ["ffffff", "ffffff"], 300),
            other => return Err(format!("unknown mode {:?}", other.unwrap_or(""))),
        };
        let bullet = match kind {
            Kind::Asteroids => "0050ff",
            _ => "ffa000",
        };
        // Slower rocks would pile up, as new ones keep coming.
        let (fastest, slowest) = match kind {
            Kind::Asteroids => (100, 2000),
            Kind::Fireworks | Kind::Bombs => (200, 60_000),
            Kind::Waterfall => (30, 2000),
            _ => (20, 60_000),
        };
        let period = number(t, "period_ms", period)?.clamp(fastest, slowest);
        let color = |name, default: &str| rgb(t.get(name).unwrap_or(&default.into()), scale);
        let palette = match t.get("colors") {
            None => Vec::new(),
            Some(Value::Array(a)) if a.len() <= MOST_COLORS => {
                a.iter().map(|c| rgb(c, scale)).collect::<Result<_>>()?
            }
            Some(_) => return Err(format!("colors should be a list of up to {MOST_COLORS}")),
        };
        Ok(Self {
            kind,
            palette,
            colors: [color("color1", colors[0])?, color("color2", colors[1])?],
            bullet: color("color3", bullet)?,
            zombie_speed: number(t, "zombie_speed", 25)?.clamp(5, 100) as f64 / 100.0,
            period: Duration::from_millis(period as u64),
            direction: match text("direction") {
                None if kind == Kind::Waterfall => Direction::Down,
                None | Some("up") => Direction::Up,
                Some("down") => Direction::Down,
                Some("both") if kind != Kind::Waterfall => Direction::Both,
                Some(other) => return Err(format!("unknown direction {other:?}")),
            },
            random: flag(t, "random")?,
            trail: number(t, "trail", 3)?.clamp(0, LONGEST_TRAIL) as usize,
            whole: flag(t, "whole")?,
            scale,
        })
    }
}

/// The show being played, with everything that is going on in it.
enum Scene {
    Waves,
    Chaos(Chaos),
    Battle(Battle),
    Zombies(Zombies),
    Bounce(Ball),
    Asteroids(Asteroids),
    Fireworks(Fireworks),
    Waterfall(Waterfall),
    Bombs(Bombs),
    Screen(Mirror),
}

/// A mode being played.
pub struct Show {
    mode: Mode,
    board: Board,
    random: Random,
    scene: Scene,
    /// Steps played so far.
    steps: u128,
}

impl Show {
    pub fn new(mode: Mode, mut random: Random) -> Self {
        let board = Board::new();
        let scene = match mode.kind {
            Kind::Waves => Scene::Waves,
            Kind::Chaos => Scene::Chaos(Chaos::new(mode.period, mode.whole, mode.scale)),
            Kind::Battle => Scene::Battle(Battle::new(&board)),
            Kind::Zombies => Scene::Zombies(Zombies::new(&board, &mut random, mode.period)),
            Kind::Bounce => Scene::Bounce(Ball::new(&mut random)),
            Kind::Waterfall => Scene::Waterfall(Waterfall::new(
                &board,
                &mut random,
                mode.direction == Direction::Up,
                1.0 / mode.period.as_secs_f64(),
                mode.trail,
            )),
            Kind::Screen => Scene::Screen(Mirror::new(&board, mode.period, mode.scale)),
            Kind::Bombs => {
                let colors = (!mode.random).then_some(mode.colors);
                Scene::Bombs(Bombs::new(colors, mode.scale, mode.period))
            }
            Kind::Fireworks => {
                Scene::Fireworks(Fireworks::new(&mode.palette, mode.scale, mode.period))
            }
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
        let key = self.board.leds.iter().position(|l| *l == led);
        if let (Scene::Zombies(zombies), Some(key)) = (&mut self.scene, key) {
            zombies.press(&self.board, key);
        }
    }

    /// Whether key presses change anything.
    pub fn wants_presses(&self) -> bool {
        matches!(self.scene, Scene::Zombies(_))
    }

    /// The colors after playing for `elapsed`, and how long until they change.
    pub fn at(&mut self, leds: &[u8], elapsed: Duration) -> (BTreeMap<u8, Rgb>, Duration) {
        let next_step = self.advance(elapsed);
        let (colors, bullet) = (&self.mode.colors, self.mode.bullet);
        let keys = 0..self.board.keys.len();
        let (shown, wait): (Vec<Rgb>, Duration) = match &mut self.scene {
            Scene::Chaos(chaos) => {
                // Colors every light, also those that are not on the board.
                let shown = chaos.colors(leds.len(), elapsed, &mut self.random);
                return (leds.iter().copied().zip(shown).collect(), chaos.redraw());
            }
            Scene::Waves => {
                let waves = elapsed.as_secs_f64() / self.mode.period.as_secs_f64();
                let way = self.mode.direction;
                let color = |key| waves::color(&self.board, key, colors, way, waves);
                (keys.map(color).collect(), WAVE_FRAME)
            }
            Scene::Battle(battle) => {
                let white = [(255.0 * self.mode.scale).round() as u8; 3];
                let color = |key| battle.color(key, colors, white, elapsed);
                let wait = if battle.is_ending(elapsed) {
                    next_step.min(FRAME)
                } else {
                    next_step
                };
                (keys.map(color).collect(), wait)
            }
            Scene::Bounce(ball) => {
                let lit = ball.key(&self.board);
                (
                    keys.map(|key| colors[usize::from(key != lit)]).collect(),
                    next_step,
                )
            }
            Scene::Zombies(game) => {
                let color = |key| game.color(&self.board, key, colors, bullet, elapsed);
                // Shots and dying zombies move faster than the chase.
                let wait = if game.is_lively() {
                    next_step.min(FRAME)
                } else {
                    next_step
                };
                (keys.map(color).collect(), wait)
            }
            Scene::Fireworks(show) => (show.colors(&self.board, elapsed), next_step),
            Scene::Bombs(show) => (show.colors(&self.board, elapsed), next_step),
            Scene::Screen(mirror) => mirror.colors(&self.board, elapsed),
            Scene::Waterfall(fall) => {
                let color = |key: usize| fall.color(&self.board.keys[key], colors);
                (keys.map(color).collect(), next_step)
            }
            Scene::Asteroids(game) => {
                (game.colors(&self.board, colors, bullet, elapsed), next_step)
            }
        };
        let others = if self.mode.kind == Kind::Bounce {
            colors[1]
        } else {
            BLACK
        };
        let mut all: BTreeMap<u8, Rgb> = leds.iter().map(|&led| (led, others)).collect();
        for (led, color) in self.board.leds.iter().zip(shown) {
            if let Some(c) = all.get_mut(led) {
                *c = color;
            }
        }
        (all, wait)
    }

    /// Play the steps that are due, and return how long until the next one.
    fn advance(&mut self, elapsed: Duration) -> Duration {
        let length = match self.scene {
            // These follow the clock.
            Scene::Waves | Scene::Chaos(_) | Scene::Screen(_) => return Duration::ZERO,
            Scene::Asteroids(_) | Scene::Fireworks(_) => FRAME,
            Scene::Waterfall(_) | Scene::Bombs(_) => FRAME,
            _ => self.mode.period,
        };
        let due = elapsed.as_nanos() / length.as_nanos() + 1;
        if due.saturating_sub(self.steps) > CATCH_UP {
            self.steps = due - 1;
        }
        let (board, random) = (&self.board, &mut self.random);
        while self.steps < due {
            let now = length * self.steps as u32;
            self.steps += 1;
            match &mut self.scene {
                Scene::Waves | Scene::Chaos(_) | Scene::Screen(_) => {}
                Scene::Battle(battle) => battle.step(board, random, now),
                Scene::Bounce(ball) => ball.step(random),
                Scene::Zombies(game) => game.step(board, random, self.mode.zombie_speed, now),
                Scene::Asteroids(game) => game.step(random, now),
                Scene::Fireworks(show) => show.step(board, random, now),
                Scene::Waterfall(fall) => fall.step(random, FRAME),
                Scene::Bombs(show) => show.step(random, now),
            }
        }
        Duration::from_nanos((due * length.as_nanos() - elapsed.as_nanos()) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Key;
    use crate::values::led;

    fn show(text: &str, seed: u64) -> Show {
        Show::new(
            Mode::parse(&text.parse().unwrap(), 1.0).unwrap(),
            Random::from(seed),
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
    fn waking_up_after_hours_carries_on_instead_of_catching_up() {
        for kind in [
            "battle",
            "zombies",
            "bounce",
            "asteroids",
            "fireworks",
            "waterfall",
            "bombs",
        ] {
            let mut show = show(&format!("kind='{kind}'"), 3);
            let leds = show.board.leds.clone();
            show.at(&leds, Duration::ZERO);
            let start = std::time::Instant::now();
            let (colors, wait) = show.at(&leds, Duration::from_secs(8 * 3600));
            assert!(start.elapsed() < Duration::from_millis(500), "{kind}");
            assert!(colors.len() == leds.len() && wait <= show.mode.period);
        }
    }

    #[test]
    fn a_war_ends_in_a_smooth_fade() {
        for period in [20, 80, 700] {
            let text =
                format!("kind='battle'\ncolor1='0000ff'\ncolor2='ff0000'\nperiod_ms={period}");
            let mut show = show(&text, 11);
            let leds = show.board.leds.clone();
            // The light of the keyboard once every key has the winner's color.
            let (mut now, mut levels) = (Duration::ZERO, Vec::new());
            loop {
                let (colors, wait) = show.at(&leds, now);
                now += wait;
                let first = colors[&leds[0]];
                let level = first[0].max(first[2]);
                let even = count(&colors, first) == leds.len();
                if even && (level == 255 || !levels.is_empty()) {
                    levels.push(level);
                } else if !levels.is_empty() {
                    break; // the next war
                }
                assert!(now < Duration::from_secs(3600), "no winner");
            }
            assert!(levels.len() > 50 && levels.ends_with(&[0]), "{levels:?}");
            for pair in levels.windows(2) {
                assert!(pair[1] <= pair[0] && pair[0] - pair[1] <= 16, "{levels:?}");
            }
        }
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
