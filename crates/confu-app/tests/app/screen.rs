//! Tests of the screen and its saver: the band, the dot display and its history.

use super::*;

/// What the Band's widget says under it: the tip showing.
fn tip(d: &Driver) -> Option<String> {
    let node = (d.nodes.iter().map(|(_, n)| n))
        .find(|n| d.name(n).as_deref() == Some(Text::WakeScreen.name()))?;
    node.description().map(str::to_owned)
}

/// Every vertex the last frame painted, summed: it moves when anything
/// drawn moves.
fn drawn(d: &Driver) -> f64 {
    (d.painted().iter())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
            _ => None,
        })
        .flat_map(|m| &m.vertices)
        .map(|v| f64::from(v.pos.x) * 3.0 + f64::from(v.pos.y))
        .sum()
}

/// Plays on for `ms` as a host does, the engine reporting twice a second.
fn play_for(d: &mut Driver, ms: f64) {
    for _ in 0..(ms / 500.0).round() as usize {
        d.time += 0.5 - 1.0 / 60.0;
        d.hear(24_000);
    }
}

/// Opens the settings and previews the screensaver from there.
fn preview(d: &mut Driver) {
    d.key("KeyU", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::PreviewScreensaver.name());
    d.frame(Vec::new());
}

/// A minute with no hands on the device, two while it plays, the Band
/// takes the whole screen with a tip under it, a new one every eight
/// seconds: how to start, stopped; what to try, playing. Its members move
/// on their own. Any input wakes the screen, and waking never stops the
/// music; Escape on the Band hands the keyboard to the wheel's bank.
#[test]
fn the_screensaver_teaches_stopped_and_playing_and_wakes_without_stopping() {
    let mut d = Driver::new();
    let wake = Text::WakeScreen.name();
    d.later(59_000.0);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "not yet");
    d.later(1_500.0);
    d.frame(Vec::new());
    assert!(d.shows(wake), "a minute stopped");
    assert!(
        d.place(wake).contains_rect(d.place(Text::Record.name())),
        "over the screen's keys too"
    );
    assert_eq!(tip(&d).as_deref(), Some(Text::TipPad.name()));
    assert_eq!(d.again, Some(0.0), "the Band moves");
    let before = drawn(&d);
    d.later(1_000.0);
    assert!((drawn(&d) - before).abs() > 1.0, "and something moved");
    d.later(8_000.0);
    d.frame(Vec::new());
    assert_eq!(
        tip(&d).as_deref(),
        Some(Text::TipShape.name()),
        "eight seconds a tip"
    );
    // Held still, it waits for the next tip.
    d.app.motion(true, d.time * 1000.0);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.again.is_some_and(|ms| ms > 1_000.0), "{:?}", d.again);
    d.app.motion(false, d.time * 1000.0);
    // Any key wakes it.
    d.key("ArrowDown", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "a key wakes it");
    // Previewed from the settings, it has the keyboard; Escape wakes it
    // and the wheel's bank has it.
    preview(&mut d);
    assert!(d.shows(wake), "Preview shows it");
    assert!(
        !d.shows(Text::StatusOnScreen.name()),
        "and shuts the settings"
    );
    assert_eq!(d.focused().as_deref(), Some(wake));
    assert_eq!(
        tip(&d).as_deref(),
        Some(Text::TipPad.name()),
        "from the first tip"
    );
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "Escape wakes it");
    let bank = d.focused().expect("a focused control");
    assert!(bank.ends_with(" bank"), "{bank}");
    assert_eq!(d.node(&bank).is_selected(), Some(true), "the showing bank");
    // Playing, it waits two minutes and teaches what to try.
    d.tap(Text::Play.name());
    assert!(d.playing());
    play_for(&mut d, 118_000.0);
    assert!(!d.shows(wake), "not yet while playing");
    play_for(&mut d, 3_000.0);
    d.frame(Vec::new());
    assert!(d.shows(wake), "two minutes while playing");
    assert_eq!(tip(&d).as_deref(), Some(Text::TipShare.name()));
    // Beside the Band, a click wakes it, and the music plays on.
    let corner = d.node(wake).bounds().expect("bounds");
    let corner = pos2(corner.x0 as f32 + 4.0, corner.y0 as f32 + 4.0) * d.scale();
    d.tap_at(corner);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "a click wakes it");
    assert!(d.playing(), "and the music plays on");
}

