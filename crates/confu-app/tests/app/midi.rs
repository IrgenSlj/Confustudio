//! The settings' audio and MIDI page: the output, and the MIDI devices the
//! engine hears.

use super::*;
use confu_app::Ask;
use confu_app::midi::Port;
use confu_app::outputs::Outputs;

fn port(input: bool, port: u8, name: &str) -> Port {
    let name = name.to_owned();
    Port { input, port, name }
}

/// Whether a key pressed on engine port `port`, channel `channel`, sounds.
fn sounds(d: &mut Driver, port: u8, channel: u8) -> bool {
    for _ in 0..60 {
        d.hear(1_600);
    }
    let at = d.engine.frame();
    d.engine.receive_midi(port, at, &[0x90 | channel, 60, 100]);
    let mut peak: f32 = 0.0;
    for _ in 0..4 {
        peak = peak.max(d.hear(1_600));
    }
    let at = d.engine.frame();
    d.engine.receive_midi(port, at, &[0x80 | channel, 60, 0]);
    peak > 0.01
}

/// Opens the settings' audio and MIDI page.
fn open(d: &mut Driver) {
    d.key("U", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::AudioMidi.name());
    d.frame(Vec::new());
}

/// Two devices set up on the page, then the app started again and the
/// devices plugged in in reverse: each does what it was set to, on
/// whichever port it is now.
#[test]
fn settings_midi_restores_each_device_and_routes_its_port() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.focus_track("Lead");
    open(&mut d);
    assert!(d.shows(Text::NoMidi.name()));
    d.app.ports(vec![
        port(true, 0, "Keys"),
        port(true, 1, "Pads"),
        port(false, 0, "Synth"),
    ]);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.on("Keys") && d.on("Pads"));
    assert!(d.shows(&format!("Synth: {}", Text::MidiOutIs.with(1))));
    assert!(
        sounds(&mut d, 0, 0) && sounds(&mut d, 1, 9),
        "new, both play"
    );

    d.tap("Pads");
    d.frame(Vec::new());
    d.tap(&format!("Keys: {}", Text::ChannelAfter.name()));
    d.frame(Vec::new());
    assert!(d.on("Keys") && !d.on("Pads"));
    assert!(
        sounds(&mut d, 0, 0) && !sounds(&mut d, 0, 1),
        "channel 1 alone"
    );
    assert!(!sounds(&mut d, 1, 0), "set to play no notes");
    let kept = d.kept.last().expect("kept").clone();

    let mut next = Driver::sized(vec2(1440.0, 900.0));
    next.app.settings(&kept);
    next.focus_track("Lead");
    next.app.ports(vec![port(true, 0, "Pads")]);
    next.app
        .ports(vec![port(true, 0, "Pads"), port(true, 1, "Keys")]);
    next.frame(Vec::new());
    assert!(!sounds(&mut next, 0, 0));
    assert!(sounds(&mut next, 1, 0) && !sounds(&mut next, 1, 1));
    // An engine that lost what it was told hears it again.
    next.app.resync();
    next.frame(Vec::new());
    assert!(!sounds(&mut next, 0, 0) && sounds(&mut next, 1, 0));
    assert!(!sounds(&mut next, 1, 1));
    // The same port under another device is that device's.
    next.app.ports(vec![port(true, 1, "Pads")]);
    next.frame(Vec::new());
    assert!(!sounds(&mut next, 1, 0));

    // A settings file holds them too.
    assert!(next.app.settings_file().contains("Pads #1"));
}

/// What the page says of MIDI it does not have shows on the page.
#[test]
fn settings_midi_says_why_there_is_none() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.app.note(
        confu_app::wire::note::MIDI.into(),
        "This browser has no MIDI.".into(),
    );
    open(&mut d);
    assert!(d.shows("This browser has no MIDI."));
}

