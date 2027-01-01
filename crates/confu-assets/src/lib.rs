//! Canonical little-endian planar PCM. Import runs outside realtime.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod beat;
mod chroma;
pub mod cuts;
pub mod grid;
pub mod pages;
pub mod parts;
pub mod sha256;
pub mod study;
pub mod take;
pub mod tonality;
pub mod wave;

use alloc::vec::Vec;

/// Bytes occupied by the asset header.
pub const HEADER_BYTES: usize = 16;
/// Maximum decoded bytes per sample, excluding its small header: four
/// minutes of 48 kHz stereo. A device may take less (`ROOM` in the page's
/// host.js); every device opens a song that keeps to this.
pub const MAX_SAMPLE_BYTES: usize = 96 * 1024 * 1024;
/// Most samples a channel: every frame's number is exact as an `f32`.
pub const MAX_FRAMES: usize = 1 << 24;
/// Maximum canonical PCM bytes referenced by one project.
pub const MAX_PROJECT_BYTES: usize = 256 * 1024 * 1024;
/// Most assets one project keeps, and so the engine holds.
pub const MAX_PROJECT_SAMPLES: usize = 256;
/// Maximum file bytes inspected by the importer, including metadata.
pub const MAX_WAV_BYTES: usize = 128 * 1024 * 1024;

/// SHA-256 of the entire canonical asset, encoded as lowercase hex in songs.
pub type Key = [u8; 32];

/// Decode the sixteen little-endian words used to send a key to a module.
pub fn key_from_words(words: &[f32]) -> Option<Key> {
    if words.len() != 16
        || words
            .iter()
            .any(|&v| !(0.0..=65535.0).contains(&v) || v != (v as u16) as f32)
    {
        return None;
    }
    let mut key = [0; 32];
    for (pair, &word) in key.chunks_exact_mut(2).zip(words) {
        pair.copy_from_slice(&(word as u16).to_le_bytes());
    }
    Some(key)
}

/// Decode a lowercase hexadecimal SHA-256 key.
pub fn parse_key(text: &str) -> Option<Key> {
    let mut key = [0; 32];
    if text.len() != 64 {
        return None;
    }
    let hex = |b| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    };
    for (out, pair) in key.iter_mut().zip(text.as_bytes().chunks_exact(2)) {
        *out = (hex(pair[0])? << 4) | hex(pair[1])?;
    }
    Some(key)
}

/// Format information for one canonical asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Original source sample rate.
    pub rate: u32,
    /// Mono (1) or stereo (2).
    pub channels: u32,
    /// Samples per channel.
    pub frames: u32,
}

impl Header {
    fn new(rate: u32, channels: u32, frames: usize) -> Result<Self, &'static str> {
        let header = Self::paged(rate, channels, frames)?;
        if frames > MAX_FRAMES.min(MAX_SAMPLE_BYTES / (channels as usize * 4)) {
            return Err("The sound is longer than 96 MiB or 16,777,216 frames.");
        }
        Ok(header)
    }

    /// One whose recording comes in pages, so it may be longer.
    fn paged(rate: u32, channels: u32, frames: usize) -> Result<Self, &'static str> {
        if !(8000..=192000).contains(&rate) || !matches!(channels, 1 | 2) {
            return Err("Sample must be mono or stereo, 8–192 kHz.");
        }
        if frames == 0 {
            return Err("The sound is empty.");
        }
        if frames > pages::MAX_FRAMES {
            return Err("The sound is longer than 268,435,456 frames.");
        }
        Ok(Self {
            rate,
            channels,
            frames: frames as u32,
        })
    }

    /// Parse and validate the 16 header bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < HEADER_BYTES || &bytes[..4] != b"CFP1" {
            return Err("Invalid canonical sample header.");
        }
        let [rate, channels, frames] = Self::words(bytes);
        Self::new(rate, channels, frames as usize)
    }

    /// Rate, channels and frames, after the mark.
    fn words(bytes: &[u8]) -> [u32; 3] {
        let word = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        [word(4), word(8), word(12)]
    }

    /// Total canonical PCM bytes excluding the header.
    pub fn pcm_bytes(self) -> usize {
        self.frames as usize * self.channels as usize * 4
    }

    fn encode(self, dest: &mut Vec<u8>) {
        dest.extend_from_slice(b"CFP1");
        dest.extend_from_slice(&self.rate.to_le_bytes());
        dest.extend_from_slice(&self.channels.to_le_bytes());
        dest.extend_from_slice(&self.frames.to_le_bytes());
    }
}

