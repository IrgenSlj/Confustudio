//! Named taps (B4): copies of the sound at chosen places of the graph, for
//! stems, recording and tests. An engine nobody taps does nothing for them.

use confu_sdk::{TapPoint, Taps};

use crate::Engine;

/// The places a host listens to and what they played since it last read.
pub(crate) struct Listeners {
    /// `None` once a switch took the module away: silent from there.
    points: Vec<(Option<TapPoint>, [Vec<f32>; 2])>,
    /// Frames heard, the same for every place.
    frames: usize,
    room: usize,
}

/// What one place played: [`Engine::tapped`].
#[derive(Clone, Copy, Debug)]
pub struct Tapped<'a> {
    /// Left side, or a mono module's one output.
    pub left: &'a [f32],
    /// Right side, or a mono module's one output.
    pub right: &'a [f32],
    /// Frames this sound runs behind the sequencers' clock. Places differ:
    /// line them up by it before adding or comparing them.
    pub late: usize,
}

impl Listeners {
    /// Keeps the block the module in `slot` just played.
    pub(crate) fn hear(
        &mut self,
        slot: usize,
        outputs: &[Vec<f32>],
        taps: Option<&Taps>,
        n: usize,
    ) {
        let (from, n) = (self.frames, n.min(self.room - self.frames));
        for (point, sides) in &mut self.points {
            let Some(point) = point.filter(|p| p.slot == slot) else {
                continue;
            };
            let sound: Option<[&[f32]; 2]> = match point.channel {
                Some(channel) => taps.and_then(|t| t.read(channel)),
                None => (outputs.first()).map(|l| [&l[..], outputs.get(1).unwrap_or(l)]),
            };
            for (side, sound) in sides.iter_mut().zip(sound.into_iter().flatten()) {
                side[from..from + n].copy_from_slice(&sound[..n]);
            }
        }
    }

    /// Every place has heard a block of `n` frames.
    pub(crate) fn advance(&mut self, n: usize) {
        self.frames = (self.frames + n).min(self.room);
    }

    /// Stays with each module where a switch moved it, or lets it go.
    pub(crate) fn follow(&mut self, to: impl Fn(usize) -> Option<usize>) {
        for (point, _) in &mut self.points {
            *point = point.and_then(|p| {
                Some(TapPoint {
                    slot: to(p.slot)?,
                    ..p
                })
            });
        }
    }
}

impl Engine {
    /// Listens at `points` from the next block on, in place of those
    /// before, with room for `frames` until [`Engine::clear_taps`]; what
    /// comes after is not kept. A place that does not exist is silent, and
    /// a new song ends them all. Allocates: never from the audio thread.
    pub fn tap(&mut self, points: &[TapPoint], frames: usize) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(room) = slot.as_mut().and_then(|s| s.module.taps()) else {
                continue;
            };
            let mut channels = Vec::new();
            for channel in (points.iter()).filter_map(|p| p.channel.filter(|_| p.slot == i)) {
                if !channels.contains(&channel) {
                    channels.push(channel);
                }
            }
            *room = (!channels.is_empty()).then(|| Box::new(Taps::new(channels, self.max_block)));
        }
        self.listeners = (!points.is_empty()).then(|| {
            let side = || vec![0.0; frames];
            Box::new(Listeners {
                points: (points.iter())
                    .map(|&point| (Some(point), [side(), side()]))
                    .collect(),
                frames: 0,
                room: frames,
            })
        });
    }

    /// What the point `index` of [`Engine::tap`] played since the taps were
    /// last cleared.
    pub fn tapped(&self, index: usize) -> Option<Tapped<'_>> {
        let listeners = self.listeners.as_ref()?;
        let (point, [left, right]) = listeners.points.get(index)?;
        let n = listeners.frames;
        Some(Tapped {
            left: &left[..n],
            right: &right[..n],
            late: point.map_or(0, |p| self.arrival.get(p.slot).copied().unwrap_or(0)),
        })
    }

    /// Makes room again, forgetting what was heard. Does not allocate.
    pub fn clear_taps(&mut self) {
        if let Some(listeners) = &mut self.listeners {
            let n = core::mem::take(&mut listeners.frames);
            for side in listeners.points.iter_mut().flat_map(|(_, sides)| sides) {
                side[..n].fill(0.0);
            }
        }
    }
}
