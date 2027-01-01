//! Timed key sequences. Each step says which keys are down and for how long;
//! keys that two steps share stay down in between.
use crate::Result;
use crate::input::{self, parse_chord};
use crate::random::Random;
use crate::values::number;
use std::ptr::null;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use toml::{Table, Value};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Repeat {
    Once,
    /// For as long as the side key is down.
    Held,
    /// Until the side key is pressed again.
    Toggle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Macro {
    pub repeat: Repeat,
    /// Each step lasts up to this share longer or shorter, newly drawn every time.
    jitter: f64,
    steps: Vec<(Vec<u16>, Duration)>,
}

impl Macro {
    pub fn parse(t: &Table) -> Result<Self> {
        let repeat = match t.get("repeat").map(|v| v.as_str().unwrap_or("")) {
            None | Some("once") => Repeat::Once,
            Some("held") => Repeat::Held,
            Some("toggle") => Repeat::Toggle,
            Some(other) => return Err(format!("unknown repeat {other:?}")),
        };
        let list = t.get("steps").and_then(Value::as_array);
        let list = list.filter(|l| (1..=500).contains(&l.len()));
        let steps = list
            .ok_or("a macro needs 1 to 500 steps")?
            .iter()
            .map(|step| {
                let t = step.as_table().ok_or("a macro step should be a section")?;
                let keys = match t
                    .get("keys")
                    .map(|k| k.as_str().ok_or("keys should be text"))
                {
                    None | Some(Ok("")) => vec![], // a pause
                    Some(keys) => parse_chord(keys?)?,
                };
                let ms = number(t, "ms", 33)?.clamp(5, 60_000) as u64;
                Ok((keys, Duration::from_millis(ms)))
            });
        let jitter = number(t, "jitter", 0)?.min(90) as f64 / 100.0;
        Ok(Self {
            repeat,
            jitter,
            steps: steps.collect::<Result<_>>()?,
        })
    }

    /// Run the steps. `change` lets go of its first keys and presses its second;
    /// `wait` waits until a time since the start, or returns false to stop.
    fn play(&self, mut change: impl FnMut(&[u16], &[u16]), mut wait: impl FnMut(Duration) -> bool) {
        let mut random = Random::new();
        let mut down: Vec<u16> = Vec::new();
        let mut until = Duration::ZERO;
        'playing: loop {
            for (keys, time) in &self.steps {
                let up: Vec<u16> = down.iter().filter(|k| !keys.contains(k)).copied().collect();
                let new: Vec<u16> = keys.iter().filter(|k| !down.contains(k)).copied().collect();
                change(&up, &new);
                down.clone_from(keys);
                // Counted from the start, so late wake-ups never add up.
                // Two draws added up: small changes are likelier than big ones.
                let drawn = (random.below(1001) + random.below(1001)) as f64 / 1000.0 - 1.0;
                until += time.mul_f64(1.0 + self.jitter * drawn);
                if !wait(until) {
                    break 'playing;
                }
            }
            if self.repeat == Repeat::Once {
                break;
            }
        }
        change(&down, &[]);
    }
}

/// A macro this far behind has missed its moment.
const LATE: Duration = Duration::from_secs(1);

/// A Windows event or timer, closed when no longer used.
struct Handle(HANDLE);
// Windows lets any thread use events and timers.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// When a macro started, for keeping time. After the PC slept it is moved, so the
/// macro goes on from there instead of rushing through everything it missed.
fn on_time(start: Instant, until: Duration, now: Instant) -> Instant {
    let late = (now - start).saturating_sub(until);
    if late > LATE { start + late } else { start }
}

