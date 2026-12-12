//! The interface: the open song, its screens, and the link that keeps a
//! running engine in step with it (see docs/ARCHITECTURE.md, D4 and C12).

pub mod link;

pub use link::{Link, Message, Outbox};