/// The page asks for the outputs as it opens. Without names a press asks
/// the person; with them it goes round by the system's, and the choice is
/// kept. Where the browser chooses, no key pretends to.
#[test]
fn settings_audio_picks_the_output_and_keeps_it() {
    let mut d = Driver::sized(vec2(390.0, 844.0));
    open(&mut d);
    assert_eq!(d.app.asks(), Some(Ask::Outputs(false)));
    assert!(d.shows(Text::OutputFixed.name()));
    assert!(
        d.shows(Text::NoMidi.name()),
        "MIDI has its place without any"
    );

    let mut now = Outputs {
        rate: 44_100.0,
        delay: 11.6,
        chooses: true,
        list: Vec::new(),
    };
    let tell = |d: &mut Driver, now: &Outputs| {
        d.app.outputs(now.clone());
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    tell(&mut d, &now);
    assert!(d.shows("Rate: 44.1 kHz") && d.shows("Delay: 12 ms"));
    d.tap("Output: System");
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), Some(Ask::Outputs(true)));

    now.list = [("a1", "Desk"), ("b2", "Headset")]
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .to_vec();
    tell(&mut d, &now);
    for (shown, next) in [
        ("Output: System", Some("a1")),
        ("Output: Desk", Some("b2")),
        ("Output: Headset", None),
        ("Output: System", Some("a1")),
    ] {
        d.tap(shown);
        d.frame(Vec::new());
        let kept = d.kept.last().expect("kept");
        let id = next.map(|id| format!(r#""output":"{id}""#));
        match id {
            Some(id) => assert!(kept.contains(&id), "{shown}: {kept}"),
            None => assert!(!kept.contains("output"), "{shown}: {kept}"),
        }
    }
    // Back in a new session, and while its device is away the system's.
    let kept = d.kept.last().expect("kept").clone();
    let mut d = Driver::sized(vec2(390.0, 844.0));
    d.app.settings(&kept);
    open(&mut d);
    tell(&mut d, &now);
    assert!(d.shows("Output: Desk"));
    now.list.remove(0);
    tell(&mut d, &now);
    assert!(d.shows("Output: System"));
}

/// The clock key of a device that takes MIDI has it hear the song's clock,
/// on whichever port it is; one that only sends has none to hear.
#[test]
fn midi_clock_out_is_a_key_of_each_device_that_takes_midi() {
    let started = |d: &mut Driver| {
        d.engine.stop();
        d.hear(1_600);
        drop(d.engine.drain_midi());
        d.engine.seek(0.0);
        d.engine.play();
        d.hear(1_600);
        let sent: Vec<_> = d.engine.drain_midi().collect();
        let starts = sent.iter().filter(|e| e.bytes[0] == 0xFA);
        starts.map(|e| e.port).collect::<Vec<_>>()
    };
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    open(&mut d);
    let list = vec![
        port(false, 1, "Drums"),
        port(false, 0, "Synth"),
        port(true, 0, "Keys"),
    ];
    d.app.ports(list);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert_eq!(started(&mut d), []);
    assert!(d.shows("Keys: Clock: Off"));
    d.tap("Drums: Clock: Off");
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows("Drums: Clock: Out") && d.shows("Synth: Clock: Off"));
    assert_eq!(started(&mut d), [1]);
    d.app.ports(vec![port(false, 4, "Drums")]);
    d.frame(Vec::new());
    assert_eq!(started(&mut d), [4]);
    d.app.resync();
    d.frame(Vec::new());
    assert_eq!(started(&mut d), [4]);
    d.tap("Drums: Clock: Out");
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert_eq!(started(&mut d), []);
}

