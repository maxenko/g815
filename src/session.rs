//! Turns side-key notices into effects. No I/O, so it can be tested alone.
use crate::config::{Action, Config};
use std::collections::BTreeMap;
use std::time::Instant;

#[derive(Debug, PartialEq)]
pub enum Effect {
    Down(Vec<u16>),
    Up(Vec<u16>),
    Perform(Action),
    Bank(u8),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    GKeys,
    MKeys,
    Mr,
}

pub struct Session {
    pub config: Config,
    pub bank: u8,
    masks: [u8; 3],
    /// Keys with a hold action, still undecided: deadline, tap, hold.
    pending: BTreeMap<String, (Instant, Option<Action>, Action)>,
    held: BTreeMap<String, Vec<u16>>,
}

impl Session {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            bank: 1,
            masks: [0; 3],
            pending: BTreeMap::new(),
            held: BTreeMap::new(),
        }
    }

    /// `mask` has one bit per key currently down.
    pub fn keys(&mut self, source: Source, mask: u8, now: Instant) -> Vec<Effect> {
        let changed = std::mem::replace(&mut self.masks[source as usize], mask) ^ mask;
        let mut effects = Vec::new();
        for bit in (0..8u8).filter(|b| changed >> b & 1 == 1) {
            let down = mask >> bit & 1 == 1;
            if source == Source::MKeys {
                if down && bit < 3 {
                    self.bank = bit + 1;
                    effects.push(Effect::Bank(self.bank));
                }
                continue;
            }
            let name = if source == Source::Mr {
                "MR".into()
            } else {
                format!("G{}", bit + 1)
            };
            effects.extend(if down {
                self.press(name, now)
            } else {
                self.release(&name)
            });
        }
        effects
    }

    fn press(&mut self, name: String, now: Instant) -> Option<Effect> {
        let tap = self.config.action(self.bank, &name).cloned();
        if let Some(hold) = self.config.action(self.bank, &format!("{name}_hold")) {
            self.pending
                .insert(name, (now + self.config.hold, tap, hold.clone()));
            return None;
        }
        match tap? {
            Action::Chord(keys) => {
                self.held.insert(name, keys.clone());
                Some(Effect::Down(keys))
            }
            other => Some(Effect::Perform(other)),
        }
    }

    fn release(&mut self, name: &str) -> Option<Effect> {
        if let Some(keys) = self.held.remove(name) {
            return Some(Effect::Up(keys));
        }
        self.pending.remove(name)?.1.map(Effect::Perform)
    }

    /// When the next undecided key becomes a hold.
    pub fn deadline(&self) -> Option<Instant> {
        self.pending.values().map(|p| p.0).min()
    }

    pub fn tick(&mut self, now: Instant) -> Vec<Effect> {
        let due: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, p)| p.0 <= now)
            .map(|(n, _)| n.clone())
            .collect();
        due.iter()
            .filter_map(|n| self.pending.remove(n))
            .map(|p| Effect::Perform(p.2))
            .collect()
    }

    /// Let go of everything, so no key stays stuck down.
    pub fn release_all(&mut self) -> Vec<Effect> {
        self.pending.clear();
        self.masks = [0; 3];
        std::mem::take(&mut self.held)
            .into_values()
            .map(Effect::Up)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Step;
    use std::time::Duration;

    fn session() -> Session {
        Session::new(Config::parse(include_str!("../g815.toml")).unwrap())
    }

    #[test]
    fn overlapping_chords_are_held_and_released_separately() {
        let (mut s, t) = (session(), Instant::now());
        assert_eq!(s.keys(Source::GKeys, 0b01, t), [Effect::Down(vec![0x7C])]);
        assert_eq!(s.keys(Source::GKeys, 0b11, t), [Effect::Down(vec![0x7D])]);
        assert_eq!(s.keys(Source::GKeys, 0b10, t), [Effect::Up(vec![0x7C])]);
        assert_eq!(s.release_all(), [Effect::Up(vec![0x7D])]);
    }

    #[test]
    fn a_key_held_across_a_bank_change_releases_what_it_pressed() {
        let (mut s, t) = (session(), Instant::now());
        s.keys(Source::GKeys, 1, t);
        assert_eq!(s.keys(Source::MKeys, 0b10, t), [Effect::Bank(2)]);
        assert_eq!(s.keys(Source::GKeys, 0, t), [Effect::Up(vec![0x7C])]);
        assert_eq!(s.keys(Source::GKeys, 1, t), [Effect::Down(vec![0x81])]);
    }

    #[test]
    fn tap_and_hold_are_told_apart() {
        let (mut s, t) = (session(), Instant::now());
        assert!(s.keys(Source::Mr, 1, t).is_empty());
        assert!(s.tick(t + Duration::from_millis(349)).is_empty());
        assert_eq!(
            s.keys(Source::Mr, 0, t),
            [Effect::Perform(Action::Chord(vec![0xB3]))]
        );
        s.keys(Source::Mr, 1, t);
        assert_eq!(
            s.tick(t + Duration::from_millis(350)),
            [Effect::Perform(Action::Chord(vec![0xAD]))]
        );
        assert!(s.keys(Source::Mr, 0, t).is_empty());
    }

    #[test]
    fn config_reads_sequences_colors_and_rejects_mistakes() {
        let c = Config::parse(
            "[lights]\ncolor='ff8000'\nbrightness=50\n[lights.keys]\ncapslock='ffffff'\n\
            [keys.M1]\nG1=['ctrl+c',{wait=5},{text='x'}]",
        )
        .unwrap();
        assert_eq!(
            c.colors(&[1, 54], 1),
            BTreeMap::from([(1, [128, 64, 0]), (54, [128; 3])])
        );
        assert_eq!(
            c.action(1, "G1"),
            Some(&Action::Steps(vec![
                Step::Keys(vec![0x11, 0x43]),
                Step::Wait(5),
                Step::Text("x".into())
            ]))
        );
        for bad in [
            "[keys.M4]\nG1='a'",
            "[keys.M1]\nG6='a'",
            "[keys.M1]\nG1='ctrl+zz'",
            "[lights]\ncolor='red'",
            "[keys.M1]\nG1={run=[]}",
            "[lights.keys]\nnope='ffffff'",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }
}
