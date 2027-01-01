//! What the lights show: key colors, one of the keyboard's own animations, a
//! timeline of frames, or a ready-made mode.
use crate::Result;
use crate::modes::Mode;
use crate::timeline::Timeline;
use crate::values::{BLACK, Rgb, bank_number, key_colors, number, rgb, table};
use std::collections::{BTreeMap, HashMap};
use toml::{Table, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Breathing,
    Cycle,
    Wave,
    Ripple,
}

/// An animation the keyboard runs by itself. It hides the key colors.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub kind: Kind,
    /// Already scaled by the brightness.
    pub color: Rgb,
    pub period_ms: u16,
    /// As the keyboard numbers them; only waves have one.
    pub direction: u8,
    /// 1-100.
    pub intensity: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Every key without a color of its own.
    pub base: Rgb,
    pub animation: Option<Animation>,
    pub timeline: Option<Timeline>,
    pub mode: Option<Mode>,
    key_colors: BTreeMap<u8, Rgb>,
    bank_colors: HashMap<u8, Rgb>,
}

const G_LEDS: std::ops::RangeInclusive<u8> = 180..=184;

const DIRECTIONS: [(&str, u8); 6] = [
    ("horizontal", 1),
    ("vertical", 2),
    ("out", 3),
    ("horizontal-reverse", 6),
    ("vertical-reverse", 7),
    ("in", 8),
];

impl Look {
    /// Everything that can be set in a theme.
    pub const NAMES: [&str; 7] = [
        "color",
        "brightness",
        "keys",
        "banks",
        "animation",
        "timeline",
        "mode",
    ];

    /// A theme file: the contents of the settings' `[lights]` section.
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_table(&text.parse().map_err(|e| format!("{e}"))?)
    }

    pub fn from_table(lights: &Table) -> Result<Self> {
        let percent = number(lights, "brightness", 100)?.min(100);
        let scale = percent as f64 / 100.0;
        let base = lights.get("color").map_or(
            Ok([255; 3].map(|c: u8| (f64::from(c) * scale).round() as u8)),
            |c| rgb(c, scale),
        )?;
        let mut bank_colors = HashMap::new();
        for (name, color) in &table(lights, "banks")? {
            bank_colors.insert(bank_number(name)?, rgb(color, scale)?);
        }
        let mut look = Self {
            base,
            animation: None,
            timeline: None,
            mode: None,
            key_colors: key_colors(lights, scale)?,
            bank_colors,
        };
        let moving = ["animation", "timeline", "mode"];
        if moving
            .iter()
            .filter(|name| lights.contains_key(**name))
            .count()
            > 1
        {
            return Err("choose only one of animation, timeline and mode".into());
        }
        if lights.contains_key("timeline") {
            look.timeline = Some(Timeline::parse(&table(lights, "timeline")?, scale)?);
        }
        if lights.contains_key("mode") {
            look.mode = Some(Mode::parse(&table(lights, "mode")?, scale)?);
        }
        if lights.contains_key("animation") {
            let animation = look.read_animation(&table(lights, "animation")?, scale, percent)?;
            // At zero brightness nothing moves: plain black keys do the same.
            if percent > 0 {
                look.animation = Some(animation);
            }
        }
        Ok(look)
    }

    fn read_animation(&self, t: &Table, scale: f64, percent: i64) -> Result<Animation> {
        let text = |name: &str| t.get(name).and_then(Value::as_str);
        let kind = match text("kind") {
            Some("breathing") => Kind::Breathing,
            Some("cycle") => Kind::Cycle,
            Some("wave") => Kind::Wave,
            Some("ripple") => Kind::Ripple,
            other => return Err(format!("unknown animation {:?}", other.unwrap_or(""))),
        };
        let name = text("direction").unwrap_or("horizontal");
        let direction = DIRECTIONS.iter().find(|d| d.0 == name);
        Ok(Animation {
            kind,
            color: t.get("color").map_or(Ok(self.base), |c| rgb(c, scale))?,
            period_ms: number(t, "period_ms", 4000)?.clamp(50, 60000) as u16,
            direction: direction
                .ok_or_else(|| format!("unknown direction {name:?}"))?
                .1,
            intensity: percent.clamp(1, 100) as u8,
        })
    }

    /// The color there is most of, if it has to be a single one and not black.
    pub fn main_color(&self) -> Rgb {
        let frames = self.timeline.iter().flat_map(Timeline::bases);
        let candidates: Vec<Rgb> = match &self.timeline {
            Some(_) => frames.collect(),
            None => [self.base].into_iter().collect(),
        };
        if let Some(color) = candidates.into_iter().find(|c| *c != BLACK) {
            return color;
        }
        let mut counts: BTreeMap<Rgb, usize> = BTreeMap::new();
        for color in self.key_colors.values().filter(|c| **c != BLACK) {
            *counts.entry(*color).or_default() += 1;
        }
        let most = counts.into_iter().max_by_key(|(_, count)| *count);
        most.map_or(BLACK, |(color, _)| color)
    }

    /// The colors of these lights while a bank is selected.
    pub fn colors(&self, leds: &[u8], bank: u8) -> BTreeMap<u8, Rgb> {
        leds.iter()
            .map(|&id| {
                let bank_color = self.bank_colors.get(&bank).filter(|_| G_LEDS.contains(&id));
                (
                    id,
                    *self
                        .key_colors
                        .get(&id)
                        .or(bank_color)
                        .unwrap_or(&self.base),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::led;

    #[test]
    fn a_theme_sets_scaled_colors_and_every_key_the_designer_draws() {
        let look = Look::parse("color='ff8000'\nbrightness=50\n[keys]\ncapslock='ffffff'").unwrap();
        assert_eq!(
            look.colors(&[1, 54], 1),
            BTreeMap::from([(1, [128, 64, 0]), (54, [128; 3])])
        );
        for (name, id) in [
            ("play", 155),
            ("previous", 158),
            ("brightness", 153),
            ("num0", 95),
            ("menu", 98),
        ] {
            assert_eq!(led(name), Some(id), "{name}");
        }
    }

    #[test]
    fn animations_are_read_and_mistakes_refused() {
        let wave =
            Look::parse("brightness=40\nanimation={kind='wave',period_ms=2100,direction='in'}")
                .unwrap();
        let a = wave.animation.unwrap();
        assert_eq!(
            (a.kind, a.period_ms, a.direction, a.intensity),
            (Kind::Wave, 2100, 8, 40)
        );
        assert!(
            Look::parse("brightness=0\nanimation={kind='wave'}")
                .unwrap()
                .animation
                .is_none()
        );
        for bad in [
            "animation={kind='x'}",
            "animation={kind='wave',direction='x'}",
            "animation='wave'",
            "color='red'",
            "color='+12345'",
            "[keys]\nnope='ffffff'",
        ] {
            assert!(Look::parse(bad).is_err(), "{bad}");
        }
    }
}
