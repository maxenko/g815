//! G815 features. Every change is in the keyboard's RAM and gone once it is unplugged,
//! except for its brightness, which it may remember, and [`Keyboard::write_block`], which
//! only "Save to keyboard" uses. Nothing here touches the firmware.
//!
//! The keyboard speaks Logitech's HID++ 2.0. It has numbered features, such as 0x8081
//! for the color of each key, and each feature has numbered functions. A call names
//! both: `hid.call(feature, function, parameters)`. The position of a feature differs
//! between firmware versions, so [`Keyboard::open`] asks for it first.
//!
//! What the functions do was learned from OpenRGB, gkeys-rs, PeriHub's notes and
//! g810-led, and checked on a real G815. See the credits in the README.
use crate::Result;
use crate::hid::{Hid, Report};
use crate::look::{Animation, Kind};
use crate::onboard::{BLOCK, Block};
use crate::values::Rgb;
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

/// Who is calling, so the programs never take each other's replies.
pub const SERVICE_ID: u8 = 0x0B;
pub const CONSOLE_ID: u8 = 0x0C;
pub const DESIGNER_ID: u8 = 0x0D;
/// Who is in charge: the profiles stored in the keyboard, or this PC.
const ONBOARD: u8 = 1;
const HOST: u8 = 2;
/// The two parts that can play one of the keyboard's own effects.
const LOGO_ZONE: u8 = 0;
const KEYS_ZONE: u8 = 1;
const FIXED_COLOR: u8 = 1; // effect index, the same in both zones
const IN_RAM: u8 = 1; // forgotten when unplugged

/// What was last sent, so an update can send only what changed.
enum Shown {
    Colors(BTreeMap<u8, Rgb>),
    Animation(Animation),
}

/// The fewest commands that give these lights their colors, as per-key function
/// number and parameters. Each takes the keyboard 6 ms, whatever it holds.
fn plan(colors: &BTreeMap<u8, Rgb>) -> Vec<(u8, [u8; 16])> {
    let mut groups: BTreeMap<Rgb, Vec<u8>> = BTreeMap::new();
    for (&led, &color) in colors {
        groups.entry(color).or_default().push(led);
    }
    let (mut ranges, mut singles, mut commands) = (Vec::new(), Vec::new(), Vec::new());
    let mut push = |function, parts: &[u8]| {
        let mut params = [0xFF; 16]; // 0xFF ends a short list
        params[..parts.len()].copy_from_slice(parts);
        commands.push((function, params));
    };
    for ([r, g, b], leds) in groups {
        let mut runs: Vec<[u8; 2]> = Vec::new();
        for &led in &leds {
            match runs.last_mut() {
                Some(run) if run[1] + 1 == led => run[1] = led,
                _ => runs.push([led, led]),
            }
        }
        // Shares of a command: 3 ranges, 13 lights of one color or 4 of any.
        let (by_range, by_single) = (runs.len() * 52, leds.len() * 39);
        let by_list = leds.len().div_ceil(13) * 156;
        if by_range <= by_list && by_range <= by_single {
            ranges.extend(runs.iter().map(|[first, last]| [*first, *last, r, g, b]));
        } else if by_list <= by_single {
            for chunk in leds.chunks(13) {
                push(6, &[&[r, g, b], chunk].concat());
            }
        } else {
            singles.extend(leds.iter().map(|&led| [led, r, g, b]));
        }
    }
    ranges.chunks(3).for_each(|c| push(5, &c.concat()));
    singles.chunks(4).for_each(|c| push(1, &c.concat()));
    commands
}

/// How long the keyboard needs to go from one set of colors to another.
pub fn update_time(from: &BTreeMap<u8, Rgb>, to: &BTreeMap<u8, Rgb>) -> Duration {
    let changed = to
        .iter()
        .filter(|(led, color)| from.get(led) != Some(color));
    let commands = plan(&changed.map(|(&led, &color)| (led, color)).collect()).len();
    let show = usize::from(commands > 0);
    Duration::from_millis((commands + show) as u64 * 6)
}

