//! Tests of the theme, the wordmark, the home screen and its keys.

use super::*;

/// A theme is worn by name, and a name with no theme leaves the look.
#[test]
fn a_theme_is_worn_by_name() {
    let mut d = Driver::new();
    assert!(d.app.theme(STAGE));
    d.frame(Vec::new());
    assert_eq!(d.app.tokens().theme, STAGE);
    assert!(!d.app.theme("no such theme"));
    assert_eq!(d.app.tokens().theme, STAGE);
    assert!(d.app.theme(STUDIO));
}

/// CONFU held switches full screen on its release, each hold once; a tap
/// only brings the device home.
#[test]
fn device_wordmark_hold_full_screen() {
    let mut d = Driver::new();
    let at = d.centre(Text::Confu.name());
    d.tap_at(at);
    assert_eq!(d.fulls, 0, "a tap is home");
    d.down(at);
    while d.time < 1.0 {
        d.frame(Vec::new());
    }
    assert_eq!(d.fulls, 0, "not while it is held");
    d.up(at);
    assert_eq!(d.fulls, 1);
    d.frame(Vec::new());
    assert_eq!(d.fulls, 1, "once");
}

/// The wordmark's studio switches the look and back; the page is told
/// each time, to keep it. The song is not touched.
#[test]
fn the_wordmark_switches_the_look() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    assert_eq!(d.app.tokens().theme, STUDIO);
    d.tap(Text::Studio.name());
    assert_eq!(d.app.tokens().theme, STAGE);
    d.tap(Text::Studio.name());
    assert_eq!(d.app.tokens().theme, STUDIO);
    assert_eq!(d.themes, [STAGE, STUDIO]);
    assert_eq!(*d.app.session().project(), song);
    assert!(!d.can_undo(), "a look is no edit");
}

/// The set's bar takes a finger past its tabs, but never on the head: in
/// any window the wordmark's upper third is the wordmark's.
#[test]
fn the_sets_bar_keeps_off_the_wordmark() {
    for (x, y) in [(1440.0, 900.0), (844.0, 390.0), (390.0, 844.0)] {
        let mut d = Driver::sized(vec2(x, y));
        d.frame(Vec::new());
        let word = d.node(Text::Studio.name()).bounds().expect("its place");
        let up = (word.y1 - word.y0) as f32 / 6.0 * d.scale();
        d.tap_at(d.centre(Text::Studio.name()) - vec2(0.0, up));
        assert_eq!(d.app.tokens().theme, STAGE, "{x} by {y}");
    }
}

/// CONFU brings the device home: the dot display says a greeting, which
/// a status reads out while it goes by. Stopped, the greetings come from
/// one deck, each once a round in a shuffled order; playing, from
/// another. Once it has gone by, the frames rest. The music plays on and
/// the song is not touched.
#[test]
fn home_greets_and_keeps_the_sound() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    assert_eq!(d.status(), Some(String::new()), "an idle line is not news");
    let stopped = d.greetings(&speaker::STOPPED);
    let status = d.node_reading(stopped.last().expect("a greeting"));
    assert_eq!(status.role(), Role::Status);
    assert_eq!(status.live(), Some(Live::Polite));
    assert!(
        d.again
            .is_some_and(|ms| ms <= 1000.0 / speaker::SPEED + 1e-9),
        "frames come as it goes by: {:?}",
        d.again
    );
    d.later(10_000.0);
    assert_eq!(d.status(), Some(String::new()), "gone by");

    d.tap(Text::Play.name());
    d.later(10_000.0);
    d.greetings(&speaker::PLAYING);
    d.later(10_000.0);
    assert_eq!(d.status(), Some(String::new()));
    // The frame its last wait asked for finds nothing left to move.
    d.frame(Vec::new());
    assert!(
        d.again.is_some_and(|ms| ms > 10_000.0),
        "and the frames rest till the Band"
    );
    assert!(d.playing(), "the music plays on");
    assert_eq!(*d.app.session().project(), song);
}

