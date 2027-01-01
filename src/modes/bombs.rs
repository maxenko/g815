//! Bombs that fall and explode. The bits of an explosion fly off in every direction
//! and leave trails that fade.
use crate::board::Board;
use crate::layout::Key;
use crate::random::Random;
use crate::values::{BLACK, Rgb, ease, mix};
use std::f64::consts::TAU;
use std::time::Duration;

type Point = (f64, f64);

/// From the blast until its last trail is gone, in seconds.
const BLAST: f64 = 1.7;
/// How long a place stays lit after a bit has passed, in seconds.
const TRAIL: f64 = 0.7;
/// Gravity, for bombs and bits, in key widths and seconds.
const GRAVITY: f64 = 9.0;
/// As many as the keyboard can show without falling behind.
const MOST: usize = 4;

struct Bomb {
    /// When it starts to fall, and from where.
    from: f64,
    x: f64,
    /// How deep it falls before it explodes.
    depth: f64,
    /// Of the bomb and the explosion.
    colors: [Rgb; 2],
    /// How fast each bit flies off.
    bits: Vec<Point>,
    /// How far the fire reaches, in key widths.
    size: f64,
}

pub struct Bombs {
    bombs: Vec<Bomb>,
    /// None for random colors.
    colors: Option<[Rgb; 2]>,
    /// Brightness of random colors, 0 to 1.
    scale: f64,
    /// Average seconds between bombs.
    period: f64,
    /// When the next one falls.
    next: f64,
}

/// How much something the size of a key lights a key when it is here. It lights a wide
/// key less.
fn near((x, y): Point, key: &Key) -> f64 {
    let off = |p: f64, start: f64, size: f64| (start - p).max(p - start - size).max(0.0);
    let distance = off(x, key.x, key.w).hypot(off(y, key.y, key.h));
    (1.0 - distance / 0.6).max(0.0) * (2.0 / key.w).min(1.0)
}

impl Bomb {
    /// How many seconds it falls. It starts just above the keys.
    fn fall(&self) -> f64 {
        (2.0 * (self.depth + 0.5) / GRAVITY).sqrt()
    }

    /// How much the explosion lights a key, this long after the bang.
    fn blast(&self, key: &Key, time: f64) -> f64 {
        let (x, y) = (
            key.x + key.w / 2.0 - self.x,
            key.y + key.h / 2.0 - self.depth,
        );
        let reach = self.size * ease(time / 0.25);
        let fire = (1.0 - ease(x.hypot(y) - reach)) * (1.0 - ease((time - 0.15) / 0.8));
        let mut most = fire;
        for (vx, vy) in &self.bits {
            // The bit itself, and where it has just been.
            for i in 0..10 {
                let ago = f64::from(i) / 10.0 * TRAIL;
                let then = time - ago;
                if then < 0.0 {
                    break;
                }
                let fallen = GRAVITY / 2.0 * then * then;
                let at = (self.x + vx * then, self.depth + vy * then + fallen);
                most = most.max(near(at, key) * (1.0 - ago / TRAIL).powi(2));
            }
        }
        most * (1.0 - ease((time - BLAST / 2.0) / (BLAST / 2.0)))
    }

    fn color(&self, key: &Key, now: f64) -> Rgb {
        // In steps, so that keys can share a command.
        let steps = |light: f64| (light * 12.0).round() / 12.0;
        let time = now - self.from;
        if time < self.fall() {
            let y = GRAVITY / 2.0 * time * time - 0.5;
            return mix(BLACK, self.colors[0], steps(near((self.x, y), key)));
        }
        let light = steps(self.blast(key, time - self.fall()));
        mix(BLACK, self.colors[1], light)
    }
}

impl Bombs {
    pub fn new(colors: Option<[Rgb; 2]>, scale: f64, period: Duration) -> Self {
        Self {
            bombs: Vec::new(),
            colors,
            scale,
            period: period.as_secs_f64(),
            next: 0.0,
        }
    }

