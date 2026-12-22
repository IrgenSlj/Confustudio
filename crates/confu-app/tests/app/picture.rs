//! Tests of the screen's picture: what each mode shows, and that the
//! engine measures only what shows.

use super::returns::{desk, press};
use super::*;
use confu_engine::status::Picture;

/// Whether anything's name begins with `words`.
fn says(d: &Driver, words: &str) -> bool {
    (d.nodes.iter()).any(|(_, n)| d.name(n).is_some_and(|name| name.starts_with(words)))
}

/// The name that begins with `words`.
fn said(d: &Driver, words: &str) -> String {
    (d.nodes.iter())
        .filter_map(|(_, n)| d.name(n))
        .find(|name| name.starts_with(words))
        .unwrap_or_else(|| panic!("nothing says {words:?}"))
}

/// The master's levels.
fn levels(d: &Driver) -> String {
    let named = (d.nodes.iter()).filter_map(|(_, n)| d.name(n));
    let mut master = named.filter(|n| n.contains(" LUFS"));
    master.next().expect("the master's levels")
}

/// Turns the wheel to `bank`.
fn turn(d: &mut Driver, bank: &str) {
    for _ in 0..12 {
        if d.bank() == bank {
            return;
        }
        d.tap(Text::NextBank.name());
        d.frame(Vec::new());
    }
    panic!("no bank {bank:?}");
}

/// The engine slot of the last module track `n`'s sound goes through.
fn ends(d: &Driver, n: usize) -> usize {
    let project = d.app.session().project();
    let voice = (project.topology().voice(project.tracks()[n].target)).expect("a voice");
    let last = voice.effects.last().map_or(voice.instrument.id, |b| b.id);
    confu_song::slot_of(project, last).expect("a slot") as usize
}

/// Holds the first step for editing.
fn hold(d: &mut Driver) {
    let at = d.pad(0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
}

/// Stopped, the sequencer shows the pattern and the engine measures
/// nothing; playing, the selected track's sound, by its last module, and
/// a light a track.
#[test]
fn the_sequencer_shows_the_pattern_and_playing_shows_the_sound() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    d.hear(4_800);
    assert!(says(&d, "Pattern map"));
    assert!(!d.shows(Text::Waveform.name()));
    assert_eq!(d.engine.looking(), None, "stopped, nothing is measured");

    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.hear(4_800);
    assert!(d.shows(Text::Waveform.name()) && d.shows(Text::TrackHits.name()));
    assert!(!says(&d, "Pattern map"));
    let bass = ends(&d, d.track("Bass"));
    assert_eq!(d.engine.looking(), Some(bass));
    let sight = d.engine.sight().expect("it measures");
    assert!(matches!(sight.picture, Picture::Wave(_)), "a waveform");

    d.focus_track("Lead");
    d.hear(4_800);
    let lead = ends(&d, d.track("Lead"));
    assert_eq!(d.engine.looking(), Some(lead), "it follows the track");
    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.hear(4_800);
    assert_eq!(d.engine.looking(), None, "and stops with the song");
}

/// A held step shows its number, its note and what else makes it play,
/// over the pattern.
#[test]
fn a_held_step_shows_what_makes_it_play() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    hold(&mut d);
    let words = said(&d, "Step 01 / ");
    let note = words.rsplit(' ').next().expect("a note");
    assert!(note.ends_with(|c: char| c.is_ascii_digit()), "{words}");
    assert!(says(&d, "Vel ") && says(&d, "Pattern map"));
    d.focus_on("Held step ratchet");
    d.key("ArrowUp", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(said(&d, "Vel ").contains("2X"), "{}", said(&d, "Vel "));

    d.focus_track("Kick");
    hold(&mut d);
    assert!(!says(&d, "Vel "), "a drum's velocity is the large figure");
}

