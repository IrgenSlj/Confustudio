//! Musical time as the engine reports it to modules (A1: one clock).
//!
//! The output frame is the only time. A block's musical position is derived
//! from a segment anchor in closed form, never accumulated per block, so a
//! render is bit-identical at any block size. Inside a segment tempo is
//! constant or ramps linearly in ticks; the engine starts a new segment at
//! every tempo change and splits a block there.
//!
//! With tempo `T(τ) = T0 + r·(τ − τ0)` (BPM, `r` in BPM per tick) and
//! `c = PPQ / (60·sample_rate)`, `dτ/dn = c·T` gives `T(n) = T0·e^(r·c·n)`,
//! so `τ(n) = τ0 + (T0/r)·expm1(r·c·n)` and its inverse
//! `n = ln1p(r·Δτ/T0) / (r·c)`. `expm1`/`ln1p` stay exact as `r → 0`; at
//! `r = 0` the constant-tempo formula is used as is.

use confu_dsp::math;

/// Ticks per quarter note.
pub const PPQ: f64 = 960.0;

/// Frames between evaluations of a control signal, on absolute engine
/// frames, never from where a block begins: so any block size reads the
/// same values (A5). Smoothers interpolate between them.
pub const CONTROL_GRID: u64 = 32;

/// Where a note belongs in what a sequencer plays
/// ([`crate::Module::record_target`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placed {
    /// The pattern.
    pub pattern: u8,
    /// The step of the pattern.
    pub step: u8,
    /// The step counted from tick zero, which tells laps apart.
    pub count: u32,
    /// The tick the step plays at, swing included.
    pub at: f64,
    /// How long after that the note is, in steps; before it, negative.
    pub time: f64,
    /// Ticks a step lasts.
    pub steps: f64,
}

/// The transport state for one block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// `true` while playing.
    pub playing: bool,
    /// Beats per minute at `anchor_tick`.
    pub tempo: f64,
    /// Tempo change per tick from the anchor on, in BPM. Zero: constant.
    pub ramp: f64,
    /// Samples per second.
    pub sample_rate: f64,
    /// Engine frame at the start of this block.
    pub frame: u64,
    /// Frame at which `anchor_tick` held: the start of the tempo segment.
    pub anchor_frame: u64,
    /// Musical position at `anchor_frame`, in ticks.
    pub anchor_tick: f64,
    /// Playback started, or position jumped, at the start of this block.
    /// Sequencers drop pending notes.
    pub restarted: bool,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            playing: false,
            tempo: 120.0,
            ramp: 0.0,
            sample_rate: 48_000.0,
            frame: 0,
            anchor_frame: 0,
            anchor_tick: 0.0,
            restarted: false,
        }
    }
}

impl Transport {
    /// Ticks per frame per BPM.
    fn rate(&self) -> f64 {
        PPQ / (60.0 * self.sample_rate)
    }

    /// Tempo in BPM at an engine frame.
    pub fn tempo_at(&self, frame: u64) -> f64 {
        if self.ramp == 0.0 {
            self.tempo
        } else {
            self.tempo + self.ramp * (self.tick_at(frame) - self.anchor_tick)
        }
    }

    /// Ticks per frame at the start of this block.
    pub fn ticks_per_frame(&self) -> f64 {
        if self.ramp == 0.0 {
            self.tempo * PPQ / (60.0 * self.sample_rate)
        } else {
            self.tempo_at(self.frame) * self.rate()
        }
    }

    /// Musical position at an engine frame.
    pub fn tick_at(&self, frame: u64) -> f64 {
        let n = frame as f64 - self.anchor_frame as f64;
        if self.ramp == 0.0 {
            self.anchor_tick + n * self.ticks_per_frame()
        } else {
            let k = self.ramp * self.rate();
            self.anchor_tick + self.tempo / self.ramp * math::exp_m1(k * n)
        }
    }

    /// Where the song stands at an engine frame: the playhead while playing,
    /// the parked position while stopped.
    pub fn position(&self, frame: u64) -> f64 {
        if self.playing {
            self.tick_at(frame)
        } else {
            self.anchor_tick
        }
    }

