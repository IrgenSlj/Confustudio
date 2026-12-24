//! Measures one drum hit in a mono buffer at any rate, and compares it with
//! what [`super::targets`] says it should be.

use std::f64::consts::TAU;

/// The edges of the four bands, in hertz.
pub const EDGES: [f64; 5] = [0.0, 150.0, 1_000.0, 5_000.0, 20_000.0];

/// What one hit measures.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// Milliseconds from the loudest 5 ms to the last at −20 and −60 dB of it.
    pub t20: f64,
    pub t60: f64,
    /// The share of the energy in each band, in percent.
    pub bands: [f64; 4],
    /// The middle of the energy, in hertz.
    pub middle: f64,
}

/// What a drum should measure at its default knobs.
pub struct Target {
    pub name: &'static str,
    /// Hits to take the mean of: noise is a little different each time.
    pub hits: usize,
    /// Seconds the buffer needs to hold: all of it down to −60 dB.
    pub seconds: f64,
    /// Pairs of a time in ms and the pitch there in hertz, and the low-pass
    /// that leaves the tone alone, in hertz; 0 for none.
    pub pitch: &'static [(f64, f64)],
    pub below: f64,
    pub t20: f64,
    pub t60: f64,
    pub bands: [f64; 4],
    pub middle: f64,
}

impl Target {
    /// Every way in which `hits` miss it, in words; none when they meet it.
    /// Pitch within 2 %, times within 10 % or 3 ms, the middle within 10 %,
    /// bands within 3 points, or 5 with noise.
    pub fn misses(&self, hits: &[Vec<f32>], rate: f64) -> Vec<String> {
        assert!(hits.len() >= self.hits, "{}: {} hits", self.name, self.hits);
        let short = hits
            .iter()
            .any(|x| (x.len() as f64) < 0.99 * self.seconds * rate);
        assert!(!short, "{}: {} s of it", self.name, self.seconds);
        let mut out = Vec::new();
        let mut near = |what: &str, is: f64, should: f64, slack: f64| {
            if is.is_nan() || (is - should).abs() > slack {
                out.push(format!(
                    "{} {what}: {is:.1}, not {should:.1} ± {slack:.1}",
                    self.name
                ));
            }
        };
        for &(ms, hz) in self.pitch {
            let is = pitch(&hits[0], rate, ms / 1000.0, self.below).unwrap_or(f64::NAN);
            near(&format!("pitch at {ms} ms"), is, hz, 0.02 * hz);
        }
        let all: Vec<Hit> = hits.iter().map(|x| measure(x, rate)).collect();
        let mean = |f: &dyn Fn(&Hit) -> f64| all.iter().map(f).sum::<f64>() / all.len() as f64;
        near(
            "-20 dB, ms",
            mean(&|h| h.t20),
            self.t20,
            (0.1 * self.t20).max(3.0),
        );
        near(
            "-60 dB, ms",
            mean(&|h| h.t60),
            self.t60,
            (0.1 * self.t60).max(3.0),
        );
        let slack = if self.hits > 1 { 5.0 } else { 3.0 };
        for k in 0..4 {
            let band = format!("{}-{} Hz, %", EDGES[k], EDGES[k + 1]);
            near(&band, mean(&|h| h.bands[k]), self.bands[k], slack);
        }
        near(
            "middle, Hz",
            mean(&|h| h.middle),
            self.middle,
            0.1 * self.middle,
        );
        out
    }
}

/// The times and the spectrum of the hit `x`.
pub fn measure(x: &[f32], rate: f64) -> Hit {
    let (t20, t60) = (fall(x, rate, 20.0), fall(x, rate, 60.0));
    let (bands, middle) = spectrum(x, rate);
    Hit {
        t20,
        t60,
        bands,
        middle,
    }
}

