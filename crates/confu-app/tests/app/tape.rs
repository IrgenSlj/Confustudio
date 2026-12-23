//! Tests of what the settings give the transport: the tape Stop runs down,
//! and how the metronome clicks and counts in.

use super::*;
use confu_engine::metronome::Sound;
use confu_song::{Chain, TopologyEdit};

/// Runs the engine `frames` on and reports its clock to the app, as the
/// page does. Returns the loudest sample of them.
pub(super) fn run(d: &mut Driver, frames: usize) -> f32 {
    let peak = d.hear(frames);
    let (frame, playing) = (d.engine.frame(), d.engine.playing());
    d.app.clock(frame, 48_000.0, playing);
    d.frame(Vec::new());
    peak
}

fn beat(d: &Driver) -> usize {
    (48_000.0 * 60.0 / d.engine.tempo()).round() as usize
}

/// Presses `label` in the open sheet and draws what it did.
fn press(d: &mut Driver, label: &str) {
    d.tap(label);
    d.frame(Vec::new());
}

/// Presses the row that starts with `text` in the open sheet.
fn choose(d: &mut Driver, text: Text) -> String {
    let shown = |d: &Driver| {
        let named = d.nodes.iter().filter_map(|(_, n)| d.name(n));
        let mut rows = named.filter(|name| name.starts_with(&format!("{}: ", text.name())));
        rows.next().expect("its row")
    };
    let label = shown(d);
    press(d, &label);
    shown(d)
}

/// Stop runs the tape down over half a beat and only then stops at the
/// start, silent; Play after it is as loud as before. The settings set its
/// length, and Off stops at once.
#[test]
fn stop_runs_the_tape_down_for_as_long_as_the_settings_say() {
    let mut d = Driver::new();
    let beat = beat(&d);
    let stop = Text::Stop.name();
    d.tap(Text::Play.name());
    let loud = run(&mut d, 2 * beat);
    assert!(loud > 0.1);
    d.tap(stop);
    run(&mut d, beat / 4);
    assert!(d.engine.playing(), "the song runs on under the tape");
    run(&mut d, beat / 4 + 4_800);
    assert!(!d.engine.playing());
    assert_eq!(d.engine.position(), 0.0, "back at the start");
    assert!(run(&mut d, 4_800) < 1.0e-3, "the tape has run down");
    // The tape lets go once the tails are past.
    run(&mut d, 24_000);
    assert_eq!(d.app.session().transport().state(), State::Stopped);
    d.tap(Text::Play.name());
    let again = run(&mut d, 2 * beat);
    assert!((again / loud - 1.0).abs() < 0.2, "{again} after {loud}");

    // A second Stop while it runs down cuts it.
    d.tap(stop);
    run(&mut d, beat / 4);
    d.tap(stop);
    assert!(!d.engine.playing());
    assert_eq!(d.said().as_deref(), Some(Text::SoundOff.name()));
    assert_eq!(run(&mut d, beat), 0.0);

    press(&mut d, Text::ShowSettings.name());
    d.frame(Vec::new());
    for next in ["1 beat", "2 beats", "4 beats", "Off"] {
        let shown = choose(&mut d, Text::TapeOnStop);
        assert_eq!(shown, format!("Tape stop on Stop: {next}"));
    }
    press(&mut d, Text::Close.name());
    let kept = d.kept.last().expect("kept").clone();
    let mut next = Driver::new();
    next.app.settings(&kept);
    next.tap(Text::Play.name());
    run(&mut next, beat);
    next.tap(stop);
    assert!(!next.engine.playing(), "Off stops at once");
}

