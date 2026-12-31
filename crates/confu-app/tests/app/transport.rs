//! Tests of transport: play, tap, tempo, mute, record and pattern cues.

use confu_widgets::style::colour;

use super::*;

#[test]
fn play_starts_the_engine_when_the_finger_lands() {
    let mut d = Driver::new();
    assert!(!d.engine.playing());
    let at = d.centre("Play");
    d.down(at);
    assert!(
        d.engine.playing(),
        "playing on the press, before any release"
    );
    d.up(at);
    assert!(d.engine.playing(), "the release does nothing more");
    assert!(d.node("Pause").role() == Role::Button);
    d.tap("Pause");
    assert!(!d.engine.playing());
}

/// A tap whose press and release reach the same frame, as a trackpad's
/// tap sends them, still acts, once.
#[test]
fn a_tap_quicker_than_a_frame_still_acts_once() {
    let mut d = Driver::new();
    let at = d.centre("Play");
    let tap = |d: &mut Driver, at| {
        d.step(
            vec![Event::PointerMoved(at), button(at, true), button(at, false)],
            vec![touch(MOUSE, Phase::Down, at), touch(MOUSE, Phase::Up, at)],
        );
    };
    tap(&mut d, at);
    assert!(d.engine.playing());
    d.frame(Vec::new());
    assert!(d.engine.playing(), "acts once");
    let pause = d.centre("Pause");
    tap(&mut d, pause);
    assert!(!d.engine.playing());
}

#[test]
fn a_fader_drag_reaches_the_engine_and_undoes_in_one_step() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let before = d.mixer("ch1_gain");
    d.drag_by(&label, vec2(0.0, 120.0));
    let after = d.mixer("ch1_gain");
    assert!(
        after < before - 1.0,
        "the drag pulled the fader down: {before} → {after}"
    );
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(
        d.mixer("ch1_gain").to_bits(),
        before.to_bits(),
        "one step undoes the whole drag"
    );
    d.key("KeyZ", Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(d.mixer("ch1_gain").to_bits(), after.to_bits());
}

/// A finger resting on a fader longer than a lease still holds its drag:
/// the frames go on while it is down, so the whole drag is one step.
#[test]
fn a_drag_that_rests_midway_is_still_one_step() {
    let mut d = Driver::in_mixer();
    let label = d.level(0);
    let before = d.mixer("ch1_gain");
    let from = d.centre(&label);
    d.down(from);
    d.moved(from + vec2(0.0, 40.0));
    for _ in 0..180 {
        d.frame(Vec::new());
    }
    d.moved(from + vec2(0.0, 80.0));
    d.up(from + vec2(0.0, 80.0));
    assert!(d.mixer("ch1_gain") < before - 1.0);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.mixer("ch1_gain").to_bits(), before.to_bits());
}

#[test]
fn mute_and_tempo_reach_the_engine() {
    let mut d = Driver::in_mixer();
    assert!(!d.silent(0));
    d.tap(&Text::MuteOf.with(d.strip(0)));
    assert!(d.silent(0));
    let tempo = d.engine.tempo();
    d.drag_by("Tempo", vec2(0.0, -40.0));
    assert!(d.engine.tempo() > tempo, "{tempo} → {}", d.engine.tempo());
}

