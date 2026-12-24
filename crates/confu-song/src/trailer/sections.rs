//! The trailer's sections: what every track plays in each, and what moves.

use super::notes::{chords, climb, drum, held, line, rolled};
use super::*;

const FOUR: &str = "9... 9... 9... 9...";
const HATS: &str = "7373 7373 73.3 7373";
const OFF: &str = "..7. ..7. ..7. ..7.";
const BACK: &str = ".... 8... .... 8...";
const REST: &str = ".... .... .... ....";

/// The bass on one note, and moving with the chords.
const STAY: &str = "0 . . 0 . . 12 . 3 . 0 10 . . 7 .";
const MOVE: [&str; 4] = [
    STAY,
    "-4 . . -4 . . 8 . 0 . -4 3 . . 0 .",
    "3 . . 3 . . 15 . 7 . 3 10 . . 7 .",
    "-2 . . -2 . . 10 . 5 . -2 5 . . 2 .",
];
const HOOK: [&str; 4] = [
    "0 . . 7 . . 3 . 10 . 0 . . 3 7 .",
    "0 . . 7 . . 3 . 10 . 12 . . 10 7 .",
    "3 . . 7 . . 3 . 10 . 0 . . 3 7 .",
    "2 . . 7 . . 5 . 10 . 2 . . 5 -2 .",
];
const ACID: [&str; 2] = [
    "0 0 12' . 3 0 10' . 0 7 0 12' 5 . 3_ 0",
    "0 . 12_ 0 3 0 10'_ 12 0 0 15' . 7_ 5 3_ 0",
];
const WILD: [&str; 2] = [
    "0 12' 0 3_ 5 0 10' 0_ 12 0 15'_ 12 10 0 7' 3",
    "0 12' 0 3_ 5 0 10' 0_ 12 24' 15_ 12 10' 0 7_ 3",
];
/// The tune: `(step, note, length)`, over the four chords.
const TUNE: [(usize, i32, f64); 13] = [
    (0, 7, 6.2),
    (6, 10, 2.2),
    (8, 12, 8.0),
    (16, 14, 4.2),
    (20, 12, 2.2),
    (22, 10, 2.2),
    (24, 7, 7.0),
    (32, 10, 6.2),
    (38, 12, 2.2),
    (40, 15, 8.0),
    (48, 14, 6.2),
    (54, 10, 2.2),
    (56, 12, 7.5),
];
/// Where the piano answers the beat.
const STABS: [(usize, f64); 4] = [(3, 0.6), (6, 0.7), (10, 0.55), (14, 0.65)];
const DRIVE: [(usize, f64); 5] = [(0, 0.7), (3, 0.6), (6, 0.7), (10, 0.65), (13, 0.6)];

impl Making {
    pub(super) fn sections(&mut self) {
        for (i, (name, _)) in SECTIONS.iter().enumerate() {
            let (pattern, name) = (PatternId(i as u32), (*name).to_owned());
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
        }
        for name in ["Kick", "Snare", "Clap", "Hat", "Open", "Bass", "Lead"] {
            self.play(0, name, 1, Steps::default());
        }
        self.opening();
        self.first_drop();
        self.quiet();
        self.second_drop();
        let rows = SECTIONS.iter().enumerate().map(|(i, &(_, bars))| Row {
            pattern: PatternId(i as u32),
            bars,
            signature: (i == STOP).then(|| Signature::new(2, 4).expect("two quarters")),
        });
        self.run(Command::SetRows {
            song: SONG,
            rows: rows.collect(),
        });
    }

    /// Hats with ghosts that come and go, and a shuffle in their timing.
    fn hats(&mut self, section: usize) {
        self.play(section, "Hat", 1, drum(&[HATS]));
        for ghost in [1, 5, 9, 13] {
            self.step(section, "Hat", ghost, |s| {
                s.chance = 0.75;
                s.micro = 0.06;
            });
        }
        // One lets go a little longer.
        self.step(section, "Hat", 14, |s| {
            s.locks = vec![("hat_decay".to_owned(), 110.0)];
        });
    }

