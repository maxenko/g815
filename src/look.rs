//! What the lights show: key colors, one of the keyboard's own animations, a
//! timeline of frames, or a ready-made mode.
use crate::Result;
use crate::modes::Mode;
use crate::timeline::Timeline;
use std::collections::{BTreeMap, HashMap};
use toml::{Table, Value};

pub type Rgb = [u8; 3];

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

/// The light with this name.
pub fn led(name: &str) -> Option<u8> {
    const FROM_ENTER: &str = "enter esc backspace tab space minus equals lbracket rbracket \
        backslash iso_hash semicolon quote grave comma period slash capslock";
    const FROM_PRINT: &str = "printscreen scrolllock pause insert home pageup delete end pagedown \
        right left down up numlock num_slash num_star num_minus num_plus num_enter num1 num2 num3 \
        num4 num5 num6 num7 num8 num9 num0 num_dot iso_backslash menu";
    const MODIFIERS: &str = "lctrl lshift lalt lwin rctrl rshift ralt rwin";
    const MEDIA: &str = "play mute next previous";
    if let &[c] = name.as_bytes() {
        return "abcdefghijklmnopqrstuvwxyz1234567890"
            .find(c as char)
            .map(|i| i as u8 + 1);
    }
    let numbered = |prefix, last, offset| {
        name.strip_prefix(prefix)
            .and_then(|n: &str| n.parse::<u8>().ok())
            .filter(|n| (1..=last).contains(n))
            .map(|n| n + offset)
    };
    let listed = |list: &str, first: u8| {
        list.split_whitespace()
            .position(|n| n == name)
            .map(|i| first + i as u8)
    };
    numbered("f", 12, 54)
        .or_else(|| numbered("g", 5, 179))
        .or_else(|| listed(FROM_ENTER, 37))
        .or_else(|| listed(FROM_PRINT, 67))
        .or_else(|| listed(MODIFIERS, 104))
        .or_else(|| listed(MEDIA, 155))
        .or((name == "brightness").then_some(153))
        .or((name == "logo").then_some(210))
}

pub(crate) fn bank_number(name: &str) -> Result<u8> {
    match name {
        "all" => Ok(0),
        "M1" => Ok(1),
        "M2" => Ok(2),
        "M3" => Ok(3),
        _ => Err(format!("unknown bank {name:?}")),
    }
}

pub(crate) fn rgb(value: &Value, scale: f64) -> Result<Rgb> {
    let bad = || format!("color {value} is not \"RRGGBB\"");
    let hex = value.as_str().ok_or_else(bad)?.trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let n = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
    Ok([n >> 16, n >> 8, n].map(|c| ((c & 0xFF) as f64 * scale).round() as u8))
}

/// The single-key colors in a `keys` sub-table.
pub(crate) fn key_colors(parent: &Table, scale: f64) -> Result<BTreeMap<u8, Rgb>> {
    let mut colors = BTreeMap::new();
    for (name, color) in &table(parent, "keys")? {
        let id = led(&name.to_lowercase()).ok_or_else(|| format!("unknown light {name:?}"))?;
        colors.insert(id, rgb(color, scale)?);
    }
    Ok(colors)
}

/// A sub-table, or an empty one if it is missing.
pub(crate) fn table(parent: &Table, name: &str) -> Result<Table> {
    match parent.get(name) {
        None => Ok(Table::new()),
        Some(Value::Table(t)) => Ok(t.clone()),
        Some(_) => Err(format!("{name} should be a section")),
    }
}

/// A whole number, or `default` if it is missing.
pub(crate) fn number(parent: &Table, name: &str, default: i64) -> Result<i64> {
    parent.get(name).map_or(Ok(default), |v| {
        v.as_integer()
            .filter(|n| *n >= 0)
            .ok_or_else(|| format!("{name} should be a whole number"))
    })
}

impl Look {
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