    /// First engine frame at or after `tick`, clamped to the frame range.
    /// A tick a slowing ramp never reaches gives `u64::MAX`.
    pub fn frame_of(&self, tick: f64) -> u64 {
        let delta = tick - self.anchor_tick;
        let frames = if self.ramp == 0.0 {
            delta / self.ticks_per_frame()
        } else {
            let x = self.ramp * delta / self.tempo;
            if x <= -1.0 {
                return u64::MAX;
            }
            math::ln_1p(x) / (self.ramp * self.rate())
        };
        if frames <= 0.0 {
            self.anchor_frame
        } else {
            self.anchor_frame.saturating_add(math::ceil(frames) as u64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_beat_at_120_bpm_is_half_a_second() {
        let t = Transport {
            anchor_frame: 1_000,
            ..Transport::default()
        };
        assert_eq!(t.frame_of(PPQ), 1_000 + 24_000);
        assert_eq!(t.tick_at(1_000 + 24_000), PPQ);
        assert_eq!(t.frame_of(-5.0), 1_000);
        assert_eq!(t.frame_of(f64::MAX), u64::MAX);
    }

    #[test]
    fn a_ramp_matches_the_integral_of_its_tempo() {
        // 120 → 240 BPM over 8 beats: r = 120 / (8·960) BPM per tick.
        let t = Transport {
            ramp: 120.0 / (8.0 * PPQ),
            ..Transport::default()
        };
        let end = t.frame_of(8.0 * PPQ);
        // `end` is the first frame at or after the tick: up to one frame late,
        // and the tempo rises r·c·T ≈ 0.00125 BPM per frame there.
        let over = t.tempo_at(end) - 240.0;
        assert!((-1e-9..0.0013).contains(&over), "{over}");
        // Time over a linear-in-beats ramp: (60·B/ΔT)·ln(T1/T0) seconds.
        let seconds = 60.0 * 8.0 / 120.0 * libm::log(2.0);
        assert_eq!(end, libm::ceil(seconds * 48_000.0) as u64);
    }

    #[test]
    fn a_slowing_ramp_never_reaches_a_tick_past_zero_tempo() {
        let t = Transport {
            ramp: -120.0 / (4.0 * PPQ),
            ..Transport::default()
        };
        assert_eq!(t.frame_of(4.0 * PPQ), u64::MAX);
        assert!(t.frame_of(3.9 * PPQ) < u64::MAX);
    }

    /// The frames past the anchor the properties look at.
    const SPAN: u64 = 1 << 22;

    fn transport() -> impl Strategy<Value = Transport> {
        (
            20.0..999.0f64,
            prop_oneof![Just(0.0), -1.0..0.05f64],
            prop_oneof![Just(44_100.0), Just(48_000.0), Just(96_000.0)],
            0..1u64 << 40,
            -1e6..1e9f64,
        )
            .prop_map(|(tempo, ramp, sample_rate, anchor_frame, anchor_tick)| {
                // A slowing ramp decays as T0·e^(r·c·n): keep the tempo
                // above 1 BPM over the span, |r| ≤ ln(T0)/(c·SPAN) at the
                // lowest rate. Slower, a frame moves the tick by less
                // than a float's step at a billion ticks.
                let ramp = if ramp < 0.0 {
                    let c = PPQ / (60.0 * 44_100.0);
                    ramp * libm::log(tempo) / (c * SPAN as f64)
                } else {
                    ramp
                };
                Transport {
                    tempo,
                    ramp,
                    sample_rate,
                    anchor_frame,
                    anchor_tick,
                    ..Transport::default()
                }
            })
    }

    proptest! {
        #[test]
        fn frame_to_tick_to_frame_is_within_one_frame(t in transport(), n in 0..SPAN) {
            let frame = t.anchor_frame + n;
            let back = t.frame_of(t.tick_at(frame));
            prop_assert!(back.abs_diff(frame) <= 1, "{frame} → {back}");
        }

        #[test]
        fn ticks_never_run_backwards(t in transport(), n in 0..SPAN, step in 1..4096u64) {
            let a = t.anchor_frame + n;
            prop_assert!(t.tick_at(a + step) >= t.tick_at(a));
        }

        #[test]
        fn frames_never_run_backwards(t in transport(), a in 0.0..1e6f64, b in 0.0..1e6f64) {
            let (lo, hi) = (a.min(b), a.max(b));
            prop_assert!(t.frame_of(t.anchor_tick + lo) <= t.frame_of(t.anchor_tick + hi));
        }

        #[test]
        fn position_ignores_where_blocks_start(t in transport(), n in 0..SPAN, block in 1..4096u64) {
            // The block start (`frame`) never enters the conversion.
            let frame = t.anchor_frame + n;
            let other = Transport { frame: frame - n % block, ..t };
            prop_assert_eq!(t.tick_at(frame).to_bits(), other.tick_at(frame).to_bits());
        }
    }
}

/// Where a sequencer is in the song (see [`crate::Module::section_at`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// The song's row that plays.
    pub row: u8,
    /// Sixteenths since it began, whatever the sequencer's rate.
    pub at: f64,
    /// The pattern the row gives the tracks without one of their own there.
    pub pattern: u8,
    /// The sequencer's steps since that pattern's loop would have begun.
    pub step: f64,
}

/// What a curve is drawn over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Over {
    /// The loop of a pattern, while its sequencer plays it.
    #[default]
    Pattern,
    /// The same, while the song's section gives it to every track.
    Shared,
    /// A section of the song.
    Section,
}
