//! 32-bit float WAV files through `confu-media`'s writer and strict reader.

use confu_media::wav::{self, Encoding, Spec};
use std::io::{self, Write};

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
    let spec = Spec::new(sample_rate, channels, Encoding::Float32);
    let file = wav::write(spec, samples, &[])
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.0))?;
    w.write_all(&file)
}

/// Reads a 32-bit float WAV file.
pub fn read_f32(bytes: &[u8]) -> Result<Audio, String> {
    let wav = wav::read(bytes).map_err(|e| e.0.to_owned())?;
    if wav.spec.encoding != Encoding::Float32 {
        return Err("only 32-bit float WAV is supported".to_owned());
    }
    Ok(Audio {
        sample_rate: wav.spec.sample_rate,
        channels: wav.spec.channels,
        samples: wav.samples,
    })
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
    fn rejects_non_wav_input() {
        assert!(read_f32(b"not audio at all").is_err());
    }
}
