//! Equalizer bands: low shelf, bell and high shelf.
//!
//! Each band is a trapezoidal (TPT) state-variable filter whose outputs are
//! mixed into a shelf or bell, after Andrew Simper's "SVF linear trap"
//! derivation. Boost and cut are mirror images in dB, the cutoff is
//! pre-warped, and coefficients may change every sample without going
//! unstable. [`Coefs::response_db`] evaluates the exact digital response, so
//! a curve drawn from it is what the band does to the sound.
//!
//! A band at 0 dB has `m0 = 1, m1 = m2 = 0`. [`Band::tick`] still runs the
//! filter, so a host that needs bit-exact passthrough skips flat bands
//! (see [`Coefs::is_flat`]).

use crate::math;

/// Which curve a band draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Boost or cut below the corner.
    LowShelf,
    /// Boost or cut around the centre.
    Bell,
    /// Boost or cut above the corner.
    HighShelf,
    /// Pass below the corner (gain unused).
    LowPass,
    /// Pass above the corner (gain unused).
    HighPass,
    /// Pass around the centre, unchanged there (gain unused).
    BandPass,
}

/// Mixing coefficients for one band at one setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    m0: f32,
    m1: f32,
    m2: f32,
}

impl Coefs {
    /// The identity band.
    pub const FLAT: Self = Self {
        g: 0.0,
        k: 1.0,
        a1: 1.0,
        a2: 0.0,
        a3: 0.0,
        m0: 1.0,
        m1: 0.0,
        m2: 0.0,
    };

    /// Coefficients for `shape` with corner or centre `freq_hz`, quality `q`
    /// and gain `db`. The frequency is clamped below Nyquist.
    pub fn new(shape: Shape, freq_hz: f32, q: f32, db: f32, sample_rate: f32) -> Self {
        let a = math::pow(10.0, db / 40.0);
        let ratio = (freq_hz / sample_rate).clamp(1.0e-4, 0.49);
        let g0 = libm::tanf(core::f32::consts::PI * ratio);
        let q = q.max(0.1);
        let (g, k, m0, m1, m2) = match shape {
            Shape::Bell => {
                let k = 1.0 / (q * a);
                (g0, k, 1.0, k * (a * a - 1.0), 0.0)
            }
            Shape::LowShelf => {
                let k = 1.0 / q;
                (g0 / math::sqrt(a), k, 1.0, k * (a - 1.0), a * a - 1.0)
            }
            Shape::HighShelf => {
                let k = 1.0 / q;
                (g0 * math::sqrt(a), k, a * a, k * (1.0 - a) * a, 1.0 - a * a)
            }
            Shape::LowPass => (g0, 1.0 / q, 0.0, 0.0, 1.0),
            Shape::HighPass => {
                let k = 1.0 / q;
                (g0, k, 1.0, -k, -1.0)
            }
            Shape::BandPass => (g0, 1.0 / q, 0.0, 1.0 / q, 0.0),
        };
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self {
            g,
            k,
            a1,
            a2,
            a3: g * a2,
            m0,
            m1,
            m2,
        }
    }

    /// The same band, giving `wet` of its sound and `dry` of what goes in.
    #[must_use]
    pub fn mixed(self, dry: f32, wet: f32) -> Self {
        Self {
            m0: dry + wet * self.m0,
            m1: wet * self.m1,
            m2: wet * self.m2,
            ..self
        }
    }

    /// Whether the band passes the input unchanged.
    pub fn is_flat(&self) -> bool {
        self.m0 == 1.0 && self.m1 == 0.0 && self.m2 == 0.0
    }

    /// Exact gain of the band at `freq_hz`, in dB.
    pub fn response_db(&self, freq_hz: f32, sample_rate: f32) -> f32 {
        if self.is_flat() {
            return 0.0;
        }
        // The trapezoidal SVF is the bilinear transform of the analog
        // prototype: on the unit circle s = j·tan(πf/fs)/g.
        let ratio = (freq_hz / sample_rate).clamp(0.0, 0.4999);
        let w = libm::tanf(core::f32::consts::PI * ratio) / self.g;
        // Denominator 1 − w² + j·k·w; numerator m0·D + m1·(j·w) + m2.
        let (dr, di) = (1.0 - w * w, self.k * w);
        let nr = self.m0 * dr + self.m2;
        let ni = self.m0 * di + self.m1 * w;
        let power = (nr * nr + ni * ni) / (dr * dr + di * di).max(1.0e-30);
        10.0 * math::log10(power.max(1.0e-30))
    }
}

/// The filter's low-pass corner at full left, and high-pass corner at full right.
pub const FILTER_LOW_HZ: f32 = 80.0;
/// See [`FILTER_LOW_HZ`].
pub const FILTER_HIGH_HZ: f32 = 8_000.0;
/// The filter's quality: a slight lift at the corner, like a DJ filter.
pub const FILTER_Q: f32 = 1.0;
/// Half-width of the filter knob's off zone around the centre, so a knob
/// dragged back by hand switches the filter off.
pub const FILTER_DEAD: f32 = 0.03;

