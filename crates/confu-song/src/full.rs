//! A full track to test with: the factory groove grown into a song of five
//! sections, with an acid line, a pad and a piano on channels of their own.
//! Not a preset: it plays every kind of track at once, ready on load.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::command::Command;
use crate::edit::TopologyEdit;
use crate::layout::Slot;
use crate::project::{PatternId, Project, Row, Step, Steps, Track, TrackKind};
use crate::topology::{Block, BlockId, Voice};

/// The sections, in bank order, and the bars each plays in the song.
const SECTIONS: [(&str, u32); 5] = [
    ("Intro", 4),
    ("Groove", 8),
    ("Acid", 8),
    ("Break", 4),
    ("Drop", 8),
];
/// A new instrument: module, track name, root in octaves from C4 (A, the
/// factory's key), gate in steps, and its channel's gain and reverb send.
type Added = (&'static str, &'static str, f64, f64, f64, f64);
const ADDED: [Added; 3] = [
    ("confu.acid", "Acid", -2.25, 0.5, -5.0, 0.0),
    ("confu.poly", "Pad", -1.25, 0.9, -14.0, 0.2),
    ("confu.piano", "Piano", -0.25, 0.75, 0.0, 0.12),
];
/// A, F, C and G: a bar each, as notes above A and the chord over them.
const CHORDS: [(i32, [i32; 2]); 4] = [(0, [3, 7]), (-4, [4, 7]), (3, [4, 7]), (-2, [4, 7])];

impl Project {
    /// The full track (see the module docs).
    pub fn full_track() -> Self {
        let mut project = Self::factory();
        project.songs[0].name = "Full track".to_owned();
        let added: Vec<BlockId> = ADDED.iter().map(|a| project.add(*a)).collect();
        let [acid, pad, piano] = [added[0], added[1], added[2]];
        let id = |name: &str| (project.tracks.iter().find(|t| t.name == name)).map(|t| t.seq);
        let factory = ["Kick", "Snare", "Clap", "Open", "Bass", "Lead"].map(id);
        let [kick, snare, clap, open, bass, lead] =
            factory.map(|id| id.expect("the factory's tracks"));
        // Every section starts as the groove, then drops or adds parts.
        let groove = PatternId(0);
        for (at, (name, _)) in SECTIONS.iter().enumerate().skip(1) {
            let copy = Command::AddPattern {
                pattern: PatternId(at as u32),
                name: (*name).to_owned(),
                copy: Some(groove),
                at,
            };
            copy.apply(&mut project).expect("a fresh pattern");
        }
        project.patterns[0].name = SECTIONS[0].0.to_owned();
        let [intro, groove, acid_part, broken, drop] = [0, 1, 2, 3, 4].map(PatternId);
        let mut set = |track, pattern, length, steps: Steps| {
            let pattern = project.patterns.iter_mut().find(|p| p.id == pattern);
            let sequence = pattern.and_then(|p| p.tracks.get_mut(&track));
            let sequence = sequence.expect("every pattern plays every track");
            sequence.length = length;
            sequence.steps = steps;
        };
        let silent = Steps::default;
        for track in [snare, clap, open, bass, lead] {
            set(track, intro, 16, silent());
        }
        set(piano, intro, 64, chords(&[0], 0.6, 15.0));
        set(pad, groove, 64, chords(&[0], 0.5, 15.5));
        set(lead, acid_part, 16, silent());
        set(acid, acid_part, 16, line());
        for track in [kick, snare, clap] {
            set(track, broken, 16, silent());
        }
        set(pad, broken, 64, chords(&[0], 0.55, 15.5));
        set(piano, broken, 64, chords(&[0, 6, 10], 0.55, 2.0));
        set(acid, drop, 16, line());
        set(pad, drop, 64, chords(&[0], 0.5, 15.5));
        set(piano, drop, 64, chords(&[2, 6, 10, 14], 0.5, 1.0));
        let rows = SECTIONS.iter().zip(0..);
        let rows = rows.map(|(&(_, bars), id)| Row {
            pattern: PatternId(id),
            bars,
            signature: None,
        });
        project.songs[0].rows = rows.collect();
        project
    }