/// Wait until `until` after `start`, to well under a millisecond. False if
/// `cancel` was set.
fn wait_until(start: Instant, until: Duration, timer: &Handle, cancel: &Handle) -> bool {
    let left = until.saturating_sub(start.elapsed());
    unsafe {
        let due = -((left.as_nanos() / 100) as i64); // relative, in 100 ns
        if timer.0.is_null() || SetWaitableTimer(timer.0, &due, 0, None, null(), 0) == 0 {
            return WaitForSingleObject(cancel.0, left.as_millis() as u32) == WAIT_TIMEOUT;
        }
        let handles = [cancel.0, timer.0];
        WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) == WAIT_OBJECT_0 + 1
    }
}

/// A macro being played. Dropping it stops it and lets go of its keys.
pub struct Runner {
    pub played: Arc<Macro>,
    /// Set to make the thread stop.
    cancel: Arc<Handle>,
    thread: Option<JoinHandle<()>>,
}

impl Runner {
    /// Play a macro on a thread of its own.
    pub fn start(played: Arc<Macro>) -> Self {
        Self::with(played, input::change)
    }

    fn with(played: Arc<Macro>, change: impl FnMut(&[u16], &[u16]) + Send + 'static) -> Self {
        let cancel = Arc::new(Handle(unsafe { CreateEventW(null(), 1, 0, null()) }));
        let (stop, steps) = (cancel.clone(), played.clone());
        let thread = std::thread::spawn(move || {
            let timer = Handle(unsafe {
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                let precise = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
                CreateWaitableTimerExW(null(), null(), precise, TIMER_ALL_ACCESS)
            });
            let mut start = Instant::now();
            steps.play(change, |until| {
                start = on_time(start, until, Instant::now());
                wait_until(start, until, &timer, &stop)
            });
        });
        Self {
            played,
            cancel,
            thread: Some(thread),
        }
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        unsafe { SetEvent(self.cancel.0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn sequence(text: &str) -> Macro {
        Macro::parse(&text.parse().unwrap()).unwrap()
    }

    const CIRCLE: &str = "steps=[{keys='right',ms=17},{keys='right+down',ms=17},{keys='down',ms=17},\
        {keys='down+left',ms=17},{keys='left',ms=17},{keys='left+up',ms=17},{keys='up',ms=17},{keys='up+p',ms=50}]\n";
    const LEFT: u16 = 0x25;
    const UP: u16 = 0x26;
    const RIGHT: u16 = 0x27;
    const DOWN: u16 = 0x28;
    const P: u16 = 0x50;

    #[test]
    fn a_circle_rolls_from_one_direction_to_the_next() {
        let (mut changes, mut times) = (Vec::new(), Vec::new());
        sequence(CIRCLE).play(
            |up, down| changes.push((up.to_vec(), down.to_vec())),
            |until| {
                times.push(until.as_millis());
                true
            },
        );
        let expected = [
            (vec![], vec![RIGHT]),
            (vec![], vec![DOWN]),
            (vec![RIGHT], vec![]),
            (vec![], vec![LEFT]),
            (vec![DOWN], vec![]),
            (vec![], vec![UP]),
            (vec![LEFT], vec![]),
            (vec![], vec![P]),
            (vec![UP, P], vec![]),
        ];
        assert_eq!(changes, expected);
        assert_eq!(times, [17, 34, 51, 68, 85, 102, 119, 169]);
    }

    #[test]
    fn a_macro_does_not_rush_after_sleep() {
        let (start, until) = (Instant::now(), Duration::from_millis(500));
        let (soon, hours) = (Duration::from_millis(900), Duration::from_secs(8 * 3600));
        assert_eq!(on_time(start, until, start + soon), start);
        // The next step is due now, and the ones after it at their usual pace.
        let moved = on_time(start, until, start + hours);
        assert_eq!(moved + until, start + hours);
    }

    #[test]
    fn jitter_varies_every_step_within_its_limit() {
        let run = |jitter| {
            let mut times = vec![Duration::ZERO];
            let m = sequence(&format!(
                "jitter={jitter}\nrepeat='held'\nsteps=[{{keys='a',ms=100}},{{ms=100}}]"
            ));
            m.play(
                |_, _| {},
                |until| {
                    times.push(until);
                    times.len() < 400
                },
            );
            times
                .windows(2)
                .map(|w| (w[1] - w[0]).as_micros() as i64 - 100_000)
                .collect::<Vec<_>>()
        };
        assert!(run(0).iter().all(|off| *off == 0));
        let off = run(20);
        assert!(off.iter().all(|o| o.abs() <= 20_001));
        assert!(off.iter().any(|o| *o > 12_000) && off.iter().any(|o| *o < -12_000));
        assert!(
            (off.iter().sum::<i64>() / off.len() as i64).abs() < 2_000,
            "not slower or faster overall"
        );
        assert_ne!(off, run(20));
    }

    #[test]
    fn stopping_half_way_lets_go_of_every_key() {
        for repeat in ["once", "held", "toggle"] {
            let m = sequence(&format!("{CIRCLE}repeat='{repeat}'"));
            for stop_after in 1..30 {
                let (mut down, mut waits) = (std::collections::BTreeSet::new(), 0);
                m.play(
                    |up, new| {
                        up.iter().for_each(|k| assert!(down.remove(k)));
                        new.iter().for_each(|k| assert!(down.insert(*k)));
                    },
                    |_| {
                        waits += 1;
                        waits < stop_after
                    },
                );
                assert!(down.is_empty());
                assert_eq!(
                    waits,
                    if repeat == "once" {
                        stop_after.min(8)
                    } else {
                        stop_after
                    }
                );
            }
        }
    }

    #[test]
    fn steps_land_on_time() {
        let (start, log) = (Instant::now(), Arc::new(Mutex::new(Vec::new())));
        let seen = log.clone();
        let m = Arc::new(sequence(&format!("{CIRCLE}repeat='held'")));
        let runner = Runner::with(m, move |_, _| seen.lock().unwrap().push(start.elapsed()));
        std::thread::sleep(Duration::from_millis(1000));
        assert!(runner.is_running());
        drop(runner);
        let log = log.lock().unwrap();
        let ms: Vec<f64> = log
            .iter()
            .map(|t| (*t - log[0]).as_secs_f64() * 1e3)
            .collect();
        let mut late: Vec<f64> = ms[..ms.len() - 1]
            .iter()
            .enumerate()
            .map(|(i, at)| at - (i / 8 * 169 + i % 8 * 17) as f64)
            .collect();
        late.sort_by(f64::total_cmp);
        println!(
            "{} steps, late by: median {:.2} ms, most {:.2} ms",
            late.len(),
            late[late.len() / 2],
            late[late.len() - 1]
        );
        assert!(
            late.len() > 40 && late[late.len() / 2].abs() < 2.0,
            "{late:?}"
        );
    }

    /// Presses F22-F24 for real, so only on request: `-- --ignored`.
    #[test]
    #[ignore]
    fn windows_sees_the_keys_and_sees_them_let_go() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let down = || [0x85, 0x86, 0x87].map(|k| unsafe { GetAsyncKeyState(k) } < 0);
        let m = sequence("steps=[{keys='f22',ms=60},{keys='f22+f23',ms=60},{keys='f24',ms=60}]");
        let (runner, start) = (Runner::start(Arc::new(m)), Instant::now());
        let at = |ms| {
            std::thread::sleep(Duration::from_millis(ms).saturating_sub(start.elapsed()));
            down()
        };
        assert_eq!(
            (at(30), at(90), at(150), at(240)),
            (
                [true, false, false],
                [true, true, false],
                [false, false, true],
                [false; 3]
            )
        );
        assert!(!runner.is_running());
        let m = sequence("repeat='toggle'\nsteps=[{keys='f22+f23',ms=5000}]");
        let runner = Runner::start(Arc::new(m));
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(down(), [true, true, false]);
        drop(runner);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(down(), [false; 3]);
    }
}
