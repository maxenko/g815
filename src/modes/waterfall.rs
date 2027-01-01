//! A waterfall: drops that fall from the top, or rise from the bottom, with or without
//! a trail.
use crate::board::Board;
use crate::layout::Key;
use crate::random::Random;
use crate::values::{BLACK, Rgb, mix};
use std::time::Duration;

/// Enough to look like a waterfall, and few enough for the keyboard to keep up.
const DROPS: usize = 14;

struct Drop {
    /// Where it falls, in key widths from the left.
    x: f64,
    /// How far it has come, in key widths. Below 0 it is still to appear.
    y: f64,
    /// Its own speed, compared to the others.
    pace: f64,
}

pub struct Waterfall {
    drops: Vec<Drop>,
    /// Rising instead of falling.
    rising: bool,
    /// Key widths a second.
    speed: f64,
    /// How long the trails are, in key widths.
    trail: f64,
    /// The size of the board.
    width: f64,
    height: f64,
}

impl Waterfall {
    pub fn new(board: &Board, random: &mut Random, rising: bool, speed: f64, trail: usize) -> Self {
        let end = |edge: fn(&Key) -> f64| board.keys.iter().map(edge).fold(0.0, f64::max);
        let mut fall = Self {
            drops: Vec::new(),
            rising,
            speed,
            trail: trail as f64,
            width: end(|k| k.x + k.w),
            height: end(|k| k.y + k.h),
        };
        for _ in 0..DROPS {
            let mut drop = fall.drop(random);
            // Spread out, so they do not all arrive together.
            drop.y -= random.below(1000) as f64 / 1000.0 * (fall.height + fall.trail);
            fall.drops.push(drop);
        }
        fall
    }

    /// A new drop, just out of sight, in the roomiest of a few random places.
    fn drop(&self, random: &mut Random) -> Drop {
        let mut anywhere = || random.below(1000) as f64 / 1000.0 * self.width;
        let room = |x: f64| {
            // Those further down are no longer in the way.
            let near = self.drops.iter().filter(|d| d.y < self.height / 2.0);
            near.map(|d| (d.x - x).abs()).fold(f64::MAX, f64::min)
        };
        let better = |a: f64, b: f64| if room(b) > room(a) { b } else { a };
        let x = better(better(anywhere(), anywhere()), anywhere());
        Drop {
            x,
            y: -0.5,
            pace: 0.75 + random.below(501) as f64 / 1000.0,
        }
    }

    /// Let everything fall for this long.
    pub fn step(&mut self, random: &mut Random, time: Duration) {
        let way = self.speed * time.as_secs_f64();
        for i in 0..self.drops.len() {
            self.drops[i].y += way * self.drops[i].pace;
            if self.drops[i].y > self.height + self.trail + 0.5 {
                self.drops[i] = self.drop(random);
            }
        }
    }

    /// The color of a key. `colors` are the drops and the trails.
    pub fn color(&self, key: &Key, colors: &[Rgb; 2]) -> Rgb {
        const POINTS: usize = 4;
        let mut brightest = BLACK;
        for drop in &self.drops {
            if !(key.x..key.x + key.w).contains(&drop.x) {
                continue;
            }
            let (mut head, mut trail) = (0.0, 0.0);
            for n in 0..POINTS {
                let y = key.y + key.h * (n as f64 + 0.5) / POINTS as f64;
                // How far this point is behind the middle of the drop.
                let y = if self.rising { self.height - y } else { y };
                let behind = drop.y - y;
                if behind.abs() <= 0.5 {
                    head += 1.0;
                } else if behind > 0.0 && behind < self.trail + 0.5 {
                    trail += 1.0 - (behind - 0.5) / self.trail;
                }
            }
            // A drop is small, so it lights a wide key less. In steps, so that keys
            // can share a command.
            let share = (2.0 / key.w).min(1.0) / POINTS as f64;
            let steps = |light: f64| (light * share * 12.0).round() / 12.0;
            let trail = mix(BLACK, colors[1], steps(trail));
            let color = mix(trail, colors[0], steps(head));
            brightest = std::array::from_fn(|c| brightest[c].max(color[c]));
        }
        brightest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: [Rgb; 2] = [[255, 255, 255], [0, 0, 255]];

    fn one(rising: bool, trail: usize) -> (Board, Waterfall, Random) {
        let (board, mut random) = (Board::new(), Random::from(3));
        let mut fall = Waterfall::new(&board, &mut random, rising, 5.0, trail);
        fall.drops.truncate(1);
        // Down the column of Q, 1 and A.
        let q = board.keys.iter().find(|k| k.name == "q").unwrap();
        (fall.drops[0].x, fall.drops[0].y) = (q.x + 0.5, -0.5);
        fall.drops[0].pace = 1.0;
        (board, fall, random)
    }

    #[test]
    fn drops_cross_the_keyboard_the_right_way_with_their_trail() {
        for (rising, trail) in [(false, 3), (true, 3), (false, 0), (true, 0)] {
            let (board, mut fall, mut random) = one(rising, trail);
            let mut heads: Vec<f64> = Vec::new();
            while fall.drops[0].y < fall.height {
                let lit = |color: Rgb| color != BLACK;
                let white = |c: Rgb| c[0] > 200;
                let all = board.keys.iter().map(|k| (k, fall.color(k, &COLORS)));
                let all: Vec<_> = all.filter(|(_, c)| lit(*c)).collect();
                if let Some((head, _)) = all.iter().find(|(_, c)| white(*c)) {
                    heads.push(head.y);
                    // The trail is behind it, and only there.
                    for (key, color) in all.iter().filter(|(_, c)| c[0] == 0) {
                        assert!(trail > 0 && color[2] > 0);
                        assert_eq!(key.y > head.y, rising, "{} {}", key.name, head.name);
                    }
                    if trail == 0 {
                        assert!(all.len() <= 2);
                    }
                }
                fall.step(&mut random, Duration::from_millis(40));
            }
            let sorted = heads.is_sorted_by(|a, b| if rising { a >= b } else { a <= b });
            heads.dedup();
            assert!(sorted && heads.len() >= 5, "{heads:?}");
        }
    }

    #[test]
    fn it_never_runs_dry_and_wets_every_key() {
        let (board, mut random) = (Board::new(), Random::from(9));
        let mut fall = Waterfall::new(&board, &mut random, false, 7.0, 3);
        let mut wet = vec![false; board.keys.len()];
        for step in 0..6000 {
            fall.step(&mut random, Duration::from_millis(40));
            let colors = board.keys.iter().map(|k| fall.color(k, &COLORS));
            let lit: Vec<bool> = colors.map(|c| c != BLACK).collect();
            assert!(step < 50 || lit.iter().any(|l| *l));
            wet.iter_mut().zip(&lit).for_each(|(w, l)| *w |= l);
        }
        assert!(wet.iter().all(|w| *w));
    }
}