    /// The backbeat: a clap over a snare whose ghosts change by the round.
    fn back(&mut self, section: usize) {
        self.play(section, "Clap", 1, drum(&[BACK]));
        self.play(section, "Snare", 1, drum(&[".... 6..2 .2.. 6..3"]));
        for (ghost, condition) in [(7, 21), (9, 22), (15, 44)] {
            self.step(section, "Snare", ghost, |s| s.condition = condition);
        }
    }

    /// The kick, with a roll into every fourth bar's end.
    fn four(&mut self, section: usize) {
        self.play(section, "Kick", 1, drum(&["9... 9... 9... 9..6"]));
        self.step(section, "Kick", 15, |s| {
            s.ratchet = 3;
            s.condition = 44;
        });
    }

    /// The rim goes round in twelve steps against everyone's sixteen.
    fn rim(&mut self, section: usize) {
        self.play(section, "Rim", 1, drum(&["7..5 ..6. .4.."]));
        self.length(section, "Rim", 12);
        self.step(section, "Rim", 9, |s| {
            s.locks = vec![("snare_tune".to_owned(), 300.0)];
        });
    }

    /// Intro, Pulse, Groove, Lift and Acid.
    fn opening(&mut self) {
        self.play(0, "Kick", 1, drum(&[FOUR]));
        self.play(0, "Piano", 4, chords(&[(0, 0.55)], 14.0));
        self.play(0, "Acid", 2, line(&ACID, 0.8));
        self.draw(0, "Acid", &[("level", "0:0.25")]);
        self.punch(0, &[("filter", "0:-0.6 60:-0.02~0.3 63:0")]);

        self.four(1);
        self.hats(1);
        self.play(1, "Piano", 4, chords(&STABS, 1.6));
        self.play(
            1,
            "Clap",
            4,
            drum(&[REST, BACK, BACK, ".... 8... .... 8.68"]),
        );
        self.play(
            1,
            "Bass",
            4,
            line(
                &[REST, REST, REST, ". . . . . . . . . . 0 10 . . 7 ."],
                0.85,
            ),
        );

        self.four(2);
        self.hats(2);
        self.back(2);
        self.rim(2);
        self.play(2, "Open", 1, drum(&[".... .... ..7. ...."]));
        self.play(2, "Bass", 1, line(&[STAY], 0.85));
        self.play(2, "Piano", 4, chords(&STABS, 1.6));

        self.four(3);
        self.hats(3);
        self.back(3);
        self.rim(3);
        self.play(3, "Open", 1, drum(&[OFF]));
        self.play(3, "Bass", 4, line(&MOVE, 0.85));
        self.play(3, "Pad", 4, chords(&[(0, 0.6)], 15.5));
        self.play(3, "Lead", 4, line(&HOOK, 0.75));
        // The lead comes out from under the pad.
        self.draw(3, "Lead", &[("cutoff", "0:500 63:2400")]);
        // Each time round, the last beat is thrown into the echo.
        self.punch(3, &[("echo", "0:0 59.9:0 60:0.6 63.5:0")]);

        self.four(4);
        self.hats(4);
        self.back(4);
        self.rim(4);
        self.play(4, "Open", 1, drum(&[".... .... ..7. ...."]));
        self.play(4, "Acid", 2, line(&ACID, 0.8));
        self.play(
            4,
            "Bass",
            1,
            line(&["0 . . . . . . . . . 0 . . . . ."], 0.8),
        );
        self.play(4, "Pad", 4, chords(&[(0, 0.4)], 15.5));
        self.punch(4, &[("crush", "0:0 55.9:0 56:0.35 63.5:0")]);
    }

    /// Build and Drop.
    fn first_drop(&mut self) {
        self.play(
            5,
            "Kick",
            4,
            drum(&[FOUR, FOUR, FOUR, "9... 9... .... ...."]),
        );
        self.play(5, "Snare", 4, climb());
        self.hats(5);
        self.play(5, "Acid", 2, line(&WILD, 0.8));
        self.draw(
            5,
            "Acid",
            &[("cutoff", "0:420"), ("resonance", "0:0.7 31:0.85")],
        );
        self.play(5, "Pad", 4, chords(&[(0, 0.6)], 15.5));
        self.draw(5, "Pad", &[("cutoff", "0:900 63:6000~0.2")]);
        // The low end leaves, the last beat stutters, and FILL lets the
        // snare's last roll through.
        self.punch(
            5,
            &[
                ("filter", "0:0 8:0.05 62:0.5 63.5:0"),
                ("gate", "0:0 31.9:0 32:0.7 47.9:0.7 48:0"),
                ("repeat", "0:0 55.9:0 56:1 63.4:1 63.5:0"),
                ("repeat_div", "0:1 59.9:1 60:3"),
                ("arp", "0:0 55.9:0 56:1"),
            ],
        );
        self.fill(5, "0:0 59:0 59.5:1");

        self.full(6);
        self.play(6, "Acid", 2, line(&ACID, 0.8));
    }

