//! The MIDI devices, set on the settings' MIDI page and heard by the engine.

use super::*;
use confu_app::midi::Port;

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

/// Opens the settings' MIDI page.
fn open(d: &mut Driver) {
    d.key("U", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::Midi.name());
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
