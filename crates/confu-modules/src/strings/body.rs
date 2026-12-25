//! The wooden body: resonances side by side, two channels each. The first
//! ones are a violin's measured signature modes; the rest stand in for its
//! plates and for the broad rise near 2.5 kHz. A larger instrument's lie
//! lower, the wood's more so than the bridge's.

use core::f32::consts::TAU;

use confu_dsp::math;

/// Each resonance: its pitch in Hz, how sharp it is, and its share of the
/// left and the right.
const MODES: [[f32; 4]; 20] = [
    [280.0, 18.0, 0.9, 0.9],
    [405.0, 30.0, 0.25, -0.1],
    [460.0, 32.0, 1.0, 0.9],
    [550.0, 32.0, 1.1, 1.1],
    [700.0, 25.0, 0.4, 0.6],
    [830.0, 25.0, -0.5, 0.4],
    [980.0, 25.0, 0.6, 0.5],
    [1120.0, 25.0, 0.5, -0.6],
    [1290.0, 25.0, -0.5, 0.5],
    [1480.0, 22.0, 0.6, 0.4],
    [1700.0, 22.0, 0.5, 0.7],
    [1950.0, 18.0, 0.8, -0.6],
    [2200.0, 16.0, 0.9, 0.9],
    [2480.0, 14.0, 1.0, -0.9],
    [2800.0, 14.0, -0.9, 1.0],
    [3200.0, 12.0, 0.8, 0.7],
    [3700.0, 12.0, 0.5, -0.6],
    [4400.0, 10.0, 0.4, 0.4],
    [5400.0, 8.0, -0.3, 0.3],
    [7000.0, 6.0, 0.2, 0.2],
];

/// One resonance's two poles, and its share of each channel.
#[derive(Clone, Copy, Debug, Default)]
struct Mode {
    turn: f32,
    keep: f32,
    share: [f32; 2],
    last: [f32; 2],
    before: [f32; 2],
}

/// The body all of an instrument's strings stand on.
#[derive(Clone, Debug, Default)]
pub(super) struct Body {
    modes: [Mode; MODES.len()],
    input: [f32; 2],
}

impl Body {
    /// Shapes it: `wood` and `bridge` scale the lowest and the highest
    /// resonance against a violin's, those between in between; `sharper`
    /// scales how sharp they are.
    pub fn shape(&mut self, [wood, bridge, sharper]: [f32; 3], rate: f32) {
        let top = (MODES.len() - 1) as f32;
        for (i, (mode, [hz, sharp, left, right])) in self.modes.iter_mut().zip(MODES).enumerate() {
            let w = TAU * hz * (wood + (bridge - wood) * i as f32 / top) / rate;
            let radius = math::exp(-w / (2.0 * sharp * sharper));
            mode.turn = 2.0 * radius * math::cos(w);
            mode.keep = -radius * radius;
            let gain = 2.0 * (1.0 - radius);
            mode.share = [gain * left, gain * right];
        }
    }

    pub fn reset(&mut self) {
        self.input = [0.0; 2];
        for mode in &mut self.modes {
            mode.last = [0.0; 2];
            mode.before = [0.0; 2];
        }
    }

    pub fn is_silent(&self) -> bool {
        self.input == [0.0; 2]
            && (self.modes.iter()).all(|m| m.last == [0.0; 2] && m.before == [0.0; 2])
    }

    /// One sample of the bridge's push, in what the body sounds. A push
    /// that stands still moves nothing.
    #[inline]
    pub fn tick(&mut self, push: [f32; 2]) -> [f32; 2] {
        let mut out = [0.0; 2];
        for c in 0..2 {
            let drive = 0.3 * push[c] + push[c] - self.input[c];
            self.input[c] = push[c];
            for mode in &mut self.modes {
                let next = drive + mode.turn * mode.last[c] + mode.keep * mode.before[c];
                out[c] += mode.share[c] * (next - mode.last[c]);
                // Both at once: one alone would strike it again.
                let rests = next.abs().max(mode.last[c].abs()) < 1e-15;
                mode.before[c] = if rests { 0.0 } else { mode.last[c] };
                mode.last[c] = if rests { 0.0 } else { next };
            }
        }
        out
    }
}
