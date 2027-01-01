//! One bowed or plucked string: two travelling waves, one each side of the
//! bow, and the friction between them.
//!
//! The bow drags the string along until the wave that comes back from the
//! nut tears it loose, once a period. A bow that is too light lets it slip
//! more often, one that is too heavy holds it: between the two it speaks.
//! From rest a string needs many periods to find that motion, so a stroke
//! starts already in it ([`Bowed::start`]), quietly, and grows.
//!
//! It runs at 64 kHz or more ([`oversampling`]): the slip is sharper than
//! a sample at 48 kHz, and high notes would lose it. The bow catches the
//! string and loses it between two samples ([`Bowed::turns`]): only on whole
//! ones it would pull a high note out of tune.

use core::f32::consts::TAU;

use confu_dsp::math;

/// The lowest note a string is long enough for: E1, bent down by a fifth.
const LOWEST_HZ: f32 = 27.5;
/// The farthest from the bridge a bow goes, of the string's length.
pub(super) const FARTHEST: f32 = 0.105;
/// Friction while the bow holds the string, while it slips fast, and how
/// fast is half way, in metres a second.
const STICKS: f32 = 0.8;
const SLIPS: f32 = 0.3;
const HALF_WAY: f32 = 0.1;
/// What each end gives back.
const BRIDGE: f32 = 0.99;
const NUT: f32 = 0.998;
/// Of a period, how long the corner that runs round the string is.
const ROUND: f32 = 0.03;
/// How many samples early a corner comes under a bow, times the harmonic its
/// roundness begins at: measured, the same for every note and rate.
const EARLY: f32 = 2.0;
/// What the friction was a sample ago when there was none: nothing turned.
const AT_REST: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];

/// A way as short as this still reads only what the string has written, and
/// a period as short keeps both ways longer.
const SHORTEST: f32 = 2.0;
const BRIEFEST: f32 = 16.0;

/// How many times the engine's rate a string runs at.
pub(super) fn oversampling(rate: f32) -> usize {
    if rate < 80_000.0 { 2 } else { 1 }
}

/// A wave on its way: written at one end, read `delay` samples later.
#[derive(Clone, Debug, Default)]
struct Line {
    wave: Box<[f32]>,
    write: usize,
}

impl Line {
    fn prepare(&mut self, longest: f32) {
        self.wave = vec![0.0; (longest as usize + 4).next_power_of_two()].into_boxed_slice();
        self.write = 0;
    }

    fn longest(&self) -> f32 {
        self.wave.len().saturating_sub(4) as f32
    }

    #[inline]
    fn put(&mut self, x: f32) {
        self.write = (self.write + 1) & (self.wave.len() - 1);
        self.wave[self.write] = x;
    }

    /// Adds `x` to the newest sample.
    #[inline]
    fn mend(&mut self, x: f32) {
        self.wave[self.write] += x;
    }

    /// The wave `delay` samples before the next one written, `delay` at
    /// least [`SHORTEST`]: third-order Lagrange, which keeps the high harmonics.
    #[inline]
    fn read(&self, delay: f32) -> f32 {
        let mask = self.wave.len() - 1;
        let whole = delay as usize;
        let t = delay - whole as f32;
        let ago = |k: usize| self.wave[(self.write + self.wave.len() + 2 - whole - k) & mask];
        let (p, q, r) = (t + 1.0, t - 1.0, t - 2.0);
        p * r * (q * ago(1) - t * ago(2)) * 0.5 + t * q * (p * ago(3) - r * ago(0)) / 6.0
    }
}

/// A string, its bow and its two ends.
#[derive(Clone, Debug, Default)]
pub(super) struct Bowed {
    rate: f32,
    bridge: Line,
    nut: Line,
    /// Samples from the bow to the bridge and back, and to the nut and
    /// back; and how much they change each sample.
    ways: [f32; 2],
    steps: [f32; 2],
    period: f32,
    /// Of each new sample, what the ends' filters keep back.
    keeps: [f32; 2],
    low: [f32; 2],
    /// The bow holds the string.
    sticks: bool,
    /// A sample ago: how far the string was over what the bow can hold, and
    /// under the root that ends a slip once it is gone.
    was: [f32; 2],
    /// What belongs in both waves' newest sample of a turn since.
    owed: f32,
    /// Slips since it was prepared.
    #[cfg(test)]
    slips: u32,
}

impl Bowed {
    /// Sizes the string for `rate`, its own: see [`oversampling`].
    pub fn prepare(&mut self, rate: f32) {
        self.rate = rate;
        let longest = rate / LOWEST_HZ;
        self.bridge.prepare(longest * FARTHEST);
        self.nut.prepare(longest);
    }

