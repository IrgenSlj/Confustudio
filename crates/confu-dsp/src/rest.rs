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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saturate::DcBlocker;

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
