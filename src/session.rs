//! Turns side-key notices into effects. No I/O, so it can be tested alone.
use crate::actions::Action;
use crate::config::Config;
use crate::macros::{Macro, Repeat};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

/// What the service should do next.
#[derive(Debug, PartialEq)]
pub enum Effect {
    /// Press these keys, or let go of them.
    Down(Vec<u16>),
    Up(Vec<u16>),
    /// Carry out a whole action.
    Perform(Action),
    /// Play this key's macro, or stop it if it is a toggle already playing.
    Play(String, Arc<Macro>),
    /// The key was let go, which ends its macro.
    Finish(String),
    /// Another bank was selected.
    Bank(u8),
}

/// The keyboard reports its side keys in three groups.
#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    GKeys,
    MKeys,
    Mr,
}

/// What is going on with the side keys.
pub struct Session {
    pub config: Config,
    pub bank: u8,
    /// The keys that are down, one bit each, for every [`Source`].
    masks: [u8; 3],
    /// Keys with a hold action, still undecided: deadline, tap, hold.
    pending: BTreeMap<String, (Instant, Option<Action>, Action)>,
    /// What each side key is holding down.
    held: BTreeMap<String, Vec<u16>>,
    /// Keys whose macro lasts as long as they are down.
    playing: BTreeSet<String>,
}

impl Session {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            bank: 1,
            masks: [0; 3],
            pending: BTreeMap::new(),
            held: BTreeMap::new(),
            playing: BTreeSet::new(),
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
        // A macro starts at once, so its key cannot have a hold action too.
        if let Some(Action::Macro(played)) = tap {
            if played.repeat == Repeat::Held {
                self.playing.insert(name.clone());
            }
            return Some(Effect::Play(name, played));
        }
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
        if self.playing.remove(name) {
            return Some(Effect::Finish(name.into()));
        }
        if let Some(keys) = self.held.remove(name) {
            // Not those that another side key is still holding.
            let free = |k: &u16| !self.held.values().any(|other| other.contains(k));
            return Some(Effect::Up(keys.into_iter().filter(free).collect()));
        }
        self.pending.remove(name)?.1.map(Effect::Perform)
    }

    /// When the next undecided key becomes a hold.
    pub fn deadline(&self) -> Option<Instant> {
        self.pending.values().map(|p| p.0).min()
    }

    /// Turn keys that have been down for long enough into holds.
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
        self.playing.clear();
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
    use crate::actions::Step;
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
    fn a_key_in_two_chords_stays_down_until_both_are_released() {
        let config = Config::parse("[keys.M1]\nG1='shift+a'\nG2='shift+b'").unwrap();
        let (mut s, t) = (Session::new(config), Instant::now());
        s.keys(Source::GKeys, 0b11, t);
        assert_eq!(s.keys(Source::GKeys, 0b10, t), [Effect::Up(vec![0x41])]);
        let last = [Effect::Up(vec![0x10, 0x42])];
        assert_eq!(s.keys(Source::GKeys, 0, t), last);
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
            [Effect::Perform(Action::Steps(vec![Step::NextTheme]))]
        );
        s.keys(Source::Mr, 1, t);
        assert_eq!(
            s.tick(t + Duration::from_millis(350)),
            [Effect::Perform(Action::Steps(vec![Step::PreviousTheme]))]
        );
        assert!(s.keys(Source::Mr, 0, t).is_empty());
    }

    #[test]
    fn macros_replace_a_keys_actions_and_end_as_asked() {
        let (mut s, t) = (session(), Instant::now());
        let text = "[macros.spin]\nrepeat='held'\nsteps=[{keys='left'}]\n[macros.hit]\nsteps=[{keys='a'}]\n\
            [keys.M1]\nG1='spin'\nMR='hit'";
        s.config.add_macros(text).unwrap();
        assert!(matches!(&s.keys(Source::GKeys, 1, t)[..], [Effect::Play(k, _)] if k == "G1"));
        s.keys(Source::MKeys, 0b10, t);
        assert_eq!(s.keys(Source::GKeys, 0, t), [Effect::Finish("G1".into())]);
        s.keys(Source::MKeys, 0b01, t);
        // MR has a hold action in the settings; the macro does not wait for it.
        assert!(matches!(&s.keys(Source::Mr, 1, t)[..], [Effect::Play(k, _)] if k == "MR"));
        assert!(s.keys(Source::Mr, 0, t).is_empty() && s.deadline().is_none());
        for bad in [
            "[keys.M1]\nG1='none'",
            "[macros.x]\nsteps=[]",
            "[macros.x]\nsteps=[{keys='zz'}]",
            "[macros.x]\nsteps=[{}]\n[keys.M1]\nG9='x'",
        ] {
            assert!(s.config.add_macros(bad).is_err(), "{bad}");
        }
        assert!(Config::parse("[keys.M1]\nG1_hold={steps=[{keys='a'}]}").is_err());
    }

    #[test]
    fn config_reads_sequences_colors_and_rejects_mistakes() {
        let c = Config::parse(
            "[lights]\ncolor='ff8000'\nbrightness=50\n[lights.keys]\ncapslock='ffffff'\n\
            [keys.M1]\nG1=['ctrl+c',{wait=5},{text='x'}]",
        )
        .unwrap();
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