/// A complete asset with interleaving removed.
#[derive(Debug)]
pub struct Sample {
    header: Header,
    pcm: Vec<f32>,
}

impl Sample {
    /// Source format.
    pub fn header(&self) -> Header {
        self.header
    }

    /// One planar channel; mono mirrors to the right output.
    pub fn channel(&self, channel: usize) -> &[f32] {
        let frames = self.header.frames as usize;
        let start = channel.min(self.header.channels as usize - 1) * frames;
        &self.pcm[start..start + frames]
    }

    /// Decode a complete canonical file using the same validation as paged upload.
    pub fn from_canonical(bytes: &[u8]) -> Result<Self, &'static str> {
        let mut builder = SampleBuilder::new(bytes)?;
        builder.append(&bytes[HEADER_BYTES..])?;
        builder.finish()
    }
}

fn valid(value: f32) -> bool {
    value.is_finite()
        && value.abs() <= 8.0
        && !value.is_subnormal()
        && value.to_bits() != 0x8000_0000
}

/// Validate a complete canonical file without allocating a playback buffer.
pub fn check_canonical(bytes: &[u8]) -> Result<(), &'static str> {
    let header = Header::parse(bytes)?;
    if bytes.len() != HEADER_BYTES + header.pcm_bytes() {
        return Err("Sample length disagrees with its header.");
    }
    if bytes[HEADER_BYTES..]
        .chunks_exact(4)
        .any(|p| !valid(f32::from_le_bytes(p.try_into().unwrap())))
    {
        return Err("Invalid sample amplitude.");
    }
    Ok(())
}

/// Accepts validated pages in order. A voice can only see a complete sample.
pub struct SampleBuilder(Sample);

impl SampleBuilder {
    /// Reserve exactly the capacity declared in a validated header.
    pub fn new(header: &[u8]) -> Result<Self, &'static str> {
        let header = Header::parse(header)?;
        let mut pcm = Vec::new();
        pcm.try_reserve_exact(header.pcm_bytes() / 4)
            .map_err(|_| "Could not reserve sample memory.")?;
        Ok(Self(Sample { header, pcm }))
    }

    /// Validate and append one page of canonical little-endian PCM.
    pub fn append(&mut self, bytes: &[u8]) -> Result<(), &'static str> {
        if !bytes.len().is_multiple_of(4)
            || bytes.len() > self.0.header.pcm_bytes() - 4 * self.0.pcm.len()
        {
            return Err("Invalid sample page length.");
        }
        let pcm = &mut self.0.pcm;
        let decode = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
        let before = pcm.len();
        for bytes in bytes.chunks_exact(4) {
            let value = decode(bytes);
            if !valid(value) {
                pcm.truncate(before);
                return Err("Invalid sample amplitude.");
            }
            pcm.push(value);
        }
        Ok(())
    }

    /// Publish only once the declared frames have all arrived.
    pub fn finish(self) -> Result<Sample, &'static str> {
        if self.0.pcm.len() * 4 != self.0.header.pcm_bytes() {
            return Err("Incomplete sample.");
        }
        Ok(self.0)
    }
}