/// How far the filter knob is past its off zone, from -1 at full left to 1.
/// It starts at the edge of the zone, so a sweep is continuous.
pub fn turned(position: f32) -> f32 {
    let raw = position.clamp(-1.0, 1.0);
    raw.signum() * ((raw.abs() - FILTER_DEAD).max(0.0) / (1.0 - FILTER_DEAD))
}

/// The DJ filter sweep: low-pass left, high-pass right, bypass at centre.
pub fn sweep(position: f32, sample_rate: f32) -> Coefs {
    resonant(turned(position), FILTER_Q, sample_rate)
}

/// [`sweep`] for a knob [`turned`] by `f`, with the quality `q`.
pub fn resonant(f: f32, q: f32, sample_rate: f32) -> Coefs {
    if f < 0.0 {
        let hz = 20_000.0 * math::pow(FILTER_LOW_HZ / 20_000.0, -f);
        Coefs::new(Shape::LowPass, hz, q, 0.0, sample_rate)
    } else if f > 0.0 {
        let hz = 20.0 * math::pow(FILTER_HIGH_HZ / 20.0, f);
        Coefs::new(Shape::HighPass, hz, q, 0.0, sample_rate)
    } else {
        Coefs::FLAT
    }
}

/// One band's filter state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Band {
    ic1: f32,
    ic2: f32,
}

impl Band {
    /// A band at rest.
    pub const ZERO: Self = Self { ic1: 0.0, ic2: 0.0 };

    /// Clears the state.
    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// At rest: silence in gives silence out and leaves it at rest.
    pub fn is_silent(&self) -> bool {
        self.ic1 == 0.0 && self.ic2 == 0.0
    }

    /// Processes one sample.
    #[inline]
    pub fn tick(&mut self, x: f32, c: &Coefs) -> f32 {
        let v3 = x - self.ic2;
        let v1 = c.a1 * self.ic1 + c.a2 * v3;
        let v2 = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        c.m0 * x + c.m1 * v1 + c.m2 * v2
    }
}

#[inline]
fn flush(x: f32) -> f32 {
    if math::abs(x) < 1.0e-20 { 0.0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// Steady-state gain of a sine through the band, in dB.
    fn measured(shape: Shape, f0: f32, db: f32, f: f32) -> f32 {
        let c = Coefs::new(shape, f0, 0.707, db, SR);
        let mut band = Band::default();
        let (mut energy_in, mut energy_out) = (0.0f64, 0.0f64);
        for i in 0..96_000 {
            let x = math::sin(core::f32::consts::TAU * f * (i as f32 / SR));
            let y = band.tick(x, &c);
            if i >= 48_000 {
                energy_in += f64::from(x * x);
                energy_out += f64::from(y * y);
            }
        }
        (10.0 * libm::log10(energy_out / energy_in)) as f32
    }

    #[test]
    fn analytic_response_matches_the_filter() {
        for shape in [Shape::LowShelf, Shape::Bell, Shape::HighShelf] {
            for db in [-12.0, 6.0] {
                for f in [60.0, 400.0, 1_000.0, 3_000.0, 12_000.0] {
                    let c = Coefs::new(shape, 1_000.0, 0.707, db, SR);
                    let (want, got) = (c.response_db(f, SR), measured(shape, 1_000.0, db, f));
                    assert!(
                        (want - got).abs() < 0.05,
                        "{shape:?} {db} dB at {f} Hz: {want} vs {got}"
                    );
                }
            }
        }
    }

    #[test]
    fn shapes_reach_their_gain_where_they_should() {
        let low = Coefs::new(Shape::LowShelf, 120.0, 0.707, 9.0, SR);
        assert!((low.response_db(20.0, SR) - 9.0).abs() < 0.2);
        assert!(low.response_db(5_000.0, SR).abs() < 0.05);
        let bell = Coefs::new(Shape::Bell, 1_000.0, 0.7, -9.0, SR);
        assert!((bell.response_db(1_000.0, SR) + 9.0).abs() < 0.01);
        let high = Coefs::new(Shape::HighShelf, 8_000.0, 0.707, 6.0, SR);
        assert!((high.response_db(20_000.0, SR) - 6.0).abs() < 0.3);
        assert!(high.response_db(200.0, SR).abs() < 0.05);
    }

    #[test]
    fn boost_and_cut_mirror() {
        for shape in [Shape::LowShelf, Shape::Bell, Shape::HighShelf] {
            let up = Coefs::new(shape, 1_000.0, 0.707, 8.0, SR);
            let down = Coefs::new(shape, 1_000.0, 0.707, -8.0, SR);
            for f in [100.0, 700.0, 1_000.0, 1_500.0, 9_000.0] {
                assert!(
                    (up.response_db(f, SR) + down.response_db(f, SR)).abs() < 0.02,
                    "{shape:?} at {f}"
                );
            }
        }
    }

    #[test]
    fn zero_db_is_flat() {
        for shape in [Shape::LowShelf, Shape::Bell, Shape::HighShelf] {
            assert!(Coefs::new(shape, 500.0, 0.7, 0.0, SR).is_flat());
        }
    }
}
