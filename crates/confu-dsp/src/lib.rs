//! Realtime DSP building blocks.
//!
//! This crate is `no_std` on purpose: nothing in it can allocate, lock, or do
//! I/O, so everything here is safe to call from the audio thread.

#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

pub mod bbd;
pub mod chorus;
pub mod diode;
pub mod display;
pub mod env;
pub mod eq;
pub mod fader;
pub mod filter;
pub mod hit;
pub mod interp;
pub mod isolator;
mod ln_cosh;
pub mod loudness;
pub mod matched;
pub mod math;
pub mod metal;
pub mod moving;
pub mod noise;
pub mod osc;
pub mod oversample;
pub mod pitch;
pub mod rest;
pub mod ring;
pub mod saturate;
pub mod sinc;
pub mod smooth;
pub mod twins;
pub mod voice;
