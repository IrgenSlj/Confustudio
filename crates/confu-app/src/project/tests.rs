//! The Project page, a control at a time.

use super::*;
use crate::mode::tests::Harness;
use confu_session::{Actor, Session};
use confu_song::SwingGrid;
use egui::{Event, pos2};

/// The middle of the device.
const MIDDLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(880.0, 600.0));

/// Applies what the view asked, as the app does.
fn run(session: &mut Session, actions: Vec<Action>) {
    for action in actions {
        match action {
            Action::Edit(edit) => {
                (session.apply(Actor::User, None, edit, 0.0)).expect("the edit applies");
            }
            Action::Select(change) => {
                if let Select::Pattern(pattern) = change {
                    let cue = session.cue();
                    session.cue_to(Cue { pattern, ..cue });
                }
                session.select(change);
            }
            Action::Cue(cue) => {
                session.cue_to(cue);
            }
            other => panic!("asked {other:?}"),
        }
    }
}

/// Clicks the control named `label` and applies what it asks.
fn press(h: &mut Harness, view: &mut State, label: &str) {
    h.frame_in(view, MIDDLE, Vec::new());
    let click = h.click(label);
    let actions = h.frame_in(view, MIDDLE, click);
    run(&mut h.session, actions);
    h.frame_in(view, MIDDLE, Vec::new());
}

fn names(session: &Session) -> Vec<String> {
    let bank = session.project().patterns();
    bank.iter().map(|p| p.name.clone()).collect()
}

fn rows(session: &Session) -> Vec<Row> {
    let song = session.selection().song();
    (session.project().song(song)).map_or_else(Vec::new, |s| s.rows.clone())
}

#[test]
fn project_ribbon_undoes_and_the_pads_open_the_settings() {
    let mut h = Harness::new();
    let mut view = State::default();
    h.frame_in(&mut view, MIDDLE, Vec::new());
    let copies = format!("Copy: {}", tile_name(0, &h.session.project().patterns()[0]));
    let undo = |h: &Harness| h.find(Text::UndoEdit.name(), Role::Button).is_some();
    assert!(!undo(&h), "nothing to undo");
    press(&mut h, &mut view, &copies);
    press(&mut h, &mut view, Text::FileTab.name());
    let settings = Action::Sheet(Some(Sheet::Settings(Page::General)));
    for (text, asked) in [
        (Text::UndoEdit, vec![Action::Undo]),
        (Text::SwitchLook, vec![Action::Look]),
        (Text::AllSettings, vec![settings]),
        (Text::ExportSong, vec![Action::Page(Ask::SaveSong(None))]),
    ] {
        let click = h.click(text.name());
        assert_eq!(h.frame_in(&mut view, MIDDLE, click), asked, "{text:?}");
        h.frame_in(&mut view, MIDDLE, Vec::new());
    }
}

/// The words on the pads and the keys leave room at both sides, the longest
/// too.
#[test]
fn project_words_leave_room_beside_them() {
    let mut h = Harness::new();
    let mut view = State::default();
    h.frame_in(&mut view, MIDDLE, Vec::new());
    let room = |h: &Harness, name: &str, says: &str| {
        let node = h.find(name, Role::Button).expect("a key");
        let key = node.bounds().expect("a place").width() as f32;
        let at = h.words.iter().position(|w| *w == says).expect("its words");
        (key - h.widths[at]) / 2.0
    };
    for (name, says) in [
        ("Patterns", "PATTERNS"),
        ("Add A01 to the song", "ADD TO"),
        ("Add A01 to the song", "SONG"),
    ] {
        let room = room(&h, name, says);
        assert!(room >= black::BESIDE_WORD, "{says}: {room}");
    }
    press(&mut h, &mut view, Text::FileTab.name());
    for text in [Text::StartAfresh, Text::ExportSound, Text::DeleteSong] {
        let room = room(&h, text.name(), &text.name().to_uppercase());
        assert!(room >= black::BESIDE_WORD, "{text:?}: {room}");
    }
}

#[test]
fn project_export_wav_shows_how_far_it_is_and_then_saves() {
    let mut h = Harness::new();
    let mut view = State::default();
    press(&mut h, &mut view, Text::FileTab.name());
    for (export, text, ask) in [
        (Export::Idle, Text::ExportSound, Ask::ExportSound),
        (Export::Running(42), Text::StopExport, Ask::StopSound),
        (Export::Ready, Text::SaveExport, Ask::SaveSound),
    ] {
        h.export = export;
        h.frame_in(&mut view, MIDDLE, Vec::new());
        let click = h.click(text.name());
        let asked = h.frame_in(&mut view, MIDDLE, click);
        assert_eq!(asked, [Action::Page(ask)], "{export:?}");
        h.frame_in(&mut view, MIDDLE, Vec::new());
    }
}

