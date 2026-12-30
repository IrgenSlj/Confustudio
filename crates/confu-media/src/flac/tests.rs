use super::bits::Writer;
use super::*;
use std::{vec, vec::Vec};

/// Noise from a counter, the same every time, −1 to 1.
fn noise(i: usize) -> f32 {
    (confu_dsp::noise::counter(7, i as u64) >> 40) as f32 / 8_388_608.0 - 1.0
}

/// A plucked tone with a little noise, on whole steps of `bits`.
fn tone(len: usize, pitch: f32, bits: u8) -> Vec<f32> {
    let full = (1u32 << (bits - 1)) as f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            let x = 0.7 * (t * pitch * core::f32::consts::TAU).sin() * (-3.0 * t).exp()
                + 0.001 * noise(i);
            (x * full).round() / full + 0.0
        })
        .collect()
}

fn back(rate: u32, bits: u8, channels: &[&[f32]]) -> usize {
    let bytes = write(rate, bits, channels).unwrap();
    let audio = read(&bytes, 1 << 24).unwrap();
    assert_eq!((audio.rate, audio.bits), (rate, bits));
    assert_eq!(audio.channels.len(), channels.len());
    for (ours, theirs) in channels.iter().zip(&audio.channels) {
        assert_eq!(ours.len(), theirs.len());
        for (a, b) in ours.iter().zip(theirs) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }
    bytes.len()
}

#[test]
fn a_recording_comes_back_bit_for_bit() {
    for bits in [16, 24] {
        for len in [1, 2, 5, 33, 4095, 4096, 4097, 20_000] {
            let (a, b) = (tone(len, 110.0, bits), tone(len, 330.0, bits));
            back(48_000, bits, &[&a]);
            back(44_100, bits, &[&a, &b]);
            back(12_345, bits, &[&a, &a]);
        }
    }
}

#[test]
fn the_hardest_sounds_come_back_too() {
    let top = |bits: u8| 1.0 - 1.0 / (1u32 << (bits - 1)) as f32;
    for bits in [16, 24] {
        let square: Vec<f32> = (0..9_000)
            .map(|i| if i / 3 % 2 == 0 { top(bits) } else { -1.0 })
            .collect();
        let other: Vec<f32> = square
            .iter()
            .map(|&x| if x < 0.0 { top(bits) } else { -1.0 })
            .collect();
        let full = (1u32 << (bits - 1)) as f32;
        let hiss: Vec<f32> = (0..9_000)
            .map(|i| (noise(i) * full).floor() / full + 0.0)
            .collect();
        let mut click = vec![0.0; 9_000];
        click[5_000] = -1.0;
        for x in [&square, &hiss, &click] {
            back(96_000, bits, &[x]);
            back(96_000, bits, &[x, &other]);
        }
    }
}

#[test]
fn silence_takes_almost_nothing_and_a_tone_under_half() {
    let silence = vec![0.0; 48_000];
    assert!(back(48_000, 24, &[&silence]) < 250);
    let tone = tone(48_000, 110.0, 16);
    assert!(back(48_000, 16, &[&tone]) < 48_000);
}

#[test]
fn pieces_of_any_length_write_the_same_file() {
    let (a, b) = (tone(10_000, 110.0, 24), tone(10_000, 220.0, 24));
    let whole = write(48_000, 24, &[&a, &b]).unwrap();
    let mut encoder = Encoder::new(48_000, 2, 24).unwrap();
    for (a, b) in a.chunks(777).zip(b.chunks(777)) {
        encoder.push(&[a, b]).unwrap();
    }
    assert!(encoder.finish().unwrap() == whole);
}

#[test]
fn a_depth_is_named_only_when_every_sample_fits_it() {
    let (sixteen, more) = (1.0 / 32_768.0, 1.0 / 8_388_608.0);
    assert_eq!(depth(&[&[0.0, -1.0, 0.5, sixteen]]), Some(16));
    assert_eq!(depth(&[&[0.0], &[more]]), Some(24));
    for x in [1.0, 1.5, -0.0, more / 2.0, f32::NAN, f32::INFINITY, 0.1] {
        assert_eq!(depth(&[&[0.5, x]]), None, "{x}");
        assert_eq!(write(48_000, 24, &[&[x]]), Err(Error::Depth), "{x}");
        assert!(depth(&[&[at_24_bits(x)]]).is_some(), "{x}");
    }
    assert_eq!(at_24_bits(2.0), 1.0 - more);
    assert_eq!(at_24_bits(0.5), 0.5);
}

