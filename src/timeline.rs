//! Frame-by-frame animation, played by this program rather than the keyboard.
use crate::Result;
use crate::look::{Rgb, key_colors, number, rgb};
use std::collections::BTreeMap;
use std::time::Duration;
use toml::{Table, Value};

/// How one frame turns into the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// Stay, then jump.
    Hold,
    /// A CSS-style cubic Bezier from (0,0) to (1,1).
    Bezier([f64; 4]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Playback {
    Loop,
    PingPong,
    Once,
}

#[derive(Clone, Debug, PartialEq)]
struct Frame {
    base: Rgb,
    keys: BTreeMap<u8, Rgb>,
    time: Duration,
    curve: Curve,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    frames: Vec<Frame>,
    playback: Playback,
}

/// Blends are redrawn at most this often.
const STEP: Duration = Duration::from_millis(16);

impl Curve {
    fn parse(value: Option<&Value>) -> Result<Self> {
        let named = match value {
            None => "linear",
            Some(Value::String(name)) => name,
            Some(Value::Array(points)) => {
                let numbers: Vec<f64> = points
                    .iter()
                    .filter_map(|v| v.as_float().or(v.as_integer().map(|i| i as f64)))
                    .collect();
                return match numbers[..] {
                    [x1, y1, x2, y2]
                        if points.len() == 4
                            && [x1, x2].iter().all(|x| (0.0..=1.0).contains(x))
                            && [y1, y2].iter().all(|y| (-2.0..=3.0).contains(y)) =>
                    {
                        Ok(Curve::Bezier([x1, y1, x2, y2]))
                    }
                    _ => Err("a curve is four numbers: x1, y1, x2, y2, with x from 0 to 1".into()),
                };
            }
            Some(other) => return Err(format!("unknown curve {other}")),
        };
        Ok(match named {
            "hold" => Curve::Hold,
            "linear" => Curve::Bezier([0.0, 0.0, 1.0, 1.0]),
            "ease-in" => Curve::Bezier([0.42, 0.0, 1.0, 1.0]),
            "ease-out" => Curve::Bezier([0.0, 0.0, 0.58, 1.0]),
            "ease-in-out" => Curve::Bezier([0.42, 0.0, 0.58, 1.0]),
            other => return Err(format!("unknown curve {other:?}")),
        })
    }

    /// Blend amount at `x`, the share of the frame's time that has passed.
    fn at(self, x: f64) -> f64 {
        let Curve::Bezier([x1, y1, x2, y2]) = self else {
            return 0.0;
        };
        let bezier = |a: f64, b: f64, t: f64| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        // x only ever rises with t, so halving the interval always finds it.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..24 {
            let mid = (low + high) / 2.0;
            if bezier(x1, x2, mid) < x {
                low = mid;
            } else {
                high = mid;
            }
        }
        bezier(y1, y2, (low + high) / 2.0)
    }
}

/// Mix two colors. Blends move in steps of 4 out of 255: too small to see, and
/// it lets similar keys share a command.
pub(crate) fn mix(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    std::array::from_fn(|i| {
        if a[i] == b[i] {
            return a[i];
        }
        let value = f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * amount;
        ((value / 4.0).round() * 4.0).clamp(0.0, 255.0) as u8
    })
}

impl Timeline {
    pub(crate) fn parse(table: &Table, scale: f64) -> Result<Self> {
        let playback = match table.get("playback").map(|v| v.as_str().unwrap_or("")) {
            None | Some("loop") => Playback::Loop,
            Some("ping-pong") => Playback::PingPong,
            Some("once") => Playback::Once,
            Some(other) => return Err(format!("unknown playback {other:?}")),
        };
        let list = table.get("frames").and_then(Value::as_array);
        let list = list.ok_or("a timeline needs frames")?;
        if !(1..=200).contains(&list.len()) {
            return Err("a timeline needs 1 to 200 frames".into());
        }
        let frames = list.iter().map(|frame| {
            let t = frame.as_table().ok_or("a frame should be a section")?;
            Ok(Frame {
                base: rgb(t.get("color").ok_or("a frame needs a color")?, scale)?,
                keys: key_colors(t, scale)?,
                time: Duration::from_millis(number(t, "ms", 500)?.clamp(20, 60_000) as u64),
                curve: Curve::parse(t.get("curve"))?,
            })
        });
        Ok(Self {
            frames: frames.collect::<Result<_>>()?,
            playback,
        })
    }