    /// Tunes it to `hz` over the next `samples` of its own, or at once when
    /// there are none, with the bow `place` of its length from the bridge.
    /// The bridge takes more of the harmonics from `corner` up, the nut a
    /// third of that; both hold the wave back, so the ways are shorter. While
    /// it is `bowed` its corner comes round early, so they are longer.
    pub fn tune(&mut self, hz: f32, place: f32, corner: f32, bowed: bool, samples: usize) {
        self.period = (self.rate / hz.max(LOWEST_HZ)).max(BRIEFEST);
        let w = TAU / self.period;
        let bridge = math::exp(-w * corner).min(0.6);
        self.keeps = [bridge, bridge * 0.3];
        let (sin, cos) = (math::sin(w), math::cos(w));
        let held = |a: f32| libm::atan2f(a * sin, 1.0 - a * cos) / w;
        let early = if bowed { EARLY / corner } else { 0.0 };
        let both = self.period + early - held(self.keeps[0]) - held(self.keeps[1]);
        let near = (both * place).clamp(SHORTEST, self.bridge.longest());
        let goal = [near, (both - near).clamp(SHORTEST, self.nut.longest())];
        if samples == 0 {
            self.ways = goal;
            self.steps = [0.0; 2];
        } else {
            self.steps = [0, 1].map(|i| (goal[i] - self.ways[i]) / samples as f32);
        }
    }

    /// Puts the string in the motion a bow at `speed` keeps it in, just
    /// after it slipped: a corner that runs round it once a period.
    pub fn start(&mut self, speed: f32) {
        let period = self.period;
        let place = self.ways[0] / (self.ways[0] + self.ways[1]);
        let saw = |t: f32| {
            let t = t / period;
            let x = t - libm::floorf(t) - 0.5;
            let edge = 0.5 - x.abs();
            let y = if edge < ROUND {
                x.signum() * (0.5 - ROUND) * edge / ROUND
            } else {
                x
            };
            -speed / place * y
        };
        let half = place * period * 0.5;
        let now = period * 0.5 + half + 1.0;
        for (line, way, longest, sign) in [
            (&mut self.bridge, half, self.ways[0], -1.0),
            (&mut self.nut, -half, self.ways[1], 1.0),
        ] {
            let mask = line.wave.len() - 1;
            // What a bend could reach before the string has written it.
            for k in 0..(longest as usize + 8).min(line.wave.len()) {
                line.wave[(line.write + line.wave.len() - k) & mask] =
                    sign * saw(now - k as f32 + way);
            }
        }
        self.low = [
            -saw(now + half - place * period),
            saw(now - half - (1.0 - place) * period),
        ];
        self.sticks = true;
        self.was = AT_REST;
    }

    /// Stops it dead.
    pub fn stop(&mut self) {
        self.bridge.wave.fill(0.0);
        self.nut.wave.fill(0.0);
        self.low = [0.0; 2];
        self.sticks = false;
    }

    /// One sample: the wave that arrives at the bridge. The bow goes at
    /// `speed` metres a second and presses with `force`, over twice the
    /// string's impedance; no force lifts it. `push` plucks, and `rings` is
    /// what the string keeps of each round.
    #[inline]
    pub fn tick(&mut self, speed: f32, force: f32, push: f32, rings: f32) -> f32 {
        let arrives = self.bridge.read(self.ways[0]);
        let back = self.nut.read(self.ways[1]);
        self.ways[0] += self.steps[0];
        self.ways[1] += self.steps[1];
        self.low[0] += (1.0 - self.keeps[0]) * (arrives - self.low[0]);
        self.low[1] += (1.0 - self.keeps[1]) * (back - self.low[1]);
        let from_bridge = -BRIDGE * rings * self.low[0];
        let from_nut = -NUT * self.low[1];
        let pull = push + self.friction(from_bridge + from_nut - speed, force);
        if self.owed != 0.0 {
            self.bridge.mend(self.owed);
            self.nut.mend(self.owed);
            self.owed = 0.0;
        }
        self.bridge.put(snap(from_nut + pull));
        self.nut.put(snap(from_bridge + pull));
        arrives
    }

    /// What the bow adds to both waves, where the string would pass it at
    /// `past` were there none. Slipping at `x`, `|past| - x` is the force
    /// times the friction at `x`: a quadratic, so there is nothing to
    /// iterate. Where it could hold as well as slip, it goes on as it was.
    #[inline]
    fn friction(&mut self, past: f32, force: f32) -> f32 {
        if force <= 0.0 {
            self.sticks = false;
            self.was = AT_REST;
            return 0.0;
        }
        let fast = past.abs();
        let b = HALF_WAY - fast + force * SLIPS;
        let c = HALF_WAY * (force * STICKS - fast);
        let root = b * b - 4.0 * c;
        let slip = if root >= 0.0 {
            0.5 * (math::sqrt(root) - b)
        } else {
            -1.0
        };
        let over = fast - force * STICKS;
        let held = self.sticks;
        self.sticks = if over <= 0.0 && slip > 0.0 {
            held
        } else {
            over <= 0.0 || slip <= 0.0
        };
        if held != self.sticks {
            self.owed = past.signum() * self.turns([over, root], slip, b);
            #[cfg(test)]
            {
                self.slips += u32::from(held);
            }
        }
        self.was = [over, root];
        if self.sticks {
            -past
        } else {
            -past.signum() * (fast - slip)
        }
    }

