//! The trailer: the one song the studio brings along, which shows the most
//! it can do today. The factory's groove grown into a whole track, with
//! every instrument, groups, pedals, returns, modulators, scenes and
//! automation.
//!
//! It is made only of [`Command`]s, so everything in it can be made by hand
//! too. A test names each instrument, pedal and kind of edit and fails while
//! the trailer leaves one out without a reason: a new one gets its place
//! here (`crates/confu-app/tests/app/trailer.rs`).

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use confu_sdk::Signature;

use crate::automation::{Breakpoint, Lane};
use crate::command::Command;
use crate::edit::TopologyEdit;
use crate::key::KeySource;
use crate::layout::Slot;
use crate::modulators::Modulator;
use crate::project::{FILL, PatternId, Project, Row, SongId, Step, Steps, Track, TrackKind};
use crate::project::{descriptor, registered};
use crate::scale::{Scale, Shape};
use crate::stick::{Push, Stick};
use crate::topology::{Block, BlockId, Chain, Voice};

mod notes;
mod sections;
mod sound;

/// The song's place in its project.
const SONG: SongId = SongId(0);

/// The sections, in bank and song order, and the bars each plays.
const SECTIONS: [(&str, u32); 13] = [
    ("Intro", 4),
    ("Pulse", 4),
    ("Groove", 8),
    ("Lift", 8),
    ("Acid", 8),
    ("Build", 4),
    ("Drop", 8),
    ("Break", 8),
    ("Solo", 8),
    ("Stop", 1),
    ("Drop 2", 16),
    ("Outro", 4),
    ("End", 4),
];
/// The section of half a bar: everything stops before the second drop.
const STOP: usize = 9;

impl Project {
    /// The trailer (see the module docs).
    pub fn trailer() -> Self {
        let mut making = Making(Self::factory());
        making.sound();
        making.sections();
        making.0
    }
}

/// The trailer while it is made.
struct Making(Project);

impl Making {
    fn run(&mut self, command: Command) {
        let done = command.apply(&mut self.0);
        done.expect("the trailer makes only edits that hold");
    }

    fn edit(&mut self, edit: TopologyEdit) {
        self.run(Command::Topology(edit));
    }

    /// The track of this name.
    fn track(&self, name: &str) -> &Track {
        let mut tracks = self.0.tracks.iter();
        tracks.find(|t| t.name == name).expect("a track of ours")
    }

    /// Its sequencer, which is the track's ID.
    fn seq(&self, name: &str) -> BlockId {
        self.track(name).seq
    }

    /// Its instrument.
    fn voice(&self, name: &str) -> BlockId {
        self.track(name).target
    }

    fn fresh(&self) -> BlockId {
        self.0.fresh_ids().next().expect("IDs to spare")
    }

    fn set(&mut self, block: BlockId, values: &[(&str, f64)]) {
        for &(id, value) in values {
            self.run(Command::SetParam {
                block,
                id: id.to_owned(),
                value: Some(value),
            });
        }
    }

    /// Sets a track's mixer channel, by what comes after `ch1_`.
    fn mix(&mut self, name: &str, values: &[(&str, f64)]) {
        let voice = self.0.topology.voice(self.voice(name));
        let channel = voice.expect("a voice of its own").channel + 1;
        for &(id, value) in values {
            self.set(Slot::MIXER, &[(&format!("ch{channel}_{id}"), value)]);
        }
    }

    /// Puts a pedal at the end of a chain, or before its last ones.
    fn pedal(
        &mut self,
        chain: Chain,
        before: usize,
        module: &str,
        values: &[(&str, f64)],
    ) -> BlockId {
        let id = self.fresh();
        let module = registered(module).expect("a pedal of ours").id;
        let index = self.0.topology.chain(chain).map_or(0, |c| c.len()) - before;
        let block = Block::new(id, module);
        self.edit(TopologyEdit::InsertBlock {
            chain,
            index,
            block,
        });
        self.set(id, values);
        id
    }

