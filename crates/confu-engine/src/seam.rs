//! A live edit without a click.
//!
//! An edit gives running modules other cables between two blocks: a pedal
//! comes or goes, a path grows later and the others wait for it. What such a
//! module hears jumps there. Its [`Seam`] carries the sound over until the new
//! cables bring all of theirs, then melts it away over [`MELT_MS`]: what the
//! old cable would bring now, so a wire put in between changes no bit, or
//! where the sound stood if its source is gone. A module that kept its cables
//! is never touched.
//!
//! A mixer without latency is mended where it sums, for its channels change
//! ports when a pedal makes a mono voice stereo; anything else where it
//! listens, so no echo of the jump stays in it.

use std::boxed::Box;
use std::vec::Vec;

use confu_sdk::{Module, ModuleKind, PortDescriptor, PortKind};

use crate::Slot;

/// How long a jump takes to melt away.
const MELT_MS: f32 = 3.0;

/// The mend of one slot: of its outputs or its inputs.
#[derive(Debug)]
pub(crate) struct Seam {
    /// Per port, the last sample before the edit; past the wait, the jump.
    held: Box<[f32]>,
    /// Per port, the slot and port it alone heard before, if that still runs
    /// ahead of it: this goes on in place of `held`.
    pub was: Box<[Option<(usize, usize)>]>,
    /// Frames until the new cables bring all of their sound.
    wait: usize,
    /// Frames since the edit.
    at: usize,
    melt: usize,
    /// It is on the outputs, not the inputs.
    pub sums: bool,
    /// What it mends. A control signal is a figure, a tempo or a place in the
    /// beat: it steps, for what lies between two of them is a third.
    ports: &'static [PortDescriptor],
    /// The slot has other cables than before the edit under way.
    pub due: bool,
}

impl Seam {
    /// A seam at rest for `module`. Allocates.
    pub fn new(module: &dyn Module, sample_rate: f32) -> Self {
        let d = module.descriptor();
        let sums = d.kind == ModuleKind::Mixer && module.latency_frames() == 0;
        let ports = if sums { d.outputs } else { d.inputs };
        let melt = ((MELT_MS * 0.001 * sample_rate) as usize).max(1);
        Self {
            held: std::vec![0.0; ports.len()].into(),
            was: std::vec![None; ports.len()].into(),
            wait: 0,
            at: melt,
            melt,
            sums,
            ports,
            due: false,
        }
    }

    /// Whether there is nothing to mend.
    pub fn rests(&self) -> bool {
        self.at >= self.wait + self.melt
    }

    /// Forgets the edit: a reset leaves nothing to carry over.
    pub fn clear(&mut self) {
        (self.wait, self.at) = (0, self.melt);
    }

    /// An edit cut `ports` after their frame `last`; the new sound is whole
    /// `wait` frames on.
    fn open(&mut self, ports: &[Vec<f32>], last: usize, wait: usize) {
        for (held, port) in self.held.iter_mut().zip(ports) {
            *held = port[last];
        }
        self.wait = wait.max(self.wait.saturating_sub(self.at));
        self.at = 0;
    }

    /// Mends `n` frames of `ports`, whose old sources are in `slots`; nothing
    /// to do at rest.
    pub fn mend(&mut self, ports: &mut [Vec<f32>], slots: &[Option<Slot>], n: usize) {
        if self.rests() {
            return;
        }
        let melt = self.melt as f32;
        let left = |t: f32| 1.0 - t * t * (3.0 - 2.0 * t);
        let audio = |d: &PortDescriptor| d.kind == PortKind::Audio;
        let all = self.held.iter_mut().zip(&self.was).zip(ports);
        let mended = self.ports.iter().zip(all).filter(|(d, _)| audio(d));
        for (_, ((held, was), port)) in mended {
            let was = was.and_then(|(slot, port)| Some(&slots[slot].as_ref()?.outputs[port]));
            if let Some(was) = was {
                for (at, (x, was)) in (self.at..).zip(port[..n].iter_mut().zip(was)) {
                    let t = at.saturating_sub(self.wait) as f32 / melt;
                    if t >= 1.0 {
                        break;
                    }
                    *x = if t > 0.0 {
                        *x + (was - *x) * left(t)
                    } else {
                        *was
                    };
                }
                continue;
            }
            for (at, x) in (self.at..).zip(&mut port[..n]) {
                if at < self.wait {
                    *x = *held;
                    continue;
                }
                if at == self.wait {
                    *held -= *x;
                }
                let t = (at - self.wait) as f32 / melt;
                if t >= 1.0 {
                    break;
                }
                *x += *held * left(t);
            }
        }
        self.at += n;
    }
}

