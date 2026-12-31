//! Tests of editing and saving a song: colour, rename, delete and chords.

use super::*;
use confu_song::{Place, SampleRef};

/// The track's colour key, as the first version had it: a window of the
/// palette, Auto and an RGB entry. A choice is one undo step and saves
/// with the song; a bad hex reads invalid; Escape shuts the window and
/// nothing else.
#[test]
fn the_colour_key_picks_a_palette_colour_or_rgb() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let bass = d.track("Bass");
    let colour = |d: &Driver| d.app.session().project().tracks()[bass].colour.clone();
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    let auto = Text::TrackColourOf.with("Auto");
    assert!(d.shows(&auto), "the key reads Auto");
    assert!(!d.shows(Text::TrackColour.name()), "its window shut");

    d.tap(&auto);
    d.frame(Vec::new());
    assert_eq!(d.node(Text::TrackColour.name()).role(), Role::Dialog);
    assert_eq!(d.node(Text::Palette.name()).role(), Role::RadioGroup);
    assert!(d.on("Auto"), "Auto chosen");
    d.tap("Kiln");
    d.frame(Vec::new());
    assert!(!d.shows(Text::TrackColour.name()), "a choice shuts it");
    assert_eq!(colour(&d).as_deref(), Some("#98320a"));
    assert!(d.shows(&Text::TrackColourOf.with("Kiln")));
    assert_eq!(d.focused(), Some(Text::TrackColourOf.with("Kiln")));

    d.tap(&Text::TrackColourOf.with("Kiln"));
    d.tap("RGB");
    d.frame(Vec::new());
    let hex = Text::HexColour.name();
    assert_eq!(
        d.focused().as_deref(),
        Some(hex),
        "the entry takes the keys"
    );
    assert_eq!(d.node(hex).value(), Some("#98320a"));
    d.type_text("#zz0");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.node(hex).invalid(), Some(Invalid::True), "a bad hex");
    assert_eq!(colour(&d).as_deref(), Some("#98320a"), "and no change");
    for _ in 0..4 {
        d.key("Backspace", Modifiers::NONE);
    }
    d.type_text("3C9");
    d.frame(Vec::new());
    assert_eq!(d.node(hex).invalid(), None, "typing clears the mark");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(
        colour(&d).as_deref(),
        Some("#33cc99"),
        "three digits expand"
    );
    assert!(d.shows(&Text::TrackColourOf.with("#33cc99")));
    assert!(d.sent().is_empty(), "the letters played no notes");

    // It saves with the song.
    let saved = d.app.session().project().to_json();
    let project = Project::from_json(&saved).expect("a project");
    let mut again = Driver::with(project, vec2(1440.0, 900.0));
    again.focus_track("Bass");
    again.tap(Text::InstrumentKey.name());
    again.frame(Vec::new());
    assert!(again.shows(&Text::TrackColourOf.with("#33cc99")));

    // Escape shuts the window, not the panel, with no change.
    let key = Text::TrackColourOf.with("#33cc99");
    d.tap(&key);
    d.frame(Vec::new());
    assert!(d.shows(Text::TrackColour.name()));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(
        !d.shows(Text::TrackColour.name()),
        "Escape shuts the window"
    );
    assert!(d.shows(Text::InstrumentPanel.name()), "and not the panel");
    assert_eq!(d.focused(), Some(key.clone()), "the focus back on the key");
    assert_eq!(colour(&d).as_deref(), Some("#33cc99"));

    d.tap(&key);
    d.tap("Auto");
    d.frame(Vec::new());
    assert_eq!(colour(&d), None, "Auto gives the role's colour back");
    assert!(d.shows(&auto));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(colour(&d).as_deref(), Some("#33cc99"), "one undo step");
}

/// RGB shows an own colour in the palette's place: a drag through the
/// shades and the hues writes its three numbers and its hex, a number typed
/// moves it, and SET takes it as one step.
#[test]
fn an_own_colour_is_dragged_or_typed() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let bass = d.track("Bass");
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    d.tap(&Text::TrackColourOf.with("Auto"));
    d.frame(Vec::new());
    d.tap("RGB");
    d.frame(Vec::new());
    assert!(!d.shows("Maroon"), "the palette makes way");
    let reads = |d: &Driver| {
        [Text::Red, Text::Green, Text::Blue, Text::HexColour]
            .map(|t| d.node(t.name()).value().unwrap_or_default().to_owned())
    };
    // To the far end of the hues, then to the shades' top right corner.
    for (name, by) in [
        (Text::Hues, vec2(-900.0, 0.0)),
        (Text::Shades, vec2(900.0, -900.0)),
    ] {
        let at = d.centre(name.name());
        d.down(at);
        d.moved(at + by);
        d.up(at + by);
        d.frame(Vec::new());
    }
    assert_eq!(reads(&d), ["255", "0", "0", "#ff0000"]);
    d.tap(Text::Green.name());
    d.key("End", Modifiers::NONE);
    d.key("Backspace", Modifiers::NONE);
    d.type_text("128");
    d.frame(Vec::new());
    assert_eq!(reads(&d), ["255", "128", "0", "#ff8000"]);
    assert!(!d.can_undo(), "nothing is taken yet");
    d.tap(Text::SetColour.name());
    d.frame(Vec::new());
    let colour = d.app.session().project().tracks()[bass].colour.clone();
    assert_eq!(colour.as_deref(), Some("#ff8000"));
    assert!(d.can_undo() && d.sent().is_empty());
}