/// The mixer shows the selected strip's spectrum, with the EQ over a
/// channel's, its peak and RMS, the master's peak, loudness and limiter,
/// and what the channel sends.
#[test]
fn the_mixer_shows_the_spectrum_and_the_levels() {
    let mut d = desk();
    d.key("Space", Modifiers::NONE);
    press(&mut d, &Text::SelectTrack.with("Bass"));
    for _ in 0..4 {
        d.hear(4_800);
    }
    assert!(d.shows(Text::SpectrumEq.name()));
    let bass = ends(&d, d.track("Bass"));
    assert_eq!(d.engine.looking(), Some(bass));
    let sight = d.engine.sight().expect("it measures");
    assert!(matches!(sight.picture, Picture::Bands(_)), "a spectrum");
    let (strip, master) = (said(&d, "Peak "), levels(&d));
    assert!(strip.contains("RMS ") && !strip.contains('∞'), "{strip}");
    assert!(
        master.contains(" LUFS") && master.contains("Limit "),
        "{master}"
    );
    assert!(
        !master.contains("NaN") && !master.contains("−0.0"),
        "{master}"
    );
    assert!(d.engine.loudness().is_some(), "the program is measured");
    d.key("KeyQ", Modifiers::NONE);
    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.hear(4_800);
    assert!(!d.shows(Text::SpectrumEq.name()));
    assert_eq!(d.engine.looking(), None);
}

/// A page of the instrument's sound shows the curve its knobs shape.
#[test]
fn a_page_of_sound_shows_its_curve() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    for (bank, picture) in [("Filter", "Filter"), ("Envelope", "Envelope ")] {
        turn(&mut d, bank);
        let named = (d.nodes.iter().map(|(_, n)| n))
            .filter(|n| n.role() == Role::Image)
            .any(|n| d.name(n).is_some_and(|name| name.starts_with(picture)));
        assert!(named, "{bank} is drawn");
        assert!(!says(&d, "Pattern map"));
    }
    d.focus_track("Kick");
    d.frame(Vec::new());
    turn(&mut d, "Voice");
    assert!(says(&d, "Voice ") && !says(&d, "Pattern map"));
}

/// The pattern edited shows between two keys that turn it, and the ends
/// of the list turn no further.
#[test]
fn the_screen_turns_the_pattern_edited() {
    let (mut d, ..) = super::transport::two_patterns();
    let at = |d: &Driver| {
        let session = d.app.session();
        let shown = session.selection().pattern();
        let patterns = session.project().patterns();
        patterns.iter().position(|p| p.id == shown).expect("shown")
    };
    assert_eq!(at(&d), 0);
    assert!(!d.enabled(Text::PreviousPattern.name()));
    d.tap(Text::NextPattern.name());
    d.frame(Vec::new());
    assert_eq!(at(&d), 1);
    assert!(!d.enabled(Text::NextPattern.name()));
    d.tap(Text::PreviousPattern.name());
    d.frame(Vec::new());
    assert_eq!(at(&d), 0);
}

/// PROJECT says what plays, and how long the song is.
#[test]
fn project_says_what_plays() {
    let mut d = Driver::new();
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    let words = said(&d, "Pattern mode");
    assert!(
        words.contains(" sections") && words.contains(" bars"),
        "{words}"
    );
}

/// While a finger holds a control, the screen says its name and value.
#[test]
fn a_touched_control_says_its_value() {
    let mut d = Driver::new();
    let at = d.centre("Kick Tune") + vec2(0.0, -30.0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.frame(Vec::new());
    let value = |d: &Driver| d.node("Kick Tune").value().expect("a value").to_owned();
    let line = |d: &Driver| {
        let before = d.node("Kick Tune").value().expect("a value").to_owned();
        (d.nodes.iter())
            .filter(|(_, n)| n.role() == Role::Label)
            .filter_map(|(_, n)| d.name(n))
            .find(|name| name.ends_with(&format!(" {before}")))
    };
    let before = value(&d);
    assert!(line(&d).is_some(), "held at {before}");
    d.fingers(&[(1, Phase::Move, at + vec2(0.0, -40.0))]);
    d.frame(Vec::new());
    assert_ne!(value(&d), before);
    assert!(line(&d).is_some(), "and as it turns");
    d.fingers(&[(1, Phase::Up, at + vec2(0.0, -40.0))]);
    d.frame(Vec::new());
    assert!(line(&d).is_none(), "gone with the finger");
}

/// A knob a finger turns shows its curve from any bank.
#[test]
fn a_touched_knob_shows_its_curve() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    d.frame(Vec::new());
    assert_eq!(d.bank(), "Perform");
    let drawn = |d: &Driver| {
        (d.nodes.iter().map(|(_, n)| n))
            .any(|n| n.role() == Role::Image && d.name(n).as_deref() == Some("Filter"))
    };
    assert!(!drawn(&d));
    let at = d.centre("Cutoff") + vec2(0.0, -30.0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.frame(Vec::new());
    assert!(drawn(&d));
    d.fingers(&[(1, Phase::Up, at)]);
    d.frame(Vec::new());
    assert!(!drawn(&d));
}
