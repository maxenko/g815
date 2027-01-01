//! Fireworks: round bursts of several kinds on a black sky.
use crate::board::Board;
use crate::random::Random;
use crate::values::{BLACK, Rgb, ease, mix};
use std::f64::consts::TAU;
use std::time::Duration;

/// From the bang until the last light is gone.
const LIFE: Duration = Duration::from_millis(1900);
/// As many as the keyboard can show without falling behind.
const MOST: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// A ring that grows.
    Ring,
    /// Two rings of different colors, one inside the other.
    Rings,
    /// A full circle with a heart of another color.
    Bloom,
    /// A cloud of sparks, each of which dies in its own time.
    Sparks,
    /// Rays with a tail, flying out from the middle.
    Star,
}

const SHAPES: [Shape; 5] = [
    Shape::Ring,
    Shape::Rings,
    Shape::Bloom,
    Shape::Sparks,
    Shape::Star,
];

struct Burst {
    shape: Shape,
    at: (f64, f64),
    /// How far it reaches, in key widths.
    size: f64,
    colors: [Rgb; 2],
    /// When it goes off.
    from: Duration,
    /// Turns the rays of a star.
    angle: f64,
    /// For each key, when its spark dies, from 0 to 1. Only for sparks.
    sparks: Vec<f64>,
}

pub struct Fireworks {
    bursts: Vec<Burst>,
    /// Empty for random colors.
    palette: Vec<Rgb>,
    /// Brightness of random colors, 0 to 1.
    scale: f64,
    /// Average time between bursts.
    period: Duration,
    /// When the next one goes off.
    next: Duration,
}

/// A line this far away, drawn softly: 1 on it, and 0 from `width` on.
fn line(distance: f64, width: f64) -> f64 {
    1.0 - ease(distance.abs() / width)
}

impl Burst {
    /// How much it lights a point with each of its colors. `along` is how far it is in
    /// its life, from 0 to 1, and `spark` when the spark there dies.
    fn light(&self, (x, y): (f64, f64), along: f64, spark: f64) -> [f64; 2] {
        let (x, y) = (x - self.at.0, y - self.at.1);
        let distance = x.hypot(y);
        // Flies out fast and then slows down.
        let reach = self.size * (1.0 - (1.0 - along).powi(3));
        let fade = 1.0 - ease((along - 0.3) / 0.7);
        let inside = 1.0 - ease(distance - reach);
        match self.shape {
            Shape::Ring => [line(distance - reach, 1.3) * fade, 0.0],
            Shape::Rings => [
                line(distance - reach, 1.2) * fade,
                line(distance - reach * 0.45, 1.0) * fade,
            ],
            Shape::Bloom => {
                let heart = line(distance, self.size * 0.6);
                [inside * fade * (1.0 - heart), inside * fade * heart]
            }
            Shape::Sparks => [inside * (1.0 - ease((along - spark) / 0.3)), 0.0],
            Shape::Star => {
                const RAYS: f64 = 6.0;
                let turn = (y.atan2(x) - self.angle) / TAU * RAYS;
                let aside = distance * ((turn - turn.round()) / RAYS * TAU).sin();
                let tail = (1.0 - (reach - distance) / (self.size * 0.8)).clamp(0.0, 1.0);
                [line(aside, 0.9) * inside * tail * fade, 0.0]
            }
        }
    }
}

impl Fireworks {
    pub fn new(palette: &[Rgb], scale: f64, period: Duration) -> Self {
        Self {
            bursts: Vec::new(),
            palette: palette.to_vec(),
            scale,
            period,
            next: Duration::ZERO,
        }
    }

    /// Set off what is due, and forget what has burned out.
    pub fn step(&mut self, board: &Board, random: &mut Random, now: Duration) {
        self.bursts.retain(|b| now < b.from + LIFE);
        if now < self.next {
            return;
        }
        // Not like clockwork: half to one and a half times the average.
        self.next = now
            + self
                .period
                .mul_f64(0.5 + random.below(1001) as f64 / 1000.0);
        if self.bursts.len() >= MOST {
            return;
        }
        let shape = SHAPES[random.below(SHAPES.len())];
        let sparks = match shape {
            // A third of the keys get no spark.
            Shape::Sparks => (0..board.keys.len())
                .map(|_| (random.below(900) as f64 / 1000.0 - 0.3).max(-0.3))
                .collect(),
            _ => Vec::new(),
        };
        self.bursts.push(Burst {
            shape,
            at: self.place(random),
            size: 2.5 + random.below(2501) as f64 / 1000.0,
            colors: self.pick(random),
            from: now,
            angle: random.below(1000) as f64 / 1000.0 * TAU,
            sparks,
        });
    }