/// The window stands whole on every screen, its palette, Auto and RGB, and
/// an own colour's fields too, on a phone held either way as on a desk.
#[test]
fn the_colour_window_fits_the_screen() {
    for size in [vec2(1440.0, 900.0), vec2(390.0, 750.0), vec2(844.0, 390.0)] {
        let mut d = Driver::sized(size);
        d.focus_track("Bass");
        d.tap(Text::InstrumentKey.name());
        d.frame(Vec::new());
        let key = Text::TrackColourOf.with("Auto");
        d.bring(&key);
        d.tap(&key);
        d.frame(Vec::new());
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let whole = |d: &Driver, name: &str| {
            let b = d.node(name).bounds().expect("a control has bounds");
            let [min, max] = [(b.x0, b.y0), (b.x1, b.y1)].map(|(x, y)| pos2(x as f32, y as f32));
            screen.contains(min * d.scale()) && screen.contains(max * d.scale())
        };
        let hex = Text::HexColour.name();
        for name in ["Maroon", "Petal", "Mulberry", "Rose", "Auto", "RGB"] {
            assert!(whole(&d, name), "{name} at {size:?}");
        }
        // Where it has the room, it leaves its key in sight.
        let edge = |name: &str| d.node(name).bounds().expect("bounds");
        let (window, key) = (edge(Text::TrackColour.name()), edge(&key));
        let clear = window.y1 <= key.y0 || window.y0 >= key.y1;
        let low = f64::from(size.y / d.scale());
        let fits = window.height() + 40.0 < key.y0.max(low - key.y1);
        assert!(clear || !fits, "{window:?} over {key:?} at {size:?}");
        d.tap("RGB");
        d.frame(Vec::new());
        let (shades, red, set) = (Text::Shades, Text::Red, Text::SetColour);
        for name in [shades.name(), red.name(), hex, set.name(), "Auto", "RGB"] {
            assert!(whole(&d, name), "{name} at {size:?}");
        }
    }
}

/// A real song edited through the designed controls and saved: a step
/// placed accented and given a ratchet while held, the tempo a beat up,
/// all kept through a save and a reload; then the bass's filter bank,
/// the stage look and the mixer, with no edit lost.
#[test]
fn edits_and_saves_a_real_song_through_the_designed_controls() {
    let window = vec2(1440.0, 900.0);
    let mut d = Driver::sized(window);
    assert!(d.step_at(2).is_none(), "step 3 starts off");
    d.tap(Text::VelocityKey.name());
    assert!(d.on(Text::VelocityKey.name()), "ACCENT stamps new steps");
    d.tap_at(d.pad(2));
    d.frame(Vec::new());
    let step = d.step_at(2).expect("step 3 plays").clone();
    assert!(step.accent, "placed accented");

    let at = d.pad(2);
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    assert_eq!(d.bank(), "Step", "a held step shows its own values");
    d.focus_on("Held step ratchet");
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.step_at(2).map(|s| s.ratchet), Some(2));
    d.key("Escape", Modifiers::NONE);

    let tempo = |d: &Driver| {
        let project = d.app.session().project();
        project.song(d.app.session().cue().song).map(|s| s.tempo)
    };
    let was = tempo(&d).expect("a tempo");
    d.focus_on(Text::Tempo.name());
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    let now = tempo(&d).expect("a tempo");
    assert!(now > was, "the tempo goes up: {was} → {now}");

    // Saved and opened again, every edit is there.
    let saved = d.app.session().project().to_json();
    let mut d = Driver::with(Project::from_json(&saved).expect("a project"), window);
    let step = d.step_at(2).expect("step 3 kept").clone();
    assert!(step.accent && step.ratchet == 2, "the step kept: {step:?}");
    assert_eq!(tempo(&d), Some(now), "the tempo kept");

    d.focus_track("Bass");
    for _ in 0..8 {
        if d.bank() == "Filter" {
            break;
        }
        d.tap("Next bank");
        d.frame(Vec::new());
    }
    assert_eq!(d.bank(), "Filter");
    assert!(d.shows("Cutoff"), "the filter bank shows the cutoff");

    d.tap(Text::Studio.name());
    assert_eq!(d.app.tokens().theme, STAGE);
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(&d.level(0)), "the mixer shows");
    assert_eq!(d.app.session().project().to_json(), saved, "no edit lost");
}

