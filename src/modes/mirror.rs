//! The colors of the primary display on the keys, as a glow that follows it.
use super::bullets::FIELD;
use crate::board::Board;
use crate::layout::Key;
use crate::screen::{HEIGHT, Picture, Screen, WIDTH};
use crate::values::Rgb;
use std::time::Duration;

/// How often to follow the display while it changes, and while it does not.
const LOOK: Duration = Duration::from_millis(80);
const LOOK_STILL: Duration = Duration::from_millis(200);
/// Every key has its own color here, which is the most work for the keyboard. So only
/// this many change at a time, those that are furthest off first.
const AT_ONCE: usize = 48;
/// Smaller differences than this are not worth a command.
const WORTH: u8 = 10;
/// Averaging makes colors dull, so they are made stronger.
const STRONGER: f64 = 1.6;
/// And brighter, as most of what is on a display is rather dark.
const BRIGHTER: f64 = 1.5;

pub struct Mirror {
    screen: Screen,
    /// Where each key's color is now, on its way to that of the display.
    colors: Vec<[f64; 3]>,
    /// What each key shows.
    shown: Vec<Rgb>,
    /// Seconds it takes to follow a change most of the way.
    follow: f64,
    /// Brightness, 0 to 1.
    scale: f64,
    last: Option<Duration>,
}

/// The color of the part of the display that a key covers, for a light.
fn target(picture: &Picture, key: &Key) -> [f64; 3] {
    let part = |from: f64, size: f64, whole: f64, count: usize| {
        let pixel = |p: f64| (p / whole * count as f64) as usize;
        let first = pixel(from).min(count - 1);
        first..pixel(from + size).clamp(first + 1, count)
    };
    let (mut sum, mut count) = ([0.0; 3], 0.0);
    for y in part(key.y, key.h, FIELD.1, HEIGHT) {
        for x in part(key.x, key.w, FIELD.0, WIDTH) {
            let [blue, green, red, _] = picture[y][x];
            for (sum, c) in sum.iter_mut().zip([red, green, blue]) {
                *sum += f64::from(c) / 255.0;
            }
            count += 1.0;
        }
    }
    let color = sum.map(|c| c / count);
    let gray = color.iter().sum::<f64>() / 3.0;
    color.map(|c| ((gray + (c - gray) * STRONGER) * BRIGHTER).clamp(0.0, 1.0) * 255.0)
}

impl Mirror {
    pub fn new(board: &Board, follow: Duration, scale: f64) -> Self {
        Self {
            screen: Screen::new(),
            colors: vec![[0.0; 3]; board.keys.len()],
            shown: vec![[0; 3]; board.keys.len()],
            follow: follow.as_secs_f64(),
            scale,
            last: None,
        }
    }

    /// The color of every key, and how long until the next look.
    pub fn colors(&mut self, board: &Board, now: Duration) -> (Vec<Rgb>, Duration) {
        let time = self.last.map_or(LOOK, |last| now.saturating_sub(last));
        self.last = Some(now);
        // Dark if there is nothing to see.
        let picture = self.screen.picture();
        let targets = board.keys.iter();
        let targets = targets.map(|key| picture.as_ref().map_or([0.0; 3], |p| target(p, key)));
        let targets: Vec<[f64; 3]> = targets.collect();
        let moving = self.go_towards(&targets, time);
        (self.shown.clone(), if moving { LOOK } else { LOOK_STILL })
    }

    /// Go some of the way to these colors. Returns whether anything changed.
    fn go_towards(&mut self, targets: &[[f64; 3]], time: Duration) -> bool {
        let share = 1.0 - (-2.0 * time.as_secs_f64() / self.follow).exp();
        for (color, target) in self.colors.iter_mut().zip(targets) {
            for (c, t) in color.iter_mut().zip(target) {
                *c += (t - *c) * share;
            }
        }
        let wanted = |i: usize| self.colors[i].map(|c| (c * self.scale).round() as u8);
        let off = |i: usize| {
            let (now, then) = (self.shown[i], wanted(i));
            (0..3).map(|c| now[c].abs_diff(then[c])).max().unwrap_or(0)
        };
        let mut changes: Vec<(u8, usize)> = (0..self.shown.len())
            .map(|i| (off(i), i))
            .filter(|(off, i)| *off >= WORTH || *off > 0 && wanted(*i) == [0; 3])
            .collect();
        changes.sort_by_key(|(off, _)| std::cmp::Reverse(*off));
        changes.truncate(AT_ONCE);
        let changes: Vec<(usize, Rgb)> = changes.iter().map(|(_, i)| (*i, wanted(*i))).collect();
        for (i, color) in &changes {
            self.shown[*i] = *color;
        }
        !changes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_take_the_color_of_their_part_of_the_display() {
        // Red on the left, blue on the right, black in the bottom third.
        let mut picture: Picture = [[[0; 4]; WIDTH]; HEIGHT];
        for (i, pixel) in picture.as_flattened_mut().iter_mut().enumerate() {
            if i / WIDTH < 10 {
                *pixel = if i % WIDTH < WIDTH / 2 {
                    [0, 0, 255, 0]
                } else {
                    [255, 0, 0, 0]
                };
            }
        }
        let board = Board::new();
        let color = |name: &str| {
            let key = board.keys.iter().find(|k| k.name == name).unwrap();
            target(&picture, key).map(|c| c as u8)
        };
        assert_eq!(color("q"), [255, 0, 0]);
        assert_eq!(color("num9"), [0, 0, 255]);
        assert_eq!((color("space"), color("num0")), ([0; 3], [0; 3]));
        // Every key is somewhere on the display.
        for key in &board.keys {
            target(&picture, key);
        }
    }

    #[test]
    fn it_follows_softly_and_then_rests() {
        let board = Board::new();
        let mut mirror = Mirror::new(&board, Duration::from_millis(300), 0.5);
        let white = vec![[255.0; 3]; board.keys.len()];
        let mut before = mirror.shown.clone();
        for step in 0..40 {
            let moving = mirror.go_towards(&white, LOOK);
            let changed = mirror
                .shown
                .iter()
                .zip(&before)
                .filter(|(a, b)| a != b)
                .count();
            assert!(changed <= AT_ONCE && moving == (changed > 0), "{step}");
            before.clone_from(&mirror.shown);
        }
        // Brightness is half, and it stops when it is close enough.
        assert!(before.iter().all(|c| c[0].abs_diff(128) < WORTH));
        assert!(!mirror.go_towards(&white, LOOK));
        // Black is always reached.
        let black = vec![[0.0; 3]; board.keys.len()];
        for _ in 0..60 {
            mirror.go_towards(&black, LOOK);
        }
        assert!(mirror.shown.iter().all(|c| *c == [0; 3]));
    }
}