    /// The colors after playing for `elapsed`, and how long until they change.
    pub fn at(&self, leds: &[u8], elapsed: Duration) -> (BTreeMap<u8, Rgb>, Option<Duration>) {
        let count = self.frames.len();
        // Each blend as: from, to, timing frame, played backwards.
        let mut blends: Vec<(usize, usize, usize, bool)> =
            (1..count).map(|i| (i - 1, i, i - 1, false)).collect();
        match self.playback {
            Playback::Loop if count > 1 => blends.push((count - 1, 0, count - 1, false)),
            Playback::PingPong => blends.extend((1..count).rev().map(|i| (i, i - 1, i - 1, true))),
            _ => {}
        }
        let total: Duration = blends.iter().map(|b| self.frames[b.2].time).sum();
        if blends.is_empty() || self.playback == Playback::Once && elapsed >= total {
            return (self.blend(leds, count - 1, count - 1, 0.0), None);
        }
        let mut left = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
        for (from, to, timing, backwards) in blends {
            let Frame { time, curve, .. } = self.frames[timing];
            if left >= time {
                left -= time;
                continue;
            }
            let rest = time - left;
            let (a, b) = (&self.frames[from], &self.frames[to]);
            if curve == Curve::Hold || (a.base == b.base && a.keys == b.keys) {
                return (self.blend(leds, from, from, 0.0), Some(rest));
            }
            let x = left.as_secs_f64() / time.as_secs_f64();
            // Backwards retraces the same curve instead of mirroring its feel.
            let amount = if backwards {
                1.0 - curve.at(1.0 - x)
            } else {
                curve.at(x)
            };
            return (self.blend(leds, from, to, amount), Some(rest.min(STEP)));
        }
        unreachable!("elapsed is within the total")
    }

    fn blend(&self, leds: &[u8], from: usize, to: usize, amount: f64) -> BTreeMap<u8, Rgb> {
        let color = |frame: usize, led| {
            let f = &self.frames[frame];
            *f.keys.get(&led).unwrap_or(&f.base)
        };
        leds.iter()
            .map(|&led| (led, mix(color(from, led), color(to, led), amount)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timeline(text: &str) -> Result<Timeline> {
        Timeline::parse(&text.parse().unwrap(), 1.0)
    }

    fn red(t: &Timeline, ms: u64) -> (u8, Option<u64>) {
        let (colors, next) = t.at(&[1], Duration::from_millis(ms));
        (colors[&1][0], next.map(|d| d.as_millis() as u64))
    }

    const TWO: &str = "frames=[{color='000000',ms=100},{color='c80000',ms=300,curve='hold'}]\n";

    #[test]
    fn frames_blend_hold_and_loop() {
        let t = timeline(TWO).unwrap();
        assert_eq!(red(&t, 0), (0, Some(16)));
        assert_eq!(red(&t, 50), (100, Some(16)));
        assert_eq!(red(&t, 95).1, Some(5)); // never sleeps past a frame
        assert_eq!(red(&t, 150), (200, Some(250)));
        assert_eq!(red(&t, 450), (100, Some(16)));
    }

    #[test]
    fn once_stops_and_ping_pong_returns() {
        let once = timeline(&format!("{TWO}playback='once'")).unwrap();
        assert_eq!(red(&once, 100), (200, None));
        let back = timeline(&format!("{TWO}playback='ping-pong'")).unwrap();
        assert_eq!(
            (red(&back, 50).0, red(&back, 150).0, red(&back, 175).0),
            (100, 100, 52)
        );
        assert_eq!(
            red(&timeline("frames=[{color='0a0000'}]").unwrap(), 9),
            (10, None)
        );
    }

    #[test]
    fn curves_match_css_and_mistakes_are_refused() {
        let ease = Curve::Bezier([0.42, 0.0, 0.58, 1.0]);
        assert!((ease.at(0.5) - 0.5).abs() < 1e-4 && (ease.at(0.25) - 0.1292).abs() < 1e-3);
        for bad in [
            "frames=[]",
            "playback='x'\nframes=[{color='000000'}]",
            "frames=[{ms=5}]",
            "frames=[{color='000000',curve=[2,0,1,1]}]",
            "frames=[{color='000000',curve='x'}]",
        ] {
            assert!(timeline(bad).is_err(), "{bad}");
        }
    }
}
