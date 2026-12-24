//! Two sides that are one: a stereo effect behind a mono sound does the same
//! work twice. While both sides have had the same input since they were
//! reset, one computation serves both, bit for bit.

/// Whether the sides of an effect are the same. Until the first
/// [`Twins::reset`] they are taken to differ.
#[derive(Clone, Copy, Debug, Default)]
pub struct Twins(bool);

impl Twins {
    /// Both sides now have the same state.
    pub fn reset(&mut self) {
        self.0 = true;
    }

    /// Takes in the next block of both sides, and says whether the right one
    /// will be the left one again: then compute the left side alone, and copy
    /// its output and its state to the right. Once they differ they stay
    /// apart until the next reset.
    pub fn hold(&mut self, left: &[f32], right: &[f32]) -> bool {
        // By their bits: minus zero is not zero here.
        let same = |(l, r): (&f32, &f32)| l.to_bits() == r.to_bits();
        self.0 = self.0 && left.len() == right.len() && left.iter().zip(right).all(same);
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_are_twins_from_a_reset_until_they_first_differ() {
        let mut twins = Twins::default();
        assert!(!twins.hold(&[1.0], &[1.0]), "not reset yet");
        twins.reset();
        assert!(twins.hold(&[1.0, 0.0], &[1.0, 0.0]));
        assert!(twins.hold(&[f32::NAN], &[f32::NAN]));
        assert!(!twins.hold(&[0.0], &[-0.0]));
        assert!(!twins.hold(&[1.0], &[1.0]), "their pasts differ");
        twins.reset();
        assert!(twins.hold(&[1.0], &[1.0]));
        assert!(!twins.hold(&[1.0], &[1.0, 1.0]));
    }
}