/// How far a keyboard's pitch wheel bends is set on the page, kept with the
/// device and told to the engine.
#[test]
fn midi_expression_the_bend_range_is_kept_with_its_device() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.focus_track("Lead");
    open(&mut d);
    d.app.ports(vec![port(true, 0, "Keys")]);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows("Keys: Pitch bend: 2 semitones"));
    let step = |d: &mut Driver, key: Text| {
        d.tap(&format!("Keys: {}", key.name()));
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    step(&mut d, Text::Less);
    assert!(d.shows("Keys: Pitch bend: 1 semitone"));
    step(&mut d, Text::Less);
    assert!(
        d.shows("Keys: Pitch bend: 1 semitone"),
        "the least there is"
    );
    for _ in 0..5 {
        step(&mut d, Text::More);
    }
    assert!(d.shows("Keys: Pitch bend: 12 semitones"));
    let kept = d.kept.last().expect("kept").clone();
    assert!(kept.contains(r#""bend":12"#), "{kept}");

    // The lead an octave up: twice as many waves.
    let waves = |d: &mut Driver| {
        d.engine.stop();
        for _ in 0..30 {
            d.hear(1_600);
        }
        let project = d.app.session().project();
        let lead = project.tracks().iter().find(|t| t.name == "Lead");
        let slot = confu_song::slot_of(project, lead.expect("a lead").target);
        let slot = slot.expect("in the engine") as usize;
        let at = d.engine.frame();
        d.engine.receive_midi(0, at, &[0x90, 60, 100]);
        d.hear(1_600);
        let straight = d.engine.display_pitch(slot);
        d.engine.receive_midi(0, at, &[0xE0, 0x7F, 0x7F]);
        for _ in 0..4 {
            d.hear(1_600);
        }
        let bent = d.engine.display_pitch(slot);
        d.engine.receive_midi(0, at, &[0x80, 60, 0]);
        d.engine.receive_midi(0, at, &[0xE0, 0x00, 0x40]);
        bent / straight
    };
    let ratio = waves(&mut d);
    assert!((ratio - 2.0).abs() < 0.01, "{ratio}");
    // Back in a new session.
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.app.settings(&kept);
    d.focus_track("Lead");
    d.app.ports(vec![port(true, 0, "Keys")]);
    d.frame(Vec::new());
    let ratio = waves(&mut d);
    assert!((ratio - 2.0).abs() < 0.01, "{ratio}");
}

/// A keyboard with a channel a finger: one below every channel, kept with
/// its device, and each finger bends its own note, as far as such a keyboard
/// bends.
#[test]
fn proto_mpe_in_is_a_channel_setting_kept_with_its_device() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.focus_track("Lead");
    open(&mut d);
    d.app.ports(vec![port(true, 0, "Keys")]);
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows("Keys: Channel: All"));
    d.tap(&format!("Keys: {}", Text::ChannelBefore.name()));
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert!(d.shows("Keys: Channel: MPE"));
    let kept = d.kept.last().expect("kept").clone();
    assert!(kept.contains(r#""mpe":true"#), "{kept}");

    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.app.settings(&kept);
    d.focus_track("Lead");
    d.app.ports(vec![port(true, 0, "Keys")]);
    d.frame(Vec::new());
    let project = d.app.session().project();
    let lead = project.tracks().iter().find(|t| t.name == "Lead");
    let slot = confu_song::slot_of(project, lead.expect("a lead").target);
    let slot = slot.expect("in the engine") as usize;
    let at = d.engine.frame();
    d.engine.receive_midi(0, at, &[0x93, 60, 100]);
    d.hear(1_600);
    let straight = d.engine.display_pitch(slot);
    // Another finger's channel leaves it; its own bends it an octave, a
    // quarter of the way.
    d.engine.receive_midi(0, at, &[0xE4, 0x7F, 0x7F]);
    for _ in 0..4 {
        d.hear(1_600);
    }
    assert!((d.engine.display_pitch(slot) / straight - 1.0).abs() < 0.01);
    d.engine.receive_midi(0, at, &[0xE3, 0x00, 0x50]);
    for _ in 0..4 {
        d.hear(1_600);
    }
    let ratio = d.engine.display_pitch(slot) / straight;
    assert!((ratio - 2.0).abs() < 0.01, "{ratio}");
}

/// The clock key of a device that sends MIDI has the song follow it: the
/// tempo on the screen is the gear's, its start and stop are the studio's
/// own, and the song's saved tempo stays.
#[test]
fn midi_clock_in_the_song_follows_one_device() {
    let mut d = Driver::sized(vec2(1440.0, 1400.0));
    open(&mut d);
    let both = |name| [port(true, 0, name), port(false, 0, name)];
    let mut list = both("Drums").to_vec();
    list.push(port(true, 1, "Keys"));
    d.app.ports(list);
    let settle = |d: &mut Driver| {
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    settle(&mut d);
    // One that sends and takes goes round; one that only sends skips Out.
    for next in ["Out", "In", "Off", "Out", "In"] {
        let key = ["Off", "Out", "In"].into_iter();
        let now = key.map(|now| format!("Drums: Clock: {now}"));
        let now = now.into_iter().find(|key| d.shows(key)).expect("a key");
        d.tap(&now);
        settle(&mut d);
        assert!(d.shows(&format!("Drums: Clock: {next}")), "{next}");
    }
    assert_eq!(d.engine.led().port, Some(0));
    d.tap("Keys: Clock: Off");
    settle(&mut d);
    assert!(d.shows("Keys: Clock: In"));
    assert!(d.shows("Drums: Clock: Off"));
    assert_eq!(d.engine.led().port, Some(1), "one clock at a time");

    let song = d.app.session().project().clone();
    let state = |d: &Driver| d.app.session().transport().state();
    // 150 beats a minute: 800 frames a pulse.
    let mut at = d.engine.frame();
    let mut beats = |d: &mut Driver, pulses: usize| {
        for _ in 0..pulses {
            d.engine.receive_midi(1, at, &[0xF8]);
            d.hear(800);
            at += 800;
        }
    };
    d.engine.receive_midi(1, 0, &[0xFA]);
    beats(&mut d, 96);
    assert_eq!(state(&d), State::Playing);
    d.engine.receive_midi(1, 0, &[0xFC]);
    beats(&mut d, 2);
    assert_eq!(state(&d), State::Stopped);
    let says = d.status().expect("it says that it stopped");
    assert!(says.contains("150"), "the gear's tempo: {says}");
    assert_eq!(*d.app.session().project(), song, "nothing of it is saved");
}
