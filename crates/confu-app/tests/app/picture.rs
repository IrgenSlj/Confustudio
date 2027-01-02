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
    d.focus_track("Kick");
    d.hear(4_800);
    assert!(says(&d, "Pattern map"));
    assert!(!d.shows(Text::Waveform.name()));
    let told: Vec<_> = (d.nodes.iter()).filter_map(|(_, n)| d.name(n)).collect();
    let count = told.iter().filter(|name| name.ends_with("/16 steps"));
    assert_eq!(count.count(), 1, "how many are on is told: {told:?}");
    assert_eq!(d.engine.looking(), None, "stopped, nothing is measured");

    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    d.hear(4_800);
    assert!(d.shows(Text::Waveform.name()) && d.shows(Text::TrackHits.name()));
    assert!(!says(&d, "Pattern map"));
    let kick = ends(&d, d.track("Kick"));
    assert_eq!(d.engine.looking(), Some(kick));
    let sight = d.engine.sight().expect("it measures");
    assert!(matches!(sight.picture, Picture::Wave(_)), "a waveform");

    // An instrument with a filter shows it over its own sound.
    for name in ["Bass", "Lead"] {
        d.focus_track(name);
        d.hear(4_800);
        d.hear(4_800);
        let track = ends(&d, d.track(name));
        assert_eq!(d.engine.looking(), Some(track), "it follows the track");
        assert!(d.shows(Text::FilterPreview.name()) && !says(&d, "Pattern map"));
        let sight = d.engine.sight().expect("it measures");
        assert!(matches!(sight.picture, Picture::Bands(_)), "a spectrum");
    }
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