    /// The best of a few random places: far from the bursts that are still burning.
    fn place(&self, random: &mut Random) -> (f64, f64) {
        let mut anywhere = || {
            let (x, y) = (random.below(2201), random.below(551));
            (1.0 + x as f64 / 100.0, 1.0 + y as f64 / 100.0)
        };
        let room = |(x, y): (f64, f64)| {
            let others = self.bursts.iter().map(|b| (b.at.0 - x).hypot(b.at.1 - y));
            others.fold(f64::MAX, f64::min)
        };
        let places = [anywhere(), anywhere(), anywhere(), anywhere()];
        let better = |a: (f64, f64), b| if room(b) > room(a) { b } else { a };
        places.into_iter().reduce(better).unwrap_or((12.0, 4.0))
    }

    /// Two colors, which differ if the palette has more than one.
    fn pick(&self, random: &mut Random) -> [Rgb; 2] {
        let count = self.palette.len();
        if count == 0 {
            return [random.vivid(self.scale), random.vivid(self.scale)];
        }
        let first = random.below(count);
        let second = (first + 1 + random.below(count.saturating_sub(1))) % count;
        [self.palette[first], self.palette[second]]
    }

    /// The color of every key. Where bursts overlap, their light adds up.
    pub fn colors(&self, board: &Board, now: Duration) -> Vec<Rgb> {
        let color = |(i, key): (usize, &crate::layout::Key)| {
            let mut sum = BLACK;
            // A wide key is as bright as the average along it.
            let points = (key.w.round() as usize).max(1);
            for burst in self.bursts.iter().filter(|b| b.from <= now) {
                let along = (now - burst.from).as_secs_f64() / LIFE.as_secs_f64();
                let spark = burst.sparks.get(i).copied().unwrap_or(0.0);
                let mut light = [0.0; 2];
                for n in 0..points {
                    let x = key.x + key.w * (n as f64 + 0.5) / points as f64;
                    let here = burst.light((x, key.y + key.h / 2.0), along, spark);
                    light = [light[0] + here[0], light[1] + here[1]];
                }
                for (color, light) in burst.colors.into_iter().zip(light) {
                    // In steps, so keys at the same distance share a command.
                    let level = (light / points as f64 * 16.0).round() / 16.0;
                    let lit = mix(BLACK, color, level);
                    sum = std::array::from_fn(|c| sum[c].saturating_add(lit[c]));
                }
            }
            sum
        };
        board.keys.iter().enumerate().map(color).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn burst(shape: Shape, sparks: Vec<f64>) -> Fireworks {
        let mut show = Fireworks::new(&[], 1.0, Duration::from_secs(1));
        show.bursts.push(Burst {
            shape,
            at: (10.0, 4.0),
            size: 4.0,
            colors: [[255, 0, 0], [0, 0, 255]],
            from: Duration::ZERO,
            angle: 0.0,
            sparks,
        });
        show
    }

    #[test]
    fn every_burst_is_round_grows_and_fades_to_black() {
        let board = Board::new();
        for shape in SHAPES {
            let show = burst(shape, vec![0.4; board.keys.len()]);
            let mut before: Option<Vec<Rgb>> = None;
            let mut widest: f64 = 0.0;
            for ms in (0..=1900).step_by(20) {
                let colors = show.colors(&board, Duration::from_millis(ms));
                for (key, color) in board.keys.iter().zip(&colors) {
                    if *color != BLACK && key.w < 1.5 {
                        let (x, y) = (key.x + key.w / 2.0 - 10.0, key.y + key.h / 2.0 - 4.0);
                        widest = widest.max(x.hypot(y));
                    }
                }
                // After the bang, nothing jumps on its way out.
                if let Some(before) = before.filter(|_| ms > 800) {
                    for (a, b) in before.iter().zip(&colors) {
                        let jump = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
                        assert!(jump <= 48, "{shape:?} at {ms}: {a:?} to {b:?}");
                    }
                }
                before = Some(colors);
            }
            assert!((3.0..5.5).contains(&widest), "{shape:?} reached {widest}");
            assert!(before.unwrap().iter().all(|c| *c == BLACK), "{shape:?}");
        }
    }

    #[test]
    fn only_colors_of_the_palette_are_used() {
        let board = Board::new();
        let mut random = Random::from(5);
        let palette = [[200, 0, 0], [0, 200, 0], [0, 0, 200]];
        let mut show = Fireworks::new(&palette, 1.0, Duration::from_millis(200));
        let (mut shapes, mut used, mut most) = (Vec::new(), Vec::new(), 0);
        for step in 0..3000 {
            show.step(&board, &mut random, Duration::from_millis(40) * step);
            most = most.max(show.bursts.len());
            if let Some(b) = show.bursts.last() {
                assert!(b.colors[0] != b.colors[1]);
                shapes.push(format!("{:?}", b.shape));
                used.extend(b.colors);
            }
        }
        shapes.sort();
        shapes.dedup();
        used.sort();
        used.dedup();
        assert_eq!((shapes.len(), used.len(), most), (SHAPES.len(), 3, MOST));
        assert!(used.iter().all(|c| palette.contains(c)));
        let one = Fireworks::new(&palette[..1], 1.0, Duration::from_secs(1));
        assert_eq!(one.pick(&mut random), [palette[0]; 2]);
    }
}
