//! G815 features. Nothing here writes onboard profiles or firmware: apart from
//! brightness, which the keyboard may remember, every change is in its RAM.
use crate::Result;
use crate::hid::{Hid, Report};
use std::collections::BTreeMap;

pub type Rgb = [u8; 3];
/// Who is calling, so the two programs never take each other's replies.
pub const SERVICE_ID: u8 = 0x0B;
pub const CONSOLE_ID: u8 = 0x0C;
const ONBOARD: u8 = 1;
const HOST: u8 = 2;
const KEYS_ZONE: u8 = 1;
const FIXED_COLOR: u8 = 1; // effect index in the keys' zone
const IN_RAM: u8 = 1;

/// Parameters that give up to 13 lights one color.
fn color_frame(color: Rgb, leds: &[u8]) -> [u8; 16] {
    let mut params = [0xFF; 16]; // 0xFF ends a short list
    params[..3].copy_from_slice(&color);
    params[3..3 + leds.len()].copy_from_slice(leds);
    params
}

pub struct Keyboard {
    pub hid: Hid,
    pub gkeys: u8,
    pub mkeys: u8,
    pub mr: u8,
    pub per_key: u8,
    brightness: u8,
    effects: u8,
    profiles: u8,
    pub leds: Vec<u8>,
}

impl Keyboard {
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
        })
    }

    pub fn brightness(&mut self) -> Result<u16> {
        let r = self.hid.call(self.brightness, 1, &[])?;
        Ok(u16::from_be_bytes([r[0], r[1]]))
    }

    pub fn set_brightness(&mut self, percent: u8) -> Result<()> {
        self.hid
            .call(self.brightness, 2, &[0, percent.min(100)])
            .map(drop)
    }

    pub fn software_mode(&mut self) -> Result<bool> {
        Ok(self.hid.call(self.profiles, 2, &[])?[0] == HOST)
    }

    pub fn software_lights(&mut self) -> Result<bool> {
        Ok(self.hid.call(self.effects, 5, &[0])?[1] != 0)
    }

    pub fn take(&mut self) -> Result<()> {
        self.hid.call(self.profiles, 1, &[HOST])?;
        self.hid.call(self.effects, 5, &[1, 3, 6])?;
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

    pub fn light_bank(&mut self, bank: u8) -> Result<()> {
        self.hid.call(self.mkeys, 1, &[1 << (bank - 1)]).map(drop)
    }

    pub fn paint(&mut self, colors: &BTreeMap<u8, Rgb>, base: Rgb, first: bool) -> Result<()> {
        // Per-key colors only show while the zone has a fixed color. Once is
        // enough, and repeating it could flash the whole keyboard.
        if first {
            let [r, g, b] = base;
            self.hid.call(
                self.effects,
                1,
                &[KEYS_ZONE, FIXED_COLOR, r, g, b, 2, 0, 0, 0, 0, 0, 0, IN_RAM],
            )?;
        }
        let mut groups: BTreeMap<Rgb, Vec<u8>> = BTreeMap::new();
        for (&led, &color) in colors {
            groups.entry(color).or_default().push(led);
        }
        // The first frame can arrive before the keyboard has changed mode.
        for _ in 0..if first { 2 } else { 1 } {
            for (color, leds) in &groups {
                for chunk in leds.chunks(13) {
                    self.hid
                        .call(self.per_key, 6, &color_frame(*color, chunk))?;
                }
            }
            self.hid.call(self.per_key, 7, &[])?;
        }
        Ok(())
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

    #[test]
    fn colors_are_sent_red_first() {
        let frame = color_frame([0xFF, 0x50, 0x00], &[38, 180]);
        assert_eq!(frame[..6], [0xFF, 0x50, 0x00, 38, 180, 0xFF]);
    }
}
