//! Tests of the settings: CPU figure, gear sheet, status card, colours and stats.

use super::*;

/// The engine's load shows small on the screen, in whole percent, while
/// its host reports it, and goes once the reports stop.
#[test]
fn settings_cpu_indicator_reads_the_engines_load() {
    let mut d = Driver::new();
    let cpu = |d: &Driver| {
        (d.nodes.iter().map(|(_, n)| n))
            .find(|n| d.name(n).as_deref() == Some(Text::Cpu.name()))
            .map(|n| (n.role(), n.value().map(str::to_owned), n.numeric_value()))
    };
    assert_eq!(cpu(&d), None, "no engine, no figure");
    let status = Status {
        load: 0.424,
        steady: 0.204,
        ..Status::default()
    };
    d.app.status(status, d.time * 1000.0);
    d.frame(Vec::new());
    assert_eq!(
        cpu(&d),
        Some((Role::Meter, Some("20%".to_owned()), Some(20.0))),
        "the steady load, not the held peak"
    );
    assert!(
        d.again.is_some_and(|ms| ms <= 1000.0),
        "a frame comes to take it away"
    );
    d.later(1000.0);
    assert_eq!(cpu(&d), None, "an engine that stopped reporting");
}

/// The gear opens Settings over the device. Their switch takes the
/// engine's load off the screen, and the page is told to keep it for the
/// next visit, which starts with it off.
#[test]
fn settings_gear_opens_a_sheet_whose_switch_hides_the_cpu_figure() {
    let mut d = Driver::new();
    let report = |d: &mut Driver| {
        let status = Status {
            load: 0.424,
            ..Status::default()
        };
        d.app.status(status, d.time * 1000.0);
        d.frame(Vec::new());
    };
    report(&mut d);
    assert!(d.shows(Text::Cpu.name()));
    assert!(!d.shows(Text::StatusOnScreen.name()), "closed at start");
    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(d.on(Text::StatusOnScreen.name()));
    d.tap(Text::StatusOnScreen.name());
    assert!(!d.on(Text::StatusOnScreen.name()));
    report(&mut d);
    assert!(!d.shows(Text::Cpu.name()), "the figure is off");
    assert_eq!(
        d.kept,
        [r#"{"version":2,"status":false,"metronome":{"on":false}}"#]
    );
    d.tap(Text::Close.name());
    d.frame(Vec::new());
    assert!(!d.shows(Text::StatusOnScreen.name()), "Close closes");

    let mut next = Driver::new();
    next.app.settings(&d.kept[0]);
    report(&mut next);
    assert!(!next.shows(Text::Cpu.name()), "kept off");
    assert!(next.kept.is_empty(), "nothing changed to keep");
}

/// The page's lines show in a card at the screen's foot, whose cross
/// switches it off and keeps that. What the page told shows even then,
/// until the cross lets it go.
#[test]
fn settings_status_card_closes_and_what_was_told_still_shows() {
    let mut d = Driver::new();
    let card = |d: &mut Driver| {
        d.frame(Vec::new());
        d.shows(Text::CloseStatus.name())
    };
    assert!(!card(&mut d), "nothing said, no card");
    d.app.note(u32::from(note::MIDI), "MIDI: Keys.".to_owned());
    assert!(card(&mut d));
    d.tap(Text::CloseStatus.name());
    assert!(!card(&mut d), "the cross closes it");
    assert_eq!(
        d.kept,
        [r#"{"version":2,"status":false,"metronome":{"on":false}}"#]
    );
    d.app
        .note(u32::from(note::STATE), "Playing at 1.1.".to_owned());
    assert!(!card(&mut d), "the status stays off");
    d.app
        .note(u32::from(note::TOLD), "The audio stopped.".to_owned());
    assert!(card(&mut d), "what the page tells still shows");
    d.tap(Text::CloseStatus.name());
    assert!(!card(&mut d), "until the cross lets it go");
}

/// The card stays as tall as its cross, two lines, however many lines
/// the page says; the wheel scrolls the rest through it, taking the CPU
/// figure's line out of view, and a drag brings it back.
#[test]
fn settings_status_card_shows_two_lines_and_scrolls_the_rest() {
    let mut d = Driver::new();
    let tall = |d: &mut Driver| {
        d.frame(Vec::new());
        let b = d.node(Text::StatusLines.name()).bounds().expect("bounds");
        b.y1 - b.y0
    };
    let status = Status {
        load: 0.3,
        ..Status::default()
    };
    d.app.status(status, d.time * 1000.0);
    d.app.note(u32::from(note::MIDI), "MIDI: Keys.".to_owned());
    let two = tall(&mut d);
    for (slot, said) in [
        (note::PRESS, "Press to sound: 19 ms."),
        (note::ENGINE, "Engine: 48 kHz."),
        (note::HOST, "Host: ready."),
    ] {
        d.app.note(u32::from(slot), said.to_owned());
    }
    assert_eq!(tall(&mut d), two, "five lines, still two tall");
    let read = d.node(Text::StatusLines.name()).value().unwrap_or_default();
    assert!(
        read.contains("Host: ready."),
        "a screen reader reads every line"
    );
    assert!(d.shows(Text::Cpu.name()));

    let close = d.node(Text::CloseStatus.name()).bounds().expect("bounds");
    let at = pos2(close.x0 as f32 - 80.0, ((close.y0 + close.y1) / 2.0) as f32) * d.scale();
    d.wheel(at, vec2(0.0, -1000.0));
    d.frame(Vec::new());
    assert!(
        !d.shows(Text::Cpu.name()),
        "the wheel scrolls its line away"
    );
    d.down(at);
    for k in 1..=8 {
        d.moved(at + vec2(0.0, 1000.0 * k as f32 / 8.0));
    }
    d.up(at + vec2(0.0, 1000.0));
    d.frame(Vec::new());
    assert!(d.shows(Text::Cpu.name()), "a drag down brings it back");

    assert!(!d.on(Text::AllStatus.name()));
    d.tap(Text::AllStatus.name());
    assert!(d.on(Text::AllStatus.name()));
    let grown = tall(&mut d);
    assert!(
        grown > two * 2.0,
        "grown to all five lines: {grown} against {two}"
    );
    d.tap(Text::AllStatus.name());
    assert_eq!(tall(&mut d), two, "and back to two");
}

/// Settings switches a screen reader's touch through the web mirror, and
/// the page's hidden button does the same; both are kept (pattern.D6).
#[test]
fn settings_switch_the_screen_reader() {
    let mut d = Driver::new();
    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(!d.on(Text::ScreenReader.name()), "off at start");
    d.tap(Text::ScreenReader.name());
    assert!(d.on(Text::ScreenReader.name()));
    assert_eq!(
        d.kept,
        [r#"{"version":2,"status":true,"metronome":{"on":false},"reader":true}"#]
    );
    d.app.reader(false);
    d.frame(Vec::new());
    assert!(
        !d.on(Text::ScreenReader.name()),
        "the page's button turns it off"
    );
    assert_eq!(d.kept.len(), 2);
    d.app.reader(false);
    d.frame(Vec::new());
    assert_eq!(d.kept.len(), 2, "no change, nothing to keep");
}

/// Settings recolours the device from the 64 palette colours, one set
/// over both themes: a pick is kept in the settings, text on a recoloured
/// pad wears the ink that stands out, and Reset brings the theme's own
/// back. Theme and Motion are keys of their own.
#[test]
fn settings_recolour_the_device_over_both_themes() {
    let mut d = Driver::new();
    let studio = d.app.tokens().colours.clone();
    // A sheet sizes itself unseen in its first frame.
    let open = |d: &mut Driver, label: &str| {
        d.tap(label);
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    open(&mut d, Text::ShowSettings.name());
    open(&mut d, Text::Colours.name());
    d.tap(Text::ColourPads.name());
    d.frame(Vec::new());
    d.tap("abyss");
    let pads = d.app.tokens().colours.pad;
    let abyss = d.app.tokens().palette[39];
    assert_eq!(pads, abyss, "the pads wear the pick");
    assert_ne!(pads, studio.pad);
    let ink = d.app.tokens().colours.pad_ink;
    assert!(pads.contrast(ink) >= 4.5, "the ink stands out on it");
    assert_eq!(
        d.kept.last().map(String::as_str),
        Some(
            r#"{"version":2,"status":true,"metronome":{"on":false},"colours":{"pads":"pal-abyss"}}"#
        )
    );

    d.app.theme("stage");
    assert_eq!(d.app.tokens().colours.pad, abyss, "over Stage too");
    assert_ne!(d.app.tokens().colours.surface, studio.surface);
    d.app.theme("studio");

    let mut again = Driver::new();
    again.app.settings(d.kept.last().expect("kept"));
    assert_eq!(again.app.tokens().colours.pad, abyss, "read back");

    d.tap(Text::ResetColours.name());
    assert_eq!(d.app.tokens().colours, studio, "the theme's own");

    open(&mut d, Text::Close.name());
    d.tap(&format!(
        "{}: {}",
        Text::Motion.name(),
        Text::MotionSystem.name()
    ));
    assert!(
        d.kept
            .last()
            .is_some_and(|k| k.ends_with(r#""motion":"less"}"#))
    );
    d.tap(&format!(
        "{}: {}",
        Text::Theme.name(),
        Text::ThemeStudio.name()
    ));
    assert_eq!(d.app.tokens().theme, "stage");
}

/// A hold on the gear opens the stats, a tap Settings. The stats read the
/// engine's report, count what went wrong, and time the interface's
/// frames while they are open.
#[test]
fn settings_gear_held_opens_the_stats() {
    let mut d = Driver::new();
    let report = |d: &mut Driver| {
        let status = Status {
            load: 0.424,
            steady: 0.204,
            worst: 0.6,
            xruns: 2,
            ..Status::default()
        };
        d.app.status(status, d.time * 1000.0);
        d.app.work(1.5);
    };
    let gear = d.centre(Text::ShowSettings.name());
    d.down(gear);
    d.later(600.0);
    report(&mut d);
    // A sheet sizes itself unseen in its first frame.
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows(Text::Stats.name()), "a hold opens the stats");
    d.up(gear);
    d.frame(Vec::new());
    assert!(d.shows(Text::Stats.name()), "the release adds nothing");
    assert!(!d.shows(Text::StatusOnScreen.name()));
    let engine = d.node(Text::Engine.name()).value().map(str::to_owned);
    assert_eq!(engine.as_deref(), Some("Load 20%  Peak 42%  Worst 60%"));
    assert!(d.shows("Underruns: 2"), "a dropout counts");
    assert!(d.shows("Late events: 0"));
    // Press to sound, as the page times it (input.press-to-sound.devices).
    assert!(d.shows("Press to sound: --"), "no press yet");
    for ms in [30.0, 44.0, 37.0] {
        d.app.press(ms, true);
    }
    d.frame(Vec::new());
    assert!(d.shows("Press to sound: 37 ms (30-44)"));
    d.app.press(8.0, false);
    d.frame(Vec::new());
    assert!(d.shows("Press to sound: >= 8 ms"), "a floor says so");
    report(&mut d);
    d.idle(500.0);
    let frames = d.node(Text::Interface.name()).value().map(str::to_owned);
    assert_eq!(frames.as_deref(), Some("60 fps  1.5 ms"));
    d.tap(Text::Close.name());
    d.frame(Vec::new());
    assert!(!d.shows(Text::Stats.name()), "Close closes");

    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::StatusOnScreen.name()), "a tap opens Settings");
    assert!(!d.shows(Text::Stats.name()));
}

/// Under a sheet the device waits: Tab goes round the sheet's keys only,
/// and a tap beside the sheet closes it and reaches nothing under it. U
/// opens and closes it, and Escape closes it.
#[test]
fn settings_sheet_keeps_the_device_under_it_waiting() {
    let mut d = Driver::new();
    let play = d.centre(Text::Play.name());
    d.key("KeyU", Modifiers::NONE);
    // A sheet sizes itself unseen in its first frame.
    d.frame(Vec::new());
    assert!(d.shows(Text::StatusOnScreen.name()), "U opens");
    let mut met = Vec::new();
    for _ in 0..12 {
        d.key("Tab", Modifiers::NONE);
        let focused = (d.nodes.iter()).find(|(id, _)| Some(*id) == d.focus);
        met.push(focused.and_then(|(_, n)| d.name(n)).unwrap_or_default());
    }
    assert_eq!(
        met,
        [
            "Close",
            "Status on screen",
            "Screen reader",
            "Meters before the fader",
            "Live playing",
            "Metronome",
            "Tape stop on Stop: 2 beats",
            "Theme: Studio",
            "Motion: As system",
            "Colours",
            "Keyboard",
            "Preview screensaver"
        ]
    );
    d.tap_at(play);
    d.frame(Vec::new());
    assert!(!d.playing(), "the tap never reached Play");
    assert!(
        !d.shows(Text::StatusOnScreen.name()),
        "a tap beside it closes it"
    );
    d.key("KeyU", Modifiers::NONE);
    d.key("KeyU", Modifiers::NONE);
    assert!(!d.shows(Text::StatusOnScreen.name()), "U closes");
    d.key("KeyU", Modifiers::NONE);
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(Text::StatusOnScreen.name()), "Escape closes");
    d.tap(Text::Play.name());
    assert!(d.playing(), "the device works again");
}