/// A canonical asset of one or two channels of equal length.
pub fn canonical(rate: u32, channels: &[&[f32]]) -> Result<Vec<u8>, &'static str> {
    let frames = channels.first().map_or(0, |c| c.len());
    let header = Header::new(rate, channels.len() as u32, frames)?;
    let mut output = Vec::with_capacity(HEADER_BYTES + header.pcm_bytes());
    header.encode(&mut output);
    for sample in channels.iter().flat_map(|c| c.iter()) {
        output.extend_from_slice(&sample.to_le_bytes());
    }
    check_canonical(&output)?;
    Ok(output)
}

/// What a WAV holds, before any of it is decoded.
struct Wave<'a> {
    rate: u32,
    channels: u32,
    tag: u16,
    bits: u16,
    /// Bytes of a frame.
    align: usize,
    pcm: &'a [u8],
    /// Its [`grid`], if it brings one.
    bars: Option<&'a [u8]>,
}

/// How long a WAV plays, in seconds, without decoding it.
pub fn wav_seconds(bytes: &[u8]) -> Result<f64, &'static str> {
    let wave = Wave::read(bytes)?;
    Ok((wave.pcm.len() / wave.align) as f64 / f64::from(wave.rate.max(1)))
}

impl<'a> Wave<'a> {
    fn read(bytes: &'a [u8]) -> Result<Self, &'static str> {
        const INVALID: &str = "Invalid or truncated RIFF/WAVE file.";
        const FORMAT: &str = "Use integer PCM or 32-bit float WAV.";
        let word = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let short = |b: &[u8]| u16::from_le_bytes(b.try_into().unwrap());
        if bytes.len() > MAX_WAV_BYTES {
            return Err("The file is larger than 128 MiB.");
        }
        if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
            return Err(INVALID);
        }
        let end = (word(&bytes[4..8]) as usize)
            .checked_add(8)
            .ok_or(INVALID)?;
        let mut chunks = bytes.get(12..end).ok_or(INVALID)?;
        let (mut fmt, mut data, mut bars) = (None, None, None);
        while !chunks.is_empty() {
            let head = chunks.get(..8).ok_or(INVALID)?;
            let len = word(&head[4..8]) as usize;
            let body = chunks.get(8..).and_then(|b| b.get(..len)).ok_or(INVALID)?;
            match &head[..4] {
                b"fmt " if fmt.is_none() => fmt = Some(body),
                b"data" if data.is_none() => data = Some(body),
                b"fmt " | b"data" => return Err(INVALID),
                name if *name == grid::CHUNK => bars = Some(body),
                _ => {}
            }
            chunks = chunks.get(8..).and_then(|b| b.get(len..)).ok_or(INVALID)?;
            if len % 2 == 1 && !chunks.is_empty() {
                chunks = &chunks[1..];
            }
        }
        let fmt = fmt.filter(|c| c.len() >= 16).ok_or(INVALID)?;
        let pcm = data.ok_or(INVALID)?;
        let channels = u32::from(short(&fmt[2..4]));
        let rate = word(&fmt[4..8]);
        let align = usize::from(short(&fmt[12..14]));
        let bits = short(&fmt[14..16]);
        let mut tag = short(&fmt[..2]);
        if tag == 0xfffe {
            const GUID_TAIL: [u8; 14] = [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113];
            if fmt.len() < 40 || short(&fmt[16..18]) < 22 || fmt[26..40] != GUID_TAIL {
                return Err(FORMAT);
            }
            let valid = short(&fmt[18..20]);
            if valid == 0 || valid > bits {
                return Err(FORMAT);
            }
            tag = short(&fmt[24..26]);
            if tag == 3 && valid != bits {
                return Err(FORMAT);
            }
            // Extensible PCM pads valid bits on the right, so the container
            // width already gives the right normalization for the stored value.
        }
        let width = usize::from(bits / 8);
        if !matches!((tag, bits), (1, 8 | 16 | 24 | 32) | (3, 32)) {
            return Err(FORMAT);
        }
        if align == 0 || align != width * channels as usize || !pcm.len().is_multiple_of(align) {
            return Err(INVALID);
        }
        Ok(Wave {
            rate,
            channels,
            tag,
            bits,
            align,
            pcm,
            bars,
        })
    }
}

