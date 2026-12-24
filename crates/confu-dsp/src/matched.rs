//! Matched second-order sections: biquads whose magnitude follows the analog
//! prototype up to Nyquist (Vicanek, "Matched Second Order Digital Filters",
//! 2016).
//!
//! The bilinear transform squeezes the whole analog axis into the Nyquist
//! interval, so a bell or a resonant corner near the top of the band comes
//! out narrower and steeper than designed ("cramping"). Here the poles come
//! from impulse invariance (`z = e^{sT}`), which keeps their bandwidth, and
//! the zeros are solved from the squared magnitude so the response matches
//! the prototype at DC and at the centre frequency, with a flat top there.
//!
//! The design runs in `f64`: the closed forms subtract nearly equal numbers
//! at low frequencies. [`Section::tick`] also keeps `f64` state, which keeps
//! a 30 Hz bell quiet. All transcendental math is `libm`, so native and WASM
//! agree bit for bit.

/// Biquad coefficients, `H(z) = (b0 + b1 z⁻¹ + b2 z⁻²) / (1 + a1 z⁻¹ + a2 z⁻²)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    /// Numerator.
    pub b: [f64; 3],
    /// Denominator after the leading 1.
    pub a: [f64; 2],
}

impl Coefs {
    /// The identity.
    pub const FLAT: Self = Self {
        b: [1.0, 0.0, 0.0],
        a: [0.0, 0.0],
    };

    /// Whether this section leaves the signal alone.
    pub fn is_flat(&self) -> bool {
        *self == Self::FLAT
    }

    /// Bell (peaking EQ) at `freq_hz` with quality `q` and `db` of boost or
    /// cut. Prototype `(s² + s·w0·√G/Q + w0²) / (s² + s·w0/(√G·Q) + w0²)`.
    pub fn bell(freq_hz: f64, q: f64, db: f64, sample_rate: f64) -> Self {
        if db == 0.0 {
            return Self::FLAT;
        }
        let g = libm::pow(10.0, db / 20.0);
        let w0 = omega(freq_hz, sample_rate);
        let a = poles(w0, 1.0 / (2.0 * libm::sqrt(g) * q.max(0.05)));
        let (p0, p1, p2) = phis(w0);
        let [a0, a1, a2] = big_a(a);
        let g2 = g * g;
        let b0 = a0;
        let r1 = (a0 * p0 + a1 * p1 + a2 * p2) * g2;
        let r2 = (-a0 + a1 + 4.0 * (p0 - p1) * a2) * g2;
        let big_b2 = (r1 - r2 * p1 - b0) / (4.0 * p1 * p1);
        let big_b1 = r2 + b0 + 4.0 * (p1 - p0) * big_b2;
        Self {
            b: numerator(b0, big_b1, big_b2),
            a,
        }
    }

    /// 12 dB/octave low-pass at `freq_hz` with resonance `q`: unity at DC,
    /// the prototype's `Q` at the cutoff, one zero.
    pub fn lowpass(freq_hz: f64, q: f64, sample_rate: f64) -> Self {
        let w0 = omega(freq_hz, sample_rate);
        let q = q.max(0.05);
        let a = poles(w0, 1.0 / (2.0 * q));
        let (p0, p1, p2) = phis(w0);
        let [a0, a1, a2] = big_a(a);
        let r1 = (a0 * p0 + a1 * p1 + a2 * p2) * q * q;
        let big_b0 = a0;
        let big_b1 = ((r1 - big_b0 * p0) / p1).max(0.0);
        let b0 = 0.5 * (libm::sqrt(big_b0) + libm::sqrt(big_b1));
        Self {
            b: [b0, libm::sqrt(big_b0) - b0, 0.0],
            a,
        }
    }

    /// 12 dB/octave high-pass at `freq_hz` with resonance `q`: a double zero
    /// at DC and the prototype's `Q` at the cutoff.
    pub fn highpass(freq_hz: f64, q: f64, sample_rate: f64) -> Self {
        let w0 = omega(freq_hz, sample_rate);
        let q = q.max(0.05);
        let a = poles(w0, 1.0 / (2.0 * q));
        let (p0, p1, p2) = phis(w0);
        let [a0, a1, a2] = big_a(a);
        let b0 = libm::sqrt(a0 * p0 + a1 * p1 + a2 * p2) / (4.0 * p1) * q;
        Self {
            b: [b0, -2.0 * b0, b0],
            a,
        }
    }