#[test]
fn a_wrong_shape_is_refused() {
    assert_eq!(write(48_000, 16, &[]), Err(Error::Shape));
    assert_eq!(write(48_000, 16, &[&[]]), Err(Error::Shape));
    assert_eq!(write(48_000, 20, &[&[0.0]]), Err(Error::Shape));
    assert_eq!(write(0, 16, &[&[0.0]]), Err(Error::Shape));
    assert_eq!(write(48_000, 16, &[&[0.0], &[0.0, 0.0]]), Err(Error::Shape));
}

#[test]
fn a_reader_stops_at_its_limit() {
    let bytes = write(48_000, 16, &[&vec![0.0; 50_000]]).unwrap();
    assert_eq!(read(&bytes, 49_999), Err(Error::TooLong));
    assert!(read(&bytes, 50_000).is_ok());
    // The same when the stream does not say how long it is.
    let mut unsaid = bytes;
    unsaid[21] &= 0xF0;
    unsaid[22..26].fill(0);
    assert_eq!(read(&unsaid, 49_999).unwrap_err(), Error::TooLong);
    assert!(read(&unsaid, 50_000).is_ok());
}

#[test]
fn a_lost_or_swapped_frame_shows() {
    let pcm = tone(BLOCK * 3, 110.0, 16);
    let bytes = write(48_000, 16, &[&pcm]).unwrap();
    let mut starts: Vec<usize> = (42..bytes.len() - 4)
        .filter(|&i| bytes[i..i + 4] == [0xFF, 0xF8, 0xCA, 0x08])
        .collect();
    assert_eq!(starts.len(), 3);
    starts.push(bytes.len());
    let with = |order: &[usize]| {
        let mut file = bytes[..42].to_vec();
        for &i in order {
            file.extend_from_slice(&bytes[starts[i]..starts[i + 1]]);
        }
        read(&file, 1 << 20)
    };
    assert!(with(&[0, 1, 2]).is_ok());
    assert_eq!(with(&[0, 2, 1]), Err(Error::Damaged));
    assert_eq!(with(&[0, 2]), Err(Error::Damaged));
    assert_eq!(with(&[0, 1]), Err(Error::Truncated));
    assert_eq!(with(&[0, 1, 2, 2]), Err(Error::Damaged));
}

#[test]
fn every_flipped_bit_and_every_cut_is_refused() {
    let (a, b) = (tone(500, 110.0, 16), tone(500, 111.0, 16));
    let bytes = write(48_000, 16, &[&a, &b]).unwrap();
    let whole = read(&bytes, 1 << 20).unwrap();
    for cut in 0..bytes.len() {
        assert!(read(&bytes[..cut], 1 << 20).is_err(), "cut at {cut}");
    }
    let mut unseen = Vec::new();
    for bit in 0..bytes.len() * 8 {
        let mut broken = bytes.clone();
        broken[bit / 8] ^= 0x80 >> (bit % 8);
        if read(&broken, 1 << 20).as_ref() == Ok(&whole) {
            unseen.push(bit / 8);
        } else if bit / 8 >= 42 {
            assert!(read(&broken, 1 << 20).is_err(), "bit {bit}");
        }
    }
    // Only what the description says for others may change unseen: the block
    // and frame sizes and the MD5.
    assert!(
        unseen.iter().all(|i| matches!(i, 8..=17 | 26..=41)),
        "{unseen:?}"
    );
}