/// On a phone held sideways the settings are taller than the window: they
/// scroll, and the last row still answers.
#[test]
fn settings_scroll_when_the_window_is_short() {
    let mut d = Driver::sized(vec2(844.0, 390.0));
    d.key("KeyU", Modifiers::NONE);
    d.frame(Vec::new());
    // Where a control is, on the window: its middle, clear of the edges.
    let inside = |d: &Driver, label: &str| (20.0..=370.0).contains(&d.centre(label).y);
    assert!(inside(&d, Text::Close.name()));
    let last = Text::PreviewScreensaver.name();
    assert!(!inside(&d, last));
    let first = d.centre(Text::StatusOnScreen.name());
    d.wheel(first, vec2(0.0, -2_000.0));
    d.idle(500.0);
    assert!(inside(&d, last), "scrolled to the end");
    assert!(inside(&d, Text::Close.name()), "Close stays");
    // Tab brings the row it reaches into sight, back to the first.
    d.focus_on(last);
    d.focus_on(Text::StatusOnScreen.name());
    d.idle(500.0);
    assert!(inside(&d, Text::StatusOnScreen.name()));
}

/// Without punch effects on the master there is no tape to run.
#[test]
fn stop_is_at_once_when_the_master_has_no_tape() {
    let mut project = Project::factory();
    let master = project.topology().chain(Chain::Master).expect("a master");
    let mut blocks = master.iter();
    let punch = blocks.find(|b| b.module == "confu.punch").expect("punch");
    let off = TopologyEdit::SetBypass {
        block: punch.id,
        bypass: true,
    };
    Command::Topology(off).apply(&mut project).expect("off");
    let mut d = Driver::with(project, vec2(1440.0, 900.0));
    d.tap(Text::Play.name());
    let beat = beat(&d);
    run(&mut d, beat);
    d.tap(Text::Stop.name());
    assert!(!d.engine.playing());
}

/// Holding the CLICK light opens how it clicks. Each row reaches the engine
/// and is kept with the browser, the song unchanged; the count-in takes
/// two bars, or none.
#[test]
fn settings_metronome_sets_the_click_and_the_count_in() {
    let mut d = Driver::new();
    let song = d.app.session().project().to_json();
    let light = d.centre(Text::Click.name());
    d.down(light);
    d.later(600.0);
    d.frame(Vec::new());
    d.up(light);
    d.frame(Vec::new());
    assert!(d.shows(Text::Metronome.name()), "a hold opens it");
    assert!(!d.engine.click(), "and leaves the click as it was");

    assert!(d.shows("Level: \u{2212}12 dB"));
    press(&mut d, Text::Louder.name());
    assert!(d.shows("Level: \u{2212}9 dB"));
    for _ in 0..5 {
        press(&mut d, Text::Softer.name());
    }
    assert!(d.shows("Level: \u{2212}24 dB"));
    assert_eq!(choose(&mut d, Text::ClickSound), "Sound: Tick");
    assert_eq!(choose(&mut d, Text::ClickSound), "Sound: Wood");
    press(&mut d, Text::ClickAccent.name());
    assert!(!d.on(Text::ClickAccent.name()));
    assert_eq!(choose(&mut d, Text::ClicksABeat), "Clicks a beat: 2");
    assert_eq!(choose(&mut d, Text::CountIn), "Count-in: 2 bars");
    let click = d.engine.click_as();
    assert_eq!((click.level, click.sound), (-24.0, Sound::Wood));
    assert_eq!((click.accent, click.clicks), (false, 2));
    press(&mut d, Text::Close.name());
    assert!(!d.shows(Text::StatusOnScreen.name()), "back to the device");
    let kept = d.kept.last().expect("kept").clone();
    assert_eq!(d.app.session().project().to_json(), song);

    let mut next = Driver::new();
    next.app.settings(&kept);
    next.frame(Vec::new());
    assert_eq!(next.engine.click_as(), click, "the next visit has it");
    next.tap(Text::Record.name());
    next.tap(Text::Play.name());
    let beat = beat(&next);
    run(&mut next, 7 * beat);
    assert!(next.engine.counting_in(), "two bars");
    run(&mut next, 2 * beat);
    assert!(next.engine.playing());

    let mut now = Driver::new();
    now.app
        .settings(&kept.replace("\"countIn\":2", "\"countIn\":0"));
    now.tap(Text::Record.name());
    now.tap(Text::Play.name());
    assert!(now.engine.playing(), "no count");
    assert!(now.app.session().transport().recording());
}