    /// Drop a bomb if it is time, and forget those that have burned out.
    pub fn step(&mut self, random: &mut Random, now: Duration) {
        let now = now.as_secs_f64();
        self.bombs.retain(|b| now < b.from + b.fall() + BLAST);
        if now < self.next {
            return;
        }
        let mut between =
            |low: f64, high: f64| low + (high - low) * random.below(1001) as f64 / 1000.0;
        // Not like clockwork: half to one and a half times the average.
        self.next = now + self.period * between(0.5, 1.5);
        if self.bombs.len() >= MOST {
            return;
        }
        // The best of a few places, far from the others.
        let room = |x: f64| {
            let others = self.bombs.iter().map(|b| (b.x - x).abs());
            others.fold(f64::MAX, f64::min)
        };
        let places = [(); 4].map(|()| between(1.0, 23.0));
        let better = |a: f64, b: f64| if room(b) > room(a) { b } else { a };
        let x = places.into_iter().reduce(better).unwrap_or(12.0);
        // Thrown out evenly, and a little upwards.
        let (count, turn) = (7, between(0.0, TAU));
        let bits = (0..count).map(|i| {
            let (angle, speed) = (
                turn + TAU * f64::from(i) / f64::from(count),
                between(4.0, 7.5),
            );
            (angle.cos() * speed, angle.sin() * speed * 0.8 - 2.5)
        });
        let bits = bits.collect();
        let (depth, size) = (between(3.0, 6.5), between(1.4, 2.4));
        let colors = self.colors;
        self.bombs.push(Bomb {
            from: now,
            x,
            depth,
            colors: colors.unwrap_or_else(|| [random.vivid(self.scale), random.vivid(self.scale)]),
            bits,
            size,
        });
    }

    /// The color of every key. Where explosions overlap, their light adds up.
    pub fn colors(&self, board: &Board, now: Duration) -> Vec<Rgb> {
        let color = |key: &Key| {
            self.bombs.iter().fold(BLACK, |sum, bomb| {
                let lit = bomb.color(key, now.as_secs_f64());
                std::array::from_fn(|c| sum[c].saturating_add(lit[c]))
            })
        };
        board.keys.iter().map(color).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: [Rgb; 2] = [[255, 255, 255], [255, 0, 0]];

    #[test]
    fn a_bomb_falls_explodes_and_leaves_trails_that_fade() {
        let board = Board::new();
        for seed in 1..30 {
            let mut random = Random::from(seed * 977);
            let mut show = Bombs::new(Some(COLORS), 1.0, Duration::from_secs(60));
            show.step(&mut random, Duration::ZERO);
            let fall = show.bombs[0].fall();
            let lit = |at: f64| -> Vec<(f64, f64, Rgb)> {
                let colors = show.colors(&board, Duration::from_secs_f64(at));
                let all = board.keys.iter().zip(colors).filter(|(_, c)| *c != BLACK);
                all.map(|(k, c)| (k.x + k.w / 2.0, k.y + k.h / 2.0, c))
                    .collect()
            };
            // Falling: a few keys in the color of the bomb, going down.
            let (high, low) = (lit(fall * 0.5), lit(fall * 0.95));
            for keys in [&high, &low] {
                assert!(keys.len() <= 6 && keys.iter().all(|k| k.2[0] == k.2[2]));
            }
            let deepest = |keys: &[(f64, f64, Rgb)]| keys.iter().map(|k| k.1).fold(0.0, f64::max);
            assert!(
                !low.is_empty() && deepest(&low) > deepest(&high),
                "seed {seed}"
            );
            // Exploding: many keys in the other color, further and further out.
            let (bang, later) = (lit(fall + 0.2), lit(fall + 0.6));
            assert!(bang.len() > 6 && bang.iter().chain(&later).all(|k| k.2[2] == 0));
            let x = show.bombs[0].x;
            let wide =
                |keys: &[(f64, f64, Rgb)]| keys.iter().map(|k| (k.0 - x).abs()).fold(0.0, f64::max);
            assert!(wide(&later) > show.bombs[0].size, "seed {seed}");
            // The trails fade, and then it is dark.
            let light = |keys: Vec<(f64, f64, Rgb)>| keys.iter().map(|k| u32::from(k.2[0])).sum();
            let light: Vec<u32> = [0.9, 1.3, 1.69].map(|t| light(lit(fall + t))).to_vec();
            assert!(
                light[0] > light[1] && light[1] > light[2] && light[2] < 60,
                "{light:?}"
            );
        }
    }

    #[test]
    fn random_colors_differ_and_it_never_gets_too_busy() {
        let mut random = Random::from(5);
        let mut show = Bombs::new(None, 1.0, Duration::from_millis(200));
        let (mut colors, mut most) = (Vec::new(), 0);
        for step in 0..2000 {
            show.step(&mut random, Duration::from_millis(40) * step);
            most = most.max(show.bombs.len());
            colors.extend(show.bombs.last().map(|b| b.colors[1]));
        }
        colors.sort();
        colors.dedup();
        assert!(most == MOST && colors.len() > 50);
    }
}
