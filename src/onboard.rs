//! "Save to keyboard": what the G815 does by itself, while g815d is not running.
//!
//! The keyboard has 16 blocks of 256 bytes. Block 0 lists the profiles and is never
//! changed here. Blocks 1 to 3 are the profiles that M1, M2 and M3 choose. Each has a
//! table of what its keys do, its lighting effects and a checksum. Only five keys, the
//! effects and the checksum are changed; the rest stays as it was in the backup, which
//! is made before the first write and never replaced.
//!
//! How profiles are stored and written was learned from libratbag, and compared with what
//! a real G815 had in its memory.
use crate::Result;
use crate::actions::Action;
use crate::config::Config;
use crate::input;
use crate::keyboard::{Keyboard, Stored, StoredEffects, stored_effects};
use crate::look::{Animation, Kind, Look};
use crate::modes;
use crate::values::BLACK;
use std::path::{Path, PathBuf};

pub const BLOCK: usize = 256;
pub type Block = [u8; BLOCK];
/// A copy of the keyboard's whole memory, beside the settings.
pub const BACKUP_FILE: &str = "keyboard-backup.bin";
const BLOCKS: u16 = 16;
/// Where things are in a profile.
const KEYS: usize = 32;
const EFFECTS: usize = 208;
const CHECKSUM: usize = BLOCK - 2;

/// CRC-16 CCITT, which ends every block.
fn checksum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xFFFF, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte) << 8, |crc, _| {
            if crc & 0x8000 != 0 {
                crc << 1 ^ 0x1021
            } else {
                crc << 1
            }
        })
    })
}

fn is_intact(block: &Block) -> bool {
    checksum(&block[..CHECKSUM]).to_be_bytes() == block[CHECKSUM..]
}

/// A shortcut as the keyboard stores it: modifiers, and at most one other key.
fn stored_key(keys: &[u16]) -> Option<[u8; 4]> {
    let (mut modifiers, mut key) = (0, 0);
    for vk in keys {
        match input::usage(*vk)? {
            usage @ 0xE0..=0xE7 => modifiers |= 1 << (usage - 0xE0),
            usage if key == 0 => key = usage,
            _ => return None,
        }
    }
    Some([0x80, 0x02, modifiers, key])
}

/// The stored lighting that comes closest to a theme, and what it is in words.
fn simplify(look: &Look) -> (Stored, String) {
    if let Some(animation) = &look.animation {
        let name = match animation.kind {
            Kind::Breathing => "breathing",
            Kind::Cycle => "color cycle",
            Kind::Wave => "rainbow wave",
            Kind::Ripple => "ripple",
        };
        let text = format!("the {name} effect");
        return (Stored::Effect(animation.clone()), text);
    }
    let color = match &look.mode {
        Some(mode)
            if matches!(mode.kind, modes::Kind::Chaos | modes::Kind::Screen)
                || mode.kind == modes::Kind::Bombs && mode.random
                || mode.kind == modes::Kind::Fireworks && mode.palette.is_empty() =>
        {
            let cycle = Animation {
                kind: Kind::Cycle,
                color: BLACK, // a cycle has its own
                period_ms: 8000,
                direction: 1,
                intensity: 100,
            };
            return (Stored::Effect(cycle), "the color cycle effect".into());
        }
        // The key that bounces is small, and the rest is what you see.
        Some(mode) if mode.kind == modes::Kind::Fireworks && !mode.palette.is_empty() => {
            mode.palette[0]
        }
        Some(mode) if mode.kind == modes::Kind::Bounce => mode.colors[1],
        // The explosions, and not the small bombs.
        Some(mode) if mode.kind == modes::Kind::Bombs => mode.colors[1],
        Some(mode) => mode.colors[0],
        None => look.main_color(),
    };
    let [r, g, b] = color;
    let text = match color {
        BLACK => "off".into(),
        _ => format!("one color, {r:02x}{g:02x}{b:02x}"),
    };
    (Stored::Color(color), text)
}

/// What will be stored.
pub struct Plan {
    effects: StoredEffects,
    /// For M1 to M3: what G1 to G5 do, where the keyboard can do it by itself.
    keys: [[Option<[u8; 4]>; 5]; 3],
    /// The same in words, for the user to read first.
    pub summary: Vec<String>,
}

impl Plan {
    /// From the usual theme and side keys, not those of a profile.
    pub fn new(config: &Config) -> Self {
        let (lights, look) = simplify(&config.base);
        let mut plan = Self {
            effects: stored_effects(&lights),
            keys: [[None; 5]; 3],
            summary: vec![format!("Lights: {look}")],
        };
        for (bank, keys) in plan.keys.iter_mut().enumerate() {
            let (mut stored, mut left) = (Vec::new(), Vec::new());
            for (i, key) in keys.iter_mut().enumerate() {
                let name = format!("G{}", i + 1);
                match config.usual_action(bank as u8 + 1, &name) {
                    Some(Action::Chord(chord)) => *key = stored_key(chord),
                    None => continue,
                    _ => {}
                }
                if key.is_some() {
                    &mut stored
                } else {
                    &mut left
                }
                .push(name);
            }
            let list = |names: &[String]| names.join(", ");
            let mut line = match stored.is_empty() {
                true => format!("M{}: no shortcuts", bank + 1),
                false => format!("M{}: shortcuts on {}", bank + 1, list(&stored)),
            };
            if !left.is_empty() {
                line += &format!(". Not possible without g815d: {}", list(&left));
            }
            plan.summary.push(line);
        }
        plan
    }

