//! Chance, for the light shows and for the jitter in macros.
use crate::values::Rgb;

/// Small xorshift generator: fast, and the same seed replays the same show.
pub struct Random(u64);

impl Random {
    #[cfg(test)]
    pub fn from(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// Different every time.
    pub fn new() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Self(now.map_or(1, |d| d.as_nanos() as u64) | 1)
    }

    /// A whole number from 0 up to, but not including, `n`.
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n.max(1) as u64) as usize
    }

    /// True this often, from 0 (never) to 1 (always).
    pub fn chance(&mut self, p: f64) -> bool {
        (self.below(10_000) as f64) < p * 10_000.0
    }

    /// A strong color of any hue.
    pub fn vivid(&mut self, scale: f64) -> Rgb {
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