    /// Low shelf: `db` below `freq_hz`, unity above, the slope's resonance
    /// set by `q`. Prototype (normalised by the corner, `A = 10^(db/40)`)
    /// `A·(s² + s·√A/Q + A) / (A·s² + s·√A/Q + 1)`: `A` at the corner,
    /// the same curve as the TPT band's but without bilinear cramping.
    pub fn low_shelf(freq_hz: f64, q: f64, db: f64, sample_rate: f64) -> Self {
        Self::shelf(freq_hz, q, db, sample_rate, false)
    }

    /// High shelf: `db` above `freq_hz`, unity below; the mirror of
    /// [`Coefs::low_shelf`].
    pub fn high_shelf(freq_hz: f64, q: f64, db: f64, sample_rate: f64) -> Self {
        Self::shelf(freq_hz, q, db, sample_rate, true)
    }

    fn shelf(freq_hz: f64, q: f64, db: f64, sample_rate: f64, high: bool) -> Self {
        if db == 0.0 {
            return Self::FLAT;
        }
        let q = q.max(0.05);
        let root = libm::pow(10.0, db / 80.0);
        let w0 = omega(freq_hz, sample_rate);
        // Impulse-invariant poles at the prototype's: the corner moved by
        // √A (down for a low shelf, up for a high one), damping 1/(2Q).
        let wp = if high { w0 * root } else { w0 / root };
        let a = poles(wp.min(0.999 * core::f64::consts::PI), 1.0 / (2.0 * q));
        let [a0, a1, a2] = big_a(a);
        // The squared numerator matches the prototype at DC, at Nyquist and
        // at a third point: the corner, kept clear of Nyquist where φ2 → 0.
        let analog = |w: f64| analog_shelf_power(w / w0, q, db, high);
        let big_b0 = a0 * analog(0.0);
        let big_b1 = a1 * analog(core::f64::consts::PI);
        let wm = w0.min(0.75 * core::f64::consts::PI);
        let (p0, p1, p2) = phis(wm);
        let big_b2 = ((a0 * p0 + a1 * p1 + a2 * p2) * analog(wm) - big_b0 * p0 - big_b1 * p1) / p2;
        Self {
            b: numerator(big_b0, big_b1, big_b2),
            a,
        }
    }

    /// Magnitude in dB at `freq_hz`, of exactly this digital section.
    pub fn response_db(&self, freq_hz: f64, sample_rate: f64) -> f64 {
        10.0 * libm::log10(self.power(phi(freq_hz, sample_rate)).max(1e-30))
    }

    /// Squared magnitude at `φ1 = sin²(w/2)` (0 at DC, 1 at Nyquist), in
    /// the φ form that stays exact near DC.
    pub fn power(&self, phi: f64) -> f64 {
        let (p0, p1) = (1.0 - phi, phi);
        let p2 = 4.0 * p0 * p1;
        let [b0, b1, b2] = self.b;
        let num = (b0 + b1 + b2) * (b0 + b1 + b2) * p0 + (b0 - b1 + b2) * (b0 - b1 + b2) * p1
            - 4.0 * b0 * b2 * p2;
        let den = {
            let [a0, a1, a2] = big_a(self.a);
            a0 * p0 + a1 * p1 + a2 * p2
        };
        (num / den).max(0.0)
    }

    /// The loudest point from DC to Nyquist, as `(φ1, squared magnitude)`.
    ///
    /// In φ1 both squared magnitudes are quadratics, `N(φ)` and `D(φ)`, so
    /// `N/D` turns where `N'D − ND' = 0`: another quadratic, whose cubic
    /// terms cancel. The peak is at one of its roots or at an end.
    pub fn peak(&self) -> (f64, f64) {
        let [b0, b1, b2] = self.b;
        let (s, d) = (b0 + b1 + b2, b0 - b1 + b2);
        let k = 16.0 * b0 * b2;
        let n = [s * s, d * d - s * s - k, k];
        let [a0, a1, a2] = big_a(self.a);
        let m = [a0, a1 - a0 + 4.0 * a2, -4.0 * a2];
        let qa = n[2] * m[1] - n[1] * m[2];
        let qb = 2.0 * (n[2] * m[0] - n[0] * m[2]);
        let qc = n[1] * m[0] - n[0] * m[1];
        let mut roots = [f64::NAN; 2];
        if qa == 0.0 {
            if qb != 0.0 {
                roots[0] = -qc / qb;
            }
        } else {
            let disc = qb * qb - 4.0 * qa * qc;
            if disc >= 0.0 {
                // The stable form: no cancellation between `qb` and the root.
                let q = -0.5 * (qb + libm::copysign(libm::sqrt(disc), qb));
                roots = [q / qa, if q == 0.0 { f64::NAN } else { qc / q }];
            }
        }
        [0.0, 1.0, roots[0], roots[1]]
            .into_iter()
            .filter(|phi| (0.0..=1.0).contains(phi))
            .map(|phi| (phi, self.power(phi)))
            .fold((0.0, 0.0), |best, at| if at.1 > best.1 { at } else { best })
    }
}

