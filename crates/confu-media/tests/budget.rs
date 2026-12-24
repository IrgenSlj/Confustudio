//! `perf.wave-analysis-sliced`: no slice of a long track's analysis holds a
//! frame on the slowest device we support, nor does a block of FLAC. Timed in
//! a release build.

use std::time::{Duration, Instant};

use confu_media::{flac, wave::Analyser};

/// The longest a slice may take on the floor device, in milliseconds.
const SLICE_MS: f64 = 4.0;
/// How much slower the floor device is than this test. Provisional:
/// `device.floor-calibrates-ci` measures it.
const FLOOR_SLOWER: f64 = 8.0;
/// Each slice's best of this many counts: what else the machine does is
/// not the slice's.
const TRIES: usize = 5;

#[test]
#[cfg_attr(debug_assertions, ignore = "timed in a release build")]
fn perf_wave_analysis_sliced_holds_no_frame() {
    // Ten minutes in stereo, noise in every band.
    let mut seed = 1_u32;
    let track: Vec<f32> = (0..48_000 * 600 * 2)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 23) as f32 - 1.0
        })
        .collect();
    let mut best: Vec<Duration> = Vec::new();
    for _ in 0..TRIES {
        let mut a = Analyser::new(48_000, 2);
        for n in 0.. {
            let began = Instant::now();
            let more = a.slice(&track);
            let took = began.elapsed();
            match best.get_mut(n) {
                Some(least) => *least = took.min(*least),
                None => best.push(took),
            }
            if !more {
                break;
            }
        }
    }
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    let worst = best.iter().copied().max().map_or(0.0, ms);
    let whole: f64 = best.iter().copied().map(ms).sum();
    let budget = SLICE_MS / FLOOR_SLOWER;
    println!(
        "{} slices, the longest {worst:.3} ms (budget {budget:.3}), all {whole:.0} ms",
        best.len()
    );
    assert!(worst <= budget, "a slice took {worst:.3} ms of {budget:.3}");
}

/// A page writes and reads a recording block by block between frames, so
/// one block is what may not hold a frame.
#[test]
#[cfg_attr(debug_assertions, ignore = "timed in a release build")]
fn a_block_of_flac_holds_no_frame() {
    let mut seed = 1_u32;
    let mut noisy = |i: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let saw = (i * 300 % 65_536) as f32 / 65_536.0 - 0.5;
        flac::at_24_bits(saw + (seed >> 8) as f32 / (1 << 27) as f32)
    };
    let (left, right): (Vec<f32>, Vec<f32>) = (0..flac::BLOCK * 200)
        .map(|i| (noisy(i), noisy(i * 2)))
        .unzip();
    let (mut writes, mut reads) = (f64::MAX, f64::MAX);
    for _ in 0..TRIES {
        let began = Instant::now();
        let file = flac::write(48_000, 24, &[&left, &right]).unwrap();
        writes = writes.min(began.elapsed().as_secs_f64() * 1000.0 / 200.0);
        let began = Instant::now();
        assert!(flac::read(&file, left.len()).unwrap().channels[0] == left);
        reads = reads.min(began.elapsed().as_secs_f64() * 1000.0 / 200.0);
    }
    println!("a block of FLAC: write {writes:.3} ms, read {reads:.3} ms");
    assert!(writes * FLOOR_SLOWER < SLICE_MS, "{writes} ms");
    assert!(reads * FLOOR_SLOWER < SLICE_MS, "{reads} ms");
}
