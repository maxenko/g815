//! The keys as a place to play: where they are and which ones touch.
use crate::layout::{self, Key};
use crate::values::led;

/// The keys as a board: where they are and which touch.
pub struct Board {
    /// The light of each key, in the same order as `keys`.
    pub leds: Vec<u8>,
    pub keys: Vec<Key>,
    /// The keys that touch each key, as positions in `keys`.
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
                    let ((ax, ay), (bx, by)) = (self.center(i), self.center(j));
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