    /// Adds a track on its own voice and the next free channel; its ID.
    fn add(&mut self, (module, name, root, gate, gain, reverb): Added) -> BlockId {
        let channel = self.free_channel().expect("a free channel");
        let mut ids = self.fresh_ids();
        let (seq, instrument) = (ids.next(), ids.next());
        let (Some(seq), Some(instrument)) = (seq, instrument) else {
            unreachable!("a fresh song has IDs to spare");
        };
        let kind = TrackKind::Melodic {
            root,
            rows: (0..25).map(f64::from).collect(),
            gate,
        };
        let track = Track::empty(seq, name.to_owned(), instrument, kind);
        let mut commands = vec![Command::Topology(TopologyEdit::InsertTrack {
            index: self.tracks.len(),
            track: Box::new(track),
            voice: Some(Voice {
                channel,
                instrument: Block::new(instrument, module),
                effects: Vec::new(),
                group: None,
            }),
        })];
        let ch = channel + 1;
        let mix = [
            (format!("ch{ch}_gain"), gain),
            (format!("ch{ch}_send_b"), reverb),
        ];
        for (id, value) in mix {
            let block = Slot::MIXER;
            commands.push(Command::SetParam {
                block,
                id,
                value: Some(value),
            });
        }
        if module == "confu.acid" {
            let id = String::from("voicing");
            commands.push(Command::SetParam {
                block: instrument,
                id,
                value: Some(1.0),
            });
        }
        Command::Batch(commands)
            .apply(self)
            .expect("the track fits");
        seq
    }
}

/// An acid line over one bar, accents on the off notes.
fn line() -> Steps {
    const LINE: [Option<i32>; 16] = [
        Some(0),
        Some(0),
        Some(12),
        None,
        Some(3),
        Some(0),
        Some(10),
        None,
        Some(0),
        Some(7),
        Some(0),
        Some(12),
        Some(5),
        None,
        Some(3),
        Some(0),
    ];
    let mut steps = Steps::default();
    for (i, (step, note)) in steps.iter_mut().zip(LINE).enumerate() {
        *step = note.map(|n| Step {
            accent: matches!(i, 2 | 6 | 11),
            ..Step::on_note(0.8, n)
        });
    }
    steps
}

/// The four chords over four bars, struck at `at` in each bar, each
/// held `length` steps.
fn chords(at: &[usize], velocity: f64, length: f64) -> Steps {
    let mut steps = Steps::default();
    for (bar, (note, chord)) in CHORDS.iter().enumerate() {
        for &i in at {
            steps[bar * 16 + i] = Some(Step {
                chord: chord.to_vec(),
                length: Some(length),
                ..Step::on_note(velocity, *note)
            });
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::{Cue, compile};
    use confu_engine::{Engine, Patch, status::Playheads};
    use confu_modules::MODULES;

    #[test]
    fn the_full_track_reads_back_and_plays_every_section() {
        let project = Project::full_track();
        let back = Project::from_json(&project.to_json()).expect("it reads back");
        assert_eq!(back, project);
        assert_eq!(project.tracks.len(), 10, "every mixer channel plays");
        let names: Vec<_> = project.patterns.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, SECTIONS.map(|(name, _)| name));
        let bars: u32 = project.songs[0].rows.iter().map(|r| r.bars).sum();
        assert_eq!(bars, 32);
        let compiled = compile(&project, Cue::arrangement(&project));
        let patch = Patch::from_json(&compiled.to_json(), &MODULES).unwrap();
        let mut engine = Engine::with_patch(&MODULES, 8_000.0, 128, &patch);
        let mut output_l = [0.0; 128];
        let mut output_r = [0.0; 128];
        let mut heads = Playheads::default();
        engine.play();
        let frames_per_bar = 8_000.0 * 4.0 * 60.0 / project.songs[0].tempo;
        let mut bar = 0;
        for (i, (_, bars)) in SECTIONS.into_iter().enumerate() {
            let frame = ((f64::from(bar) + 0.5) * frames_per_bar).round() as u64;
            while engine.frame() < frame {
                engine.process(&mut output_l, &mut output_r);
            }
            engine.playheads(&mut heads);
            assert_eq!(heads.as_slice().len(), project.tracks.len());
            assert!(
                heads
                    .as_slice()
                    .iter()
                    .all(|head| usize::from(head.pattern) == i)
            );
            bar += bars;
        }
    }
}
