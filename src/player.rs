//! Plays a look: the one place that decides what is shown when. The background
//! program and the designer's preview both use it.
use crate::look::{Animation, Look};
use crate::modes::Show;
use crate::random::Random;
use crate::values::Rgb;
use std::collections::BTreeMap;
use std::time::Duration;

pub enum Frame<'a> {
    /// The keyboard animates by itself.
    BuiltIn(&'a Animation),
    /// These colors, and how long until they change, if ever.
    Colors(BTreeMap<u8, Rgb>, Option<Duration>),
}

pub struct Player {
    look: Look,
    show: Option<Show>,
}

impl Player {
    pub fn new(look: Look) -> Self {
        let show = look.mode.clone().map(|mode| Show::new(mode, Random::new()));
        Self { look, show }
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    /// The user pressed the key with this light.
    pub fn press(&mut self, led: u8) {
        if let Some(show) = &mut self.show {
            show.press(led);
        }
    }

    /// Whether key presses change what is shown.
    pub fn wants_presses(&self) -> bool {
        self.show.as_ref().is_some_and(Show::wants_presses)
    }

    pub fn frame(&mut self, leds: &[u8], bank: u8, elapsed: Duration) -> Frame<'_> {
        if let Some(animation) = &self.look.animation {
            return Frame::BuiltIn(animation);
        }
        let (colors, next) = if let Some(show) = &mut self.show {
            let (colors, next) = show.at(leds, elapsed);
            (colors, Some(next))
        } else if let Some(timeline) = &self.look.timeline {
            timeline.at(leds, elapsed)
        } else {
            (self.look.colors(leds, bank), None)
        };
        Frame::Colors(colors, next)
    }
}