    /// Of the jump the friction just made, what came before this sample: it
    /// let go where the string passed what the bow can hold, or caught it
    /// where the slip's root went, and both lie between two samples.
    fn turns(&self, now: [f32; 2], slip: f32, b: f32) -> f32 {
        let (k, jump) = if self.sticks {
            (1, 0.5 * b.min(0.0))
        } else {
            (0, slip)
        };
        let way = now[k] - self.was[k];
        if way == 0.0 {
            return 0.5 * jump;
        }
        jump * (now[k] / way).clamp(0.0, 1.0)
    }
}

/// A wave this small is silence, before it slows the processor.
#[inline]
fn snap(x: f32) -> f32 {
    if x.abs() < 1e-15 { 0.0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::voice::{NEAREST, PRESSURE, RISES_MS, STARTS, TOP, corner};

    /// A bowed note's slips a period once it stands, how many cents that is
    /// off, and the seconds until every period has its one slip.
    fn bow(rate: f32, note: f32, velocity: f32, place: f32, pressure: f32) -> [f32; 3] {
        let hz = 440.0 * math::exp2((note - 69.0) / 12.0);
        let force = PRESSURE[0] + (PRESSURE[1] - PRESSURE[0]) * pressure;
        let mut string = Bowed::default();
        string.prepare(rate);
        string.tune(hz, place, corner(pressure, velocity), true, 0);
        let top = TOP[0] + (TOP[1] - TOP[0]) * velocity;
        let mut speed = top * STARTS;
        string.start(speed);
        let rise = 1.0 - math::exp(-1000.0 / (RISES_MS * rate));
        let mut slips = Vec::new();
        for n in 0..(0.6 * rate) as usize {
            speed += (top - speed) * rise;
            let before = string.slips;
            string.tick(speed, force * speed / place, 0.0, 1.0);
            if string.slips > before {
                slips.push(n as f32);
            }
        }
        let period = rate / hz;
        let stray = |w: &[f32]| ((w[1] - w[0]) / period - 1.0).abs() > 0.12;
        let spoke = (slips.windows(2).rposition(stray)).map_or(0.0, |i| slips[i + 1] / rate);
        slips.retain(|&n| n > 0.4 * rate);
        let Some(&last) = slips.last().filter(|_| slips.len() > 2) else {
            return [0.0, f32::NAN, 1.0];
        };
        let once = period * (slips.len() - 1) as f32 / (last - slips[0]);
        [once, 1200.0 * libm::log2f(once), spoke]
    }

    /// Nearly six octaves, each at four velocities: the notes that do not
    /// slip just once a period, how many take over a quarter of a second
    /// to, and the most cents off, up to C6 and above it, of the steady ones.
    fn range(rate: f32, place: f32, pressure: f32) -> (Vec<String>, usize, [f32; 2]) {
        let (mut wrong, mut late, mut cents) = (Vec::new(), 0, [0.0f32; 2]);
        for note in 28..=96 {
            for velocity in [0.05, 0.3, 0.6, 1.0] {
                let [slips, off, spoke] = bow(rate, note as f32, velocity, place, pressure);
                if (slips - 1.0).abs() > 0.02 {
                    wrong.push(format!("{note} at {velocity}: {slips:.2} from {spoke:.2}"));
                } else {
                    late += usize::from(spoke > 0.25);
                    if spoke < 0.4 {
                        let high = usize::from(note > 84);
                        cents[high] = cents[high].max(off.abs());
                    }
                }
            }
        }
        (wrong, late, cents)
    }

    #[test]
    fn every_note_speaks_in_tune_at_every_velocity_place_and_pressure() {
        let middle = (NEAREST + FARTHEST) / 2.0;
        let bows = [
            (middle, 0.5),
            (NEAREST, 0.0),
            (NEAREST, 1.0),
            (FARTHEST, 0.0),
            (FARTHEST, 1.0),
        ];
        // At each rate, how many of the 276 notes may take long to speak, and
        // the cents they may be off, to C6 and above it.
        let limits = [
            (64_000.0, 8, [9.0, 22.0]),
            (88_200.0, 2, [8.0, 12.0]),
            (96_000.0, 2, [8.0, 12.0]),
        ];
        for (rate, slow, most) in limits {
            for (place, pressure) in bows {
                let (wrong, late, cents) = range(rate, place, pressure);
                let why = format!(
                    "{rate}, place {place:.3}, pressure {pressure}: {late} late, {cents:.1?} cents, {wrong:?}"
                );
                println!("{why}");
                assert!(wrong.is_empty() && late <= slow, "{why}");
                assert!(cents[0] < most[0] && cents[1] < most[1], "{why}");
            }
        }
    }
}
