//! Two armies march in from the sides and fight until one holds every key.
use crate::board::Board;
use crate::random::Random;
use crate::values::{BLACK, Rgb, ease, mix};
use std::time::Duration;

/// After a war the winning color stays for a moment, fades out, and leaves the keyboard
/// dark until the next one.
const STAY: Duration = Duration::from_millis(1000);
const FADE: Duration = Duration::from_millis(2000);
const DARK: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Battle {
    /// 0 is nobody's yet.
    owner: Vec<u8>,
    /// Steps each key still flashes for.
    flash: Vec<u8>,
    /// How far both armies have come from their side, in key widths.
    marched: f64,
    /// Who has luck on their side: -1 to 1.
    momentum: f64,
    /// Steps of fighting so far.
    fought: u32,
    /// When one side won.
    won: Option<Duration>,
}

impl Battle {
    pub fn new(board: &Board) -> Self {
        let none = vec![0; board.keys.len()];
        Self {
            owner: none.clone(),
            flash: none,
            ..Self::default()
        }
    }

    /// March or fight for one step, which starts at `now`.
    pub fn step(&mut self, board: &Board, random: &mut Random, now: Duration) {
        self.flash.iter_mut().for_each(|f| *f = f.saturating_sub(1));
        if let Some(won) = self.won {
            if now >= won + STAY + FADE + DARK {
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
            self.won = Some(now);
        }
    }

    /// Whether the winner is being shown, which goes on between steps.
    pub fn is_ending(&self, now: Duration) -> bool {
        self.won.is_some_and(|won| now < won + STAY + FADE)
    }

    /// `white` marks a key that has just changed hands.
    pub fn color(&self, i: usize, colors: &[Rgb; 2], white: Rgb, now: Duration) -> Rgb {
        match self.owner[i] {
            0 => BLACK,
            _ if self.won.is_none() && self.flash[i] > 0 => white,
            n => {
                let color = colors[usize::from(n) - 1];
                let Some(won) = self.won else { return color };
                let gone = now.saturating_sub(won + STAY).as_secs_f64() / FADE.as_secs_f64();
                mix(color, BLACK, ease(gone))
            }
        }
    }
}