/// The sound in `tests/other.flac`: a falling triangle and a little noise,
/// in whole numbers, so that every machine makes the same.
fn other(channel: i32, i: i32) -> f32 {
    let saw = (i * (300 + 7 * channel)) % 65_536 - 32_768;
    let tone = (saw.abs() - 16_384) * (1_500 - i) / 5;
    let hiss = (confu_dsp::noise::counter(9, (i * 2 + channel) as u64) >> 57) as i32;
    (tone + hiss) as f32 / 8_388_608.0
}

/// Written by another program (predictors of order 32, comments, padding).
#[test]
fn another_programs_file_reads_the_same() {
    let audio = read(include_bytes!("../../tests/other.flac"), 1_500).unwrap();
    assert_eq!((audio.rate, audio.bits), (44_100, 24));
    for (channel, pcm) in (0..).zip(&audio.channels) {
        assert_eq!(pcm.len(), 1_500);
        for (i, &x) in (0..).zip(pcm) {
            assert_eq!(x, other(channel, i), "channel {channel}, sample {i}");
        }
    }
}

/// A frame by hand: its number, its length and its subframe.
type Made<'a> = (u32, u32, &'a dyn Fn(&mut Writer));

/// A 16-bit mono stream of such frames.
fn stream(varies: u32, frames: &[Made<'_>]) -> Vec<u8> {
    let mut bytes = write(48_000, 16, &[&[0.0]]).unwrap();
    bytes.truncate(42);
    let total: u32 = frames.iter().map(|f| f.1).sum();
    bytes[22..26].copy_from_slice(&total.to_be_bytes());
    for (number, len, body) in frames {
        let mut w = Writer::default();
        w.bits(0xFFF8 | varies, 16);
        // The length in 8 bits, the rate and the depth from the start.
        w.bits(0x6000, 16);
        w.bits(*number, 8);
        w.bits(len - 1, 8);
        w.bits(u32::from(crc8(&w.bytes)), 8);
        body(&mut w);
        w.align();
        w.bits(u32::from(crc16(&w.bytes)), 16);
        bytes.extend_from_slice(&w.bytes);
    }
    bytes
}

/// The samples of such a stream.
fn made(varies: u32, frames: &[Made<'_>]) -> Result<Vec<i32>, Error> {
    let audio = read(&stream(varies, frames), 1 << 20)?;
    let whole = |x: &f32| (x * 32_768.0) as i32;
    Ok(audio.channels[0].iter().map(whole).collect())
}

/// Values, each with its width in bits.
type Bits = &'static [(i32, u32)];

fn put(pairs: Bits) -> impl Fn(&mut Writer) {
    move |w| pairs.iter().for_each(|&(v, n)| w.bits(v as u32, n))
}

#[test]
fn forms_our_writer_never_uses_are_read() {
    // Three empty low bits: said once, after the kind.
    let empty = put(&[(1, 7), (1, 1), (0b001, 3), (5, 13), (-4096, 13)]);
    assert_eq!(made(0, &[(0, 2, &empty)]), Ok(vec![40, -32_768]));
    // One earlier sample; two partitions, the second written plainly in 3
    // bits, then one of nothing but zeros.
    let plain = put(&[
        (9, 7),
        (0, 1),
        (100, 16),
        (0, 2),
        (2, 4),
        (0, 4),
        (0b01, 2),
        (15, 4),
        (3, 5),
        (-4, 3),
        (3, 3),
        (15, 4),
        (0, 5),
        (2, 4),
        (0b1_01, 3),
        (0b01_10, 4),
    ]);
    assert_eq!(
        made(0, &[(0, 8, &plain)]),
        Ok(vec![100, 99, 95, 98, 98, 98, 97, 100])
    );
    // Wide partition numbers, and a predictor of 1.5 times the last sample.
    let wide = put(&[
        (32, 7),
        (0, 1),
        (100, 16),
        (2, 4),
        (1, 5),
        (3, 3),
        (1, 2),
        (0, 4),
        (16, 5),
        (1, 1),
        (6, 16),
        (1, 1),
        (1, 16),
    ]);
    assert_eq!(made(0, &[(0, 3, &wide)]), Ok(vec![100, 153, 228]));
    // Blocks of different lengths are numbered by their first sample.
    let (one, two) = (put(&[(0, 8), (7, 16)]), put(&[(0, 8), (-7, 16)]));
    let varied = |second| made(1, &[(0, 3, &one), (second, 2, &two)]);
    assert_eq!(varied(3), Ok(vec![7, 7, 7, -7, -7]));
    assert_eq!(varied(1), Err(Error::Damaged));
    // One longer than the start says any is.
    let mut long = stream(1, &[(0, 17, &one)]);
    assert!(read(&long, 100).is_ok());
    long[8..12].copy_from_slice(&[0, 16, 0, 16]);
    assert_eq!(read(&long, 100), Err(Error::Damaged));
}

#[test]
fn values_that_cannot_be_are_refused() {
    let cases: [(&str, Bits, Error); 9] = [
        ("a first bit", &[(0x80, 8), (0, 16)], Error::Damaged),
        (
            "a reserved kind",
            &[(2 << 1, 8), (0, 32)],
            Error::Unsupported,
        ),
        (
            "no bits left",
            &[(1, 8), (0, 15), (1, 1), (0, 32)],
            Error::Damaged,
        ),
        (
            "more warm-up than samples",
            &[(12 << 1, 8), (0, 32), (0, 32)],
            Error::Damaged,
        ),
        (
            "a reserved coding",
            &[(8 << 1, 8), (2, 2), (0, 32)],
            Error::Unsupported,
        ),
        (
            "an uneven split",
            &[(8 << 1, 8), (0, 2), (1, 4), (0, 32)],
            Error::Damaged,
        ),
        (
            "weights of 16 bits",
            &[(32 << 1, 8), (0, 16), (15, 4), (0, 32)],
            Error::Damaged,
        ),
        (
            "a shift to the left",
            &[(32 << 1, 8), (0, 16), (1, 4), (-1, 5), (0, 32)],
            Error::Damaged,
        ),
        (
            "a sample past full scale",
            &[
                (9 << 1, 8),
                (32_767, 16),
                (0, 2),
                (0, 4),
                (0, 4),
                (0b001, 3),
                (1, 1),
                (0, 8),
            ],
            Error::Damaged,
        ),
    ];
    for (name, bits, error) in cases {
        assert_eq!(made(0, &[(0, 3, &put(bits))]), Err(error), "{name}");
    }
}

proptest::proptest! {
    #[test]
    fn any_bytes_are_answered_without_a_panic(
        start in proptest::collection::vec(proptest::num::u8::ANY, 0..200),
        at in 42usize..400,
    ) {
        let _ = read(&start, 1 << 16);
        let mut file = write(48_000, 24, &[&tone(300, 110.0, 24), &tone(300, 90.0, 24)]).unwrap();
        for (i, b) in start.iter().enumerate() {
            if let Some(old) = file.get_mut(at + i) {
                *old = *b;
            }
        }
        // The checksum made good, so that the damage reaches the decoder.
        let end = file.len() - 2;
        let sum = crc16(&file[42..end]).to_be_bytes();
        file[end..].copy_from_slice(&sum);
        let _ = read(&file, 1 << 16);
    }

    #[test]
    fn any_steps_come_back(
        steps in proptest::collection::vec(-8_388_608i32..8_388_608, 1..600),
        shift in 0u32..24,
        stereo in proptest::bool::ANY,
    ) {
        let a: Vec<f32> = steps.iter().map(|&v| (v >> shift) as f32 / 8_388_608.0).collect();
        let b: Vec<f32> = a.iter().rev().copied().collect();
        if stereo { back(48_000, 24, &[&a, &b]); } else { back(48_000, 24, &[&a]); }
    }
}

/// Every frame of `file` as [`frames`] finds it in stretches of `look` bytes
/// that overlap by [`HEADER`]: where it starts and its first sample.
fn found(file: &[u8], look: usize) -> Vec<(usize, u64)> {
    let mut all = Vec::new();
    let (mut at, mut next) = (START, 0);
    while at < file.len() {
        let end = file.len().min(at + look);
        for (start, len) in frames(&file[..START], &file[at..end], next).unwrap() {
            // One in the overlap comes again.
            all.push((at + start as usize, next));
            next += u64::from(len);
        }
        at = if end == file.len() { end } else { end - HEADER };
    }
    all
}

/// The start of `file` and its frames that hold `from..to`, with all that
/// follows the last frame.
fn cut(file: &[u8], found: &[(usize, u64)], from: u64, to: u64) -> Vec<u8> {
    let first = found.iter().rfind(|f| f.1 <= from).unwrap().0;
    let end = found.iter().find(|f| f.1 >= to);
    let end = end.map_or(file.len(), |f| f.0);
    [&file[..START], &file[first..end]].concat()
}

#[test]
fn pl1_media_any_part_of_a_stream_is_that_of_the_whole() {
    let (a, b) = (tone(20_000, 110.0, 24), tone(20_000, 330.0, 24));
    let mut file = write(44_100, 24, &[&a, &b]).unwrap();
    // A name behind the sound, as some programs put it.
    file.extend_from_slice(b"TAG and a name");
    let starts = found(&file, 5_000);
    let all = [0, 4_096, 8_192, 12_288, 16_384];
    assert_eq!(starts.iter().map(|f| f.1).collect::<Vec<_>>(), all);
    for (from, to) in [
        (0, 20_000),
        (0, 1),
        (4_095, 4_097),
        (4_096, 8_192),
        (9_999, 20_000),
    ] {
        let bytes = cut(&file, &starts, from, to);
        let audio = part(&bytes, from, (to - from) as usize).unwrap();
        assert_eq!((audio.rate, audio.bits), (44_100, 24));
        let range = from as usize..to as usize;
        assert_eq!(
            audio.channels,
            [&a[range.clone()], &b[range]],
            "{from} to {to}"
        );
    }
    // What the frames given do not hold.
    let bytes = cut(&file, &starts, 5_000, 9_000);
    assert_eq!(part(&bytes, 4_000, 10), Err(Error::Damaged));
    assert_eq!(part(&bytes, 12_000, 1_000), Err(Error::Truncated));
    let bytes = &bytes[..bytes.len() - 1];
    assert_eq!(part(bytes, 9_000, 10), Err(Error::Truncated));
    // One frame left out.
    let gap = [&file[..starts[1].0], &file[starts[2].0..]].concat();
    assert_eq!(part(&gap, 0, 9_000), Err(Error::Damaged));
}

#[test]
fn pl1_media_frames_are_found_in_stretches_of_any_length() {
    let file = include_bytes!("../../tests/other.flac");
    let from = file.windows(2).position(|b| b == [0xFF, 0xF8]).unwrap();
    // Its start as we keep it, without comments and padding.
    let info = [&b"fLaC\x80\0\0\x22"[..], &file[8..START]].concat();
    let one = frames(&info, &file[from..], 0).unwrap();
    assert_eq!(one[0].0, 0);
    let samples: u64 = one.iter().map(|f| u64::from(f.1)).sum();
    assert_eq!(samples, 1_500);
    // A sound that holds the headers of the frame before it and of a later
    // one, and a frame cut off.
    let quiet = put(&[(0, 8), (7, 16)]);
    let copy = |w: &mut Writer| {
        w.bits(2, 8);
        for (number, len) in [(0, 3), (107, 9)] {
            let other = stream(1, &[(number, len, &quiet)]);
            let head = other[START..START + 8].iter();
            head.for_each(|&b| w.bits(u32::from(b), 8));
        }
    };
    let file = stream(
        1,
        &[
            (0, 3, &quiet),
            (3, 8, &copy),
            (11, 96, &quiet),
            (107, 9, &quiet),
        ],
    );
    let all = found(&file, file.len());
    assert_eq!(all.iter().map(|f| f.1).collect::<Vec<_>>(), [0, 3, 11, 107]);
    for look in HEADER + 1..file.len() {
        assert_eq!(found(&file, look), all, "{look} bytes at once");
    }
    let cut = &file[START..all[3].0 + 5];
    assert_eq!(frames(&file[..START], cut, 0).unwrap().len(), 3);
}
