//! Musical time as the engine reports it to modules.

/// Ticks per quarter note.
pub const PPQ: f64 = 960.0;

/// The transport state for one block.
///
/// Time is anchored: `anchor_tick` was the musical position at engine frame
/// `anchor_frame`, and tempo has been constant since. Converting through the
/// anchor (instead of accumulating ticks per block) makes every tick ↔ frame
/// conversion independent of how the host slices blocks, so renders are
/// bit-identical at any block size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// `true` while playing.
    pub playing: bool,
    /// Beats per minute.
    pub tempo: f64,
    /// Samples per second.
    pub sample_rate: f64,
    /// Engine frame at the start of this block.
    pub frame: u64,
    /// Frame at which `anchor_tick` held.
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
            sample_rate: 48_000.0,
            frame: 0,
            anchor_frame: 0,
            anchor_tick: 0.0,
            restarted: false,
        }
    }
}

impl Transport {
    /// Ticks per frame at the current tempo.
    pub fn ticks_per_frame(&self) -> f64 {
        self.tempo * PPQ / (60.0 * self.sample_rate)
    }

    /// Musical position at an engine frame.
    pub fn tick_at(&self, frame: u64) -> f64 {
        self.anchor_tick + (frame as f64 - self.anchor_frame as f64) * self.ticks_per_frame()
    }

    /// First engine frame at or after `tick`, clamped to the frame range.
    pub fn frame_of(&self, tick: f64) -> u64 {
        let frames = (tick - self.anchor_tick) / self.ticks_per_frame();
        if frames <= 0.0 {
            self.anchor_frame
        } else {
            self.anchor_frame.saturating_add(libm::ceil(frames) as u64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
