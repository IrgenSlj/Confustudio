//! The song outlives the page (C10): what the app hands the page to store,
//! and what a page that stored it opens.

use super::*;
use confu_app::{Ask, Ours};
use confu_session::Session;
use confu_song::Cue;

/// Room for the drawer beside the device.
const WIDE: egui::Vec2 = vec2(1440.0, 900.0);

/// The app a page opens on the newest two segments it stored.
pub(super) fn reopened(d: &Driver) -> App {
    let last = &d.stored[d.stored.len().saturating_sub(2)..];
    let last: Vec<&[u8]> = last.iter().map(Vec::as_slice).collect();
    let found = Session::recover(&last, Project::from_json).expect("our format");
    let found = found.expect("a checkpoint");
    assert!(found.whole);
    App::reopen(found.session)
}

#[test]
fn pattern_c10_a_page_opens_the_song_and_its_undo_as_they_were() {
    let mut d = Driver::new();
    d.tap_at(d.pad(1));
    d.app.keep(false);
    d.idle(500.0);
    assert!(d.stored.is_empty(), "a song nobody touches is not written");
    d.tap_at(d.pad(2));
    d.idle(500.0);
    d.tap_at(d.pad(4));
    assert_eq!(d.stored.len(), 1);

    let song = d.app.session().project().clone();
    d.app = reopened(&d);
    assert_eq!(d.app.session().project(), &song);
    d.frame(Vec::new());
    for _ in 0..2 {
        assert!(d.can_undo());
        d.key("KeyZ", Modifiers::COMMAND);
    }
    assert!(d.step_at(2).is_none() && d.step_at(1).is_some());
    assert!(!d.can_undo(), "the first pad was before the page kept it");

    // Storing failed: the page asks for all of it again.
    d.app.keep(true);
    d.frame(Vec::new());
    assert_eq!(d.stored.len(), 2);
}

/// A new segment every 200 undo steps or 2 minutes, but only with an edit
/// to store: the ring of backups never fills with one song.
#[test]
fn pattern_c10_a_segment_starts_every_two_hundred_steps_or_two_minutes() {
    let mut d = Driver::new();
    d.app.keep(false);
    let steps = |d: &Driver| d.app.session().journaled().expect("kept").0;
    while steps(&d) < 199 {
        d.tap_at(d.pad(2));
    }
    // The 200th step ends the segment, and the next edit opens another.
    while steps(&d) != 0 {
        assert_eq!(d.stored.len(), 1);
        d.tap_at(d.pad(2));
    }
    assert_eq!(d.stored.len(), 1);
    edit(&mut d);
    assert_eq!(d.stored.len(), 2);
    d.time += 121.0;
    d.idle(500.0);
    assert_eq!(d.stored.len(), 2, "time alone writes nothing");
    edit(&mut d);
    edit(&mut d);
    assert_eq!(d.stored.len(), 3);
    let song = d.app.session().project();
    assert_eq!(reopened(&d).session().project(), song);
}

/// Taps a pad until the song changes: a quick second tap picks the step.
fn edit(d: &mut Driver) {
    let rev = d.app.session().rev();
    while d.app.session().rev() == rev {
        d.tap_at(d.pad(2));
    }
}

/// Another tab took the song: it says so, nothing changes it here or is
/// stored, and a key asks the page for it back.
#[test]
fn proto_single_writer_a_tab_without_the_song_only_plays() {
    let mut d = Driver::new();
    d.app.keep(false);
    d.app.elsewhere();
    d.idle(50.0);
    d.node(Text::GoOnHere.name());
    let before = d.app.session().project().clone();
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.keys().contains(&Text::GoOnHere.name().to_owned()));
    d.tap_at(d.pad(2));
    d.idle(50.0);
    assert_eq!(d.app.session().project(), &before);
    assert!(d.stored.is_empty());
    // The edit it refused asked again.
    d.tap(Text::GoOnHere.name());
    assert_eq!(d.app.asks(), Some(Ask::Reopen));
}