#[test]
fn project_saves_what_plays_names_moves_chains_and_deletes() {
    let mut h = Harness::new();
    let mut view = State::default();
    let first = h.session.project().patterns().len();
    assert_eq!(first, 1, "the factory song has one pattern");
    let start = h.session.cue().pattern;
    let copies = format!("Copy: {}", tile_name(0, &h.session.project().patterns()[0]));
    // A copy lands in the first empty place and is cued.
    press(&mut h, &mut view, &copies);
    let bank = h.session.project().patterns();
    assert_eq!(bank.len(), 2);
    let copy = bank[1].id;
    assert_eq!(bank[1].name, "A02");
    assert_eq!(h.session.cue().pattern, copy);
    assert_eq!(h.session.selection().pattern(), copy);
    // Its keys rename it and move it first.
    press(&mut h, &mut view, "Rename: A02");
    assert!(h.find("Name of pattern A02", Role::TextInput).is_some());
    let mut typed = vec![Event::Text("Drop".into())];
    typed.extend([true, false].map(|pressed| Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }));
    let clear = vec![Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    }];
    h.frame_in(&mut view, MIDDLE, clear);
    let actions = h.frame_in(&mut view, MIDDLE, typed);
    run(&mut h.session, actions);
    h.frame_in(&mut view, MIDDLE, Vec::new());
    assert_eq!(names(&h.session)[1], "Drop");
    press(&mut h, &mut view, "Earlier: A02 Drop");
    assert_eq!(names(&h.session)[0], "Drop");
    // A tap cues a tile's pattern.
    let other = tile_name(1, &h.session.project().patterns()[1]);
    press(&mut h, &mut view, &Text::PatternTile.with(other));
    assert_eq!(h.session.cue().pattern, start);
    press(&mut h, &mut view, &Text::PatternTile.with("A01 Drop"));
    assert_eq!(h.session.cue().pattern, copy);
    // The song swings on eighths, and back on steps.
    press(&mut h, &mut view, Text::FileTab.name());
    let grid = |h: &Harness| h.session.project().songs()[0].grid;
    press(&mut h, &mut view, Text::SwingOnEighths.name());
    assert_eq!(grid(&h), SwingGrid::Eighth);
    press(&mut h, &mut view, Text::SwingOnEighths.name());
    assert_eq!(grid(&h), SwingGrid::Sixteenth);
    // The song chains it twice, the first row for two bars.
    let before = rows(&h.session).len();
    press(&mut h, &mut view, Text::PatternsTab.name());
    press(&mut h, &mut view, &Text::AddRow.with("A01"));
    press(&mut h, &mut view, &Text::AddRow.with("A01"));
    assert_eq!(rows(&h.session).len(), before + 2);
    press(&mut h, &mut view, Text::SongTab.name());
    let row = format!("{} A01, 1 bar", before + 1);
    press(&mut h, &mut view, &Text::SongRow.with(&row));
    press(&mut h, &mut view, Text::MoreBars.name());
    assert_eq!(rows(&h.session)[before].bars, 2);
    // The song plays its sections, and goes back to looping.
    press(&mut h, &mut view, Text::SongModeOf.name());
    assert!(h.session.cue().song_mode);
    press(&mut h, &mut view, Text::SongModeOf.name());
    assert!(!h.session.cue().song_mode);
    // Delete asks twice, then takes the pattern and its rows; undo
    // brings both back.
    press(&mut h, &mut view, Text::PatternsTab.name());
    press(&mut h, &mut view, "Delete: A01 Drop");
    assert_eq!(names(&h.session).len(), 2, "the first press only asks");
    press(&mut h, &mut view, "Confirm delete: A01 Drop");
    assert_eq!(names(&h.session).len(), 1);
    assert_eq!(rows(&h.session).len(), before);
    assert!((h.session.undo(Actor::User)).expect("an undo"));
    assert_eq!(names(&h.session)[0], "Drop");
    assert_eq!(rows(&h.session).len(), before + 2);
}

#[test]
fn project_bank_places_read_a01_to_d16() {
    assert_eq!(place(0), "A01");
    assert_eq!(place(15), "A16");
    assert_eq!(place(16), "B01");
    assert_eq!(place(MAX_PATTERNS - 1), "D16");
}

/// Copies the first pattern until there are `many`.
fn patterns(h: &mut Harness, many: usize) {
    for at in h.session.project().patterns().len()..many {
        let edit = Command::AddPattern {
            pattern: h.session.project().fresh_pattern_id().expect("room"),
            name: place(at),
            copy: None,
            at,
        };
        (h.session.apply(Actor::User, None, edit, 0.0)).expect("the edit applies");
    }
}