/// Effect index and settings for each zone. The logo has no wave or ripple.
fn zone_effects(a: &Animation) -> [(u8, u8, [u8; 10]); 2] {
    let ([r, g, b], [hi, lo]) = (a.color, a.period_ms.to_be_bytes());
    let i = a.intensity;
    let fixed = [r, g, b, 2, 0, 0, 0, 0, 0, 0];
    let cycle = [0, 0, 0, 0, 0, hi, lo, i, 0, 0];
    let (keys, logo) = match a.kind {
        Kind::Breathing => {
            let breathing = [r, g, b, hi, lo, 0, i, 0, 0, 0];
            ((2, breathing), (3, breathing))
        }
        Kind::Cycle => ((3, cycle), (2, cycle)),
        Kind::Wave => ((4, [0, 0, 0, 0, 0, 0, lo, a.direction, i, hi]), (2, cycle)),
        Kind::Ripple => ((5, [r, g, b, 0, hi, lo, 0, 0, 0, 0]), (FIXED_COLOR, fixed)),
    };
    [(KEYS_ZONE, keys.0, keys.1), (LOGO_ZONE, logo.0, logo.1)]
}

/// The logo's effect and then that of the keys, as a stored profile has them: a number
/// that means the same for both, and the settings `zone_effects` gives.
pub type StoredEffects = [u8; 22];

/// Lighting that can be stored in the keyboard.
pub enum Stored {
    /// One color for everything.
    Color(Rgb),
    Effect(Animation),
}

pub fn stored_effects(lights: &Stored) -> StoredEffects {
    // Effects by number. The numbers used above differ between the zones; these do not.
    const KEYS: [u8; 6] = [0, 1, 0x0A, 3, 4, 0x0B];
    const LOGO: [u8; 4] = [0, 1, 3, 0x0A];
    let mut stored = [0; 22];
    let (logo, keys) = stored.split_at_mut(11);
    match lights {
        Stored::Color([r, g, b]) => {
            logo[..5].copy_from_slice(&[1, *r, *g, *b, 2]);
            keys.copy_from_slice(logo);
        }
        Stored::Effect(animation) => {
            for (zone, effect, settings) in zone_effects(animation) {
                let (part, number) = match zone {
                    LOGO_ZONE => (&mut *logo, LOGO[usize::from(effect)]),
                    _ => (&mut *keys, KEYS[usize::from(effect)]),
                };
                part[0] = number;
                part[1..].copy_from_slice(&settings);
            }
            if animation.kind == Kind::Wave {
                // As the factory stores it. What these mean is not known.
                (keys[1], keys[6]) = (0xFF, 0xFF);
            }
        }
    }
    stored
}

pub struct Keyboard {
    pub hid: Hid,
    // Where each feature is on this keyboard.
    pub gkeys: u8,
    pub mkeys: u8,
    pub mr: u8,
    pub per_key: u8,
    brightness: u8,
    effects: u8,
    profiles: u8,
    /// Every light it has.
    pub leds: Vec<u8>,
    shown: Option<Shown>,
    /// Per-key commands still to be sent for the colors in `shown`.
    queue: VecDeque<(u8, [u8; 16])>,
}

impl Keyboard {
    /// Find the keyboard, its features and its lights. Changes nothing yet.
    pub fn open(software_id: u8) -> Result<Self> {
        let mut hid = Hid::open(0x046D, 0xC33F, software_id)?;
        let mut find = |feature: u16| -> Result<u8> {
            match hid.call(0, 0, &feature.to_be_bytes())?[0] {
                0 => Err(format!("keyboard lacks feature 0x{feature:04X}")),
                index => Ok(index),
            }
        };
        let (gkeys, mkeys, mr) = (find(0x8010)?, find(0x8020)?, find(0x8030)?);
        let (brightness, effects) = (find(0x8040)?, find(0x8071)?);
        let (per_key, profiles) = (find(0x8081)?, find(0x8100)?);
        let mut leds = Vec::new();
        // The lights it has, as three pages of 112 bits.
        for page in 0..3u8 {
            let reply = hid.call(per_key, 0, &[0, page])?;
            for bit in 0..112usize {
                let id = page as usize * 112 + bit;
                if reply[2 + bit / 8] >> (bit % 8) & 1 == 1 && (1..255).contains(&id) {
                    leds.push(id as u8);
                }
            }
        }
        Ok(Self {
            hid,
            gkeys,
            mkeys,
            mr,
            per_key,
            brightness,
            effects,
            profiles,
            leds,
            shown: None,
            queue: VecDeque::new(),
        })
    }

    /// The keyboard's own brightness in percent, as set with its brightness key.
    pub fn brightness(&mut self) -> Result<u16> {
        let r = self.hid.call(self.brightness, 1, &[])?;
        Ok(u16::from_be_bytes([r[0], r[1]]))
    }

