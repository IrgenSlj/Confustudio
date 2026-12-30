//! Our own FLAC (RFC 9639): recordings kept bit for bit in about half the
//! space (H3, E1).
//!
//! - Mono and stereo, 16 or 24 bits a sample, samples as `f32` in and out.
//!   Every `f32` of a 16 or 24-bit recording is a whole step, so nothing is
//!   rounded. [`depth`] says whether a recording is one; [`write`](fn@write)
//!   refuses any other instead of bending it, and [`at_24_bits`] is the one
//!   place that rounds, for the door where a recording comes in.
//! - The writer: blocks of 4,096, the four stereo forms, fixed predictors and
//!   linear prediction, Rice-coded partitions. Equal input gives equal bytes.
//! - The reader takes any mono or stereo stream of 4 to 24 bits, from other
//!   programs too. It checks each frame's checksums, number, rate and depth
//!   and every sample's range, and answers damage with an [`Error`].
//! - The audio's MD5 is left at zero, "not known": every frame has its own
//!   checksum, and a recording is named by its SHA-256.
//!
//! [`Encoder`] and [`Decoder`] go block by block, so a page can spread a long
//! recording over many turns; [`write`](fn@write) and [`read`] do it at once.

mod bits;
mod read;
mod write;

pub use read::{Audio, Decoder, HEADER, Info, START, frames, part, read};
pub use write::{BLOCK, Encoder, at_24_bits, depth, write};

use core::fmt;

/// Why a stream could not be written or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No FLAC signature at the start.
    NotFlac,
    /// The bytes end too early.
    Truncated,
    /// Values that disagree with each other or with their checksum.
    Damaged,
    /// More than two channels, more than 24 bits, or a reserved form.
    Unsupported,
    /// More samples than the caller allows.
    TooLong,
    /// Nothing to write, a rate or depth FLAC cannot name, or channels of
    /// different lengths.
    Shape,
    /// A sample that is no whole step at this depth.
    Depth,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFlac => "not a FLAC stream",
            Self::Truncated => "the FLAC stream ends too early",
            Self::Damaged => "the FLAC stream is damaged",
            Self::Unsupported => "FLAC is read in mono or stereo, up to 24 bits",
            Self::TooLong => "the FLAC stream is longer than allowed",
            Self::Shape => "FLAC needs one or two channels of equal length, 16 or 24 bits",
            Self::Depth => "a sample does not fit this depth exactly",
        })
    }
}

/// Bits of a file's fixed start: the signature, then the first block's header
/// and body.
const SIGNATURE: &[u8; 4] = b"fLaC";
const STREAMINFO: usize = 34;

/// The rates a frame header names by a code, from code 1.
const RATES: [u32; 11] = [
    88_200, 176_400, 192_000, 8_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 96_000,
];

/// The depths a frame header names by a code; 0 is no depth.
const DEPTHS: [u8; 8] = [0, 8, 12, 0, 16, 20, 24, 32];

/// The two channels of a frame after its stereo form.
const LEFT_SIDE: u32 = 8;
const SIDE_RIGHT: u32 = 9;
const MID_SIDE: u32 = 10;

/// The checksum of a frame header, x⁸ + x² + x + 1.
fn crc8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |crc, b| {
        (0..8).fold(crc ^ b, |c, _| (c << 1) ^ if c >> 7 == 1 { 7 } else { 0 })
    })
}

/// The checksum of a whole frame, x¹⁶ + x¹⁵ + x² + 1.
fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, b| {
        (crc << 8) ^ CRC16[usize::from((crc >> 8) as u8 ^ b)]
    })
}

const CRC16: [u16; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            c = (c << 1) ^ if c >> 15 == 1 { 0x8005 } else { 0 };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

#[cfg(test)]
mod tests;