/// `φ1 = sin²(w/2)` of `freq_hz`, the coordinate of [`Coefs::power`].
pub fn phi(freq_hz: f64, sample_rate: f64) -> f64 {
    phis(omega(freq_hz, sample_rate)).1
}

/// Squared magnitude of the analog shelf at `w` (corner-normalised).
pub fn analog_shelf_power(w: f64, q: f64, db: f64, high: bool) -> f64 {
    let a = libm::pow(10.0, db / 40.0);
    let sa = libm::sqrt(a);
    // (re + j·im) for c2·s² + c1·s + c0 at s = j·w.
    let power = |c2: f64, c1: f64, c0: f64| {
        let re = c0 - c2 * w * w;
        let im = c1 * w;
        re * re + im * im
    };
    let (num, den) = if high {
        (power(a, sa / q, 1.0), power(1.0, sa / q, a))
    } else {
        (power(1.0, sa / q, a), power(a, sa / q, 1.0))
    };
    a * a * num / den
}

/// Angular frequency in radians per sample, kept just under Nyquist.
fn omega(freq_hz: f64, sample_rate: f64) -> f64 {
    core::f64::consts::TAU * (freq_hz / sample_rate).clamp(1e-5, 0.499)
}

/// Impulse-invariant poles of `s² + 2·zeta·w0·s + w0²`.
fn poles(w0: f64, zeta: f64) -> [f64; 2] {
    let decay = libm::exp(-zeta * w0);
    let a1 = if zeta <= 1.0 {
        -2.0 * decay * libm::cos(libm::sqrt(1.0 - zeta * zeta) * w0)
    } else {
        -2.0 * decay * libm::cosh(libm::sqrt(zeta * zeta - 1.0) * w0)
    };
    [a1, decay * decay]
}

/// `φ0 = 1 − sin²(w/2)`, `φ1 = sin²(w/2)`, `φ2 = 4 φ0 φ1`.
fn phis(w: f64) -> (f64, f64, f64) {
    let s = libm::sin(w / 2.0);
    let p1 = s * s;
    let p0 = 1.0 - p1;
    (p0, p1, 4.0 * p0 * p1)
}

/// The squared-magnitude form of a denominator: `|A(e^{iw})|² = A0 φ0 + A1 φ1 + A2 φ2`.
fn big_a([a1, a2]: [f64; 2]) -> [f64; 3] {
    let s = 1.0 + a1 + a2;
    let d = 1.0 - a1 + a2;
    [s * s, d * d, -4.0 * a2]
}

/// Minimum-phase numerator from its squared-magnitude form (Vicanek eq. 29).
fn numerator(big_b0: f64, big_b1: f64, big_b2: f64) -> [f64; 3] {
    let (r0, r1) = (libm::sqrt(big_b0.max(0.0)), libm::sqrt(big_b1.max(0.0)));
    let w = 0.5 * (r0 + r1);
    let b0 = 0.5 * (w + libm::sqrt((w * w + big_b2).max(0.0)));
    [b0, 0.5 * (r0 - r1), -big_b2 / (4.0 * b0)]
}

/// One section's state (transposed direct form II, `f64`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Section {
    s: [f64; 2],
}

impl Section {
    /// At rest: silence in gives silence out and leaves it at rest.
    pub fn is_silent(&self) -> bool {
        self.s == [0.0; 2]
    }

    /// Clears the state.
    pub fn reset(&mut self) {
        self.s = [0.0; 2];
    }

    /// One sample through the section.
    #[inline]
    pub fn tick(&mut self, x: f32, c: &Coefs) -> f32 {
        let x = f64::from(x);
        let y = c.b[0] * x + self.s[0];
        self.s[0] = c.b[1] * x - c.a[0] * y + self.s[1];
        self.s[1] = c.b[2] * x - c.a[1] * y;
        // Flush tails below audibility so they never reach denormals.
        if self.s[0].abs() < 1e-30 {
            self.s[0] = 0.0;
        }
        if self.s[1].abs() < 1e-30 {
            self.s[1] = 0.0;
        }
        y as f32
    }
}

