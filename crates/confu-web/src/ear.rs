//! What the device's input brings, on its way into the engine.

/// A block of it. Nothing stays from one block to the next but the level it
/// stood at: an input pulled out fades within a block.
pub(crate) struct Ear {
    sides: [Vec<f32>; 2],
    /// How many sides the worklet wrote for the next block.
    written: u32,
    last: [f32; 2],
}

impl Ear {
    /// Room for blocks of `block` frames. Allocates.
    pub fn new(block: usize) -> Self {
        Self {
            sides: [(); 2].map(|()| vec![0.0; block]),
            written: 0,
            last: [0.0; 2],
        }
    }

    /// Where the samples of `side` go.
    pub fn side(&mut self, side: usize) -> Option<&mut [f32]> {
        self.sides.get_mut(side).map(Vec::as_mut_slice)
    }

    /// The next block hears that many sides.
    pub fn hear(&mut self, sides: u32) {
        self.written = sides;
    }

    /// The `n` frames the engine hears next, if there is a sound in them.
    pub fn block(&mut self, n: usize) -> Option<[&[f32]; 2]> {
        let [left, right] = self.sides.each_mut().map(|side| &mut side[..n]);
        match core::mem::take(&mut self.written) {
            0 if self.last == [0.0; 2] => return None,
            0 => {
                for (side, last) in [&mut *left, &mut *right].into_iter().zip(self.last) {
                    for (i, x) in side.iter_mut().enumerate() {
                        *x = last * (1.0 - (i + 1) as f32 / n as f32);
                    }
                }
            }
            1 => right.copy_from_slice(left),
            _ => {}
        }
        self.last = [&*left, &*right].map(|side| side.last().copied().unwrap_or(0.0));
        Some([left, right])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_side_is_heard_on_both_and_one_pulled_out_fades() {
        let mut ear = Ear::new(4);
        assert_eq!(ear.block(4), None, "nobody there");
        ear.side(0).unwrap().fill(0.5);
        ear.side(1).unwrap().fill(-1.0);
        ear.hear(2);
        assert_eq!(ear.block(3), Some([&[0.5; 3][..], &[-1.0; 3]]));
        ear.hear(1);
        assert_eq!(ear.block(4), Some([&[0.5; 4][..]; 2]));
        let fade = [0.375, 0.25, 0.125, 0.0];
        assert_eq!(ear.block(4), Some([&fade[..]; 2]));
        assert_eq!(ear.block(4), None);
        assert!(ear.side(2).is_none());
    }
}
