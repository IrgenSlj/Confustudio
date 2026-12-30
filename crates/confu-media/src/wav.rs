//! Our own RIFF/WAVE writer (H3) and the strict reader that checks it.
//!
//! - PCM 16 and 24 bit, and 32-bit float.
//! - The extensible format whenever PCM is wider than 16 bits or a file has
//!   more than two channels, as the multichannel WAVE rules require. Float
//!   stereo keeps format 3: it is unambiguous and read everywhere.
//! - Float data carries the `fact` chunk the format requires for non-PCM.
//! - 16-bit output is TPDF-dithered with counter-based noise, so a render is
//!   the same file every time. 24-bit output rounds: its error sits near
//!   −144 dBFS, below any converter's own noise.
//! - Markers are `cue ` points, labelled in a `LIST`/`adtl` chunk.
//! - A file that may grow long ([`Encoder::long`]) keeps room for 64-bit
//!   sizes in a `JUNK` chunk. Past 4 GiB that becomes `ds64` and the file
//!   RF64: only its header changes. Others stop at 4 GiB.
//! - One with a place on a timeline ([`Encoder::placed`]) says it in `bext`.
//!
//! The encoder streams: write [`Encoder::header_len`] placeholder bytes, push
//! samples, then append the trailer and overwrite the placeholder with the
//! header [`Encoder::finish`] returns. [`write`] does it all in memory.

use alloc::{string::String, vec::Vec};
use confu_dsp::{math, noise};
use core::fmt;

use confu_assets::grid::{self, Grid};

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xFFFE;

/// Bytes of a `ds64` with no table, and of the `JUNK` that keeps its room.
const SIZES: usize = 28;
/// Bytes of a `bext` without a coding history, and where its time reference is.
const BEXT: usize = 602;
const TIME: usize = 338;

/// Bytes of one cue point.
const CUE_POINT: usize = 24;

/// Sample format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// Signed 16-bit PCM.
    Pcm16,
    /// Signed 24-bit PCM.
    Pcm24,
    /// IEEE 754 32-bit float.
    Float32,
}

impl Encoding {
    /// Bits per sample.
    pub const fn bits(self) -> u16 {
        match self {
            Self::Pcm16 => 16,
            Self::Pcm24 => 24,
            Self::Float32 => 32,
        }
    }

    /// Bytes per sample.
    pub const fn bytes(self) -> usize {
        self.bits() as usize / 8
    }
}

/// Noise added before rounding to integer samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dither {
    /// Round to nearest.
    Off,
    /// Triangular noise of ±1 LSB from the counter-based stream `seed`.
    Tpdf {
        /// Stream key: the same seed writes the same file.
        seed: u64,
    },
}

/// What a file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    /// Frames per second.
    pub sample_rate: u32,
    /// Interleaved channels.
    pub channels: u16,
    /// Sample format.
    pub encoding: Encoding,
    /// Speaker bits (extensible format only); 0 leaves channels unassigned.
    pub channel_mask: u32,
    /// Dither for integer encodings.
    pub dither: Dither,
}

impl Spec {
    /// Defaults: mono is centre, stereo is left and right, more channels are
    /// unassigned (stems, not surround); 16-bit is dithered.
    pub const fn new(sample_rate: u32, channels: u16, encoding: Encoding) -> Self {
        Self {
            sample_rate,
            channels,
            encoding,
            channel_mask: match channels {
                1 => 0x4,
                2 => 0x3,
                _ => 0,
            },
            dither: match encoding {
                Encoding::Pcm16 => Dither::Tpdf { seed: 0 },
                _ => Dither::Off,
            },
        }
    }

    const fn extensible(&self) -> bool {
        self.channels > 2 || matches!(self.encoding, Encoding::Pcm24)
    }

    const fn format_tag(&self) -> u16 {
        if self.extensible() {
            EXTENSIBLE
        } else if matches!(self.encoding, Encoding::Float32) {
            FLOAT
        } else {
            PCM
        }
    }

    const fn fmt_len(&self) -> usize {
        match self.format_tag() {
            PCM => 16,
            FLOAT => 18,
            _ => 40,
        }
    }

    const fn has_fact(&self) -> bool {
        matches!(self.encoding, Encoding::Float32)
    }