/// A tap on a member of the Band wakes the screen on that member's
/// track: the track is selected, the dot display names it, and an ember
/// ring goes out from the tap and fades.
#[test]
fn tapping_a_band_member_wakes_the_screen_on_its_track() {
    let mut d = Driver::new();
    preview(&mut d);
    let wake = Text::WakeScreen.name();
    let tracks = d.app.session().project().tracks().to_vec();
    assert_eq!(tracks.len(), 7);
    // The middle member, the fourth of seven, stands at the middle.
    let band = d.node(wake).bounds().expect("bounds");
    let at = pos2(
        (band.x0 + band.x1) as f32 / 2.0,
        (band.y0 + 0.6 * (band.y1 - band.y0)) as f32,
    ) * d.scale();
    let embers = |d: &Driver| {
        (d.painted().iter())
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .flat_map(|m| &m.vertices)
            .filter(|v| {
                let [r, g, b, a] = v.color.to_array().map(f32::from);
                // The ring's ember, faded: red, a quarter as green, half
                // that blue.
                a > 8.0 && r > 8.0 && (g / r - 0.267).abs() < 0.03 && (b / r - 0.133).abs() < 0.03
            })
            .count()
    };
    d.tap_at(at);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "the tap wakes it");
    let picked = d.app.session().selection().track();
    assert_eq!(picked, Some(tracks[3].seq), "on the middle member's track");
    let named = format!("{} UP FRONT", tracks[3].name.to_uppercase());
    assert_eq!(named, "HAT UP FRONT");
    assert_eq!(d.said().as_deref(), Some(named.as_str()));
    assert!(embers(&d) > 0, "a ring goes out");
    d.later(500.0);
    assert_eq!(embers(&d), 0, "and fades");
}

/// The Band is the tracks whose keys show, eight at most, the master left
/// out: scrolling the track keys wakes the screen, and the Band that comes
/// back starts from the first key in view.
#[test]
fn the_band_is_the_tracks_whose_keys_show() {
    let mut d = Driver::with(Project::trailer(), vec2(1024.0, 768.0));
    let wake = Text::WakeScreen.name();
    let tracks: Vec<_> = (d.app.session().project().tracks().iter())
        .map(|t| (t.seq, t.name.clone()))
        .collect();
    assert_eq!(tracks.len(), 12);
    // The first member of eight, by the width the stage gives each.
    let first = |d: &mut Driver| {
        let screen = d.place(wake);
        let span = (screen.width() - 96.0) / 8.0;
        let at = screen.center() + vec2(-3.5 * span, 0.15 * screen.height());
        d.tap_at(at * d.scale());
        d.frame(Vec::new());
        assert!(!d.shows(wake));
        d.app.session().selection().track()
    };
    preview(&mut d);
    assert_eq!(first(&mut d), Some(tracks[0].0));
    preview(&mut d);
    let key = tracks[4].1.clone();
    let (from, at) = (d.place(&key).left(), d.centre(&key));
    d.wheel(at, vec2(-300.0, 0.0));
    d.frame(Vec::new());
    assert!(!d.shows(wake), "scrolling the keys wakes it");
    assert!(d.place(&key).left() < from - 50.0, "and scrolls them");
    preview(&mut d);
    assert_eq!(first(&mut d), Some(tracks[4].0), "eight still, to the last");
}