    pub fn set_brightness(&mut self, percent: u8) -> Result<()> {
        self.hid
            .call(self.brightness, 2, &[0, percent.min(100)])
            .map(drop)
    }

    /// Whether this PC is in charge, rather than the stored profiles.
    pub fn software_mode(&mut self) -> Result<bool> {
        Ok(self.hid.call(self.profiles, 2, &[])?[0] == HOST)
    }

    /// Whether this PC sets the lights.
    pub fn software_lights(&mut self) -> Result<bool> {
        Ok(self.hid.call(self.effects, 5, &[0])?[1] != 0)
    }

    /// Take control of the lights and the side keys.
    pub fn take(&mut self) -> Result<()> {
        self.shown = None;
        self.queue.clear();
        self.hid.call(self.profiles, 1, &[HOST])?;
        self.hid.call(self.effects, 5, &[1, 3, 6])?;
        // G1-G5 now report to us instead of pressing F1-F5.
        self.hid.call(self.gkeys, 2, &[1]).map(drop)
    }

    /// Hand everything back, attempting every step even if one fails.
    pub fn give_back(&mut self) -> Result<()> {
        let steps: [(u8, u8, &[u8]); 4] = [
            (self.gkeys, 2, &[0]),
            (self.mr, 0, &[0]),
            (self.effects, 5, &[1, 0, 0]),
            (self.profiles, 1, &[ONBOARD]),
        ];
        let mut result = Ok(());
        for (index, function, params) in steps {
            if let Err(e) = self.hid.call(index, function, params) {
                result = Err(format!(
                    "could not fully hand back control, replug the keyboard: {e}"
                ));
            }
        }
        result
    }

    /// Whether its memory is laid out the way `onboard` expects: 3 profiles of format 4
    /// for 8 keys, in 16 blocks of 256 bytes.
    pub fn check_memory(&mut self) -> Result<()> {
        let about = self.hid.call(self.profiles, 0, &[])?;
        match about[..9] {
            [1, 4, _, 3, _, 8, 16, 1, 0] => Ok(()),
            _ => Err("this keyboard stores its profiles in an unknown way".into()),
        }
    }

    /// Read a block of its memory.
    pub fn read_block(&mut self, number: u16) -> Result<Block> {
        let mut block = [0; BLOCK];
        for (i, part) in block.chunks_mut(16).enumerate() {
            let ([n1, n2], [at1, at2]) = (number.to_be_bytes(), (i as u16 * 16).to_be_bytes());
            let reply = self.hid.call(self.profiles, 5, &[n1, n2, at1, at2])?;
            part.copy_from_slice(&reply[..16]);
        }
        Ok(block)
    }

    /// Replace a block of its memory. This stays after it is unplugged.
    pub fn write_block(&mut self, number: u16, block: &Block) -> Result<()> {
        let ([n1, n2], [size1, size2]) = (number.to_be_bytes(), (BLOCK as u16).to_be_bytes());
        self.hid
            .call(self.profiles, 6, &[n1, n2, 0, 0, size1, size2])?;
        for part in block.chunks(16) {
            self.hid.call(self.profiles, 7, part)?;
        }
        self.hid.call(self.profiles, 8, &[]).map(drop)
    }

    /// Light M1, M2 or M3.
    pub fn light_bank(&mut self, bank: u8) -> Result<()> {
        self.hid.call(self.mkeys, 1, &[1 << (bank - 1)]).map(drop)
    }

    /// Start one of the keyboard's own effects in a zone.
    fn zone(&mut self, zone: u8, effect: u8, settings: [u8; 10]) -> Result<()> {
        let mut params = [0; 13];
        params[..2].copy_from_slice(&[zone, effect]);
        params[2..12].copy_from_slice(&settings);
        params[12] = IN_RAM;
        self.hid.call(self.effects, 1, &params).map(drop)
    }

    /// Run one of the keyboard's own animations.
    pub fn animate(&mut self, animation: &Animation) -> Result<()> {
        if !matches!(&self.shown, Some(Shown::Animation(a)) if a == animation) {
            self.queue.clear();
            for (zone, effect, settings) in zone_effects(animation) {
                self.zone(zone, effect, settings)?;
            }
            self.shown = Some(Shown::Animation(animation.clone()));
        }
        Ok(())
    }