/// The song keeps itself, so the key for saving asks the page whether it is
/// kept; where another tab has it, the sheet says so again.
#[test]
fn pattern_c10_the_save_key_asks_whether_the_song_is_kept() {
    let mut d = Driver::new();
    d.app.keep(false);
    d.key("S", Modifiers::COMMAND);
    assert_eq!(d.app.asks(), Some(Ask::Kept));
    d.tap("PLAYER");
    d.frame(Vec::new());
    d.key("S", Modifiers::COMMAND);
    assert_eq!(d.app.asks(), Some(Ask::Kept), "with any console in hand");
    d.app.elsewhere();
    d.idle(50.0);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    d.key("S", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), None);
    d.node(Text::GoOnHere.name());
}

/// Start over puts the start track in this one's place, in one undo step,
/// and Play plays all of it.
#[test]
fn pattern_c10_new_starts_afresh_and_undo_brings_the_song_back() {
    let mut d = Driver::new();
    let before = d.app.session().project().clone();
    d.tap(Text::ShowProject.name());
    d.tap(Text::FileTab.name());
    d.tap(Text::StartAfresh.name());
    assert_eq!(d.app.asks(), Some(Ask::Ours(Ours::Start)));
    d.app.open_ours(Project::start()).unwrap();
    assert!(d.app.session().project() == &Project::start());
    assert_eq!(d.app.session().cue(), Cue::arrangement(&Project::start()));
    // Undo's key wakes in the next frame.
    d.frame(Vec::new());
    d.tap(Text::UndoEdit.name());
    assert!(d.app.session().project() == &before);
}

/// Export hands the page the song and a name for its file; Import puts
/// the song of a file in this one's place, in one undo step.
#[test]
fn project_exports_current_song_imports_separate_copy() {
    let mut d = Driver::new();
    d.app.keep(false);
    d.tap(Text::ShowProject.name());
    d.tap(Text::FileTab.name());
    d.tap(Text::ExportSong.name());
    assert_eq!(d.app.asks(), Some(Ask::SaveSong(None)));
    let (name, song) = d.app.song_file(None).unwrap();
    assert_eq!(name, "Song 1.confu");
    assert_eq!(&song, &d.app.session().project().to_json());
    // Its key does the same in every view, whichever console is in hand.
    let both = Modifiers::COMMAND | Modifiers::SHIFT;
    for view in [Text::ShowProject, Text::ShowMixer] {
        d.tap(view.name());
        d.key("E", both);
        assert_eq!(d.app.asks(), Some(Ask::SaveSong(None)), "{view:?}");
    }
    d.tap("PLAYER");
    d.frame(Vec::new());
    d.key("E", both);
    assert_eq!(d.app.asks(), Some(Ask::SaveSong(None)));
    d.tap("GROOVER");
    d.tap(Text::ShowProject.name());
    d.tap(Text::ImportSong.name());
    assert_eq!(d.app.asks(), Some(Ask::OpenSong));

    let before = d.app.session().project().clone();
    let copy = Project::trailer();
    d.app.import(copy.clone(), false).unwrap();
    d.idle(50.0);
    assert!(d.app.session().project() == &copy);
    assert_eq!(d.stored.len(), 1, "it is kept");
    assert!(reopened(&d).session().project() == &copy);
    d.tap(Text::UndoEdit.name());
    assert!(d.app.session().project() == &before);
}