    /// The profile for a bank, made from the one in the backup.
    fn apply(&self, bank: usize, original: &Block) -> Block {
        let mut block = *original;
        for (i, key) in self.keys[bank].iter().enumerate() {
            if let Some(key) = key {
                block[KEYS + i * 4..][..4].copy_from_slice(key);
            }
        }
        block[EFFECTS..][..self.effects.len()].copy_from_slice(&self.effects);
        let sum = checksum(&block[..CHECKSUM]);
        block[CHECKSUM..].copy_from_slice(&sum.to_be_bytes());
        block
    }
}

/// Everything this program knows how to change safely. Anything else is refused.
fn check(blocks: &[Block]) -> Result<()> {
    let strange = |what: &str| Err(format!("{what}, so nothing was changed"));
    if blocks.len() != usize::from(BLOCKS) || !blocks[..4].iter().all(is_intact) {
        return strange("the stored profiles are damaged or unknown");
    }
    for bank in 1..=3u8 {
        let entry = usize::from(bank - 1) * 4;
        // "Profile 1 is in block 1 and can be used", and so on.
        if blocks[0][entry..entry + 3] != [0, bank, 1] {
            return strange("the keyboard's list of profiles is not as expected");
        }
        let keys = &blocks[usize::from(bank)][KEYS..KEYS + 20];
        if keys.chunks(4).any(|key| key[0] != 0x80) {
            return strange("the stored G-keys are not as expected");
        }
    }
    Ok(())
}

fn backup_path(settings: &Path) -> PathBuf {
    settings.with_file_name(BACKUP_FILE)
}

pub fn has_backup(settings: &Path) -> bool {
    backup_path(settings).exists()
}

fn read_backup(settings: &Path) -> Result<Vec<Block>> {
    let path = backup_path(settings);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (blocks, rest) = bytes.as_chunks::<BLOCK>();
    if !rest.is_empty() {
        return Err(format!("{} is damaged", path.display()));
    }
    check(blocks)?;
    Ok(blocks.to_vec())
}

