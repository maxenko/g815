//! One lit key that bounces around the keyboard.
use crate::board::Board;
use crate::random::Random;

/// A point flying over the keyboard; the key under it lights up.
pub struct Ball {
    at: [f64; 2],
    speed: [f64; 2],
}

impl Ball {
    /// The middles of the outer keys, leaving out the sparse top row.
    const EDGES: [(f64, f64); 2] = [(0.5, 23.5), (1.75, 7.0)];

    pub fn new(random: &mut Random) -> Self {
        let mut start =
            |(low, high): (f64, f64)| low + (high - low) * random.below(100) as f64 / 100.0;
        let at = Self::EDGES.map(&mut start);
        let speed = [1.0, 0.6].map(|s| if random.chance(0.5) { s } else { -s });
        Self { at, speed }
    }

    /// Fly on, bouncing off the edges.
    pub fn step(&mut self, random: &mut Random) {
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

    /// The key it is over.
    pub fn key(&self, board: &Board) -> usize {
        board.closest((self.at[0], self.at[1]))
    }
}
