//! The start track: a small warm dub house loop, eight bars at 118, for a
//! hand's first Play and first changes. START OVER opens it.

use super::notes::{BAR, drum, held, line};
use super::*;

/// Its two patterns, four bars each.
const PATTERNS: [&str; 2] = ["Dub", "Tune"];

/// A chord: its lowest note in semitones above A, and the notes over that.
type Chord = (i32, [i32; 4]);
const AM9: Chord = (0, [3, 7, 10, 14]);
const FMAJ9: Chord = (-4, [4, 7, 11, 14]);
const EM7: Chord = (-5, [3, 7, 10, 17]);
/// The chords of each pattern's bars.
const CHORDS: [[Chord; 4]; 2] = [[AM9, AM9, FMAJ9, FMAJ9], [AM9, AM9, FMAJ9, EM7]];
/// Where each bar strikes its chord: the echoes fill the rest.
const STRIKES: [(usize, f64); 2] = [(3, 0.8), (10, 0.5)];

const BASS: [[&str; 4]; 2] = [
    [
        "0 . . . . . 0 . . . 7 . . 10 . .",
        "0 . . . . . 0 . . . 12 . . 7 . .",
        "-4 . . . . . -4 . . . 3 . . 0 . .",
        "-4 . . . . . -4 . . . 8 . . 3 . .",
    ],
    [
        "0 . . . . . 0 . . . 7 . . 10 . .",
        "0 . . . . . 0 . . . 12 . . 7 . .",
        "-4 . . . . . -4 . . . 3 . . 0 . .",
        "-5 . . . . . -5 . . . 2 . -2 . . .",
    ],
];
/// The tune: `(step, note, length)`.
const TUNE: [(usize, i32, f64); 6] = [
    (6, 7, 2.0),
    (10, 10, 3.0),
    (16, 12, 6.0),
    (38, 7, 2.0),
    (42, 3, 3.0),
    (48, 2, 7.0),
];

impl Project {
    /// The start track (see the module docs).
    pub fn start() -> Self {
        let mut making = Making(Self::factory());
        making.start_sound();
        making.start_room();
        making.start_notes();
        making.0
    }
}

impl Making {
    fn start_sound(&mut self) {
        self.run(Command::RenameSong {
            song: SONG,
            name: "Start".to_owned(),
        });
        self.run(Command::SetTempo {
            song: SONG,
            tempo: 118.0,
        });
        self.run(Command::SetSwing {
            song: SONG,
            swing: 0.12,
        });
        self.run(Command::SetScale {
            song: SONG,
            scale: Some(Scale {
                key: 9,
                shape: Shape::Minor,
            }),
        });
        self.edit(TopologyEdit::RemoveTrack(self.seq("Snare")));
        let chords = TrackKind::Melodic {
            root: -0.25,
            rows: (0..25).map(f64::from).collect(),
            gate: 0.5,
        };
        self.add(5, "Chords", "confu.poly", chords);
        self.set(
            self.voice("Kick"),
            &[
                ("kick_tune", 47.0),
                ("kick_decay", 320.0),
                ("kick_punch", 0.4),
            ],
        );
        self.set(
            self.voice("Chords"),
            &[
                ("cutoff", 850.0),
                ("resonance", 0.2),
                ("env_amount", 0.3),
                ("attack", 4.0),
                ("sustain", 0.35),
                ("release", 260.0),
                ("chorus", 2.0),
            ],
        );
        self.set(
            self.voice("Bass"),
            &[
                ("waveform", 2.0),
                ("cutoff", 320.0),
                ("resonance", 0.15),
                ("env_amount", 1.2),
                ("release", 120.0),
            ],
        );
        self.set(
            self.voice("Lead"),
            &[
                ("waveform", 2.0),
                ("cutoff", 1_200.0),
                ("attack", 12.0),
                ("sustain", 0.5),
                ("release", 500.0),
            ],
        );
        self.set(Slot::MASTER, &[("gain", 7.0)]);
    }

    /// The tape's repeats, three sixteenths apart, into a dark room, and the
    /// levels.
    fn start_room(&mut self) {
        let chain = Chain::Voice(self.voice("Chords"));
        let echo = self.pedal(
            chain,
            0,
            "confu.echo",
            &[
                ("time", 2.0),
                ("intensity", 0.55),
                ("echo", 0.45),
                ("wear", 0.45),
            ],
        );
        self.edit(TopologyEdit::SetTrails {
            block: echo,
            trails: true,
        });
        self.pump(chain, 0.55);
        self.pump(Chain::Voice(self.voice("Bass")), 0.4);
        let filter = (self.voice("Chords"), "cutoff", 0.12);
        self.modulate("Chords", 128.0, "0:-1 0.5:1", filter);
        self.set(Slot::DELAY, &[("feedback", 0.45), ("tone", 2_200.0)]);
        self.set(
            Slot::REVERB,
            &[("size", 0.8), ("decay", 3.2), ("low_cut", 250.0)],
        );
        self.mix("Kick", &[("gain", -2.0)]);
        self.mix("Clap", &[("gain", -6.5), ("send_b", 0.2)]);
        self.mix("Hat", &[("gain", -5.5), ("send_b", 0.04)]);
        self.mix("Open", &[("gain", -7.5), ("send_b", 0.06)]);
        self.mix("Bass", &[("gain", -3.0), ("mono_below", 200.0)]);
        self.mix(
            "Chords",
            &[
                ("gain", -12.5),
                ("send_b", 0.45),
                ("low_cut", 1.0),
                ("low_cut_freq", 180.0),
            ],
        );
        self.mix(
            "Lead",
            &[("gain", -3.0), ("send_a", 0.35), ("send_b", 0.35)],
        );
    }

    fn start_notes(&mut self) {
        for (i, name) in PATTERNS.into_iter().enumerate() {
            let (pattern, name) = (PatternId(i as u32), name.to_owned());
            self.run(if i == 0 {
                Command::RenamePattern { pattern, name }
            } else {
                Command::AddPattern {
                    pattern,
                    name,
                    copy: None,
                    at: i,
                }
            });
            self.play(i, "Kick", 1, drum(&["9... 9... 9... 9..."]));
            self.play(i, "Clap", 1, drum(&[".... 7... .... 7..."]));
            self.play(i, "Hat", 1, drum(&["4253 4253 4253 4254"]));
            self.play(i, "Open", 1, drum(&["..6. ..6. ..6. ..7."]));
            self.play(i, "Bass", 4, line(&BASS[i], 0.8));
            let mut chords = Steps::default();
            for (bar, (note, chord)) in CHORDS[i].iter().enumerate() {
                for (at, velocity) in STRIKES {
                    chords[bar * BAR + at] = Some(Step {
                        chord: chord.to_vec(),
                        length: Some(1.6),
                        ..Step::on_note(velocity, *note)
                    });
                }
            }
            self.play(i, "Chords", 4, chords);
        }
        self.play(0, "Lead", 4, Steps::default());
        self.play(1, "Lead", 4, held(&TUNE, 0.6));
        let rows = (0..PATTERNS.len()).map(|i| Row::new(PatternId(i as u32), 4));
        self.run(Command::SetRows {
            song: SONG,
            rows: rows.collect(),
        });
    }
}