/// The track's actions in the instrument panel: its name typed and
/// kept, Delete track asked twice, and undo giving back the exact lane,
/// its place, steps and voice; the name saves with the song.
#[test]
fn track_edits_persist_and_undo_restores_the_exact_lane() {
    let window = vec2(1440.0, 900.0);
    let mut d = Driver::sized(window);
    d.focus_track("Bass");
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    let field = Text::TrackName.name();
    assert_eq!(d.node(field).value(), Some("Bass"));
    d.tap(field);
    d.frame(Vec::new());
    assert_eq!(d.focused().as_deref(), Some(field));
    d.key("KeyA", Modifiers::COMMAND);
    d.type_text("Pluck");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    let bass = d.track("Pluck");
    assert!(d.on("Pluck"), "renamed, still selected");
    assert!(d.sent().is_empty(), "the letters played no notes");

    // Escape takes a delete asked back; the panel stays.
    d.tap(Text::DeleteTrack.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::ConfirmDelete.name()), "asked once more");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(Text::DeleteTrack.name()), "taken back");
    assert!(d.shows(Text::InstrumentPanel.name()), "the panel stays");

    let before = d.app.session().project().clone();
    let count = before.tracks().len();
    d.tap(Text::DeleteTrack.name());
    d.frame(Vec::new());
    d.tap(Text::ConfirmDelete.name());
    d.frame(Vec::new());
    let after = d.app.session().project();
    assert_eq!(after.tracks().len(), count - 1);
    assert!(!d.shows("Pluck"), "deleted");
    assert!(
        after
            .topology()
            .voice(before.tracks()[bass].target)
            .is_none(),
        "its voice went with it"
    );

    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert_eq!(
        *d.app.session().project(),
        before,
        "undo gives the exact lane back"
    );
    assert_eq!(d.track("Pluck"), bass, "in its place");

    let saved = d.app.session().project().to_json();
    let mut again = Driver::with(Project::from_json(&saved).expect("a project"), window);
    again.frame(Vec::new());
    assert!(again.shows("Pluck"), "the name saves with the song");
}

/// D3: F2 opens the track's name with all of it picked, to type over.
/// Delete empties the picked steps; with none it asks, and pressed again
/// deletes the track. The question mark shows the keys and shuts them.
#[test]
fn keys_rename_and_delete_the_track_and_show_the_keys() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.focus_track("Bass");
    d.key("F2", Modifiers::NONE);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert_eq!(d.focused().as_deref(), Some(Text::TrackName.name()));
    d.type_text("Pluck");
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.on("Pluck"), "typed over the old name");
    d.key("KeyI", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(Text::InstrumentPanel.name()));

    // The picked steps go first; the track stays.
    let count = d.app.session().project().tracks().len();
    let lit = (0..16).find(|&n| d.lit(n)).expect("a lit pad");
    let pad = d.pad(lit);
    d.fingers(&[(1, Phase::Down, pad)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, pad)]);
    assert_eq!(d.picks(), [lit]);
    d.key("Delete", Modifiers::NONE);
    assert!(!d.lit(lit), "the picked step is empty");
    assert_eq!(d.app.session().project().tracks().len(), count);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());

    let before = d.app.session().project().clone();
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(Text::ConfirmDelete.name()), "asked once more");
    assert_eq!(*d.app.session().project(), before);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(Text::DeleteTrack.name()), "Escape takes it back");
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    d.key("Delete", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(d.app.session().project().tracks().len(), count - 1);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(*d.app.session().project(), before, "one undo step");

    d.key("Slash", Modifiers::SHIFT);
    d.frame(Vec::new());
    assert!(d.shows(Text::KeysBasic.name()), "the key list");
    d.key("Slash", Modifiers::SHIFT);
    d.frame(Vec::new());
    assert!(!d.shows(Text::KeysBasic.name()));
}

