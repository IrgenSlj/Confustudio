//! 32-bit float WAV reading and writing.
//!
//! Writes `WAVE_FORMAT_IEEE_FLOAT` with the 18-byte `fmt ` chunk and the
//! `fact` chunk the spec requires for non-PCM data.

use std::io::{self, Write};

const FORMAT_IEEE_FLOAT: u16 = 3;

/// Decoded audio.
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    /// Samples per second.
    pub sample_rate: u32,
    /// Interleaved channel count.
    pub channels: u16,
    /// Interleaved samples.
    pub samples: Vec<f32>,
}

/// Writes interleaved float samples as a WAV file.
pub fn write_f32<W: Write>(
    w: &mut W,
    sample_rate: u32,
    channels: u16,
    samples: &[f32],
) -> io::Result<()> {
    let too_big = || io::Error::new(io::ErrorKind::InvalidInput, "audio exceeds 4 GiB");
    let data_bytes = u32::try_from(samples.len() * 4).map_err(|_| too_big())?;
    let frames = data_bytes / 4 / u32::from(channels.max(1));
    let riff_size = 4 + (8 + 18) + (8 + 4) + 8 + data_bytes;
    let block_align = channels * 4;

    w.write_all(b"RIFF")?;
    w.write_all(&riff_size.to_le_bytes())?;
    w.write_all(b"WAVE")?;

    w.write_all(b"fmt ")?;
    w.write_all(&18u32.to_le_bytes())?;
    w.write_all(&FORMAT_IEEE_FLOAT.to_le_bytes())?;
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&sample_rate.to_le_bytes())?;
    w.write_all(&(sample_rate * u32::from(block_align)).to_le_bytes())?;
    w.write_all(&block_align.to_le_bytes())?;
    w.write_all(&32u16.to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())?;

    w.write_all(b"fact")?;
    w.write_all(&4u32.to_le_bytes())?;
    w.write_all(&frames.to_le_bytes())?;

    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    for s in samples {
        w.write_all(&s.to_le_bytes())?;
    }
    Ok(())
}

/// Reads a 32-bit float WAV file.
pub fn read_f32(bytes: &[u8]) -> Result<Audio, String> {
    let u16_at = |i: usize| -> Result<u16, String> {
        bytes
            .get(i..i + 2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .ok_or_else(|| "truncated".to_owned())
    };
    let u32_at = |i: usize| -> Result<u32, String> {
        bytes
            .get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| "truncated".to_owned())
    };

    if bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err("not a RIFF/WAVE file".to_owned());
    }
    let mut format = None;
    let mut pos = 12;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32_at(pos + 4)? as usize;
        let body = pos + 8;
        match id {
            b"fmt " => {
                if u16_at(body)? != FORMAT_IEEE_FLOAT || u16_at(body + 14)? != 32 {
                    return Err("only 32-bit float WAV is supported".to_owned());
                }
                format = Some((u16_at(body + 2)?, u32_at(body + 4)?));
            }
            b"data" => {
                let (channels, sample_rate) = format.ok_or("data chunk before fmt chunk")?;
                let data = bytes.get(body..body + size).ok_or("truncated data chunk")?;
                let samples = data
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .collect();
                return Ok(Audio {
                    sample_rate,
                    channels,
                    samples,
                });
            }
            _ => {}
        }
        pos = body + size + (size & 1);
    }
    Err("no data chunk".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_bit_exactly() {
        let samples = vec![0.0, 1.0, -1.0, 0.25, f32::MIN_POSITIVE, -0.333];
        let mut bytes = Vec::new();
        write_f32(&mut bytes, 48_000, 2, &samples).unwrap();
        let audio = read_f32(&bytes).unwrap();
        assert_eq!(audio.sample_rate, 48_000);
        assert_eq!(audio.channels, 2);
        assert_eq!(audio.samples, samples);
    }

    #[test]
    fn header_sizes_are_consistent() {
        let mut bytes = Vec::new();
        write_f32(&mut bytes, 44_100, 1, &[0.5; 10]).unwrap();
        let riff_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff_size + 8, bytes.len());
    }

    #[test]
    fn rejects_non_wav_input() {
        assert!(read_f32(b"not audio at all").is_err());
    }
}