    const fn block_align(&self) -> usize {
        self.channels as usize * self.encoding.bytes()
    }
}

/// A marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cue {
    /// Frame the marker points at.
    pub frame: u32,
    /// Name; empty for none.
    pub label: String,
}

/// Why a file could not be written or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(pub &'static str);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Streams samples into WAVE data bytes.
#[derive(Clone, Debug)]
pub struct Encoder {
    spec: Spec,
    samples: u64,
    clipped: u64,
    non_finite: u64,
    long: bool,
    place: Option<u64>,
}

impl Encoder {
    /// An encoder for `spec`.
    pub fn new(spec: Spec) -> Result<Self, Error> {
        if spec.channels == 0 || spec.sample_rate == 0 {
            return Err(Error("a file needs channels and a sample rate"));
        }
        if spec.channel_mask != 0 && spec.channel_mask.count_ones() != u32::from(spec.channels) {
            return Err(Error("the channel mask names a different channel count"));
        }
        Ok(Self {
            spec,
            samples: 0,
            clipped: 0,
            non_finite: 0,
            long: false,
            place: None,
        })
    }

    /// The same for a file that may pass 4 GiB.
    #[must_use]
    pub const fn long(mut self) -> Self {
        self.long = true;
        self
    }

    /// The same for a file whose first frame is the `frame`th of a timeline,
    /// where an editor that reads `bext` puts it.
    #[must_use]
    pub const fn placed(mut self, frame: u64) -> Self {
        self.place = Some(frame);
        self
    }

    /// The spec being written.
    pub const fn spec(&self) -> &Spec {
        &self.spec
    }

    /// Whole frames pushed so far.
    pub fn frames(&self) -> u64 {
        self.samples / u64::from(self.spec.channels)
    }

    /// Samples beyond full scale, held at the extreme code.
    pub const fn clipped(&self) -> u64 {
        self.clipped
    }

    /// NaN or infinite samples, written as silence.
    pub const fn non_finite(&self) -> u64 {
        self.non_finite
    }

    /// The header of a file of `frames`, before they are known.
    pub fn header(spec: Spec, frames: u32) -> Result<Vec<u8>, Error> {
        let mut whole = Self::new(spec)?;
        whole.samples = u64::from(frames) * u64::from(spec.channels);
        Ok(whole.finish(&[], None)?.0)
    }

    /// Bytes of the header, the same for any length.
    pub const fn header_len(&self) -> usize {
        let long = if self.long { 8 + SIZES } else { 0 };
        let place = if self.place.is_some() { 8 + BEXT } else { 0 };
        let fact = if self.spec.has_fact() { 12 } else { 0 };
        12 + long + 8 + self.spec.fmt_len() + place + fact + 8
    }

    /// Appends the data bytes of interleaved samples. A push may end inside
    /// a frame; the next one continues it.
    pub fn push(&mut self, interleaved: &[f32], out: &mut Vec<u8>) {
        out.reserve(interleaved.len() * self.spec.encoding.bytes());
        for &x in interleaved {
            let x = if x.is_finite() {
                x
            } else {
                self.non_finite += 1;
                0.0
            };
            match self.spec.encoding {
                Encoding::Float32 => out.extend_from_slice(&x.to_le_bytes()),
                Encoding::Pcm16 => {
                    out.extend_from_slice(&(self.quantize(x, 16) as i16).to_le_bytes());
                }
                Encoding::Pcm24 => out.extend_from_slice(&self.quantize(x, 24).to_le_bytes()[..3]),
            }
            self.samples += 1;
        }
    }

    fn quantize(&mut self, x: f32, bits: u32) -> i32 {
        let full = f64::from(1u32 << (bits - 1));
        let dither = match self.spec.dither {
            Dither::Off => 0.0,
            Dither::Tpdf { seed } => {
                // Two uniform halves of one counter draw sum to a triangle.
                let r = noise::counter(seed, self.samples);
                ((r >> 32) as f64 + (r & 0xFFFF_FFFF) as f64) / 4_294_967_296.0 - 1.0
            }
        };
        // Full scale is ±1; +1 itself lands on the top code, one LSB short.
        if x.abs() > 1.0 {
            self.clipped += 1;
        }
        math::floor(f64::from(x) * full + dither + 0.5).clamp(-full, full - 1.0) as i32
    }

