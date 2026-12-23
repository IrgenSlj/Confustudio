//! `perf.wave-analysis-sliced`: no slice of a long track's analysis holds a
//! frame on the slowest device we support. Timed in a release build.

use std::time::{Duration, Instant};

use confu_media::wave::Analyser;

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