    /// Queue what differs from the colors already shown. `send` sends it.
    pub fn paint(&mut self, colors: BTreeMap<u8, Rgb>) -> Result<()> {
        const SHOW: (u8, [u8; 16]) = (7, [0; 16]);
        if let Some(Shown::Colors(old)) = &self.shown {
            let changed = colors
                .iter()
                .filter(|(led, color)| old.get(led) != Some(color));
            let commands = plan(&changed.map(|(&led, &color)| (led, color)).collect());
            if !commands.is_empty() {
                // Leftovers go first, so newer colors win.
                self.queue.retain(|c| *c != SHOW);
                self.queue.extend(commands);
                self.queue.push_back(SHOW);
            }
        } else {
            // Key colors only show while the zone has a fixed color.
            let first = colors.values().next().copied().unwrap_or_default();
            for zone in [KEYS_ZONE, LOGO_ZONE] {
                self.zone(
                    zone,
                    FIXED_COLOR,
                    [first[0], first[1], first[2], 2, 0, 0, 0, 0, 0, 0],
                )?;
            }
            // The first frame can arrive before the keyboard has changed mode.
            self.queue.clear();
            for _ in 0..2 {
                self.queue.extend(plan(&colors));
                self.queue.push_back(SHOW);
            }
        }
        self.shown = Some(Shown::Colors(colors));
        Ok(())
    }

    /// Send up to `limit` queued commands. True once everything is shown.
    pub fn send(&mut self, limit: usize) -> Result<bool> {
        for _ in 0..limit {
            let Some((function, params)) = self.queue.pop_front() else {
                return Ok(true);
            };
            self.hid.call(self.per_key, function, &params)?;
        }
        Ok(self.queue.is_empty())
    }

    /// True if `r` is a reply to another program that is setting key colors.
    pub fn is_rival_paint(&self, r: &Report) -> bool {
        // Function 0 only lists the keys; `g815 status` does that too.
        r[2] == self.per_key && r[3] & 0x0F != 0 && r[3] >> 4 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the keyboard would show after these commands.
    fn obey(commands: &[(u8, [u8; 16])]) -> BTreeMap<u8, Rgb> {
        let mut shown = BTreeMap::new();
        for (function, p) in commands {
            match function {
                1 => p.chunks(4).take_while(|c| c[0] != 0xFF).for_each(|c| {
                    shown.insert(c[0], [c[1], c[2], c[3]]);
                }),
                5 => p[..15]
                    .chunks(5)
                    .take_while(|c| c[0] != 0xFF)
                    .for_each(|c| {
                        for led in c[0]..=c[1] {
                            shown.insert(led, [c[2], c[3], c[4]]);
                        }
                    }),
                6 => p[3..]
                    .iter()
                    .take_while(|led| **led != 0xFF)
                    .for_each(|led| {
                        shown.insert(*led, [p[0], p[1], p[2]]);
                    }),
                other => panic!("unexpected function {other}"),
            }
        }
        shown
    }

    fn leds() -> impl Iterator<Item = u8> {
        (1..=111)
            .chain([153])
            .chain(155..=158)
            .chain(180..=184)
            .chain([210])
    }

    #[test]
    fn every_light_gets_its_color_in_few_commands() {
        let uniform: BTreeMap<_, _> = leds().map(|l| (l, [0xFF, 0x50, 0])).collect();
        let distinct: BTreeMap<_, _> = leds().map(|l| (l, [l, 255 - l, 7])).collect();
        let striped: BTreeMap<_, _> = leds().map(|l| (l, [l % 2 * 200, 9, 9])).collect();
        let mixed: BTreeMap<_, _> = leds()
            .map(|l| (l, [if l < 60 { 1 } else { l % 7 }, 0, 0]))
            .collect();
        for (colors, most) in [(uniform, 2), (distinct, 31), (striped, 11), (mixed, 14)] {
            let commands = plan(&colors);
            assert_eq!(obey(&commands), colors);
            assert!(
                commands.len() <= most,
                "{} commands, expected at most {most}",
                commands.len()
            );
        }
    }

    #[test]
    fn a_wave_is_laid_out_like_the_keyboards_own_stored_one() {
        let wave = Animation {
            kind: Kind::Wave,
            color: [0; 3],
            period_ms: 0x0834,
            direction: 1,
            intensity: 100,
        };
        let [(zone, effect, settings), logo] = zone_effects(&wave);
        assert_eq!(
            (zone, effect, &settings[6..]),
            (1, 4, &[0x34, 1, 0x64, 0x08][..])
        );
        assert_eq!(logo, (0, 2, [0, 0, 0, 0, 0, 0x08, 0x34, 0x64, 0, 0]));
    }
}