    /// Adds a track on a voice and a mixer channel of its own.
    fn add(&mut self, index: usize, name: &str, module: &str, kind: TrackKind) {
        let channel = self.0.free_channel().expect("a free channel");
        let mut ids = self.0.fresh_ids();
        let (Some(seq), Some(instrument)) = (ids.next(), ids.next()) else {
            unreachable!("IDs to spare");
        };
        let module = registered(module).expect("an instrument of ours").id;
        let track = Track::empty(seq, name.to_owned(), instrument, kind);
        self.edit(TopologyEdit::InsertTrack {
            index,
            track: Box::new(track),
            voice: Some(Voice {
                channel,
                instrument: Block::new(instrument, module),
                effects: Vec::new(),
                group: None,
            }),
        });
    }

    /// What a track plays in a section, over so many bars.
    fn play(&mut self, section: usize, name: &str, bars: u32, steps: Steps) {
        let (track, pattern) = (self.seq(name), PatternId(section as u32));
        self.run(Command::SetSteps {
            track,
            pattern,
            steps,
        });
        self.length(section, name, bars * notes::BAR as u32);
    }

    fn length(&mut self, section: usize, name: &str, length: u32) {
        self.run(Command::SetLength {
            track: self.seq(name),
            pattern: PatternId(section as u32),
            length,
        });
    }

    /// Changes one step that already plays.
    fn step(&mut self, section: usize, name: &str, step: usize, change: impl FnOnce(&mut Step)) {
        let (track, pattern) = (self.seq(name), PatternId(section as u32));
        let sequence = self.0.sequence(track, pattern).expect("every track plays");
        let mut value = sequence.steps[step].clone().expect("a step that plays");
        change(&mut value);
        self.run(Command::SetStep {
            track,
            pattern,
            step,
            value: Some(value),
        });
    }

    /// Draws a track's automation in a section: params and their curves
    /// ([`curve`]), in each param's own unit.
    fn draw(&mut self, section: usize, name: &str, lanes: &[(&str, &str)]) {
        let (owner, of) = (self.seq(name), self.track(name).target_type);
        self.lanes(section, owner, of, lanes);
    }

    /// The same for the master's Punch FX.
    fn punch(&mut self, section: usize, lanes: &[(&str, &str)]) {
        self.lanes(section, Slot::PUNCH, "confu.punch", lanes);
    }

    fn lanes(&mut self, section: usize, track: BlockId, of: &str, lanes: &[(&str, &str)]) {
        let d = descriptor(of).expect("a module of ours");
        let lanes = lanes.iter().map(|&(id, text)| {
            let param = &d.params[d.param_index(id).expect("a param of ours")];
            let mut points = curve(text);
            for point in &mut points {
                point.value = f64::from(param.to_normalized(point.value as f32));
            }
            let param = id.to_owned();
            Lane { param, points }
        });
        self.run(Command::SetLanes {
            track,
            pattern: PatternId(section as u32),
            lanes: lanes.collect(),
        });
    }

    /// Holds FILL for every track where its curve is up.
    fn fill(&mut self, section: usize, text: &str) {
        self.run(Command::SetLanes {
            track: Slot::MIXER,
            pattern: PatternId(section as u32),
            lanes: vec![Lane {
                param: FILL.to_owned(),
                points: curve(text),
            }],
        });
    }
}

/// A curve as text: `where:value` a point, with `~bend` where the line from
/// it bends.
fn curve(text: &str) -> Vec<Breakpoint> {
    let number = |text: &str| text.parse().expect("a number of ours");
    let points = text.split_whitespace().map(|point| {
        let (at, value) = point.split_once(':').expect("a point of ours");
        let (value, tension) = value.split_once('~').unwrap_or((value, "0"));
        Breakpoint {
            at: number(at),
            value: number(value),
            tension: number(tension),
        }
    });
    points.collect()
}

#[cfg(test)]
mod tests;