impl Slot {
    /// Mends the slot after an edit; see [`Seam::open`].
    pub(crate) fn sew(&mut self, last: usize, wait: usize) {
        let ports = if self.seam.sums {
            &self.outputs
        } else {
            &self.inputs
        };
        self.seam.open(ports, last, wait);
    }

    /// Mends what it hears, once that is gathered; whether it did.
    pub(crate) fn mend_inputs(&mut self, slots: &[Option<Slot>], n: usize) -> bool {
        if self.seam.rests() || self.seam.sums {
            return false;
        }
        self.seam.mend(&mut self.inputs, slots, n);
        self.still = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: PortDescriptor = PortDescriptor {
        id: "l",
        name: "Left",
        kind: PortKind::Audio,
        channels: 1,
    };

    /// A seam opened on a sound that stood at 1, over one that stands at
    /// `new` once `wait` frames of silence are past, in blocks of `block`.
    fn mended(new: f32, wait: usize, block: usize) -> Vec<f32> {
        let mut seam = Seam {
            held: std::vec![0.0].into(),
            was: std::vec![None].into(),
            wait: 0,
            at: 100,
            melt: 100,
            sums: true,
            ports: &[SIDE],
            due: false,
        };
        seam.open(&[std::vec![0.5, 1.0]], 1, wait);
        let mut heard = Vec::new();
        while heard.len() < 400 {
            let sound = |k| if heard.len() + k < wait { 0.0 } else { new };
            let mut ports = [(0..block).map(sound).collect::<Vec<_>>()];
            seam.mend(&mut ports, &[], block);
            heard.extend_from_slice(&ports[0]);
        }
        assert!(seam.rests());
        heard.truncate(400);
        heard
    }

    #[test]
    fn a_jump_melts_away_and_a_wait_is_bridged() {
        let heard = mended(-1.0, 40, 400);
        assert!(heard[..=40].iter().all(|x| *x == 1.0));
        assert!(heard.windows(2).all(|w| (w[1] - w[0]).abs() < 0.04));
        assert!(heard[140..].iter().all(|x| *x == -1.0));
    }

    /// Half way from no tempo to 120 lies a tempo nobody plays.
    #[test]
    fn a_control_steps_beside_a_sound_that_melts() {
        const TEMPO: PortDescriptor = PortDescriptor {
            kind: PortKind::Control,
            ..SIDE
        };
        let mut seam = Seam {
            held: std::vec![0.0; 2].into(),
            was: std::vec![None; 2].into(),
            wait: 0,
            at: 100,
            melt: 100,
            sums: false,
            ports: &[SIDE, TEMPO],
            due: false,
        };
        seam.open(&[std::vec![0.0], std::vec![0.0]], 0, 10);
        let mut ports = [std::vec![1.0; 128], std::vec![120.0; 128]];
        seam.mend(&mut ports, &[], 128);
        assert!(ports[0][60] > 0.0 && ports[0][60] < 1.0);
        assert!(ports[1].iter().all(|x| *x == 120.0));
    }

    #[test]
    fn a_seam_is_the_same_at_any_block_size() {
        for wait in [0, 40, 130] {
            let whole = mended(-0.3, wait, 400);
            for block in [1, 7, 64, 128] {
                assert_eq!(mended(-0.3, wait, block), whole, "{wait}, {block}");
            }
        }
    }
}