/// D3: keys pick views and tracks; the key list, opened from the
/// settings, moves a key from one command to another and puts every key
/// back; a second Stop cuts the tails the first let ring.
#[test]
fn keys_pick_views_and_tracks_the_keyboard_page_rebinds_and_resets_them_and_a_second_stop_silences()
{
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let (mixer, sequencer) = (Text::ShowMixer.name(), Text::ShowSequencer.name());
    d.key("E", Modifiers::NONE);
    assert!(d.on(mixer), "E shows the mixer");
    d.key("Q", Modifiers::NONE);
    assert!(d.on(sequencer), "Q the sequencer");
    d.key("2", Modifiers::NONE);
    let second = d.app.session().project().tracks()[1].seq;
    assert_eq!(d.app.session().selection().track(), Some(second));

    d.key("Space", Modifiers::NONE);
    assert!(d.playing());
    let beat = d.sixteenth() * 4;
    assert!(d.hear(beat) > 0.0);
    d.tap(Text::Stop.name());
    assert!(!d.playing());
    assert!(d.hear(128) > 0.0, "a tail rings on after the first Stop");
    d.tap(Text::Stop.name());
    assert_eq!(d.said().as_deref(), Some(Text::SoundOff.name()));
    assert_eq!(d.hear(beat), 0.0, "the second cuts it");

    // U opens the settings, and its Keyboard key the key list.
    d.key("U", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::Keyboard.name());
    d.frame(Vec::new());
    // Its row lies just past the window's foot: the list scrolls to it.
    let list = d.centre("Sequencer: Q. Change");
    d.wheel(list, vec2(0.0, -120.0));
    d.later(500.0);
    d.frame(Vec::new());
    d.tap("Mixer: E. Change");
    d.frame(Vec::new());
    assert!(d.shows("Mixer: Press a key. Change"));
    d.key("Q", Modifiers::NONE);
    assert_eq!(d.said().as_deref(), Some("Mixer: Q, taken from Sequencer"));
    assert!(d.shows("Mixer: Q. Change") && d.shows("Sequencer: no key. Change"));
    // A note key stays the notes'; Escape stops listening.
    d.tap("Mixer: Q. Change");
    d.key("Z", Modifiers::NONE);
    assert_eq!(d.said().as_deref(), Some("Z is kept for playing"));
    d.tap("Mixer: Q. Change");
    d.key("Escape", Modifiers::NONE);
    assert!(d.shows("Mixer: Q. Change"), "Escape keeps the key");
    // Escape again closes the settings.
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows("Mixer: Q. Change"));
    d.key("Q", Modifiers::NONE);
    assert!(d.on(mixer), "Q shows the mixer now");
    let kept = d.kept.last().expect("the keys kept").clone();
    assert!(kept.contains(r#""Show(Mixer)":["KeyQ"]"#), "{kept}");

    // A later visit keeps them, and the basic keys put them back.
    let mut next = Driver::sized(vec2(1440.0, 900.0));
    next.app.settings(&kept);
    next.key("Q", Modifiers::NONE);
    assert!(next.on(mixer));
    next.key("U", Modifiers::NONE);
    next.frame(Vec::new());
    next.tap(Text::Keyboard.name());
    next.frame(Vec::new());
    next.tap(Text::KeysBasic.name());
    next.frame(Vec::new());
    assert!(next.shows("Mixer: E. Change") && next.shows("Sequencer: Q. Change"));
    assert_eq!(
        next.kept.last().map(String::as_str),
        Some(r#"{"version":2,"status":true,"metronome":{"on":false}}"#)
    );
}

/// D4: CONFU brings the device home from wherever it was: the sequencer
/// back on show, both side panels shut, the music playing on.
#[test]
fn home_shows_the_sequencer_with_the_panels_shut() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let (instrument, rack) = (Text::InstrumentPanel.name(), Text::EffectsRack.name());
    d.tap(Text::Play.name());
    d.tap(Text::ShowMixer.name());
    d.tap(Text::InstrumentKey.name());
    d.tap(Text::Fx.name());
    d.frame(Vec::new());
    assert!(d.on(Text::ShowMixer.name()), "the mixer on show");
    assert!(d.shows(instrument) && d.shows(rack));

    d.tap(Text::Confu.name());
    d.frame(Vec::new());
    assert!(d.on(Text::ShowSequencer.name()), "the sequencer again");
    assert!(!d.shows(instrument) && !d.shows(rack), "both panels shut");
    assert!(d.playing(), "the music plays on");
}

/// Home lets go of the focus, so the keys go back to the device.
#[test]
fn home_lets_go_of_the_focus() {
    let mut d = Driver::new();
    d.focus_on(Text::Confu.name());
    d.key("Space", Modifiers::NONE);
    let said = d.status().expect("a status");
    assert!(
        speaker::STOPPED.iter().any(|t| t.name() == said),
        "the key pressed CONFU: {said:?}"
    );
    d.key("Space", Modifiers::NONE);
    assert!(d.playing(), "Space is the device's again");
}

/// The dot display says the tempo as the music starts and stops, from
/// the keys or the page's media keys alike.
#[test]
fn the_dot_display_says_play_and_stop() {
    let mut d = Driver::new();
    let session = d.app.session();
    let tempo = (session.project().song(session.cue().song))
        .expect("a song")
        .tempo;
    let (play, stop) = (
        Text::PlayAt.with(tempo.round()),
        Text::StopAt.with(tempo.round()),
    );
    d.tap(Text::Play.name());
    d.frame(Vec::new());
    assert_eq!(d.status(), Some(play.clone()));
    d.later(500.0);
    assert_eq!(d.status(), Some(play), "while it goes by");
    d.app.transport(Input::Stop);
    d.frame(Vec::new());
    assert_eq!(d.status(), Some(stop));
}

/// The gear at the console's edge stands level with the speaker beside it,
/// and clear of the side tabs under it.
#[test]
fn the_gear_stands_level_with_the_speaker() {
    for window in [vec2(1440.0, 900.0), vec2(390.0, 700.0)] {
        for tab in ["GROOVER", "PLAYER", "MIXER"] {
            let mut d = Driver::sized(window);
            d.frame(Vec::new());
            d.tap(tab);
            d.idle(500.0);
            // The narrowest mixers have no speaker.
            if !d.shows(Text::DotDisplay.name()) {
                assert_eq!(tab, "MIXER");
                continue;
            }
            let [gear, speaker] = [Text::ShowSettings, Text::DotDisplay].map(|text| {
                let b = d.node(text.name()).bounds().expect("drawn");
                (b.y0 + b.y1) / 2.0
            });
            assert!((gear - speaker).abs() < 1.0, "{tab}: {gear} by {speaker}");
        }
    }
}
