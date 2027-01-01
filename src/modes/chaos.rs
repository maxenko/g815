//! Random colors. Every key, or the whole keyboard as one, fades out and back in
//! with a new color in its own time.
use crate::random::Random;
use crate::values::{BLACK, Rgb, mix};
use std::time::Duration;

/// Holds a color, fades out, and fades back in with the next one.
struct Fader {
    now: Rgb,
    next: Rgb,
    /// When the fade starts, in seconds of play.
    fade: f64,
}

impl Fader {
    /// Its color at a time. One change takes `cycle` seconds on average, and the
    /// fade out and in is the `fading` share of that.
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

pub struct Chaos {
    /// One for each light, or a single one for the whole keyboard.
    faders: Vec<Fader>,
    whole: bool,
    /// Average seconds between changes.
    cycle: f64,
    /// Brightness, 0 to 1.
    scale: f64,
}

impl Chaos {
    pub fn new(period: Duration, whole: bool, scale: f64) -> Self {
        // Any faster no longer looks soft.
        let fastest = Duration::from_millis(if whole { 1500 } else { 2500 });
        Self {
            faders: Vec::new(),
            whole,
            cycle: period.max(fastest).as_secs_f64(),
            scale,
        }
    }

    /// How often to redraw the fades. One color for the whole keyboard is cheap to
    /// send, so it can change more often.
    pub fn redraw(&self) -> Duration {
        Duration::from_millis(if self.whole { 30 } else { 60 })
    }

    /// The colors of this many lights after playing for `elapsed`.
    pub fn colors(&mut self, lights: usize, elapsed: Duration, random: &mut Random) -> Vec<Rgb> {
        let count = if self.whole { 1 } else { lights };
        while self.faders.len() < count {
            self.faders.push(Fader {
                now: random.vivid(self.scale),
                next: random.vivid(self.scale),
                // Starting at different times keeps them out of step.
                fade: self.cycle * random.below(1000) as f64 / 1000.0,
            });
        }
        // A quarter of the keys fading at once is as much as the keyboard can take.
        let fading = if self.whole { 0.6 } else { 0.25 };
        let time = elapsed.as_secs_f64();
        let each = self.faders.iter_mut();
        let shown: Vec<Rgb> = each
            .map(|f| f.at(time, self.cycle, fading, random, self.scale))
            .collect();
        (0..lights).map(|i| shown[i % count]).collect()
    }
}