/// Milliseconds from the loudest 5 ms of `x` to the last within `db` of it,
/// a step of 1 ms at a time.
pub fn fall(x: &[f32], rate: f64, db: f64) -> f64 {
    let window = (0.005 * rate).round() as usize;
    let mut sums = vec![0.0f64];
    for &v in x {
        sums.push(sums[sums.len() - 1] + f64::from(v) * f64::from(v));
    }
    let ends = |ms: usize| (ms as f64 * rate / 1000.0).round() as usize + window;
    let power: Vec<f64> = (0..)
        .map_while(|ms| Some(sums.get(ends(ms))? - sums[ends(ms) - window]))
        .collect();
    let top = power.iter().copied().fold(0.0, f64::max);
    assert!(top > 0.0, "silence, or shorter than 5 ms");
    let first = power.iter().position(|&p| p == top).unwrap();
    let last = power
        .iter()
        .rposition(|&p| p >= top * 10f64.powf(-db / 10.0))
        .unwrap();
    (last - first + 1) as f64
}

/// The pitch of `x` at `seconds`, in hertz: over the whole cycle that holds
/// it, between zero crossings. `below` first takes off what lies above it,
/// twice 12 dB an octave without moving anything in time; 0 leaves `x` alone.
/// None outside the tone.
pub fn pitch(x: &[f32], rate: f64, seconds: f64, below: f64) -> Option<f64> {
    let mut y: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
    if below > 0.0 {
        for _ in 0..2 {
            lowpass(&mut y, below / rate);
            y.reverse();
        }
    }
    let zeros: Vec<f64> = (y.windows(2).enumerate())
        .filter(|(_, w)| (w[0] < 0.0) != (w[1] < 0.0))
        .map(|(i, w)| (i as f64 + w[0] / (w[0] - w[1])) / rate)
        .collect();
    let cycle = zeros.windows(3).min_by(|a, b| {
        let far = |w: &[f64]| (0.5 * (w[0] + w[2]) - seconds).abs();
        far(a).total_cmp(&far(b))
    })?;
    (cycle[0] <= seconds && seconds <= cycle[2]).then(|| 1.0 / (cycle[2] - cycle[0]))
}

/// 12 dB an octave above `corner`, a part of the rate, without a peak.
fn lowpass(x: &mut [f64], corner: f64) {
    let g = (0.5 * TAU * corner).tan();
    let (mut a, mut b) = (0.0, 0.0);
    for v in x {
        let high = (*v - (g + std::f64::consts::SQRT_2) * a - b)
            / (1.0 + g * (g + std::f64::consts::SQRT_2));
        let band = g * high + a;
        let low = g * band + b;
        a = g * high + band;
        b = g * band + low;
        *v = low;
    }
}

/// The share of each band in percent, and the middle of the energy in hertz,
/// up to 20 kHz.
pub fn spectrum(x: &[f32], rate: f64) -> ([f64; 4], f64) {
    let size = x.len().next_power_of_two();
    let mut re: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
    re.resize(size, 0.0);
    let mut im = vec![0.0; size];
    fft(&mut re, &mut im);
    let (mut bands, mut moment) = ([0.0; 4], 0.0);
    for i in 1..size / 2 {
        let hz = i as f64 * rate / size as f64;
        let Some(k) = (0..4).find(|&k| hz < EDGES[k + 1]) else {
            break;
        };
        let power = re[i] * re[i] + im[i] * im[i];
        bands[k] += power;
        moment += hz * power;
    }
    let sum: f64 = bands.iter().sum();
    (bands.map(|b| 100.0 * b / sum), moment / sum)
}

/// The energy of `x` below 18 kHz, in decibels.
pub fn heard(x: &[f32], rate: f64) -> f64 {
    let n = x.len().next_power_of_two();
    let mut re: Vec<f64> = x.iter().map(|x| f64::from(*x)).collect();
    re.resize(n, 0.0);
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let end = (18_000.0 * n as f64 / rate) as usize;
    let sum: f64 = (1..end).map(|k| re[k] * re[k] + im[k] * im[k]).sum();
    10.0 * (sum / (n as f64 * rate)).log10()
}

/// The transform of a power of two of points, in place.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = if bits == 0 {
            0
        } else {
            i.reverse_bits() >> (usize::BITS - bits)
        };
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (sin, cos) = (-0.5 * TAU * k as f64 / half as f64).sin_cos();
            for a in (k..n).step_by(2 * half) {
                let b = a + half;
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
}
