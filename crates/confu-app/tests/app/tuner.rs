//! The tuner beside the track's fine tuning: it reads the instrument while
//! its page shows, and sounds a plain tone to tune by.

use super::*;

/// The tuner's page, one bank back from the first.
fn open(name: &str) -> Driver {
    let mut d = Driver::new();
    d.focus_track(name);
    d.tap(Text::PreviousBank.name());
    d.frame(Vec::new());
    d
}

/// Presses (or lets go of) middle C on a keyboard, and hears a while.
fn key(d: &mut Driver, down: bool) {
    let at = d.engine.frame();
    let status = if down { 0x90 } else { 0x80 };
    d.engine.receive_midi(0, at, &[status, 60, 100]);
    for _ in 0..30 {
        d.hear(1_600);
    }
}

/// The note the tuner reads and how far off it is, in cents.
fn reads(d: &Driver) -> (String, i32) {
    let names = d.nodes.iter().filter_map(|(_, n)| d.name(n));
    let words = names.into_iter().find(|n| n.contains(" cents · "));
    let words = words.expect("the tuner reads a note");
    let mut words = words.split(' ');
    let note = words.next().unwrap().to_owned();
    (note, words.next().unwrap().parse().unwrap())
}

#[test]
fn studio_tuner_reads_the_note_and_follows_the_fine_tuning() {
    let mut d = open("Lead");
    assert_eq!(d.bank(), "Tune");
    d.hear(1_600);
    assert!(d.shows(Text::TunerWaits.name()));
    key(&mut d, true);
    let track = &d.app.session().project().tracks()[d.track("Lead")];
    let plays = confu_song::slot_of(d.app.session().project(), track.target);
    assert_eq!(d.engine.looking(), plays.map(|slot| slot as usize));
    let (note, before) = reads(&d);
    assert!(before.abs() <= 10, "{note} {before}");

    let fine = format!("Lead {}", Text::TrackFine.name());
    let up = Some(ActionData::NumericValue(25.0));
    d.assist(&fine, Action::SetValue, up);
    key(&mut d, true);
    let (same, after) = reads(&d);
    assert_eq!(same, note);
    assert!((after - before - 25).abs() <= 3, "{before}, then {after}");
    assert!(d.foot().iter().any(|line| line == Text::TunerHigh.name()));
    assert!(d.can_undo());

    key(&mut d, false);
    for _ in 0..60 {
        d.hear(1_600);
    }
    assert!(d.shows(Text::TunerWaits.name()), "it forgets the note");
    d.tap(Text::NextBank.name());
    d.hear(1_600);
    assert_ne!(d.engine.looking(), plays.map(|slot| slot as usize));
}

#[test]
fn studio_tuner_sounds_its_tone_while_its_page_shows() {
    let mut d = open("Bass");
    let loud = |d: &mut Driver| {
        // The tone fades within a tenth of a second.
        for _ in 0..4 {
            d.hear(1_600);
        }
        let click = d.engine.click_buffer().iter();
        click.fold(0.0_f32, |a, x| a.max(x.abs()))
    };
    let tone = Text::TunerTone.name();
    assert_eq!(loud(&mut d), 0.0);
    d.tap(tone);
    assert!(d.on(tone) && loud(&mut d) > 0.05);
    d.tap(tone);
    assert!(!d.on(tone));
    assert_eq!(loud(&mut d), 0.0, "pressed again, it stops");
    d.tap(tone);
    assert!(loud(&mut d) > 0.05);
    d.tap(Text::NextBank.name());
    assert_eq!(loud(&mut d), 0.0, "it goes with its key");
    d.tap(Text::PreviousBank.name());
    assert!(!d.on(tone), "and stays off");
    assert!(!d.can_undo());
}

#[test]
fn studio_tuner_is_for_tracks_that_play_notes() {
    assert_ne!(open("Kick").bank(), "Tune");
}