    /// The header and the trailer (pad byte, markers, bar lines) for what was
    /// pushed.
    pub fn finish(&self, cues: &[Cue], grid: Option<&Grid>) -> Result<(Vec<u8>, Vec<u8>), Error> {
        let spec = &self.spec;
        if !self.samples.is_multiple_of(u64::from(spec.channels)) {
            return Err(Error("the samples end inside a frame"));
        }
        let frames = self.frames();
        if cues.iter().any(|c| u64::from(c.frame) > frames) {
            return Err(Error("a marker points past the end"));
        }
        let data = self.samples * spec.encoding.bytes() as u64;

        let mut trailer = Vec::new();
        if data % 2 == 1 {
            trailer.push(0);
        }
        markers(cues, &mut trailer);
        if let Some(bars) = grid.map(Grid::bytes) {
            trailer.extend_from_slice(&grid::CHUNK);
            trailer.extend_from_slice(&(bars.len() as u32).to_le_bytes());
            trailer.extend_from_slice(&bars);
        }

        let riff = (self.header_len() as u64 - 8) + data + trailer.len() as u64;
        // All ones stand for a size that `ds64` tells.
        let wide = u32::try_from(riff).is_err();
        if wide && !self.long {
            return Err(Error("past 4 GiB a file needs RF64"));
        }
        let word = |x: u64| if wide { u32::MAX } else { x as u32 }.to_le_bytes();

        let mut h = Vec::with_capacity(self.header_len());
        h.extend_from_slice(if wide { b"RF64" } else { b"RIFF" });
        h.extend_from_slice(&word(riff));
        h.extend_from_slice(b"WAVE");
        if self.long {
            h.extend_from_slice(if wide { b"ds64" } else { b"JUNK" });
            h.extend_from_slice(&(SIZES as u32).to_le_bytes());
            for size in [riff, data, frames] {
                h.extend_from_slice(&if wide { size } else { 0 }.to_le_bytes());
            }
            h.extend_from_slice(&0u32.to_le_bytes());
        }
        h.extend_from_slice(b"fmt ");
        h.extend_from_slice(&(spec.fmt_len() as u32).to_le_bytes());
        h.extend_from_slice(&spec.format_tag().to_le_bytes());
        h.extend_from_slice(&spec.channels.to_le_bytes());
        h.extend_from_slice(&spec.sample_rate.to_le_bytes());
        let align = spec.block_align() as u32;
        h.extend_from_slice(&(spec.sample_rate * align).to_le_bytes());
        h.extend_from_slice(&(align as u16).to_le_bytes());
        h.extend_from_slice(&spec.encoding.bits().to_le_bytes());
        match spec.format_tag() {
            FLOAT => h.extend_from_slice(&0u16.to_le_bytes()),
            EXTENSIBLE => {
                h.extend_from_slice(&22u16.to_le_bytes());
                h.extend_from_slice(&spec.encoding.bits().to_le_bytes());
                h.extend_from_slice(&spec.channel_mask.to_le_bytes());
                let sub = match spec.encoding {
                    Encoding::Float32 => FLOAT,
                    _ => PCM,
                };
                h.extend_from_slice(&guid(sub));
            }
            _ => {}
        }
        if let Some(place) = self.place {
            h.extend_from_slice(b"bext");
            h.extend_from_slice(&(BEXT as u32).to_le_bytes());
            let at = h.len();
            h.resize(at + BEXT, 0);
            let maker = b"CONFUstudio";
            h[at + 256..][..maker.len()].copy_from_slice(maker);
            h[at + TIME..][..8].copy_from_slice(&place.to_le_bytes());
            h[at + TIME + 8] = 1; // its version: no loudness in it
        }
        if spec.has_fact() {
            h.extend_from_slice(b"fact");
            h.extend_from_slice(&4u32.to_le_bytes());
            h.extend_from_slice(&word(frames));
        }
        h.extend_from_slice(b"data");
        h.extend_from_slice(&word(data));
        debug_assert_eq!(h.len(), self.header_len());
        Ok((h, trailer))
    }
}