/// A newer build's song plays and changes nothing, on the screen or in the
/// browser, and a key opens one's own again.
#[test]
fn pattern_e1_a_newer_file_opens_for_reading() {
    let mut d = Driver::new();
    d.app.keep(false);
    let newer = Project::trailer();
    d.app.import(newer.clone(), true).unwrap();
    // A write that failed before is tried again, and must not store it.
    d.app.keep(true);
    d.idle(50.0);
    d.node(Text::BackToMine.name());
    d.key("Escape", Modifiers::NONE);
    d.idle(50.0);
    d.tap(Text::Play.name());
    d.idle(50.0);
    assert!(d.playing());
    d.tap_at(d.pad(2));
    d.idle(50.0);
    assert!(d.app.session().project() == &newer);
    assert!(d.stored.is_empty());
    assert!(d.app.import(Project::factory(), false).is_err());
    d.tap(Text::BackToMine.name());
    assert_eq!(d.app.asks(), Some(Ask::Reopen));
}

/// Export track in the instrument panel hands the page the track alone,
/// and Import in the picker adds it with its sound and its face, focused,
/// in one undo step.
#[test]
fn project_track_exported_from_instrument_panel_imports() {
    let mut from = Project::factory();
    let mono = from.tracks().last().unwrap().clone();
    let swap = confu_song::TopologyEdit::ReplaceInstrument {
        block: mono.target,
        module: "confu.mono",
    };
    let glide = Command::SetParam {
        block: mono.target,
        id: "glide".into(),
        value: Some(0.5),
    };
    for command in [Command::Topology(swap), glide] {
        command.apply(&mut from).unwrap();
    }
    let mut d = Driver::with(from.clone(), WIDE);
    d.focus_track(&mono.name);
    d.tap(Text::InstrumentKey.name());
    d.idle(300.0);
    d.unfold();
    d.bring(Text::ExportTrack.name());
    d.tap(Text::ExportTrack.name());
    assert_eq!(d.app.asks(), Some(Ask::SaveSong(Some(mono.seq))));
    let (name, file) = d.app.song_file(Some(mono.seq)).unwrap();
    assert_eq!(name, format!("{}.confu", mono.name));

    let mut d = Driver::sized(WIDE);
    let before = d.app.session().project().clone();
    d.tap(Text::AddTrack.name());
    d.idle(300.0);
    d.tap(Text::ImportTrack.name());
    assert_eq!(d.app.asks(), Some(Ask::OpenSong));
    let file = Project::from_json(&file).unwrap();
    d.app.import_track(&file).unwrap();
    d.idle(50.0);
    let song = d.app.session().project();
    assert_eq!(song.tracks().len(), before.tracks().len() + 1);
    let new = song.tracks().last().unwrap();
    assert_eq!(new.name, "Lead 2");
    let voice = song.topology().voice(new.target).unwrap();
    assert_eq!(voice.instrument.module, "confu.mono");
    assert_eq!(song.param(new.target, "glide"), Some(0.5));
    let sound = song.params().get(&new.target);
    assert_eq!(sound, from.params().get(&mono.target));
    assert_eq!(d.app.session().selection().track(), Some(new.seq));
    d.key("Z", Modifiers::COMMAND);
    d.idle(50.0);
    assert!(d.app.session().project() == &before, "one undo step");
}

/// A track's file finds no room in a song whose mixer channels are all
/// taken, and none in a song that is only for listening; both say why and
/// change nothing.
#[test]
fn project_a_track_without_room_is_refused() {
    let mut d = Driver::sized(WIDE);
    let factory = d.app.session().project().clone();
    let file = factory.alone(factory.tracks()[0].seq).unwrap();
    while d.app.session().project().free_channel().is_some() {
        d.app.import_track(&file).unwrap();
    }
    let full = d.app.session().project().clone();
    let why = d.app.import_track(&file).unwrap_err();
    assert_eq!(why, "Every mixer channel is taken.");
    assert!(d.app.session().project() == &full);

    let mut d = Driver::sized(WIDE);
    d.app.import(factory.clone(), true).unwrap();
    let why = d.app.import_track(&file).unwrap_err();
    assert_eq!(why, format!("{}.", Text::NotHere.name()));
    assert!(d.app.session().project() == &factory);
}
