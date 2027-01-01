//! What every settings file is made of: colors, light and bank names, numbers.
use crate::Result;
use std::collections::BTreeMap;
use toml::{Table, Value};

/// Red, green and blue.
pub type Rgb = [u8; 3];

pub const BLACK: Rgb = [0; 3];

/// Mix two colors. Blends move in steps of 4 out of 255: too small to see, and
/// it lets similar keys share a command.
pub fn mix(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    std::array::from_fn(|i| {
        if a[i] == b[i] {
            return a[i];
        }
        let value = f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * amount;
        ((value / 4.0).round() * 4.0).clamp(0.0, 255.0) as u8
    })
}

/// From 0 to 1, starting and ending gently, as `x` goes from 0 to 1.
pub fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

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

pub fn bank_number(name: &str) -> Result<u8> {
    match name {
        "all" => Ok(0),
        "M1" => Ok(1),
        "M2" => Ok(2),
        "M3" => Ok(3),
        _ => Err(format!("unknown bank {name:?}")),
    }
}

pub fn rgb(value: &Value, scale: f64) -> Result<Rgb> {
    let bad = || format!("color {value} is not \"RRGGBB\"");
    let hex = value.as_str().ok_or_else(bad)?.trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let n = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
    Ok([n >> 16, n >> 8, n].map(|c| ((c & 0xFF) as f64 * scale).round() as u8))
}

/// The single-key colors in a `keys` sub-table.
pub fn key_colors(parent: &Table, scale: f64) -> Result<BTreeMap<u8, Rgb>> {
    let mut colors = BTreeMap::new();
    for (name, color) in &table(parent, "keys")? {
        let id = led(&name.to_lowercase()).ok_or_else(|| format!("unknown light {name:?}"))?;
        colors.insert(id, rgb(color, scale)?);
    }
    Ok(colors)
}

/// A sub-table, or an empty one if it is missing.
pub fn table(parent: &Table, name: &str) -> Result<Table> {
    match parent.get(name) {
        None => Ok(Table::new()),
        Some(Value::Table(t)) => Ok(t.clone()),
        Some(_) => Err(format!("{name} should be a section")),
    }
}

/// A whole number, or `default` if it is missing.
pub fn number(parent: &Table, name: &str, default: i64) -> Result<i64> {
    parent.get(name).map_or(Ok(default), |v| {
        v.as_integer()
            .filter(|n| *n >= 0)
            .ok_or_else(|| format!("{name} should be a whole number"))
    })
}

/// A yes or no, which is no if it is missing.
pub fn flag(parent: &Table, name: &str) -> Result<bool> {
    parent.get(name).map_or(Ok(false), |v| {
        v.as_bool()
            .ok_or_else(|| format!("{name} should be true or false"))
    })
}

/// Names that mean nothing here, most likely misspelled.
pub fn unknown_names(parent: &Table, known: &[&str]) -> Vec<String> {
    let names = parent.keys().filter(|k| !known.contains(&k.as_str()));
    names.map(|k| format!("{k:?} means nothing here")).collect()
}
