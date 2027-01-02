//! Tests of the settings: CPU figure, gear sheet, status card, colours and stats.

use super::*;
use confu_app::Ask;
use confu_app::Timing;
use confu_engine::status::{PLAYING, RESTING};
use confu_widgets::tokens::PALETTE;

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
    let report = |d: &mut Driver, steady: f32| {
        let status = Status {
            load: 0.924,
            steady,
            ..Status::default()
        };
        d.app.status(status, d.time * 1000.0);
        d.frame(Vec::new());
    };
    report(&mut d, 0.604);
    assert_eq!(cpu(&d), None, "nothing to worry about");
    report(&mut d, 0.744);
    assert_eq!(
        cpu(&d),
        Some((Role::Meter, Some("74%".to_owned()), Some(74.0))),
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
            load: 0.924,
            steady: 0.8,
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

/// A tap on the screen's foot opens a card with the page's lines, and its
/// cross closes it. With the status off nothing opens it but what the page
/// told, until the cross lets that go.
#[test]
fn settings_status_card_opens_from_the_foot_and_closes() {
    let mut d = Driver::new();
    let key = Text::AllStatus.name();
    let card = |d: &mut Driver| {
        d.frame(Vec::new());
        d.shows(Text::CloseStatus.name())
    };
    d.frame(Vec::new());
    assert!(!d.shows(key), "nothing said, nothing to open");
    d.app.note(u32::from(note::MIDI), "MIDI: Keys.".to_owned());
    assert!(!card(&mut d), "closed at rest");
    d.tap(key);
    assert!(card(&mut d));
    d.tap(Text::CloseStatus.name());
    assert!(!card(&mut d), "the cross closes it");
    assert!(d.kept.is_empty() && d.shows(key), "the status stays on");

    d.app.settings(r#"{"version":2,"status":false}"#);
    d.frame(Vec::new());
    assert!(!d.shows(key), "off, there is nothing to open");
    d.app
        .note(u32::from(note::TOLD), "The audio stopped.".to_owned());
    d.frame(Vec::new());
    d.tap(key);
    assert!(card(&mut d), "what the page tells still opens");
    let said = d.node(Text::StatusLines.name()).value().unwrap_or_default();
    assert_eq!(said, "The audio stopped.", "and alone");
    d.tap(Text::CloseStatus.name());
    assert!(!card(&mut d) && !d.shows(key), "the cross lets it go");
}

/// The card is as tall as what the page says, two lines at least, and a
/// screen reader reads every line.
#[test]
fn settings_status_card_grows_to_every_line() {
    let mut d = Driver::new();
    let tall = |d: &mut Driver| {
        d.frame(Vec::new());
        let b = d.node(Text::StatusLines.name()).bounds().expect("bounds");
        b.y1 - b.y0
    };
    d.app.note(u32::from(note::MIDI), "MIDI: Keys.".to_owned());
    d.frame(Vec::new());
    d.tap(Text::AllStatus.name());
    let two = tall(&mut d);
    for (slot, said) in [
        (note::STATE, "Stopped at 1.1."),
        (note::PRESS, "Press to sound: 19 ms."),
        (note::ENGINE, "Engine: 48 kHz."),
        (note::HOST, "Host: ready."),
    ] {
        d.app.note(u32::from(slot), said.to_owned());
    }
    let five = tall(&mut d);
    assert!(five > two * 2.0, "{five} against {two}");
    let read = d.node(Text::StatusLines.name()).value().unwrap_or_default();
    assert!(read.contains("MIDI: Keys.") && read.contains("Host: ready."));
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

/// Settings recolours the device from the 128 palette colours, one set
/// over both themes: a pick is kept in the settings, text on a recoloured
/// pad wears the ink that stands out, and Reset brings the theme's own
/// back. Theme and Motion are keys of their own.
#[test]
fn settings_recolour_the_device_over_both_themes() {
    // Tall enough for the sheet's last row.
    let mut d = Driver::sized(vec2(1024.0, 900.0));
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
    d.tap("thyme");
    let pads = d.app.tokens().colours.pad;
    let place = (PALETTE.iter().position(|&p| p == "pal-thyme")).expect("in the palette");
    let dark = d.app.tokens().palette[place];
    assert_eq!(pads, dark, "the pads wear the pick");
    assert_ne!(pads, studio.pad);
    let ink = d.app.tokens().colours.pad_ink;
    assert!(pads.contrast(ink) >= 4.5, "the ink stands out on it");
    assert_eq!(
        d.kept.last().map(String::as_str),
        Some(
            r#"{"version":2,"status":true,"metronome":{"on":false},"colours":{"pads":"pal-thyme"}}"#
        )
    );

    d.app.theme("stage");
    assert_eq!(d.app.tokens().colours.pad, dark, "over Stage too");
    assert_ne!(d.app.tokens().colours.surface, studio.surface);
    d.app.theme("studio");

    let mut again = Driver::new();
    again.app.settings(d.kept.last().expect("kept"));
    assert_eq!(again.app.tokens().colours.pad, dark, "read back");

    d.tap(Text::ResetColours.name());
    assert_eq!(d.app.tokens().colours, studio, "the theme's own");

    open(&mut d, Text::General.name());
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
    open(&mut d, Text::Colours.name());
    d.tap(&format!(
        "{}: {}",
        Text::Theme.name(),
        Text::ThemeStudio.name()
    ));
    assert_eq!(d.app.tokens().theme, "stage");
}

/// A press whose sound leaves the device `ms` after it.
fn timed(ms: f64, latency: f64) -> Timing {
    Timing {
        pressed: 1000.0,
        frame: 48_000.0,
        rate: 48_000.0,
        context: 1.0,
        performance: 1000.0 + ms,
        latency,
    }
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
        d.app.press(&timed(ms, 0.012));
    }
    d.frame(Vec::new());
    assert!(d.shows("Press to sound: 37 ms (30-44)"));
    d.app.press(&timed(8.0, f64::NAN));
    d.frame(Vec::new());
    assert!(d.shows("Press to sound: >= 8 ms"), "a floor says so");
    report(&mut d);
    d.idle(500.0);
    let frames = d.node(Text::Interface.name()).value().map(str::to_owned);
    assert_eq!(frames.as_deref(), Some("60 fps  1.5 ms  p95 1.5 ms"));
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
    // Large enough for Play to stand clear of the sheet.
    let mut d = Driver::sized(vec2(1024.0, 900.0));
    let play = d.centre(Text::Play.name());
    d.key("KeyU", Modifiers::NONE);
    // A sheet sizes itself unseen in its first frame.
    d.frame(Vec::new());
    assert!(d.shows(Text::StatusOnScreen.name()), "U opens");
    let sheet = (d.nodes.iter()).find(|(_, n)| n.is_modal());
    let name = sheet.and_then(|(_, n)| d.name(n));
    assert_eq!(name.as_deref(), Some("Settings"), "the page hears of it");
    let mut met = Vec::new();
    for _ in 0..16 {
        d.key("Tab", Modifiers::NONE);
        let focused = (d.nodes.iter()).find(|(id, _)| Some(*id) == d.focus);
        met.push(focused.and_then(|(_, n)| d.name(n)).unwrap_or_default());
    }
    assert_eq!(
        met,
        [
            "Close",
            "General",
            "Audio/MIDI",
            "Metronome",
            "Colours",
            "Keyboard",
            "Decks",
            "Swap knobs",
            "Preview screensaver",
            "Status on screen",
            "Screen reader",
            "Panels on the pads",
            "Artwork on pedals and instruments",
            "Meters before the fader",
            "Live playing",
            "Tape stop on Stop: 0.5 beats"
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

/// The settings' last tab sets up the decks: a tap on a small console takes
/// it in hand, the keys and a drag move it along the row, a new deck comes
/// beside the one in hand, and a deck goes only when Delete is confirmed.
/// The mixer stays.
#[test]
fn settings_decks_order_add_and_delete_the_consoles() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.key("KeyU", Modifiers::NONE);
    d.frame(Vec::new());
    // Other keys under the sheet have the same names: by their roles.
    let find = |d: &Driver, role: Role, name: &str| {
        let named = |n: &Node| n.role() == role && d.name(n).as_deref() == Some(name);
        let (_, node) = d.nodes.iter().find(|(_, n)| named(n)).expect(name);
        let b = node.bounds().expect("bounds");
        pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0) * d.scale()
    };
    let at = find(&d, Role::Tab, "Decks");
    d.tap_at(at);
    d.frame(Vec::new());
    let row = |d: &Driver| {
        let kinds = ["GROOVER", "MIXER", "PLAYER"];
        let small = |n: &Node| {
            let name = d.name(n).unwrap_or_default();
            n.role() == Role::RadioButton && kinds.iter().any(|k| name.starts_with(k))
        };
        let mut row: Vec<_> = (d.nodes.iter())
            .filter(|(_, n)| small(n))
            .map(|(_, n)| (n.bounds().expect("bounds").x0, d.name(n).expect("a name")))
            .collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        row.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
    };
    let does = |d: &mut Driver, name: &str| {
        d.tap(name);
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    assert_eq!(row(&d), ["GROOVER", "MIXER", "PLAYER"]);
    does(&mut d, Text::MoveRight.name());
    assert_eq!(row(&d), ["MIXER", "GROOVER", "PLAYER"]);
    let (from, to) = (
        find(&d, Role::RadioButton, "GROOVER"),
        find(&d, Role::RadioButton, "MIXER"),
    );
    d.down(from);
    for part in [0.3, 0.7, 1.0] {
        d.moved(from + (to - vec2(20.0, 0.0) - from) * part);
    }
    d.up(to - vec2(20.0, 0.0));
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert_eq!(row(&d), ["GROOVER", "MIXER", "PLAYER"]);
    let mixer = find(&d, Role::RadioButton, "MIXER");
    d.tap_at(mixer);
    d.frame(Vec::new());
    assert!(d.shows(Text::MixerStays.name()));
    does(&mut d, "+ PLAYER");
    assert_eq!(row(&d), ["GROOVER", "MIXER", "PLAYER 2", "PLAYER 1"]);
    does(&mut d, "Delete PLAYER 2");
    does(&mut d, Text::Cancel.name());
    assert_eq!(row(&d).len(), 4, "Cancel keeps it");
    does(&mut d, "Delete PLAYER 2");
    does(&mut d, "Confirm delete: PLAYER 2");
    assert_eq!(row(&d), ["GROOVER", "MIXER", "PLAYER"]);
}

/// A colour picked for one console is that console's alone and is kept
/// with it; one picked for all goes over what each had, and Reset gives
/// back the chosen console's or everyone's.
#[test]
fn settings_colour_all_the_consoles_or_one() {
    // Tall enough for the sheet's last row.
    let mut d = Driver::sized(vec2(1024.0, 900.0));
    let open = |d: &mut Driver, label: &str| {
        d.tap(label);
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    let has =
        |d: &Driver, name: &str| (d.nodes.iter()).any(|(_, n)| d.name(n).as_deref() == Some(name));
    // The tapes under the sheet have the consoles' names too.
    let whose = |d: &mut Driver, name: &str| {
        let key = |n: &Node| n.role() == Role::CheckBox && d.name(n).as_deref() == Some(name);
        let (_, node) = d.nodes.iter().find(|(_, n)| key(n)).expect(name);
        let b = node.bounds().expect("bounds");
        let at = pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0) * d.scale();
        d.tap_at(at);
        d.frame(Vec::new());
    };
    let kept = |d: &Driver| {
        let text = d.kept.last().expect("kept");
        let at = text.find(",\"colours\"").or(text.find(",\"consoles\""));
        at.map_or(String::new(), |at| text[at..].to_owned())
    };
    let studio = d.app.tokens().colours.clone();
    open(&mut d, Text::ShowSettings.name());
    open(&mut d, Text::Colours.name());
    assert!(has(&d, Text::ColourBackground.name()));
    whose(&mut d, "PLAYER");
    assert!(
        !has(&d, Text::ColourBackground.name()),
        "the bench is no console's"
    );
    d.tap(Text::ColourPads.name());
    d.frame(Vec::new());
    d.tap("thyme");
    assert_eq!(kept(&d), r#","consoles":{"pl1":{"pads":"pal-thyme"}}}"#);
    assert_eq!(d.app.tokens().colours, studio, "the others stay");

    let mut again = Driver::new();
    again.app.settings(d.kept.last().expect("kept"));
    assert_eq!(again.app.tokens().colours, studio);

    whose(&mut d, Text::AllConsoles.name());
    d.tap("petal");
    assert_eq!(kept(&d), r#","colours":{"pads":"pal-petal"}}"#);
    whose(&mut d, "PLAYER");
    d.tap("thyme");
    d.tap(Text::ResetColours.name());
    assert_eq!(
        kept(&d),
        r#","colours":{"pads":"pal-petal"}}"#,
        "one's own go"
    );
    whose(&mut d, Text::AllConsoles.name());
    d.tap(Text::ResetColours.name());
    assert_eq!(kept(&d), "", "and everyone's");
}

/// R24: the settings go to a file and come back from it on another device,
/// the look with them.
#[test]
fn settings_go_to_a_file_and_come_back() {
    let mut d = Driver::sized(vec2(1440.0, 1000.0));
    d.key("U", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::Keyboard.name());
    d.frame(Vec::new());
    assert!(d.on(Text::KeysBasic.name()));
    d.tap(Text::KeysLoop.name());
    d.frame(Vec::new());
    assert!(d.on(Text::KeysLoop.name()) && !d.on(Text::KeysBasic.name()));
    assert_eq!(d.app.asks(), None);
    d.tap(Text::General.name());
    d.frame(Vec::new());
    d.tap(Text::SaveSettings.name());
    assert_eq!(d.app.asks(), Some(Ask::SaveSettings));
    assert_eq!(d.app.asks(), None, "asked once");
    d.tap(Text::LoadSettings.name());
    assert_eq!(d.app.asks(), Some(Ask::LoadSettings));

    let file = d.app.settings_file();
    let file = confu_json::parse(&file).expect("the file is JSON");
    let look = file.get("look").and_then(|v| v.as_str());
    assert_eq!(look, Some(&*d.app.tokens().theme));
    let kept = file.get("settings").expect("the settings").to_string();
    let mut next = Driver::sized(vec2(1440.0, 900.0));
    next.app.settings(&kept);
    next.key("F9", Modifiers::NONE);
    next.frame(Vec::new());
    assert!(next.on(Text::ShowMixer.name()), "the loaded keys play");
}

/// The engine's own stop under too much load says so on a sheet whatever
/// was open. Its one key goes on from there in the light sound; Close or
/// Play goes on in the sound picked before. The page gets the settings
/// each time, which end the engine's break.
#[test]
fn settings_power_a_break_says_so_and_one_key_goes_on_in_light() {
    let report = |d: &mut Driver, flags| {
        let status = Status {
            flags,
            ..Status::default()
        };
        d.app.status(status, d.time * 1000.0);
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    let playing = |d: &Driver| d.app.session().transport().state() == State::Playing;
    let mut d = Driver::new();
    d.tap(Text::Play.name());
    report(&mut d, PLAYING);
    assert!(playing(&d) && !d.shows(Text::NeedABreak.name()));
    report(&mut d, RESTING);
    assert!(d.shows(Text::NeedABreak.name()));
    assert!(d.shows(Text::LightIs.name()), "what Light does");
    assert!(!playing(&d), "paused where it was");
    assert!(d.kept.is_empty(), "the player picks how to go on");

    d.tap(Text::GoOnInLight.name());
    assert!(playing(&d), "it plays on");
    assert!(
        d.kept
            .last()
            .is_some_and(|k| k.contains(r#""power":"light""#))
    );
    // A report made before the engine heard.
    report(&mut d, RESTING);
    assert!(!d.shows(Text::NeedABreak.name()), "said once");

    report(&mut d, PLAYING);
    report(&mut d, RESTING);
    let kept = d.kept.len();
    d.tap(Text::Close.name());
    d.frame(Vec::new());
    assert!(!d.shows(Text::NeedABreak.name()) && !playing(&d));
    assert_eq!(d.kept.len(), kept + 1, "the same settings end the break");

    let mut next = Driver::sized(vec2(1440.0, 900.0));
    next.app.settings(&d.kept[0]);
    next.key("U", Modifiers::NONE);
    next.frame(Vec::new());
    let light = format!("{}: {}", Text::Power.name(), Text::PowerLight.name());
    next.tap(&light);
    assert!(!next.kept[0].contains("power"), "Auto is not written");

    let mut phone = Driver::sized(vec2(390.0, 844.0));
    report(&mut phone, RESTING);
    let title = phone.node_reading(Text::NeedABreak.name()).bounds();
    let close = phone.node(Text::Close.name()).bounds();
    let (title, close) = (title.expect("bounds"), close.expect("bounds"));
    assert!(title.x1 <= close.x0, "{title:?} runs under {close:?}");
}
