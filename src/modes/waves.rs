//! Two colors that roll across the rows.
use super::Direction;
use crate::board::Board;
use crate::values::{Rgb, mix};
use std::f64::consts::TAU;

/// Color steps between the two colors. Few, so rows change one at a time.
const STEPS: f64 = 8.0;

/// The color of a key after this many waves have passed.
pub fn color(board: &Board, key: usize, colors: &[Rgb; 2], way: Direction, waves: f64) -> Rgb {
    let height = board.keys.iter().map(|k| k.y + 1.0).fold(0.0, f64::max);
    let y = board.keys[key].y / height;
    let along = match way {
        Direction::Up => -y,
        Direction::Down => y,
        Direction::Both => (y - (height - 1.0) / height / 2.0).abs() * 2.0,
    };
    let level = 0.5 - 0.5 * ((along - waves) * TAU).cos();
    mix(colors[0], colors[1], (level * STEPS).round() / STEPS)
}
