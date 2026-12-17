//! The interface: the open song, its screens, and the link that keeps a
//! running engine in step with it (see docs/ARCHITECTURE.md, D4 and C12).

mod actions;
pub mod app;
mod band;
mod banks;
mod bar;
mod board;
mod card;
mod chassis;
mod colour;
pub mod control;
mod face;
mod functions;
pub mod keys;
pub mod link;
mod locks;
pub mod look;
pub mod mirror;
mod mixer;
mod mode;
mod order;
mod pads;
pub mod page;
mod panel;
mod pedal;
mod picker;
mod plain;
pub mod play;
mod presets;
mod project;
mod saver;
mod screen;
mod seq;
pub mod settings;
mod sheet;
mod side;
mod sliders;
pub mod speaker;
pub mod stage;
mod stats;
mod strip;
mod view;
mod wheel;
pub mod wire;

pub use app::{Action, App, Frame};
pub use link::{Link, Message, Outbox};
