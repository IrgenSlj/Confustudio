//! Listening in: where a host may copy a graph's sound, and how a module
//! hands out the sound of its own channels, which no port carries.

use alloc::{boxed::Box, vec};

/// A place in a graph to listen: a module's first two outputs, or one of
/// its own channels ([`crate::Module::taps`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapPoint {
    /// The module's slot.
    pub slot: usize,
    /// One of the module's own channels; `None` for its outputs.
    pub channel: Option<usize>,
}

/// A channel's number and its sound, left and right.
type Channel = (usize, [Box<[f32]>; 2]);

/// Room for the sound of the channels a host listens to, one block long.
/// The module writes each piece of the block as it plays it.
#[derive(Debug)]
pub struct Taps {
    channels: Box<[Channel]>,
    /// Where the piece being played starts in the block.
    at: usize,
}

impl Taps {
    /// Room for `channels`, `max_block` frames each. Allocates.
    pub fn new(channels: impl IntoIterator<Item = usize>, max_block: usize) -> Self {
        let room = || vec![0.0; max_block].into_boxed_slice();
        Self {
            channels: (channels.into_iter())
                .map(|channel| (channel, [room(), room()]))
                .collect(),
            at: 0,
        }
    }

    /// Starts a block of `frames`, silent until the module writes it.
    pub fn begin(&mut self, frames: usize) {
        self.at = 0;
        for side in self.channels.iter_mut().flat_map(|(_, sides)| sides) {
            side[..frames].fill(0.0);
        }
    }

    /// The next piece starts `frames` later.
    pub fn advance(&mut self, frames: usize) {
        self.at += frames;
    }

    /// Where to write each of `wanted`, left and right, from this piece's
    /// first frame; `None` for one nobody listens to.
    pub fn write<const N: usize>(&mut self, wanted: [usize; N]) -> [Option<[&mut [f32]; 2]>; N] {
        let mut found = [const { None }; N];
        for (channel, [left, right]) in &mut self.channels {
            if let Some(k) = wanted.iter().position(|w| w == channel) {
                found[k] = Some([&mut left[self.at..], &mut right[self.at..]]);
            }
        }
        found
    }

    /// What `channel` played this block.
    pub fn read(&self, channel: usize) -> Option<[&[f32]; 2]> {
        let (_, [left, right]) = self.channels.iter().find(|(c, _)| *c == channel)?;
        Some([left, right])
    }
}
