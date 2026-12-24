//! A track of one song put into another, or on its own.
//!
//! What makes its sound comes along: the instrument, its pedals, the
//! modulators that hear it, every setting of theirs, and the sound its
//! sampler plays with the recordings that is cut from. What belongs to the
//! song stays there: steps, scenes, the mixer channel, a pedal's key,
//! and the MIDI channel and input of the player's own setup.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::command::Command;
use crate::edit::TopologyEdit;
use crate::modulators::Modulator;
use crate::project::{Project, TRACK_NAME, Track};
use crate::topology::{Block, BlockId, Voice};

impl Project {
    /// `name` as far as a track's goes, or numbered after it when a track
    /// has that.
    pub fn free_track_name(&self, name: &str) -> String {
        let taken = |n: &str| self.tracks().iter().any(|t| t.name == n);
        let short: String = name.chars().take(TRACK_NAME).collect();
        let mut named = short.trim_end().to_owned();
        for n in 2.. {
            if !taken(&named) {
                break;
            }
            let ending = format!(" {n}");
            let keep = TRACK_NAME.saturating_sub(ending.len());
            named = name.chars().take(keep).collect::<String>() + &ending;
        }
        named
    }

    /// The edit that adds `track` of the song `from` to this one, last, on
    /// the first free mixer channel; and the new track's ID. None when every
    /// channel is taken, there is no room for its sound or `from` has no such
    /// track.
    pub fn graft(&self, from: &Self, track: BlockId) -> Option<(Command, BlockId)> {
        let channel = self.free_channel()?;
        let track = from.tracks().iter().find(|t| t.seq == track)?;
        let topology = from.topology();
        let voice = topology.voice(track.target)?;
        let heard: Vec<&Modulator> = (topology.modulators.iter())
            .filter(|m| m.track == track.seq)
            .collect();
        let mut ids = self.fresh_ids();
        let seq = ids.next()?;
        // A pedal this build does not know cannot be added by hand.
        let blocks = (core::iter::once(&voice.instrument).chain(&voice.effects))
            .chain(heard.iter().map(|m| &m.block))
            .filter(|b| !b.is_missing());
        let new: BTreeMap<BlockId, BlockId> = blocks.map(|b| b.id).zip(ids).collect();
        let moved = |block: &Block| {
            Some(Block {
                id: *new.get(&block.id)?,
                key: None,
                ..*block
            })
        };
        let instrument = moved(&voice.instrument)?;
        let target = instrument.id;
        let mut commands = Vec::from([Command::Topology(TopologyEdit::InsertTrack {
            index: self.tracks().len(),
            track: Box::new(Track {
                name: self.free_track_name(&track.name),
                seq,
                target,
                midi_channel: None,
                input: None,
                ..track.clone()
            }),
            voice: Some(Voice {
                channel,
                instrument,
                effects: voice.effects.iter().filter_map(moved).collect(),
                group: None,
            }),
        })]);
        for modulator in heard {
            commands.push(Command::Topology(TopologyEdit::AddModulator(Modulator {
                block: moved(&modulator.block)?,
                track: seq,
                shape: modulator.shape.clone(),
            })));
        }
        for (old, &block) in &new {
            for (id, &value) in from.params().get(old).into_iter().flatten() {
                commands.push(Command::SetParam {
                    block,
                    id: id.clone(),
                    value: Some(value),
                });
            }
        }
        commands.extend(self.adopt(from, track.target, target)?);
        for route in &topology.routes {
            if let (Some(&from), Some(&to)) = (new.get(&route.from), new.get(&route.to)) {
                commands.push(Command::SetRoute {
                    from,
                    output: route.output,
                    to,
                    param: route.param.clone(),
                    amount: Some(route.amount),
                });
            }
        }
        Some((Command::Batch(commands), seq))
    }

    /// A song of nothing but `track` of this one, without its steps. None
    /// when there is no such track.
    pub fn alone(&self, track: BlockId) -> Option<Self> {
        let mut song = Self::factory();
        let first: Vec<_> = (song.tracks().iter()).map(|t| (t.seq, t.target)).collect();
        let (command, _) = song.graft(self, track)?;
        command.apply(&mut song).ok()?;
        for (seq, instrument) in first {
            for edit in [
                TopologyEdit::RemoveTrack(seq),
                TopologyEdit::RemoveVoice(instrument),
            ] {
                Command::Topology(edit).apply(&mut song).ok()?;
            }
        }
        let name = self.tracks().iter().find(|t| t.seq == track)?.name.clone();
        let seq = song.tracks()[0].seq;
        let rename = Command::SetTrackName { track: seq, name };
        rename.apply(&mut song).ok()?;
        Some(song)
    }
}
