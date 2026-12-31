//! project.time-signature at the device: the strip's signatures, and the
//! bars that the pads, the dots, the glass, the count-in and the mutes
//! keep by them.

use super::*;
use confu_sdk::{PPQ, Signature};
use confu_song::{Pages, Row};

impl Driver {
    /// Chooses `to` from the song strip's signatures, which stand at `from`.
    pub(super) fn sign(&mut self, from: &str, to: &str) {
        self.tap(&Text::SignatureOf.with(from));
        self.frame(Vec::new());
        let over = if to.ends_with("/8") { "/8" } else { "/4" };
        self.tap(&Text::ShowPads.with(format!("\u{2026}{over}")));
        self.frame(Vec::new());
        self.tap(&Text::SignatureOf.with(to));
        self.frame(Vec::new());
    }

    pub(super) fn song(&self) -> confu_song::Song {
        let session = self.app.session();
        let song = session.project().song(session.selection().song());
        song.expect("a song").clone()
    }
}

/// The factory song in `beats`/`unit`, its focused track `length` long.
fn signed(beats: u8, unit: u8, length: u32) -> Driver {
    let mut session = Session::new(Project::legacy_factory());
    let selection = session.selection();
    let commands = [
        Command::SetSignature {
            song: selection.song(),
            signature: Signature::new(beats, unit).expect("a signature"),
        },
        Command::SetLength {
            track: selection.track().expect("a track"),
            pattern: selection.pattern(),
            length,
        },
    ];
    for command in commands {
        (session.apply(Actor::User, None, command, 0.0)).expect("it applies");
    }
    Driver::with(session.project().clone(), vec2(1024.0, 768.0))
}

fn described(d: &Driver, step: usize) -> String {
    let pad = d.node(&Text::Pad.with(step));
    pad.description().unwrap_or_default().to_owned()
}

#[test]
fn time_signature_keys_set_the_song_and_a_row_in_one_step_each() {
    let mut d = Driver::new();
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    d.tap(Text::FileTab.name());
    d.frame(Vec::new());
    d.sign("4/4", "7/8");
    assert_eq!(d.song().signature, Signature::new(7, 8).unwrap());
    assert!(d.shows(&Text::SignatureOf.with("7/8")), "the pads are back");
    assert!(!d.shows(&Text::SignatureOf.with("5/4")));

    // A new pattern opens one bar long, on every track.
    d.tap(Text::PatternsTab.name());
    d.frame(Vec::new());
    d.tap(&Text::NewPatternIn.with("A02"));
    d.frame(Vec::new());
    let project = d.app.session().project();
    let made = project.patterns()[1].id;
    let lengths = (project.tracks().iter()).map(|t| project.sequence(t.seq, made).unwrap().length);
    assert!(lengths.into_iter().all(|length| length == 14));

    // A row takes its own, and gives it back.
    d.key("BracketRight", Modifiers::NONE);
    d.frame(Vec::new());
    let rows = d.song().rows.len();
    d.tap(&Text::AddRow.with("A02"));
    d.frame(Vec::new());
    let row = |d: &Driver| -> Row { d.song().rows[rows].clone() };
    assert_eq!(row(&d).signature, None);
    d.tap(Text::SongTab.name());
    d.frame(Vec::new());
    d.tap(&Text::SongRow.with(format!("{} A02, 1 bar", rows + 1)));
    d.frame(Vec::new());
    d.sign("7/8", "3/4");
    assert_eq!(row(&d).signature, Signature::new(3, 4));
    assert_eq!(d.song().signature, Signature::new(7, 8).unwrap());
    assert!(d.shows(&Text::SongRow.with(format!("{} A02, 1 bar, 3/4", rows + 1))));
    d.tap(&Text::SignatureOf.with("3/4"));
    d.frame(Vec::new());
    d.tap(Text::SongSignature.name());
    d.frame(Vec::new());
    assert_eq!(row(&d).signature, None);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(row(&d).signature, Signature::new(3, 4), "one undo step");
}

#[test]
fn time_signature_pads_show_a_bar_a_page() {
    let mut d = signed(3, 4, 24);
    assert!(d.shows(&Text::Pad.with(12)));
    assert!(!d.shows(&Text::Pad.with(13)), "four pads stay blank");
    assert!(described(&d, 9).contains("1.3"));
    d.tap(&Text::Bar.with(2));
    d.frame(Vec::new());
    assert!(d.shows(&Text::Pad.with(13)) && !d.shows(&Text::Pad.with(12)));
    assert!(described(&d, 13).contains("2.1"));
    // A finger on a blank pad changes nothing.
    let (first, last) = (d.pad(12), d.pad(23));
    let blank = pos2(first.x, last.y + (last.y - d.pad(19).y));
    let before = d.app.session().project().clone();
    d.tap_at(blank);
    assert_eq!(*d.app.session().project(), before);
    // The cursor steps over them.
    d.focus_on(&Text::Pad.with(13));
    d.key("ArrowLeft", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.focused(), Some(Text::Pad.with(12)));
    assert_eq!(d.bar(), 0);
    // A bar more, by the preset and by the page key.
    d.tap(Text::LengthLonger.name());
    assert_eq!(d.length(), 48);

    let d = signed(7, 8, 14);
    assert!(described(&d, 13).contains("1.7"), "a beat an eighth");
    assert!(!d.shows(&Text::Pad.with(15)));
}

#[test]
fn time_signature_long_bars_split_at_a_beat() {
    let pages = Pages::of(Signature::new(5, 4).unwrap());
    let mut d = signed(5, 4, 40);
    let split = pages.steps(1);
    assert!(!d.shows(&Text::Pad.with(split.start + 1)));
    d.tap(&Text::Bar.with("1b"));
    d.frame(Vec::new());
    assert!(d.shows(&Text::Pad.with(split.start + 1)) && d.shows(&Text::Pad.with(20)));
    assert!(!d.shows(&Text::Pad.with(21)));
    let (bar, beat) = pages.beat(split.start).expect("a beat starts it");
    assert!(described(&d, split.start + 1).contains(&format!("{bar}.{beat}")));
    // Every page has a dot a finger can find, clear of the keys.
    let more = d.node(Text::LengthLonger.name()).bounds().unwrap();
    for page in 0..pages.count(confu_song::STEPS) {
        let dot = d.node(&Text::Bar.with(pages.name(page))).bounds().unwrap();
        assert!(dot.x0 >= more.x1 && dot.width() >= 24.0, "{page}: {dot:?}");
    }
}

#[test]
fn time_signature_counts_in_mutes_and_reads_by_the_bar() {
    let mut d = signed(3, 4, 12);
    let beat = (48_000.0 * 60.0 / d.engine.tempo()).round() as usize;
    d.key("Space", Modifiers::NONE);
    d.hear(3 * beat + beat / 2);
    let reads = d.node(Text::Position.name()).value().map(str::to_owned);
    assert_eq!(reads.as_deref(), Some("2.1"));
    // A mute waits for the end of this bar, at the sixth beat.
    let name = names(&d)[1].clone();
    d.tap(&name);
    d.tap(&name);
    d.hear(2 * beat);
    assert!(!d.silent(1), "{}", d.engine.position() / PPQ);
    d.hear(beat);
    assert!(d.silent(1));

    let mut d = signed(3, 4, 12);
    d.tap(Text::Record.name());
    d.tap(Text::Play.name());
    d.hear(2 * beat + beat / 2);
    assert!(d.engine.counting_in());
    d.hear(beat);
    assert!(!d.engine.counting_in() && d.engine.playing(), "three beats");
}
