//! Audio files: decoding, encoding and analysis of media (layer 2).
//!
//! `no_std` with `alloc`, so the same code runs in the worklet, the browser
//! and native hosts.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod flac;
pub mod recording;
pub mod wav;
pub mod wave;
pub mod zip;