/// A whole file in memory.
pub fn write(spec: Spec, interleaved: &[f32], cues: &[Cue]) -> Result<Vec<u8>, Error> {
    let mut encoder = Encoder::new(spec)?;
    let mut data = Vec::new();
    encoder.push(interleaved, &mut data);
    let (mut file, trailer) = encoder.finish(cues, None)?;
    file.extend_from_slice(&data);
    file.extend_from_slice(&trailer);
    Ok(file)
}

/// The sub-format GUID of a format tag.
fn guid(tag: u16) -> [u8; 16] {
    let [lo, hi] = tag.to_le_bytes();
    [
        lo, hi, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    ]
}

/// Appends `cue ` and its labels; cue ids count from 1.
fn markers(cues: &[Cue], out: &mut Vec<u8>) {
    if cues.is_empty() {
        return;
    }
    out.extend_from_slice(b"cue ");
    out.extend_from_slice(&((4 + CUE_POINT * cues.len()) as u32).to_le_bytes());
    out.extend_from_slice(&(cues.len() as u32).to_le_bytes());
    for (id, cue) in (1u32..).zip(cues) {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&cue.frame.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&cue.frame.to_le_bytes());
    }
    if cues.iter().all(|c| c.label.is_empty()) {
        return;
    }
    let size_at = out.len() + 4;
    out.extend_from_slice(b"LIST\0\0\0\0adtl");
    for (id, cue) in (1u32..).zip(cues) {
        if cue.label.is_empty() {
            continue;
        }
        let size = 4 + cue.label.len() + 1;
        out.extend_from_slice(b"labl");
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(cue.label.as_bytes());
        out.push(0);
        if size % 2 == 1 {
            out.push(0);
        }
    }
    let list = (out.len() - size_at - 4) as u32;
    out[size_at..size_at + 4].copy_from_slice(&list.to_le_bytes());
}

/// A file read back.
#[derive(Clone, Debug, PartialEq)]
pub struct Wav {
    /// Its format; dither is unknown and reads as off.
    pub spec: Spec,
    /// Interleaved samples, full scale ±1.
    pub samples: Vec<f32>,
    /// Markers in file order.
    pub cues: Vec<Cue>,
    /// The frame of a timeline it starts at, if it says.
    pub place: Option<u64>,
}

