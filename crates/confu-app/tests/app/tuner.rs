//! The tuner beside the track's fine tuning: it reads the instrument while
//! its page shows, and sounds a plain tone to tune by.

use super::*;
use confu_app::{Ask, Tunes};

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

/// Two notes to the octave, as the page hands a chosen file in.
const HALVES: &str = "halves\0Two halves\n2\n600.0\n2/1\n";

fn song_scale(d: &Driver) -> Option<String> {
    let scale = &d.app.session().project().songs()[0].tuning;
    scale.as_ref().map(|t| t.name.clone())
}

fn track_scale(d: &Driver, name: &str) -> Option<String> {
    let scale = &d.app.session().project().tracks()[d.track(name)].tuning;
    scale.as_ref().map(|t| t.name.clone())
}

#[test]
fn song_microtuning_a_scale_file_tunes_the_song_or_the_track() {
    let mut d = open("Lead");
    let key = |scale: &str| Text::ScaleFile.with(scale);
    let (song, track) = (Text::ScaleSong.name(), Text::ScaleTrack.name());
    let halves = Some("Two halves".to_owned());
    assert!(d.on(song) && !d.on(track));
    assert!(!d.shows(Text::ScaleClear.name()), "nothing to clear");

    d.tap(&key(Text::ScaleEqual.name()));
    assert!(matches!(d.app.asks(), Some(Ask::LoadScale(Tunes::Song(_)))));
    d.app.import_scale(HALVES).unwrap();
    d.frame(Vec::new());
    assert!(d.shows(&key("Two halves")));
    assert_eq!(
        (song_scale(&d), track_scale(&d, "Lead")),
        (halves.clone(), None)
    );

    d.tap(track);
    assert!(d.on(track) && !d.on(song));
    d.tap(&key(Text::ScaleAsSong.name()));
    assert!(matches!(
        d.app.asks(),
        Some(Ask::LoadScale(Tunes::Track(_)))
    ));
    // The file goes where it was asked for, wherever the player is by then.
    d.focus_track("Bass");
    d.app.import_scale("Named by its file\0\n1\n2/1\n").unwrap();
    d.frame(Vec::new());
    let own = track_scale(&d, "Lead");
    assert_eq!(own.as_deref(), Some("Named by its file"));
    assert_eq!(track_scale(&d, "Bass"), None);
    assert!(d.on(song), "another track starts with what it plays");

    d.focus_track("Lead");
    d.frame(Vec::new());
    assert!(d.on(track), "its own scale is the one it plays");
    d.tap(Text::ScaleClear.name());
    assert_eq!((song_scale(&d), track_scale(&d, "Lead")), (halves, None));
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(track_scale(&d, "Lead").is_some(), "one undo step");
}

#[test]
fn song_microtuning_a_keyboard_map_comes_with_its_scale_and_a_broken_file_says_why() {
    let mut d = open("Lead");
    let equal = Text::ScaleFile.with(Text::ScaleEqual.name());
    d.tap(&equal);
    d.app.asks();
    let why = d.app.import_scale("x\0A scale\n2\n3/2\n").unwrap_err();
    assert!(why.contains("2 notes promised"), "{why}");
    d.frame(Vec::new());
    assert!(d.shows(&equal) && !d.can_undo());

    d.app
        .import_scale(&format!("{HALVES}\x000\n0\n127\n69\n69\n432.0\n"))
        .unwrap();
    let tuning = d.app.session().project().songs()[0].tuning.clone();
    assert_eq!(tuning.unwrap().keys.reference, (69, 432.0));
}