/// Gives the song `many` sections of one bar.
fn sections(h: &mut Harness, many: usize) {
    let edit = Command::SetRows {
        song: h.session.selection().song(),
        rows: vec![Row::new(PatternId(0), 1); many],
    };
    (h.session.apply(Actor::User, None, edit, 0.0)).expect("the edit applies");
}

/// The pads turn to the bank of what is picked elsewhere, and stay where
/// the ribbon turned them otherwise. A full bank has no place for more.
#[test]
fn project_banks_follow_the_picked_pattern_and_the_ribbon() {
    let mut h = Harness::new();
    let mut view = State::default();
    patterns(&mut h, MAX_PATTERNS);
    let far = h.session.project().patterns()[40].id;
    h.session.select(Select::Pattern(far));
    h.frame_in(&mut view, MIDDLE, Vec::new());
    assert!(h.find("Pattern C09", Role::Button).is_some());
    press(&mut h, &mut view, "Show D01\u{2013}D16");
    assert!(h.find("Pattern D16", Role::Button).is_some());
    assert!(h.find("Pattern C09", Role::Button).is_none());
    let copies = h.find("Copy: C09", Role::Button).expect("the key");
    assert!(
        copies.is_disabled(),
        "64 patterns are all there is room for"
    );
    // A move over the edge of a bank takes the pads along.
    press(&mut h, &mut view, "Show C01\u{2013}C16");
    press(&mut h, &mut view, "Pattern C01");
    press(&mut h, &mut view, "Earlier: C01");
    assert!(h.find("Pattern B16 C01", Role::Button).is_some());
}

/// Up to 64 sections, sixteen at a time; the last sixteen can be reached
/// once there is something on them, and full they take no more.
#[test]
fn project_sections_turn_sixteen_at_a_time() {
    let mut h = Harness::new();
    let mut view = State::default();
    sections(&mut h, 20);
    press(&mut h, &mut view, Text::SongTab.name());
    let off = |h: &Harness, name: &str| {
        let key = h.find(name, Role::Button).expect("a key");
        key.is_disabled()
    };
    assert!(!off(&h, "Show 17\u{2013}32"));
    assert!(off(&h, "Show 33\u{2013}48"));
    press(&mut h, &mut view, "Show 17\u{2013}32");
    press(&mut h, &mut view, "Row 20 A01, 1 bar");
    // It is moved back over the edge, and the pads go with it.
    for _ in 0..4 {
        press(&mut h, &mut view, Text::MoveEarlier.name());
    }
    assert!(h.find("Row 16 A01, 1 bar", Role::Button).is_some());
    sections(&mut h, SONG_ROWS);
    h.frame_in(&mut view, MIDDLE, Vec::new());
    press(&mut h, &mut view, "Show 49\u{2013}64");
    assert!(h.find("Row 64 A01, 1 bar", Role::Button).is_some());
    assert!(h.find("Add A01 to the song", Role::Button).is_none());
}

/// A key that deletes asks for 2.6 seconds, and any other press answers no.
#[test]
fn project_asks_before_a_section_goes_and_forgets_to() {
    let mut h = Harness::new();
    let mut view = State::default();
    sections(&mut h, 3);
    press(&mut h, &mut view, Text::SongTab.name());
    let sure = Text::ConfirmDelete.name();
    press(&mut h, &mut view, Text::RemoveRow.name());
    assert!(h.find(sure, Role::Button).is_some());
    press(&mut h, &mut view, "Row 2 A01, 1 bar");
    assert!(
        h.find(sure, Role::Button).is_none(),
        "another press ends it"
    );
    press(&mut h, &mut view, Text::RemoveRow.name());
    // Each frame of the harness is a sixtieth of a second.
    for _ in 0..(column::ASKS_S * 60.0) as usize + 2 {
        h.frame_in(&mut view, MIDDLE, Vec::new());
    }
    assert!(h.find(sure, Role::Button).is_none(), "and so does time");
    press(&mut h, &mut view, Text::RemoveRow.name());
    press(&mut h, &mut view, sure);
    assert_eq!(rows(&h.session).len(), 2);
}

/// A tap on a section of the map opens it on the pads.
#[test]
fn project_map_opens_a_section_on_the_pads() {
    let mut view = State::default();
    view.lay(Open::Tracks, 0);
    view.turn_to(Shows::Song);
    view.pick(18);
    assert_eq!((view.open, view.row, view.turn), (None, 18, 1));
}