/// Record arms, red on the glass; Play then counts one bar in before it
/// records from the downbeat, and disarmed, Play plays at once. The
/// CLICK light, like Shift+K, switches the click the engine plays.
#[test]
fn armed_record_counts_one_bar_before() {
    let mut d = Driver::new();
    d.app.settings(r#"{"tape":0}"#);
    let reads = |d: &Driver, label: &str| {
        let node = d.node(label);
        node.value().unwrap_or_default().to_owned()
    };
    // Runs the engine `frames` on, and reports its clock to the app as
    // the page does.
    let run = |d: &mut Driver, frames: usize| {
        d.hear(frames);
        let (frame, playing) = (d.engine.frame(), d.engine.playing());
        d.app.clock(frame, 48_000.0, playing);
        d.frame(Vec::new());
    };
    let click = Text::Click.name();
    assert!(!d.on(click), "the click starts off");
    d.tap(click);
    assert!(d.on(click));
    assert!(d.engine.click(), "the engine clicks");

    d.tap(Text::Record.name());
    assert_eq!(reads(&d, Text::Transport.name()), Text::Armed.name());
    d.tap(Text::Play.name());
    run(&mut d, 4_800);
    assert_eq!(reads(&d, Text::Transport.name()), Text::Count.name());
    assert_eq!(reads(&d, Text::Position.name()), "1.1", "the count holds");
    assert!(d.engine.counting_in());
    // A bar of 4 beats at the song's tempo, and a beat into the song.
    let beat = (48_000.0 * 60.0 / d.engine.tempo()).round() as usize;
    run(&mut d, 5 * beat);
    assert_eq!(reads(&d, Text::Transport.name()), Text::Rec.name());
    assert_ne!(reads(&d, Text::Position.name()), "1.1", "it moves on");

    d.tap(Text::Stop.name());
    run(&mut d, 128);
    d.tap(Text::Record.name());
    assert_eq!(reads(&d, Text::Transport.name()), Text::Stop.name());
    d.tap(Text::Play.name());
    run(&mut d, 4_800);
    assert_eq!(reads(&d, Text::Transport.name()), Text::Play.name());
    assert!(!d.engine.counting_in(), "no count without the arm");

    d.key("KeyK", Modifiers::SHIFT);
    assert!(!d.on(click), "Shift+K switches it back");
    assert!(!d.engine.click());
}

/// A driver on the factory song with an empty second pattern "Empty";
/// with the first pattern's ID and the empty one's.
pub fn two_patterns() -> (Driver, PatternId, PatternId) {
    let mut session = Session::new(Project::legacy_factory());
    let first = session.cue().pattern;
    let empty = session.project().fresh_pattern_id().expect("room for one");
    let name = "Empty".into();
    let add = Command::AddPattern {
        pattern: empty,
        name,
        copy: None,
        at: 1,
    };
    session.apply(Actor::User, None, add, 0.0).unwrap();
    let d = Driver::with(session.project().clone(), vec2(1024.0, 768.0));
    (d, first, empty)
}

/// C1, C12: ] chooses the next pattern, and the engine starts it when the
/// playing one ends its loop; [ goes back the same way.
#[test]
fn selecting_a_pattern_cues_it_for_the_loop_end() {
    let (mut d, first, empty) = two_patterns();
    let cued = |d: &Driver| {
        let s = d.app.session();
        (s.cue().pattern, s.selection().pattern())
    };
    let lp = *d.lengths().iter().max().unwrap() as usize * d.sixteenth();
    d.tap(Text::Play.name());
    assert!(d.hear(lp / 4) > 0.1, "the first pattern plays");
    d.key("BracketRight", Modifiers::NONE);
    assert_eq!(cued(&d), (empty, empty));
    assert!(d.hear(lp / 2) > 0.1, "until its loop ends");
    d.hear(lp / 4 + 2 * lp);
    assert!(
        d.hear(lp) < 0.005,
        "then the empty one, once the tails ring out"
    );
    d.key("BracketLeft", Modifiers::NONE);
    assert_eq!(cued(&d), (first, first));
    assert!(d.hear(2 * lp) > 0.1, "and the first again");
}

/// While playing, the glass reads the pattern the selected track plays,
/// and the one cued until the track really switches; meanwhile the pads,
/// which show the cued one, mark no step.
#[test]
fn the_glass_shows_the_playing_pattern_until_the_track_switches() {
    let (mut d, first, _) = two_patterns();
    let reads = |d: &Driver| {
        let node = d.node(Text::Playback.name());
        node.value().unwrap_or_default().to_owned()
    };
    let name = d
        .app
        .session()
        .project()
        .pattern(first)
        .unwrap()
        .name
        .clone();
    let lp = *d.lengths().iter().max().unwrap() as usize * d.sixteenth();
    assert!(!d.shows(Text::Playback.name()), "nothing plays");
    d.tap(Text::Play.name());
    d.hear(lp / 4);
    assert_eq!(reads(&d), Text::PlayingIs.with(&name));
    assert!(d.playing_pad().is_some());
    d.key("BracketRight", Modifiers::NONE);
    d.hear(lp / 4);
    let both = [Text::PlayingIs.with(&name), Text::QueuedIs.with("Empty")];
    assert_eq!(reads(&d), both.join(", "));
    assert_eq!(d.playing_pad(), None, "the pads show the pattern to come");
    d.hear(lp);
    assert_eq!(reads(&d), Text::PlayingIs.with("Empty"));
    assert!(d.playing_pad().is_some());
    d.tap(Text::Stop.name());
    d.hear(128);
    assert!(!d.shows(Text::Playback.name()));
}

/// In song mode the song goes from section to section by itself: the glass
/// names the pattern that plays and calls none queued.
#[test]
fn the_glass_calls_nothing_queued_while_the_song_plays_its_sections() {
    let mut d = Driver::with(Project::trailer(), vec2(1400.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.tap(Text::SongTab.name());
    if !d.app.session().cue().song_mode {
        d.tap(Text::SongModeOf.name());
    }
    assert!(d.app.session().cue().song_mode);
    d.tap(Text::Play.name());
    let first = d.app.session().cue().pattern;
    let first = d.app.session().project().pattern(first).unwrap();
    let first = Text::PlayingIs.with(&first.name);
    let reads = |d: &Driver| {
        let node = d.node(Text::Playback.name());
        node.value().unwrap_or_default().to_owned()
    };
    let mut others = 0;
    for _ in 0..24 {
        d.hear(48_000);
        let now = reads(&d);
        let queued = Text::QueuedIs.with("");
        assert!(!now.contains(queued.trim()), "{now}");
        others += usize::from(now != first);
    }
    assert!(others > 0, "it never left its first section");
}

#[test]
fn an_armed_count_in_ends_when_the_engines_clock_plays() {
    let mut d = Driver::new();
    d.app.transport(Input::Arm(true));
    d.app.transport(Input::PlayPause);
    d.frame(Vec::new());
    let state = |d: &Driver| d.app.session().transport().state();
    assert_eq!(state(&d), State::CountingIn);
    d.app.clock(4_800, 48_000.0, false);
    assert_eq!(state(&d), State::CountingIn, "the engine is still counting");
    d.app.clock(96_000, 48_000.0, true);
    assert_eq!(state(&d), State::Playing);
}

/// What a screen key shows: the line at its left edge, and its face and
/// icon on a grid inside that line.
fn key_paint(d: &Driver, text: Text) -> (Color32, Vec<Color32>) {
    let b = d.node(text.name()).bounds().expect("bounds");
    let at = |x: f64, y: f64| {
        d.colour_at(pos2(
            (b.x0 + x * (b.x1 - b.x0)) as f32,
            (b.y0 + y * (b.y1 - b.y0)) as f32,
        ))
    };
    let steps = || (3..=17).map(|i| f64::from(i) / 20.0);
    let inside = steps().flat_map(|y| steps().map(move |x| (x, y)));
    let line = d.colour_at(pos2(b.x0 as f32 + 1.0, (b.y0 + b.y1) as f32 / 2.0));
    (line, inside.map(|(x, y)| at(x, y)).collect())
}

/// A screen key that is on, or held, takes a grey line round itself and
/// keeps its icon as it was. Record's line and icon go the same red. The
/// player's keys are the groovebox's.
#[test]
fn a_screen_key_that_is_on_has_a_grey_line_and_its_own_icon() {
    // Large enough for the line to have a solid middle.
    let mut d = Driver::sized(vec2(1600.0, 1600.0));
    let c = d.app.tokens().colours.clone();
    let [grey, red] = [c.screen_key_on_line, c.screen_key_rec].map(colour);
    let icons = |inside: &[Color32]| {
        inside
            .iter()
            .filter(|&&p| p == colour(c.screen_icon))
            .count()
    };

    let (off, stop) = key_paint(&d, Text::Stop);
    assert!(off != grey && icons(&stop) > 20, "off: {off:?}");
    let at = d.centre(Text::Stop.name());
    d.down(at);
    assert_eq!(key_paint(&d, Text::Stop), (grey, stop.clone()), "held");
    d.up(at);
    d.frame(Vec::new());
    assert_eq!(key_paint(&d, Text::Stop), (off, stop), "let go");

    d.tap(Text::Play.name());
    d.frame(Vec::new());
    let (line, pause) = key_paint(&d, Text::Pause);
    assert_eq!(line, grey, "playing");
    assert!(icons(&pause) > 20, "its icon stays light");

    let (_, record) = key_paint(&d, Text::Record);
    d.tap(Text::Record.name());
    d.frame(Vec::new());
    let (line, armed) = key_paint(&d, Text::Record);
    assert_eq!(line, red, "armed");
    let reddened: Vec<_> = (record.iter())
        .map(|&p| if p == colour(c.screen_icon) { red } else { p })
        .collect();
    assert_eq!(armed, reddened, "the same icon, red");

    d.tap("PLAYER");
    d.frame(Vec::new());
    let (_, browse) = key_paint(&d, Text::BrowsePage);
    d.tap(Text::BrowsePage.name());
    d.frame(Vec::new());
    assert_eq!(
        key_paint(&d, Text::BrowsePage),
        (grey, browse),
        "the player"
    );
}