/// The backup, made now if there is none yet.
fn backup(kb: &mut Keyboard, settings: &Path) -> Result<Vec<Block>> {
    if !has_backup(settings) {
        let blocks: Vec<Block> = (0..BLOCKS)
            .map(|n| kb.read_block(n))
            .collect::<Result<_>>()?;
        check(&blocks)?;
        let (path, temporary) = (backup_path(settings), settings.with_file_name("backup.tmp"));
        std::fs::write(&temporary, blocks.as_flattened())
            .and_then(|()| std::fs::rename(&temporary, &path))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    read_backup(settings)
}

/// Write a block and read it back. If it did not arrive, put the old one back.
fn replace(kb: &mut Keyboard, number: u16, new: &Block) -> Result<bool> {
    let old = kb.read_block(number)?;
    if old == *new {
        return Ok(false); // this kind of memory wears out, so no needless writes
    }
    let mut write = |block: &Block| -> Result<()> {
        kb.write_block(number, block)?;
        match kb.read_block(number)? == *block {
            true => Ok(()),
            false => Err("it reads back differently".into()),
        }
    };
    let Err(problem) = write(new) else {
        return Ok(true);
    };
    Err(match write(&old) {
        Ok(()) => format!("M{number} was not saved, and is as it was before: {problem}"),
        Err(e) => format!("M{number} was not saved ({problem}), nor put back ({e}). Try again"),
    })
}

/// Store a plan in the keyboard. Returns how many of the three profiles changed.
pub fn save(kb: &mut Keyboard, settings: &Path, plan: &Plan) -> Result<usize> {
    kb.check_memory()?;
    let originals = backup(kb, settings)?;
    let mut changed = 0;
    for bank in 0..3 {
        let block = plan.apply(bank, &originals[bank + 1]);
        changed += usize::from(replace(kb, bank as u16 + 1, &block)?);
    }
    Ok(changed)
}

/// Put back what the keyboard had before the first save.
pub fn undo(kb: &mut Keyboard, settings: &Path) -> Result<usize> {
    kb.check_memory()?;
    let originals = read_backup(settings)?;
    let mut changed = 0;
    for number in 1..=3 {
        changed += usize::from(replace(kb, number, &originals[usize::from(number)])?);
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile as this keyboard came with: G1-G5 are F1-F5, and a rainbow.
    fn factory() -> Block {
        let mut block = [0xFF; BLOCK];
        for i in 0..5 {
            block[KEYS + i * 4..][..4].copy_from_slice(&[0x80, 2, 0, 0x3A + i as u8]);
        }
        let effects = [
            3, 0, 0, 0, 0, 0, 0x08, 0x34, 0x64, 0, 0, 4, 0xFF, 0, 0, 0, 0, 0xFF, 0x34, 1, 0x64, 8,
        ];
        block[EFFECTS..][..22].copy_from_slice(&effects);
        let sum = checksum(&block[..CHECKSUM]);
        block[CHECKSUM..].copy_from_slice(&sum.to_be_bytes());
        block
    }

    fn plan(text: &str) -> Plan {
        Plan::new(&Config::parse(text).unwrap())
    }

    #[test]
    fn checksums_are_the_usual_kind() {
        assert_eq!(checksum(b"123456789"), 0x29B1);
        assert!(is_intact(&factory()));
    }

    #[test]
    fn only_keys_effects_and_checksum_change() {
        let text = "[lights]\ncolor='e5ff00'\n[keys.M1]\nG1='ctrl+shift+t'\nG2='f13'\nG3={text='x'}\n\
            G4='a+b'\n[keys.M2]\nG1='win+e'";
        let (old, plan) = (factory(), plan(text));
        let new = plan.apply(0, &old);
        assert!(is_intact(&new));
        assert_eq!(new[32..36], [0x80, 2, 0b11, 0x17]);
        assert_eq!(new[36..40], [0x80, 2, 0, 0x68]);
        assert_eq!(new[40..52], old[40..52]); // what it cannot do stays as it was
        assert_eq!(new[208..219], [1, 0xE5, 0xFF, 0, 2, 0, 0, 0, 0, 0, 0]);
        assert_eq!(new[219..230], new[208..219]);
        let same = |from: usize, to: usize| new[from..to] == old[from..to];
        assert!(same(0, 32) && same(52, 208) && same(230, 254));
        assert_eq!(plan.apply(1, &old)[32..36], [0x80, 2, 0b1000, 0x08]);
        assert!(plan.summary[1].contains("G1, G2") && plan.summary[1].contains("G3, G4"));
    }

    #[test]
    fn effects_are_stored_the_way_the_factory_does_it() {
        let wave = "[lights.animation]\nkind='wave'\nperiod_ms=2100";
        let new = plan(wave).apply(0, &factory());
        assert_eq!(new, factory());
    }

    #[test]
    fn themes_become_what_comes_closest() {
        let words = |text: &str| plan(text).summary[0].clone();
        assert!(words("[lights]\ncolor='102030'").ends_with("102030"));
        let painted = "[lights]\ncolor='000000'\n[lights.keys]\na='ff0000'\ns='ff0000'\nd='00ff00'";
        assert!(words(painted).ends_with("ff0000"));
        assert!(words("[lights.mode]\nkind='bounce'").ends_with("2000a0"));
        assert!(words("[lights.mode]\nkind='chaos'").contains("cycle"));
        let frames = "[lights]\ntimeline={frames=[{color='000000'},{color='00ff00'}]}";
        assert!(words(frames).ends_with("00ff00"));
    }

    #[test]
    fn an_unfamiliar_keyboard_is_refused() {
        let mut list = [0xFF; BLOCK];
        list[..12].copy_from_slice(&[0, 1, 1, 0, 0, 2, 1, 0, 0, 3, 1, 0]);
        let sum = checksum(&list[..CHECKSUM]);
        list[CHECKSUM..].copy_from_slice(&sum.to_be_bytes());
        let mut blocks = vec![[0xFF; BLOCK]; 16];
        blocks[0] = list;
        (1..4).for_each(|i| blocks[i] = factory());
        assert!(check(&blocks).is_ok());
        for (block, byte) in [(0, 1), (1, 32), (2, 100), (3, 255)] {
            let mut changed = blocks.clone();
            changed[block][byte] ^= 1;
            assert!(check(&changed).is_err(), "{block} {byte}");
        }
        assert!(check(&blocks[..15]).is_err());
    }

    /// Reads a real keyboard and changes nothing, so only on request: `-- --ignored`.
    #[test]
    #[ignore]
    fn a_real_keyboard_has_the_expected_memory() {
        let mut kb = Keyboard::open(crate::keyboard::CONSOLE_ID).unwrap();
        kb.check_memory().unwrap();
        let blocks: Vec<Block> = (0..BLOCKS).map(|n| kb.read_block(n).unwrap()).collect();
        check(&blocks).unwrap();
        let plan = plan("[lights]\ncolor='e5ff00'\n[keys.all]\nG1='ctrl+c'");
        for bank in 0..3 {
            let (old, new) = (&blocks[bank + 1], plan.apply(bank, &blocks[bank + 1]));
            let changed: Vec<usize> = (0..BLOCK).filter(|i| old[*i] != new[*i]).collect();
            println!("M{}: bytes {changed:?}", bank + 1);
            let allowed = |i: &usize| matches!(i, 32..52 | 208..230 | 254..256);
            assert!(is_intact(&new) && changed.iter().all(allowed));
        }
    }
}
