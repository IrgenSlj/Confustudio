//! The device's widgets (D4) and the design tokens they draw with (D5).

#![forbid(unsafe_code)]

pub mod board;
pub mod dots;
pub mod paint;
pub mod print;
pub mod stretch;
pub mod strings;
pub mod style;
pub mod tokens;
pub mod vector;
pub mod wave;

pub use confu_json::few::{sort_few, sort_few_by};