    /// Everything a drop has.
    fn full(&mut self, section: usize) {
        self.four(section);
        self.hats(section);
        self.back(section);
        self.rim(section);
        self.play(section, "Open", 1, drum(&["..7. ..7. ..X. ..7."]));
        self.play(section, "Bass", 4, line(&MOVE, 0.9));
        self.play(section, "Pad", 4, chords(&[(0, 0.6)], 15.5));
        self.play(section, "Piano", 4, chords(&DRIVE, 1.3));
        self.play(section, "Lead", 4, line(&HOOK, 0.8));
    }

    /// Break, Solo and Stop: the kick is gone and the tune comes in.
    fn quiet(&mut self) {
        self.play(7, "Piano", 4, rolled(0.6));
        self.play(7, "Pad", 4, chords(&[(0, 0.5)], 15.5));
        self.play(7, "Hat", 1, drum(&["..3. ..3. ..3. ..34"]));
        self.punch(7, &[("wash", "0:0.35 6:0")]);

        self.play(8, "Piano", 4, rolled(0.65));
        self.play(8, "Pad", 4, chords(&[(0, 0.6)], 15.5));
        self.play(8, "Solo", 4, held(&TUNE, 0.8));
        self.draw(8, "Solo", &[("cutoff", "0:700 63:2200")]);
        self.hats(8);
        self.rim(8);
        self.play(8, "Clap", 1, drum(&[BACK]));
        self.play(
            8,
            "Bass",
            4,
            line(
                &[
                    "0 . . . . . . . . . . . . . . .",
                    "-4 . . . . . . . . . . . . . . .",
                    "3 . . . . . . . . . . . . . . .",
                    "-2 . . . . . . . . . . . -2 0 2 .",
                ],
                0.8,
            ),
        );

        // Two beats: the tape runs down.
        self.play(STOP, "Piano", 1, chords(&[(0, 0.8)], 7.0));
        self.play(STOP, "Pad", 1, chords(&[(0, 0.7)], 7.5));
        self.play(STOP, "Snare", 1, drum(&["7... .... .... ...."]));
        self.punch(
            STOP,
            &[
                ("tape", "0:0 0.9:0 1:1 7.8:1 7.9:0"),
                ("cut", "0:0 7.4:0 7.5:1"),
            ],
        );
    }

    /// Drop 2 and Outro.
    fn second_drop(&mut self) {
        self.full(10);
        self.play(10, "Acid", 2, line(&WILD, 0.8));
        self.play(10, "Solo", 4, held(&TUNE, 0.7));

        self.four(11);
        self.hats(11);
        self.rim(11);
        self.play(11, "Clap", 1, drum(&[BACK]));
        self.play(11, "Bass", 1, line(&[STAY], 0.8));
        self.play(11, "Acid", 2, line(&ACID, 0.8));
        self.play(11, "Piano", 4, chords(&STABS, 1.6));

        // The kick stays to the last bar, the acid sinks, and one chord is
        // left in the room.
        self.play(
            12,
            "Kick",
            4,
            drum(&[FOUR, FOUR, FOUR, "9... .... .... ...."]),
        );
        self.play(12, "Hat", 4, drum(&[HATS, HATS, HATS]));
        self.play(12, "Acid", 4, line(&[ACID[0], ACID[1], ACID[0]], 0.8));
        self.draw(
            12,
            "Acid",
            &[("cutoff", "0:420 47:130"), ("level", "0:0.7 47:0.2")],
        );
        let mut last = Steps::default();
        last[3 * notes::BAR] = chords(&[(0, 0.7)], 15.0)[0].clone();
        self.play(12, "Piano", 4, last);
        self.punch(12, &[("wash", "0:0 44:0 48:0.45 52:0")]);
    }
}