/// Reads a file as this writer writes it, rejecting anything else: sizes
/// and padding exact, the extensible format exactly where it is required,
/// `fact` with float, every marker inside the data. Imports of other files
/// go through the tolerant decoder.
pub fn read(bytes: &[u8]) -> Result<Wav, Error> {
    let u32_at = |i: usize| {
        bytes
            .get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let truncated = Error("truncated");
    if bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(Error("not RIFF/WAVE"));
    }
    if u32_at(4).ok_or(truncated)? as usize + 8 != bytes.len() {
        return Err(Error("the RIFF size is not the file size"));
    }

    let mut spec: Option<Spec> = None;
    let (mut fact, mut place) = (None, None);
    let mut samples = None;
    let mut first = 12;
    let mut points: Vec<(u32, u32)> = Vec::new();
    let mut labels: Vec<(u32, String)> = Vec::new();
    let mut pos = 12;
    while pos < bytes.len() {
        let id = bytes.get(pos..pos + 4).ok_or(truncated)?;
        let size = u32_at(pos + 4).ok_or(truncated)? as usize;
        let body = pos + 8;
        let end = body + size;
        if end + (size & 1) > bytes.len() {
            return Err(Error("a chunk runs past the end or misses its pad byte"));
        }
        let chunk = &bytes[body..end];
        match id {
            b"JUNK" if pos == 12 && size == SIZES => first += 8 + SIZES,
            b"fmt " if pos == first => spec = Some(read_format(chunk)?),
            b"fmt " => return Err(Error("fmt is not the first chunk")),
            b"bext" => {
                if size != BEXT || place.is_some() || samples.is_some() {
                    return Err(Error("bad bext chunk"));
                }
                let time = chunk[TIME..].first_chunk().ok_or(truncated)?;
                place = Some(u64::from_le_bytes(*time));
            }
            b"fact" => {
                if size != 4 || fact.is_some() {
                    return Err(Error("bad fact chunk"));
                }
                fact = u32_at(body);
            }
            b"data" => {
                let spec = spec.ok_or(Error("data before fmt"))?;
                if samples.is_some() || !size.is_multiple_of(spec.block_align()) {
                    return Err(Error("bad data chunk"));
                }
                samples = Some(decode(spec.encoding, chunk));
            }
            b"cue " => {
                let count = u32_at(body).ok_or(truncated)? as usize;
                if size != 4 + CUE_POINT * count || !points.is_empty() {
                    return Err(Error("bad cue chunk"));
                }
                for p in chunk[4..].chunks_exact(CUE_POINT) {
                    let word = |i: usize| u32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
                    if &p[8..12] != b"data" || word(12) != 0 || word(16) != 0 || word(4) != word(20)
                    {
                        return Err(Error("a cue point is not a plain data offset"));
                    }
                    if points.iter().any(|&(id, _)| id == word(0)) {
                        return Err(Error("repeated cue id"));
                    }
                    points.push((word(0), word(20)));
                }
            }
            b"LIST" if chunk.get(0..4) == Some(b"adtl") => read_labels(&chunk[4..], &mut labels)?,
            name if *name == grid::CHUNK => {
                Grid::parse(chunk).ok_or(Error("bad bar lines"))?;
            }
            _ => return Err(Error("unexpected chunk")),
        }
        pos = end + (size & 1);
    }

    let spec = spec.ok_or(Error("no fmt chunk"))?;
    let samples = samples.ok_or(Error("no data chunk"))?;
    let frames = samples.len() / usize::from(spec.channels);
    match (spec.has_fact(), fact) {
        (true, Some(n)) if n as usize == frames => {}
        (false, None) => {}
        _ => return Err(Error("fact is missing, unexpected or wrong")),
    }
    let mut cues = Vec::with_capacity(points.len());
    for &(id, frame) in &points {
        if frame as usize > frames {
            return Err(Error("a marker points past the end"));
        }
        let label = labels
            .iter()
            .find(|(l, _)| *l == id)
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        cues.push(Cue { frame, label });
    }
    if labels
        .iter()
        .any(|(l, _)| points.iter().all(|&(id, _)| id != *l))
    {
        return Err(Error("a label names no cue"));
    }
    Ok(Wav {
        spec,
        samples,
        cues,
        place,
    })
}