/// Butterworth section Qs for a cut of 1, 2 or 4 sections (12, 24, 48 dB/oct).
pub fn butterworth_qs(sections: usize) -> &'static [f64] {
    match sections {
        1 => &[core::f64::consts::FRAC_1_SQRT_2],
        2 => &[0.541_196_100_146_197, 1.306_562_964_876_376_8],
        _ => &[
            0.509_795_579_104_159_2,
            0.601_344_886_935_045_3,
            0.899_976_223_136_415_6,
            2.562_915_447_741_505_5,
        ],
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    const SR: f64 = 48_000.0;

    /// Analog bell magnitude in dB.
    fn analog_bell(f: f64, f0: f64, q: f64, db: f64) -> f64 {
        let g = libm::pow(10.0, db / 20.0);
        let (w, w0) = (f, f0);
        let re = w0 * w0 - w * w;
        let num = re * re + (w * w0 * libm::sqrt(g) / q).powi(2);
        let den = re * re + (w * w0 / (libm::sqrt(g) * q)).powi(2);
        10.0 * libm::log10(num / den)
    }

    #[test]
    fn a_bell_matches_its_analog_prototype_up_to_nyquist() {
        for (f0, q, db) in [
            (100.0, 1.0, 6.0),
            (1_000.0, 2.0, -12.0),
            (8_000.0, 0.7, 9.0),
            (16_000.0, 1.0, -9.0),
        ] {
            let c = Coefs::bell(f0, q, db, SR);
            // Exact at the centre, unity at DC.
            assert!(
                (c.response_db(f0, SR) - db).abs() < 0.01,
                "{f0}: centre {}",
                c.response_db(f0, SR)
            );
            assert!(c.response_db(5.0, SR).abs() < 0.05);
            // Its worst deviation from the prototype below 20 kHz.
            let mut worst: f64 = 0.0;
            let mut f = 20.0;
            while f < 20_000.0 {
                worst = worst.max((c.response_db(f, SR) - analog_bell(f, f0, q, db)).abs());
                f *= 1.05;
            }
            // The bilinear bell (the mixer's TPT band) on the same settings.
            let blt = crate::eq::Coefs::new(
                crate::eq::Shape::Bell,
                f0 as f32,
                q as f32,
                db as f32,
                SR as f32,
            );
            let mut blt_worst: f64 = 0.0;
            let mut f = 20.0;
            while f < 20_000.0 {
                let d = f64::from(blt.response_db(f as f32, SR as f32)) - analog_bell(f, f0, q, db);
                blt_worst = blt_worst.max(d.abs());
                f *= 1.05;
            }
            // Measured: 0.41 dB vs 2.45 dB at 8 kHz, 0.54 dB vs 4.37 dB at 16 kHz.
            let bound = if f0 < 2_000.0 { 0.01 } else { 0.6 };
            assert!(
                worst < bound,
                "{f0} Hz, Q {q}, {db} dB: worst {worst:.3} dB"
            );
            assert!(
                worst <= blt_worst / 4.0 || worst < 0.01,
                "{f0} Hz: matched {worst:.3} vs bilinear {blt_worst:.3}"
            );
            std::println!(
                "{f0:>6} Hz Q {q} {db:>5} dB: matched {worst:.3} dB, bilinear {blt_worst:.3} dB"
            );
        }
    }

    #[test]
    fn shelves_match_their_analog_prototype_up_to_nyquist() {
        let db = |power: f64| 10.0 * libm::log10(power);
        for (f0, q, gain, high) in [
            (100.0, 0.707, 9.0, false),
            (300.0, 1.2, -12.0, false),
            (2_000.0, 0.707, 6.0, true),
            (8_000.0, 0.707, 9.0, true),
            (12_000.0, 2.0, -9.0, true),
            (16_000.0, 0.707, 6.0, true),
        ] {
            let c = if high {
                Coefs::high_shelf(f0, q, gain, SR)
            } else {
                Coefs::low_shelf(f0, q, gain, SR)
            };
            let shape = if high {
                crate::eq::Shape::HighShelf
            } else {
                crate::eq::Shape::LowShelf
            };
            let blt = crate::eq::Coefs::new(shape, f0 as f32, q as f32, gain as f32, SR as f32);
            let (mut worst, mut blt_worst): (f64, f64) = (0.0, 0.0);
            let mut f = 20.0;
            while f < 20_000.0 {
                let want = db(analog_shelf_power(f / f0, q, gain, high));
                worst = worst.max((c.response_db(f, SR) - want).abs());
                blt_worst =
                    blt_worst.max((f64::from(blt.response_db(f as f32, SR as f32)) - want).abs());
                f *= 1.05;
            }
            std::println!(
                "{f0:>6} Hz Q {q} {gain:>5} dB: matched {worst:.3} dB, bilinear {blt_worst:.3} dB"
            );
            // Measured: 0.07 vs 0.62 dB at 8 kHz. Close to Nyquist three
            // numerator terms can't follow the whole curve: a resonant (Q 2)
            // cut at 12 kHz gives 1.2 vs 2.7 dB, a 16 kHz shelf 0.83 vs 1.45.
            let bound = if f0 < 2_000.0 { 0.05 } else { 1.25 };
            assert!(worst < bound, "{f0} Hz {gain} dB: worst {worst:.3} dB");
            assert!(
                worst <= 0.6 * blt_worst || worst < 0.05,
                "{f0} Hz: matched {worst:.3} vs bilinear {blt_worst:.3}"
            );
        }
    }

    #[test]
    fn cuts_fall_at_their_slope_and_meet_the_corner() {
        let lp = Coefs::lowpass(1_000.0, core::f64::consts::FRAC_1_SQRT_2, SR);
        assert!((lp.response_db(1_000.0, SR) + 3.01).abs() < 0.02);
        assert!(lp.response_db(10.0, SR).abs() < 0.01);
        let octave = lp.response_db(4_000.0, SR) - lp.response_db(8_000.0, SR);
        assert!((octave - 12.0).abs() < 1.0, "{octave}");
        let hp = Coefs::highpass(200.0, core::f64::consts::FRAC_1_SQRT_2, SR);
        assert!((hp.response_db(200.0, SR) + 3.01).abs() < 0.02);
        assert!(hp.response_db(20_000.0, SR).abs() < 0.05);
        let octave = hp.response_db(50.0, SR) - hp.response_db(25.0, SR);
        assert!((octave - 12.0).abs() < 0.5, "{octave}");
    }

    #[test]
    fn the_section_plays_its_response() {
        // A 997 Hz sine through a +6 dB bell at 1 kHz comes out about 2x.
        let c = Coefs::bell(1_000.0, 1.0, 6.0, SR);
        let mut s = Section::default();
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let x = libm::sinf(core::f32::consts::TAU * 997.0 * i as f32 / SR as f32) * 0.25;
            let y = s.tick(x, &c);
            if i > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        let want = 0.25 * libm::pow(10.0, c.response_db(997.0, SR) / 20.0) as f32;
        assert!((peak / want - 1.0).abs() < 0.01, "{peak} vs {want}");
    }

    #[test]
    fn the_peak_is_the_loudest_point_of_a_dense_scan() {
        // Log-spaced from 1e-6 of Nyquist up, where low corners are fine.
        let scan = |c: &Coefs| {
            (0..=200_000)
                .map(|i| {
                    let w = core::f64::consts::PI * libm::pow(10.0, -6.0 + f64::from(i) * 3e-5);
                    c.power(phis(w).1)
                })
                .fold(0.0, f64::max)
        };
        let mut sections = std::vec::Vec::new();
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            for f in [20.0, 63.0, 1_000.0, 9_000.0, 20_000.0] {
                for q in [0.1, 0.707, 3.0, 18.0] {
                    for db in [-24.0, 6.0, 24.0] {
                        sections.push(Coefs::bell(f, q, db, sr));
                        sections.push(Coefs::low_shelf(f, q, db, sr));
                        sections.push(Coefs::high_shelf(f, q, db, sr));
                    }
                    sections.push(Coefs::highpass(f, q, sr));
                    sections.push(Coefs::lowpass(f, q, sr));
                }
            }
        }
        for c in &sections {
            let (phi, power) = c.peak();
            assert_eq!(power, c.power(phi));
            let db = |p: f64| 10.0 * libm::log10(p);
            let (exact, scanned) = (db(power), db(scan(c)));
            // Below the scan only by rounding (poles crowding DC cost the
            // root a few digits); above it only by what falls between its
            // points on the narrowest resonance.
            assert!(
                exact >= scanned - 1e-6 && exact <= scanned + 0.01,
                "{c:?}: {exact} vs {scanned}"
            );
        }
    }
}