/// A press sliding left along the dot display undoes a step each 48
/// pixels, right redoes, as it goes, and sounds nothing; a tap plays the
/// focused track for a tap's length: a drum track's voice, a melodic
/// track's picked note or its root.
#[test]
fn the_dot_display_slides_through_the_history_and_a_tap_plays_the_track() {
    let mut d = Driver::in_mixer();
    let mut songs = vec![d.app.session().project().clone()];
    for name in ["Kick", "Bass", "Lead"] {
        let level = d.level(d.track(name));
        d.drag_by(&level, vec2(0.0, 40.0));
        songs.push(d.app.session().project().clone());
    }
    let display = Text::DotDisplay.name();
    d.drag(display, -100.0);
    assert!(*d.app.session().project() == songs[1], "two steps back");
    d.drag(display, 50.0);
    assert!(*d.app.session().project() == songs[2], "one forward");
    d.drag(display, 40.0);
    assert!(*d.app.session().project() == songs[2], "too short a slide");
    assert!(d.sent().is_empty(), "no slide sounds");
    assert!(d.hear(4800) < 1e-6, "nor does the engine");

    let played = confu_app::play::PLAYED as f32;
    let instrument = |d: &Driver, name: &str| {
        let project = d.app.session().project();
        let track = &project.tracks()[d.track(name)];
        let slot = confu_song::slot_of(project, track.target).expect("a slot");
        (u16::try_from(slot).expect("a slot"), track.clone())
    };
    d.focus_track("Kick");
    let (slot, kick) = instrument(&d, "Kick");
    let voice = kick.voice().expect("a drum track") as f32;
    d.tap(display);
    assert_eq!(d.sent(), [(slot, true, voice, played)]);
    assert!(d.hear(4800) > 0.01, "the engine plays it");
    d.idle(200.0);
    assert_eq!(d.sent(), [(slot, false, voice, 0.0)], "a tap's length");

    d.focus_track("Bass");
    let (slot, bass) = instrument(&d, "Bass");
    let TrackKind::Melodic { root, .. } = bass.kind else {
        panic!("the bass is melodic");
    };
    let pitch = |note: i32| (root + f64::from(note) / 12.0) as f32;
    d.tap(display);
    assert_eq!(d.sent()[0], (slot, true, pitch(0), played), "the root");
    d.idle(200.0);
    d.key("KeyQ", Modifiers::NONE);
    let pattern = d.app.session().selection().pattern();
    let sequence = (d.app.session().project().sequence(bass.seq, pattern)).expect("the bass plays");
    let (step, note) = (sequence.steps[..16].iter().enumerate())
        .find_map(|(n, s)| Some((n, s.as_ref()?.note.filter(|&n| n != 0)?)))
        .expect("a note off the root");
    let pad = d.pad(step);
    d.fingers(&[(1, Phase::Down, pad)]);
    d.idle(400.0);
    d.fingers(&[(1, Phase::Up, pad)]);
    assert_eq!(d.picks(), [step]);
    d.sent();
    d.tap(display);
    assert_eq!(d.sent(), [(slot, true, pitch(note), played)], "the pick's");
}

/// The master's key held throws the Band a party on the whole glass: every
/// member hops on the beat, the tempo's while nothing plays, and playing on
/// does not end it. The key held again does, and so does a tap on the
/// glass. A tap on the key still takes the mix in hand.
#[test]
fn screen_holding_master_throws_band_party() {
    let mut d = Driver::new();
    let (wake, party) = (Text::WakeScreen.name(), Text::PartyTip.name());
    let hold = |d: &mut Driver| {
        let at = d.centre(Text::MasterKey.name());
        d.fingers(&[(5, Phase::Down, at)]);
        d.idle(600.0);
        let early = d.said();
        d.idle(200.0);
        let said = d.said();
        d.fingers(&[(5, Phase::Up, at)]);
        d.frame(Vec::new());
        (early, said)
    };
    let (early, said) = hold(&mut d);
    assert_ne!(early.as_deref(), Some(Text::Party.name()), "not yet");
    assert_eq!(said.as_deref(), Some(Text::Party.name()));
    assert_eq!(tip(&d).as_deref(), Some(party));
    assert!(d.app.session().selection().track().is_some(), "no tap");

    // Stopped at 122 beats a minute they still leap, and land.
    let mut seen = Vec::new();
    for _ in 0..60 {
        d.frame(Vec::new());
        seen.push(drawn(&d));
    }
    seen.dedup();
    assert!(seen.len() > 20, "they move: {}", seen.len());

    // Pads, keys and the transport go on under it.
    d.key("Space", Modifiers::NONE);
    d.tap("Snare");
    d.hear(24_000);
    assert!(d.playing() && d.shows(wake), "the party goes on");

    let (_, said) = hold(&mut d);
    assert_eq!(said.as_deref(), Some(Text::PartyOver.name()));
    assert!(!d.shows(wake));

    hold(&mut d);
    assert!(d.shows(wake));
    d.tap(wake);
    d.frame(Vec::new());
    assert!(!d.shows(wake), "a tap on the glass ends it too");
}
