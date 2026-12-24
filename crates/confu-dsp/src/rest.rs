//! Rest: when a module may be skipped instead of processing silence.

/// Whether `state` is a fixed point of a silent frame: `frame` run on a
/// copy writes +0.0 and leaves the copy equal to `state`. Every later silent
/// frame then does the same, so skipping them is exact. For state that
/// settles somewhere other than zero (a held magnetization, a DC blocker
/// holding a constant input).
pub fn holds<S: Copy + PartialEq>(state: &S, frame: impl FnOnce(&mut S) -> f32) -> bool {
    let mut next = *state;
    frame(&mut next).to_bits() == 0 && next == *state
}

/// How long a circular buffer has taken in nothing but +0.0, told a block at
/// a time: looking at a block that sounds ends at its first sample, so the
/// loop that fills the buffer pays nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stillness {
    zeros: usize,
}

impl Stillness {
    /// The buffer was cleared.
    pub fn clear(&mut self) {
        self.zeros = usize::MAX;
    }

    /// Takes in the last `frames` samples written to `ring`, which end just
    /// before `write`.
    pub fn hear(&mut self, ring: &[f32], write: usize, frames: usize) {
        let zero = |x: &f32| x.to_bits() == 0;
        let newest = &ring[write.saturating_sub(frames)..write];
        let wrapped = frames.saturating_sub(write).min(ring.len() - write);
        let still =
            newest.iter().rev().all(zero) && ring[ring.len() - wrapped..].iter().rev().all(zero);
        self.zeros = if still {
            self.zeros.saturating_add(frames)
        } else {
            0
        };
    }

    /// Whether a buffer of `len` samples holds +0.0 throughout.
    pub fn fills(&self, len: usize) -> bool {
        self.zeros >= len
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saturate::DcBlocker;

    #[test]
    fn a_ring_is_still_once_zeros_have_filled_it() {
        let mut ring = [0.0; 8];
        let (mut write, mut still) = (0, Stillness::default());
        let mut play = |x: &[f32]| {
            for &x in x {
                ring[write] = x;
                write = (write + 1) % ring.len();
            }
            still.hear(&ring, write, x.len());
            let fills = still.fills(ring.len());
            assert!(!fills || ring.iter().all(|x| x.to_bits() == 0), "{ring:?}");
            fills
        };
        assert!(!play(&[0.0; 5]), "what it held before is unknown");
        assert!(play(&[0.0; 5]));
        // Across the end of the buffer, first and last in the block.
        assert!(!play(&[0.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
        assert!(!play(&[0.0; 7]));
        assert!(play(&[0.0; 7]));
        assert!(!play(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert!(!play(&[0.0; 6]));
        assert!(play(&[0.0; 6]));
        assert!(!play(&[-0.0]), "minus zero is not +0.0");
        still.clear();
        assert!(still.fills(usize::MAX));
    }

    #[test]
    fn a_dc_blocker_rests_on_a_held_input_once_its_output_is_zero() {
        let mut dc = DcBlocker::default();
        // A step it has fully blocked: input held, output snapped to zero.
        for _ in 0..200_000 {
            dc.tick(0.25);
        }
        assert!(!dc.is_silent());
        assert!(holds(&dc, |d| d.tick(0.25)));
        // A fresh step is not rest.
        assert!(!holds(&dc, |d| d.tick(0.5)));
    }
}
