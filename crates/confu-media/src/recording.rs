//! A recording between its files and its canonical PCM (E1, H3), which is
//! [`confu_assets`]'s: what the engine plays and what its digest names.
//!
//! - [`import`] is the one door for a sound file: it rounds to 24 bits, once
//!   and before the digest, so that every later step is exact.
//! - [`pack`] and [`unpack`] carry it in a song's file and back to the bit:
//!   as FLAC, or as 32-bit float WAV when 24 bits cannot hold it.

use alloc::vec::Vec;

use confu_assets::{HEADER_BYTES, Header, MAX_FRAMES, Sample};

use crate::flac;
use crate::wav::{self, Encoding, Spec};

/// The canonical PCM of a WAV from anywhere. One louder than full scale
/// keeps its samples as they are.
pub fn import(file: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut canonical = confu_assets::decode_wav(file)?;
    let (samples, _) = canonical[HEADER_BYTES..].as_chunks_mut::<4>();
    if samples.iter().all(|&s| f32::from_le_bytes(s).abs() <= 1.0) {
        for sample in samples {
            *sample = flac::at_24_bits(f32::from_le_bytes(*sample)).to_le_bytes();
        }
    }
    Ok(canonical)
}

/// A recording as a file, and the ending of its name.
pub fn pack(canonical: &[u8]) -> Result<(&'static str, Vec<u8>), &'static str> {
    let sample = Sample::from_canonical(canonical)?;
    let Header { rate, channels, .. } = sample.header();
    let both = [sample.channel(0), sample.channel(1)];
    let planar = &both[..channels as usize];
    if let Some(bits) = flac::depth(planar)
        && let Ok(file) = flac::write(rate, bits, planar)
    {
        return Ok(("flac", file));
    }
    let interleaved: Vec<f32> = (0..planar[0].len())
        .flat_map(|frame| planar.iter().map(move |channel| channel[frame]))
        .collect();
    let spec = Spec::new(rate, channels as u16, Encoding::Float32);
    let file = wav::write(spec, &interleaved, &[]).map_err(|why| why.0)?;
    Ok(("wav", file))
}

/// The ending of the name of a file [`pack`] made, by its first bytes.
pub fn ending(file: &[u8]) -> &'static str {
    if file.starts_with(b"fLaC") {
        "flac"
    } else {
        "wav"
    }
}

/// The canonical PCM of a file [`pack`] made.
pub fn unpack(file: &[u8]) -> Result<Vec<u8>, &'static str> {
    if ending(file) == "wav" {
        return confu_assets::decode_wav(file);
    }
    let audio = flac::read(file, MAX_FRAMES).map_err(|_| "Damaged FLAC.")?;
    let planar: Vec<&[f32]> = audio.channels.iter().map(Vec::as_slice).collect();
    confu_assets::canonical(audio.rate, &planar)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(encoding: Encoding, samples: &[f32]) -> Vec<u8> {
        wav::write(Spec::new(48_000, 2, encoding), samples, &[]).unwrap()
    }

    /// proto.flac-media: what the door let in is FLAC in a song's file, and
    /// comes back to the bit; the door rounds a float once and no more.
    #[test]
    fn proto_flac_media_an_imported_recording_is_kept_as_flac_to_the_bit() {
        let samples: Vec<f32> = (0..20_000u32)
            .map(|i| (i.wrapping_mul(i) % 2_001) as f32 / 1_000.0 - 1.0)
            .collect();
        let float = import(&wave(Encoding::Float32, &samples)).unwrap();
        let exact = confu_assets::decode_wav(&wave(Encoding::Float32, &samples)).unwrap();
        assert_ne!(float, exact);
        let (left, was) = (
            Sample::from_canonical(&float).unwrap(),
            Sample::from_canonical(&exact).unwrap(),
        );
        for (new, old) in left.channel(0).iter().zip(was.channel(0)) {
            assert!((new - old).abs() <= 1.0 / 8_388_608.0, "{old} became {new}");
        }

        for encoding in [Encoding::Pcm16, Encoding::Pcm24, Encoding::Float32] {
            let pcm = import(&wave(encoding, &samples)).unwrap();
            let (ending, file) = pack(&pcm).unwrap();
            assert_eq!(ending, "flac", "{encoding:?}");
            assert!(file.len() < pcm.len(), "{encoding:?}: {}", file.len());
            assert!(unpack(&file).unwrap() == pcm, "{encoding:?}");
        }
        let pcm = import(&wave(Encoding::Pcm16, &samples)).unwrap();
        let direct = confu_assets::decode_wav(&wave(Encoding::Pcm16, &samples)).unwrap();
        assert!(pcm == direct, "16 bits need no rounding");
    }

    /// proto.flac-media: louder than full scale a recording keeps its
    /// samples, and a damaged file is no recording.
    #[test]
    fn proto_flac_media_a_loud_recording_stays_float_and_damage_is_refused() {
        let loud = [1.5, -1.0 / 3.0, 0.1, f32::MIN_POSITIVE];
        let pcm = import(&wave(Encoding::Float32, &loud)).unwrap();
        let (ending, file) = pack(&pcm).unwrap();
        assert_eq!(ending, "wav");
        assert!(unpack(&file).unwrap() == pcm);

        let pcm = import(&wave(Encoding::Pcm16, &[0.5; 64])).unwrap();
        let (_, mut file) = pack(&pcm).unwrap();
        *file.last_mut().unwrap() ^= 1;
        assert!(unpack(&file).is_err());
        assert!(unpack(&file[..20]).is_err());
    }
}