/// PROJECT names the song, says how long it is, and a tap on its map opens
/// a section on the pads. The sliders leave it the room.
#[test]
fn project_shows_the_song_and_a_tap_opens_a_section() {
    let mut d = Driver::with(Project::trailer(), vec2(1400.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    let words = said(&d, "Trailer");
    assert!(
        words.contains(" sections") && words.contains(" bars"),
        "{words}"
    );
    assert!(!d.shows(Text::SliderBanks.name()), "no sliders");
    // At the lower left the third line begins, in the middle of Drop 2.
    let map = d.node(Text::SongMap.name()).bounds().expect("a place");
    d.tap_at(pos2(map.x0 as f32 + 20.0, map.y1 as f32 - 30.0) * d.scale());
    d.frame(Vec::new());
    let picked = (d.nodes.iter().map(|(_, n)| n)).find(|n| {
        let row = d.name(n).is_some_and(|name| name.starts_with("Row "));
        row && n.toggled() == Some(Toggled::True)
    });
    let picked = picked.and_then(|n| d.name(n)).expect("a section");
    assert_eq!(picked, "Row 11 A11, 16 bars");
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

/// A knob a finger turns shows its curve from any bank, as a drum's voice
/// on PERFORM. The filter's knobs keep PERFORM's own picture.
#[test]
fn a_touched_knob_shows_its_curve() {
    let mut d = Driver::new();
    for (track, knob, curve) in [
        ("Kick", "Kick Decay", "Voice "),
        ("Lead", "Cutoff", "Filter"),
    ] {
        d.focus_track(track);
        turn(&mut d, "Perform");
        let drawn = |d: &Driver| {
            (d.nodes.iter().map(|(_, n)| n))
                .filter(|n| n.role() == Role::Image)
                .any(|n| d.name(n).is_some_and(|name| name.starts_with(curve)))
        };
        let always = curve == "Filter";
        assert_eq!(drawn(&d), always, "{knob} at rest");
        let at = d.centre(knob) + vec2(0.0, -30.0);
        d.fingers(&[(1, Phase::Down, at)]);
        d.frame(Vec::new());
        assert!(drawn(&d), "{knob} touched");
        d.fingers(&[(1, Phase::Up, at)]);
        d.frame(Vec::new());
        assert_eq!(drawn(&d), always, "{knob} let go");
    }
}

/// Every point of every picture: a drag moves the sliders beside it, the
/// point stays under the finger, and one undo takes the drag back.
#[test]
fn every_point_of_a_picture_moves_its_sliders_under_the_finger() {
    // The bank, the point, the way it goes, whether it keeps pace exactly,
    // and the sliders it moves.
    type Case<'a> = (&'a str, &'a str, Vec2, [bool; 2], &'a [&'a str]);
    let across = [true, false];
    let lead: &[Case] = &[
        (
            "Perform",
            "Cutoff point",
            vec2(-30.0, -20.0),
            across,
            &["Cutoff", "Resonance"],
        ),
        (
            "Perform",
            "Filter Env point",
            vec2(20.0, 0.0),
            across,
            &["Filter Env"],
        ),
        (
            "Source",
            "Detune point",
            vec2(20.0, 0.0),
            across,
            &["Detune"],
        ),
        (
            "Filter",
            "Cutoff point",
            vec2(-30.0, -20.0),
            across,
            &["Cutoff", "Resonance"],
        ),
        (
            "Filter",
            "Filter Env point",
            vec2(20.0, 0.0),
            across,
            &["Filter Env"],
        ),
        (
            "Filter",
            "Filter Decay point",
            vec2(10.0, 0.0),
            across,
            &["Filter Decay"],
        ),
        (
            "Envelope",
            "Attack point",
            vec2(20.0, 0.0),
            across,
            &["Attack"],
        ),
        (
            "Envelope",
            "Decay point",
            vec2(20.0, 0.0),
            across,
            &["Decay"],
        ),
        (
            "Envelope",
            "Sustain point",
            vec2(0.0, -20.0),
            [false, true],
            &["Sustain"],
        ),
        (
            "Envelope",
            "Release point",
            vec2(-20.0, 0.0),
            across,
            &["Release"],
        ),
        (
            "EQ gain",
            "Ch 3 Low Freq point",
            vec2(15.0, -20.0),
            [true, true],
            &["Lead Low"],
        ),
        (
            "EQ gain",
            "Ch 3 Mid Freq point",
            vec2(15.0, 20.0),
            [true, true],
            &["Lead Mid"],
        ),
        (
            "EQ gain",
            "Ch 3 High Freq point",
            vec2(-15.0, 20.0),
            [true, true],
            &["Lead High"],
        ),
        (
            "EQ gain",
            "Ch 3 Gain point",
            vec2(0.0, 20.0),
            [false, true],
            &["Lead Level"],
        ),
        (
            "EQ shape",
            "Ch 3 Mid Q point",
            vec2(-10.0, 0.0),
            [false, false],
            &["Lead Q"],
        ),
        (
            "Sends",
            "Ch 3 Pan point",
            vec2(20.0, 0.0),
            across,
            &["Lead Pan"],
        ),
        (
            "Sends",
            "Ch 3 Send A point",
            vec2(20.0, 0.0),
            across,
            &["Lead Delay"],
        ),
    ];
    let kick: &[Case] = &[(
        "Voice",
        "Kick Decay point",
        vec2(20.0, -20.0),
        [true, true],
        &["Kick Decay", "Kick Punch"],
    )];
    let value = |d: &Driver, name: &str| d.node(name).numeric_value().expect("a value");
    let mut d = Driver::new();
    for (track, cases) in [("Lead", lead), ("Kick", kick)] {
        d.focus_track(track);
        for (bank, point, by, exact, sliders) in cases {
            turn(&mut d, bank);
            d.idle(600.0);
            let undoes = d.can_undo();
            let from = d.centre(point);
            let before: Vec<f64> = sliders.iter().map(|s| value(&d, s)).collect();
            d.drag_by(point, *by);
            d.frame(Vec::new());
            let after: Vec<f64> = sliders.iter().map(|s| value(&d, s)).collect();
            for (n, slider) in sliders.iter().enumerate() {
                assert_ne!(before[n], after[n], "{bank}: {point} moves {slider}");
            }
            let gone = d.centre(point) - from;
            let by = *by - by.normalized() * SLOP;
            for (axis, exact) in exact.iter().enumerate() {
                let (gone, by) = (gone[axis], by[axis]);
                assert!(
                    !exact || (gone - by).abs() < 1.5,
                    "{point}: {gone} for {by}"
                );
            }
            d.key("KeyZ", Modifiers::COMMAND);
            d.frame(Vec::new());
            let back: Vec<f64> = sliders.iter().map(|s| value(&d, s)).collect();
            assert_eq!(back, before, "{point}: one undo");
            assert_eq!(d.can_undo(), undoes, "{point}: one step");
        }
    }
}

/// Two fingers move two points at once, a slider moves its point as the
/// point moves it, and a held step takes the value as its lock.
#[test]
fn points_take_a_finger_each_and_lock_a_held_step() {
    let mut d = Driver::new();
    d.focus_track("Lead");
    turn(&mut d, "Envelope");
    let value = |d: &Driver, name: &str| d.node(name).numeric_value().expect("a value");
    let (a, r) = (d.centre("Attack point"), d.centre("Release point"));
    let (attack, release) = (value(&d, "Attack"), value(&d, "Release"));
    d.fingers(&[(1, Phase::Down, a), (2, Phase::Down, r)]);
    let by = vec2(20.0, 0.0);
    d.fingers(&[(1, Phase::Move, a + by), (2, Phase::Move, r - by)]);
    d.fingers(&[(1, Phase::Up, a + by), (2, Phase::Up, r - by)]);
    d.frame(Vec::new());
    assert!(value(&d, "Attack") > attack && value(&d, "Release") < release);

    let stands = d.centre("Attack point");
    d.drag_by("Attack", vec2(0.0, 40.0));
    d.frame(Vec::new());
    assert!(
        d.centre("Attack point").x < stands.x,
        "the slider moves its point"
    );

    let song = value(&d, "Release");
    hold(&mut d);
    turn(&mut d, "Envelope");
    d.drag_by("Release point", vec2(20.0, 0.0));
    d.frame(Vec::new());
    let locks = |d: &Driver| d.step_at(0).map(|s| s.locks.len());
    assert_eq!(locks(&d), Some(1), "{:?} {:?}", names(&d), d.step_at(0));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert_eq!(value(&d, "Release"), song, "only the step has it");
}

/// What the last frame painted within `area`, as one figure that moves
/// with anything drawn there.
fn inked(d: &Driver, area: Rect) -> f64 {
    (d.painted().iter())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
            _ => None,
        })
        .flat_map(|m| &m.vertices)
        .filter(|v| area.contains(v.pos))
        .map(|v| f64::from(v.pos.y))
        .sum()
}

/// A strip picked in the mixer has the screen edit its channel: a turn on
/// the screen bends the curve there and the strip's own, no other's. Then
/// the same track's note moves in the roll.
#[test]
fn mixer_links_channel_screen_mixer_edits_real() {
    let mut d = desk();
    press(&mut d, &Text::SelectTrack.with("Bass"));
    turn(&mut d, Text::BankEqGain.name());
    d.idle(600.0);
    let place = |d: &Driver, label: &str| {
        let b = d.node(label).bounds().expect("bounds");
        let at = |x, y| pos2(x as f32, y as f32);
        Rect::from_min_max(at(b.x0, b.y0), at(b.x1, b.y1))
    };
    // The curve at the high end of the picture, and a strip's name screen.
    let mut ends = place(&d, Text::SpectrumEq.name());
    ends.min.x = ends.max.x - ends.width() * 0.05;
    let strip = place(&d, &Text::SelectTrack.with("Bass"));
    let other = place(&d, &Text::SelectTrack.with("Lead"));
    let seen = |d: &Driver| [ends, strip, other].map(|area| inked(d, area));
    let flat = seen(&d);
    d.focus_on("Bass High");
    for _ in 0..6 {
        d.key("ArrowUp", Modifiers::NONE);
    }
    d.idle(600.0);
    let high = d.node("Bass High").value().map(str::to_owned);
    assert_ne!(high.as_deref(), Some("0.0 dB"));
    let bent = seen(&d);
    assert!((bent[0] - flat[0]).abs() > 1.0, "the screen's curve bends");
    assert!((bent[1] - flat[1]).abs() > 1.0, "and the strip's");
    assert!(
        (bent[2] - flat[2]).abs() < 0.01,
        "another strip keeps its own"
    );

    d.key("KeyQ", Modifiers::NONE);
    d.focus_track("Bass");
    press(&mut d, Text::ShowRoll.name());
    let steps = |d: &Driver| {
        let named = (d.nodes.iter()).filter_map(|(_, n)| d.name(n));
        let mut on: Vec<_> = named
            .filter_map(|n| n.split_once(", step ").map(|(_, at)| at.to_owned()))
            .collect();
        on.sort();
        on
    };
    let before = steps(&d);
    assert!(before.contains(&"1".to_owned()) && !before.contains(&"2".to_owned()));
    let first = (d.nodes.iter())
        .filter_map(|(_, n)| d.name(n))
        .find(|n| n.ends_with(", step 1"))
        .expect("the first note");
    d.focus_on(&first);
    d.key("ArrowRight", Modifiers::NONE);
    d.frame(Vec::new());
    let after = steps(&d);
    assert!(after.contains(&"2".to_owned()) && !after.contains(&"1".to_owned()));
    assert!(!d.lit(0) && d.lit(1), "in the song too");
}

/// B4: the key under a send's name moves it before the fader and back, one
/// undo step each; the mixer's levels say which leave early.
#[test]
fn mixer_pre_fader_sends_have_a_key_under_their_name() {
    let mut d = Driver::new();
    d.focus_track("Lead");
    let marked = |d: &Driver| {
        let mark = format!(" {}", Text::SendPre.name());
        (d.nodes.iter()).any(|(_, n)| d.name(n).is_some_and(|name| name.contains(&mark)))
    };
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!marked(&d));
    d.key("KeyQ", Modifiers::NONE);
    d.frame(Vec::new());
    turn(&mut d, "Sends");
    let key = Text::SendsBefore.with("Delay");
    let early = |d: &Driver| {
        let project = d.app.session().project();
        let set = project.params().get(&project.topology().mixer);
        set.and_then(|m| m.iter().find(|(id, _)| id.ends_with("_send_a_pre")))
            .map(|(_, value)| *value)
    };
    assert!(!d.on(&key));
    press(&mut d, &key);
    assert!(d.on(&key));
    assert_eq!(early(&d), Some(1.0));
    d.drag("Lead Delay", 20.0);
    d.frame(Vec::new());
    assert!(d.on(&key), "its level is its own");
    press(&mut d, &key);
    assert!(!d.on(&key));
    d.key("KeyZ", Modifiers::COMMAND);
    d.frame(Vec::new());
    assert!(d.on(&key), "undo");
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(marked(&d), "the mixer says so");
}