/// Decode integer PCM or IEEE float RIFF/WAVE into canonical planar f32.
/// Accepts classic and extensible PCM (8/16/24/32 bit) and float32.
pub fn decode_wav(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    let Wave {
        rate,
        channels,
        tag,
        bits,
        align,
        pcm,
        bars: _,
    } = Wave::read(bytes)?;
    let width = usize::from(bits / 8);
    let header = Header::new(rate, channels, pcm.len() / align)?;
    let mut output = Vec::with_capacity(HEADER_BYTES + header.pcm_bytes());
    header.encode(&mut output);

    for ch in 0..channels as usize {
        for frame in pcm.chunks_exact(align) {
            let input = &frame[ch * width..][..width];
            let value = match (tag, bits) {
                (1, 8) => (f32::from(input[0]) - 128.0) / 128.0,
                (1, 16) => f32::from(i16::from_le_bytes(input.try_into().unwrap())) / 32768.0,
                (1, 24) => {
                    i32::from_le_bytes([0, input[0], input[1], input[2]]) as f32 / 2147483648.0
                }
                (1, 32) => i32::from_le_bytes(input.try_into().unwrap()) as f32 / 2147483648.0,
                (3, 32) => f32::from_le_bytes(input.try_into().unwrap()),
                _ => unreachable!(),
            };
            if !value.is_finite() || value.abs() > 8.0 {
                return Err("Wave contains non-finite or out-of-range samples.");
            }
            let value = if value == 0.0 || value.is_subnormal() {
                0.0
            } else {
                value
            };
            output.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(tag: u16, bits: u16, channels: u16, pcm: &[u8]) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        let align = channels * (bits / 8);
        for field in [
            16u32.to_le_bytes().as_slice(),
            &tag.to_le_bytes(),
            &channels.to_le_bytes(),
            &48000u32.to_le_bytes(),
            &(48000 * u32::from(align)).to_le_bytes(),
            &align.to_le_bytes(),
            &bits.to_le_bytes(),
            b"JUNK",
            &1u32.to_le_bytes(),
            &[42, 0],
            b"data",
            &(pcm.len() as u32).to_le_bytes(),
            pcm,
        ] {
            bytes.extend_from_slice(field);
        }
        let size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        bytes
    }

    #[test]
    fn integer_wave_decodes_exactly_and_duplicate_content_canonicalizes() {
        let bytes = wave(1, 24, 2, &[0, 0, 0x80, 0, 0, 0x40, 0, 0, 0, 0, 0, 0xc0]);
        let canonical = decode_wav(&bytes).unwrap();
        let sample = Sample::from_canonical(&canonical).unwrap();
        assert_eq!(sample.channel(0), &[-1.0, 0.0]);
        assert_eq!(sample.channel(1), &[0.5, -0.5]);
        let pcm16: Vec<_> = [i16::MIN, 16384, 0, -16384]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        assert_eq!(decode_wav(&wave(1, 16, 2, &pcm16)), Ok(canonical));
    }

    #[test]
    fn malformed_imports_and_partial_uploads_stay_unpublished() {
        let bytes = wave(1, 8, 1, &[0, 128, 255]);
        for split in 0..bytes.len() {
            assert!(decode_wav(&bytes[..split]).is_err());
        }
        let canonical = decode_wav(&bytes).unwrap();
        let mut upload = SampleBuilder::new(&canonical).unwrap();
        assert!(upload.append(&[0; 13]).is_err());
        assert!(upload.append(&f32::NAN.to_le_bytes()).is_err());
        assert!(upload.append(&[0; 16]).is_err());
        upload.append(&canonical[16..20]).unwrap();
        assert!(upload.finish().is_err());
        assert!(decode_wav(&wave(3, 32, 1, &f32::INFINITY.to_le_bytes())).is_err());
    }
}