fn read_format(c: &[u8]) -> Result<Spec, Error> {
    let bad = Error("bad fmt chunk");
    let u16_at = |i: usize| {
        c.get(i..i + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .ok_or(bad)
    };
    let u32_at = |i: usize| {
        c.get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or(bad)
    };
    let (tag, channels, rate) = (u16_at(0)?, u16_at(2)?, u32_at(4)?);
    let (byte_rate, align, bits) = (u32_at(8)?, u16_at(12)?, u16_at(14)?);
    let (encoding, mask) = match (tag, c.len()) {
        (PCM, 16) => (Encoding::Pcm16, 0),
        (FLOAT, 18) if u16_at(16)? == 0 => (Encoding::Float32, 0),
        (EXTENSIBLE, 40) if u16_at(16)? == 22 && u16_at(18)? == bits => {
            let sub = u16_at(24)?;
            if c[24..40] != guid(sub) {
                return Err(Error("unknown sub-format"));
            }
            let encoding = match (sub, bits) {
                (PCM, 16) => Encoding::Pcm16,
                (PCM, 24) => Encoding::Pcm24,
                (FLOAT, 32) => Encoding::Float32,
                _ => return Err(bad),
            };
            (encoding, u32_at(20)?)
        }
        _ => return Err(bad),
    };
    let mut spec = Spec::new(rate, channels, encoding);
    if tag == EXTENSIBLE {
        spec.channel_mask = mask;
    }
    spec.dither = Dither::Off;
    let consistent = encoding.bits() == bits
        && channels > 0
        && rate > 0
        && usize::from(align) == spec.block_align()
        && u64::from(byte_rate) == u64::from(rate) * u64::from(align)
        && (mask == 0 || mask.count_ones() == u32::from(channels))
        && (tag == EXTENSIBLE) == spec.extensible();
    if consistent { Ok(spec) } else { Err(bad) }
}

fn read_labels(mut list: &[u8], out: &mut Vec<(u32, String)>) -> Result<(), Error> {
    let bad = Error("bad label");
    while !list.is_empty() {
        let size = list
            .get(4..8)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or(bad)?;
        let body = list.get(8..8 + size).ok_or(bad)?;
        if &list[0..4] != b"labl" || size < 5 || body[size - 1] != 0 {
            return Err(bad);
        }
        let id = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
        let text = core::str::from_utf8(&body[4..size - 1]).map_err(|_| bad)?;
        out.push((id, String::from(text)));
        list = list.get(8 + size + (size & 1)..).ok_or(bad)?;
    }
    Ok(())
}

fn decode(encoding: Encoding, data: &[u8]) -> Vec<f32> {
    match encoding {
        Encoding::Float32 => data
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect(),
        Encoding::Pcm16 => data
            .chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0)
            .collect(),
        Encoding::Pcm24 => data
            .chunks_exact(3)
            .map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{string::ToString, vec};

    const ENCODINGS: [Encoding; 3] = [Encoding::Pcm16, Encoding::Pcm24, Encoding::Float32];

    /// A sweep through the whole range, with odd frame counts.
    fn signal(channels: u16, frames: usize) -> Vec<f32> {
        (0..frames * usize::from(channels))
            .map(|i| math::sin(i as f32 * 0.013) * 0.999 - (i % 7) as f32 * 1.0e-6)
            .collect()
    }

    fn lsb(encoding: Encoding) -> f32 {
        match encoding {
            Encoding::Pcm16 => 1.0 / 32_768.0,
            Encoding::Pcm24 => 1.0 / 8_388_608.0,
            Encoding::Float32 => 0.0,
        }
    }

    #[test]
    fn proto_wav_writer_round_trips_every_format() {
        for encoding in ENCODINGS {
            for channels in [1, 2, 3, 6] {
                for frames in [0, 1, 3, 1_001] {
                    let input = signal(channels, frames);
                    let spec = Spec::new(44_100, channels, encoding);
                    let file = write(spec, &input, &[]).unwrap();
                    let wav = read(&file).unwrap_or_else(|e| {
                        panic!("{encoding:?} x{channels} {frames} frames: {e}")
                    });
                    let mut expect = spec;
                    expect.dither = Dither::Off;
                    assert_eq!(wav.spec, expect);
                    assert_eq!(wav.samples.len(), input.len());
                    // TPDF spans ±1 LSB on top of rounding's half.
                    let tolerance = 1.5 * lsb(encoding);
                    for (a, b) in input.iter().zip(&wav.samples) {
                        assert!((a - b).abs() <= tolerance, "{encoding:?}: {a} vs {b}");
                    }
                    if encoding == Encoding::Float32 {
                        assert_eq!(wav.samples, input);
                    }
                }
            }
        }
    }

    #[test]
    fn proto_wav_writer_picks_the_format_the_rules_require() {
        let tag = |encoding, channels| {
            let file = write(Spec::new(48_000, channels, encoding), &[], &[]).unwrap();
            (
                u16::from_le_bytes([file[20], file[21]]),
                &file[36..40] == b"fact",
            )
        };
        assert_eq!(tag(Encoding::Pcm16, 2), (PCM, false));
        assert_eq!(tag(Encoding::Pcm16, 3), (EXTENSIBLE, false));
        assert_eq!(tag(Encoding::Pcm24, 1), (EXTENSIBLE, false));
        assert_eq!(tag(Encoding::Float32, 2), (FLOAT, false));
        let float = write(Spec::new(48_000, 2, Encoding::Float32), &[], &[]).unwrap();
        assert_eq!(&float[38..42], b"fact");
        let six = write(Spec::new(48_000, 6, Encoding::Float32), &[], &[]).unwrap();
        assert_eq!(u16::from_le_bytes([six[20], six[21]]), EXTENSIBLE);
        assert_eq!(six[44..60], guid(FLOAT));
        assert_eq!(&six[60..64], b"fact");
    }

    #[test]
    fn proto_wav_writer_pads_odd_data_and_sizes_add_up() {
        let file = write(Spec::new(48_000, 1, Encoding::Pcm24), &[0.5], &[]).unwrap();
        assert_eq!(file.len() % 2, 0);
        assert_eq!(*file.last().unwrap(), 0);
        let riff = u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff + 8, file.len());
        assert_eq!(read(&file).unwrap().samples, vec![0.5]);
    }

    #[test]
    fn proto_wav_writer_streams_the_same_bytes_as_one_write() {
        let input = signal(2, 999);
        for encoding in ENCODINGS {
            let spec = Spec::new(96_000, 2, encoding);
            let mut encoder = Encoder::new(spec).unwrap();
            let mut data = vec![0; encoder.header_len()];
            for piece in input.chunks(37) {
                encoder.push(piece, &mut data);
            }
            let (header, trailer) = encoder.finish(&[], None).unwrap();
            data[..header.len()].copy_from_slice(&header);
            data.extend_from_slice(&trailer);
            assert_eq!(data, write(spec, &input, &[]).unwrap(), "{encoding:?}");
        }
    }

    /// A long file's header alone changes past 4 GiB, and it stays as long.
    #[test]
    fn proto_bwf_rf64_turns_the_spare_chunk_into_sizes() {
        let spec = Spec::new(96_000, 2, Encoding::Float32);
        let header = |samples| {
            let mut encoder = Encoder::new(spec).unwrap().long();
            encoder.samples = samples;
            (encoder.header_len(), encoder.finish(&[], None).unwrap().0)
        };
        let (room, short) = header(2_000);
        assert_eq!((&short[..4], &short[12..16]), (&b"RIFF"[..], &b"JUNK"[..]));
        // Six hours.
        let frames = 6 * 3_600 * 96_000_u64;
        let (_, long) = header(2 * frames);
        assert_eq!((short.len(), long.len()), (room, room));
        assert_eq!((&long[..4], &long[12..16]), (&b"RF64"[..], &b"ds64"[..]));
        let wide = |at: usize| u64::from_le_bytes(*long[at..].first_chunk().unwrap());
        let data = 8 * frames;
        assert_eq!(long[4..8], [0xff; 4]);
        assert_eq!(wide(20), room as u64 - 8 + data);
        assert_eq!((wide(28), wide(36)), (data, frames));
        assert_eq!(&long[room - 8..room - 4], b"data");
        assert_eq!(long[room - 4..], [0xff; 4]);
        let mut plain = Encoder::new(spec).unwrap();
        plain.samples = 2 * frames;
        assert!(plain.finish(&[], None).is_err(), "no room was kept");
    }

    /// The place on a timeline is read back, and the sound is the same.
    #[test]
    fn proto_bwf_rf64_says_where_a_stem_starts() {
        let input = signal(2, 100);
        let spec = Spec::new(48_000, 2, Encoding::Float32);
        let mut encoder = Encoder::new(spec).unwrap().long().placed(5_000_000_000);
        let mut file = vec![0; encoder.header_len()];
        encoder.push(&input, &mut file);
        let (header, _) = encoder.finish(&[], None).unwrap();
        file[..header.len()].copy_from_slice(&header);
        let back = read(&file).unwrap();
        assert_eq!(back.place, Some(5_000_000_000));
        assert_eq!(back.samples, input);
        let plain = read(&write(spec, &input, &[]).unwrap()).unwrap();
        assert_eq!(plain.place, None);
    }

    #[test]
    fn proto_wav_writer_keeps_markers_and_their_labels() {
        let cues = vec![
            Cue {
                frame: 0,
                label: "Intro".to_string(),
            },
            Cue {
                frame: 7,
                label: String::new(),
            },
            Cue {
                frame: 10,
                label: "Drop ü".to_string(),
            },
        ];
        for encoding in ENCODINGS {
            let file = write(Spec::new(48_000, 2, encoding), &signal(2, 10), &cues).unwrap();
            assert_eq!(read(&file).unwrap().cues, cues);
        }
        let past = [Cue {
            frame: 11,
            label: String::new(),
        }];
        let spec = Spec::new(48_000, 2, Encoding::Pcm24);
        assert!(write(spec, &signal(2, 10), &past).is_err());
    }

    /// studio.take-tempo: a take's grid reads back exactly, beside its marks
    /// and after a pad byte, and the reader of any WAV passes over it.
    #[test]
    fn studio_take_tempo_a_grid_reads_back_exactly() {
        let line = |frame, ticks| grid::Line { frame, ticks };
        let lines = vec![line(0, 3_840), line(4, 2_880), line(7, 0)];
        let bars = Grid::new(960, lines).unwrap();
        let spec = Spec::new(48_000, 1, Encoding::Pcm24);
        let mut encoder = Encoder::new(spec).unwrap();
        let mut data = Vec::new();
        encoder.push(&signal(1, 7), &mut data);
        let cues = [Cue {
            frame: 4,
            label: "2".into(),
        }];
        let (header, trailer) = encoder.finish(&cues, Some(&bars)).unwrap();
        let file = [header, data, trailer].concat();
        assert_eq!(Grid::of_wav(&file), Some(bars));
        assert_eq!(read(&file).unwrap().cues, cues);
        let plain = write(spec, &signal(1, 7), &cues).unwrap();
        assert_eq!(Grid::of_wav(&plain), None);
        let sound = |file: &[u8]| confu_assets::decode_wav(file).unwrap();
        assert_eq!(sound(&file), sound(&plain));
    }

    #[test]
    fn proto_wav_writer_dither_is_triangular_and_repeatable() {
        let spec = Spec::new(48_000, 1, Encoding::Pcm16);
        let silence = vec![0.0; 100_000];
        let a = write(spec, &silence, &[]).unwrap();
        assert_eq!(a, write(spec, &silence, &[]).unwrap());
        let mut other = spec;
        other.dither = Dither::Tpdf { seed: 1 };
        assert_ne!(a, write(other, &silence, &[]).unwrap());
        // ±1 LSB triangle, rounded: 0 three quarters of the time, ±1 an eighth each.
        let wav = read(&a).unwrap();
        let count = |v: f32| wav.samples.iter().filter(|&&s| s * 32_768.0 == v).count();
        assert_eq!(count(-1.0) + count(0.0) + count(1.0), silence.len());
        assert!((count(0.0) as f64 / 1.0e5 - 0.75).abs() < 0.01);
        assert!((count(1.0) as f64 / 1.0e5 - 0.125).abs() < 0.01);
        assert!((count(-1.0) as f64 / 1.0e5 - 0.125).abs() < 0.01);
    }

    #[test]
    fn proto_wav_writer_clips_counts_and_silences_non_finite_input() {
        let mut spec = Spec::new(48_000, 1, Encoding::Pcm24);
        spec.dither = Dither::Off;
        let mut encoder = Encoder::new(spec).unwrap();
        let mut data = Vec::new();
        encoder.push(&[2.0, -2.0, 1.0, -1.0, f32::NAN, f32::INFINITY], &mut data);
        assert_eq!((encoder.clipped(), encoder.non_finite()), (2, 2));
        let (mut file, trailer) = encoder.finish(&[], None).unwrap();
        file.extend_from_slice(&data);
        file.extend_from_slice(&trailer);
        let full = 8_388_607.0 / 8_388_608.0;
        assert_eq!(
            read(&file).unwrap().samples,
            vec![full, -1.0, full, -1.0, 0.0, 0.0]
        );
    }

    #[test]
    fn proto_wav_writer_reader_rejects_what_the_writer_never_writes() {
        let good = write(Spec::new(48_000, 2, Encoding::Float32), &signal(2, 5), &[]).unwrap();
        assert!(read(&good).is_ok());
        let broken = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut file = good.clone();
            f(&mut file);
            read(&file).is_err()
        };
        assert!(broken(&|f| f.truncate(f.len() - 1)));
        assert!(broken(&|f| f.push(0)));
        assert!(broken(&|f| f[4] ^= 1));
        assert!(broken(&|f| f[36..40].copy_from_slice(b"junk")));
        assert!(broken(&|f| f[32] = 7));
        assert!(broken(&|f| f[46] = 9));
        // A 16-bit stereo file in the extensible format is legal but not ours.
        let mut ext = write(Spec::new(48_000, 3, Encoding::Pcm16), &signal(3, 2), &[]).unwrap();
        ext[22] = 2;
        assert!(read(&ext).is_err());
        assert!(read(b"RIFF\x04\0\0\0WAVE").is_err());
    }
}