/// A held melodic step takes a chord on its Note bank, named as the
/// first version named them, and keeps it through a save and a reload;
/// a drum step has no chord.
#[test]
fn a_melodic_step_takes_a_chord_from_the_step_screen() {
    let window = vec2(1440.0, 900.0);
    let hold = |d: &mut Driver, n: usize| {
        let at = d.pad(n);
        d.fingers(&[(1, Phase::Down, at)]);
        d.idle(400.0);
        d.fingers(&[(1, Phase::Up, at)]);
        d.frame(Vec::new());
        d.tap("Note & condition bank");
        d.frame(Vec::new());
    };
    let mut d = Driver::sized(window);
    d.focus_track("Bass");
    if d.step_at(2).is_none() {
        d.tap_at(d.pad(2));
    }
    hold(&mut d, 2);
    let chord = "Held step chord";
    assert_eq!(d.node(chord).value(), Some("None"));
    d.focus_on(chord);
    for _ in 0..14 {
        d.key("ArrowUp", Modifiers::NONE);
    }
    d.frame(Vec::new());
    assert_eq!(d.node(chord).value(), Some("MIN7"));
    assert_eq!(d.step_at(2).map(|s| s.chord.clone()), Some(vec![3, 7, 10]));

    let saved = d.app.session().project().to_json();
    let mut d = Driver::with(Project::from_json(&saved).expect("a project"), window);
    d.focus_track("Bass");
    hold(&mut d, 2);
    assert_eq!(d.node(chord).value(), Some("MIN7"), "kept through a reload");
    d.key("Escape", Modifiers::NONE);

    d.focus_track("Kick");
    if d.step_at(0).is_none() {
        d.tap_at(d.pad(0));
    }
    hold(&mut d, 0);
    assert!(d.shows("Held step condition"), "on the Note bank");
    assert!(!d.shows(chord), "a drum step has no chord");
}

/// A recording of `name`, told from others by `byte`.
fn recording(name: &str, byte: &str) -> SampleRef {
    SampleRef {
        hash: byte.repeat(32),
        name: name.into(),
        bytes: 16 + 4 * 48_000,
    }
}

/// The factory song with its last two tracks on samplers that play the
/// recordings `first` and `second`.
fn sampled(first: SampleRef, second: SampleRef) -> (Project, [String; 2]) {
    let mut project = Project::factory();
    let at = project.tracks().len() - 2;
    let two = [at, at + 1].map(|n| project.tracks()[n].clone());
    for (track, recording) in two.iter().zip([first, second]) {
        let load = project.sampled(track.seq, recording, Place::Keys);
        load.unwrap().apply(&mut project).unwrap();
    }
    (project, two.map(|track| track.name))
}

/// Deleting a track whose recording nothing else plays asks each time
/// whether the recording leaves the song too, in place of the second press;
/// closed, it deletes nothing. Either answer is one undo step.
#[test]
fn a_deleted_sampler_track_asks_whether_its_recording_goes_too() {
    for mixer in [false, true] {
        let (project, [_, name]) = sampled(recording("Clap", "ab"), recording("Voice", "cd"));
        let mut d = Driver::with(project, vec2(1440.0, 900.0));
        d.focus_track(&name);
        if mixer {
            d.key("KeyE", Modifiers::NONE);
        } else {
            d.tap(Text::InstrumentKey.name());
        }
        d.frame(Vec::new());
        let before = d.app.session().project().clone();
        let ask = |d: &mut Driver| {
            let key = Text::DeleteNamed.with(&name);
            d.tap(if mixer {
                &key
            } else {
                Text::DeleteTrack.name()
            });
            d.idle(50.0);
            assert!(d.shows(&Text::DeleteAsked.with(&name)), "{mixer}: a sheet");
            assert!(d.shows(&Text::OnlyPlays.with("Voice")), "says which");
            assert!(*d.app.session().project() == before, "nothing gone yet");
        };
        ask(&mut d);
        d.key("Escape", Modifiers::NONE);
        d.idle(50.0);
        assert!(!d.shows(Text::KeepRecording.name()), "closed");
        assert!(*d.app.session().project() == before, "nothing deleted");

        for (answer, left) in [(Text::KeepRecording, 2), (Text::DeleteRecording, 1)] {
            ask(&mut d);
            d.tap(answer.name());
            d.idle(50.0);
            let after = d.app.session().project();
            assert_eq!(after.tracks().len() + 1, before.tracks().len());
            assert_eq!(after.recordings().len(), left, "{answer:?}");
            assert_eq!(after.sounds().len(), left, "{answer:?}");
            assert!(!d.shows(answer.name()), "the sheet closed");
            d.key("KeyZ", Modifiers::COMMAND);
            d.idle(50.0);
            assert!(*d.app.session().project() == before, "one undo step");
            d.focus_track(&name);
            d.frame(Vec::new());
        }
    }
}

/// A recording another track plays stays, so there is nothing to ask: the
/// key asks for its second press as on any track.
#[test]
fn a_recording_another_track_plays_stays_unasked() {
    let (project, [_, name]) = sampled(recording("Voice", "ab"), recording("Voice", "ab"));
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.focus_track(&name);
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    d.tap(Text::DeleteTrack.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::ConfirmDelete.name()));
    d.tap(Text::ConfirmDelete.name());
    d.frame(Vec::new());
    assert_eq!(d.app.session().project().recordings().len(), 1);
}
