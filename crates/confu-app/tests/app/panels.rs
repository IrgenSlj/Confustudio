//! Tests of the layout: glyphs, side tabs, drawers and panels.

use super::*;

/// The first pad of each beat says so. While the music plays, only the
/// dot display moves of itself; with motion reduced, not even that: the
/// tempo holds still, no ring of light sets out, and the gear jumps.
#[test]
fn beats_stand_out_and_only_the_dot_display_moves() {
    let mut d = Driver::new();
    let beat = |d: &Driver, n: usize| {
        let said = d.node(&Text::Pad.with(n)).description()?.to_owned();
        let beat = Text::PadBeat.with("");
        (said.split(", ")).find_map(|s| s.strip_prefix(&beat).map(str::to_owned))
    };
    let beats: Vec<(usize, String)> = (1..=16)
        .filter_map(|n| beat(&d, n).map(|b| (n, b)))
        .collect();
    let bar = [(1, "1.1"), (5, "1.2"), (9, "1.3"), (13, "1.4")].map(|(n, b)| (n, b.to_owned()));
    assert_eq!(beats, bar);
    // Frames that ask for the next at once, from the pointer coming over
    // the gear until a third of a second on.
    let gear = d.centre(Text::ShowSettings.name());
    let sliding = |d: &mut Driver| {
        d.moved(gear);
        let mut busy = usize::from(d.again == Some(0.0));
        for _ in 0..20 {
            d.frame(Vec::new());
            busy += usize::from(d.again == Some(0.0));
        }
        d.moved(pos2(1.0, 1.0));
        d.idle(500.0);
        busy
    };
    let column = 1000.0 / speaker::SPEED;
    d.hear(0);
    d.tap(Text::Play.name());
    d.tap(Text::Confu.name());
    assert_ne!(d.said().as_deref(), Some(""), "a greeting");
    assert!(d.again.is_some_and(|ms| ms <= column), "a column at a time");
    d.hear(d.sixteenth() / 2);
    assert_eq!(d.app.pulses(), 1, "the downbeat's kick rings");
    d.later(8000.0);
    // A frame for the engine's figure going stale, then rest.
    assert_eq!(d.said(), Some(String::new()), "gone by");
    assert!(
        d.again.is_some_and(|ms| ms > 10_000.0),
        "and the frames rest till the Band"
    );
    let frames = (0.16 * 60.0) as usize;
    assert!(sliding(&mut d) >= frames, "the gear slides out");
    // With motion reduced.
    d.app.motion(true, d.time * 1000.0);
    d.app.transport(Input::Stop);
    d.frame(Vec::new());
    d.tap(Text::Play.name());
    d.tap(Text::Confu.name());
    let greeting = d.said();
    assert_ne!(greeting.as_deref(), Some(""));
    // A frame for Play turning Pause, then nothing until the hold ends.
    d.frame(Vec::new());
    let held = speaker::MESSAGE_HOLD_MS - 100.0;
    assert!(
        d.again.is_some_and(|ms| ms > held),
        "held still: {:?}",
        d.again
    );
    let pulses = d.app.pulses();
    for _ in 0..4 {
        d.hear(d.sixteenth() * 4);
    }
    assert_eq!(d.app.pulses(), pulses, "no ring for a bar of kicks");
    assert_eq!(d.status(), greeting, "still reads out");
    // In two pieces at most.
    d.later(2.0 * speaker::MESSAGE_HOLD_MS);
    assert_eq!(d.said(), Some(String::new()));
    assert!(
        d.again.is_some_and(|ms| ms > 10_000.0),
        "rests till the Band"
    );
    // The frames the pointer's coming over takes, without a slide.
    assert!(sliding(&mut d) <= 2, "the gear jumps out");
}

#[test]
fn the_instrument_key_is_icon_only_and_the_fx_key_matches_the_tabs_on_every_layout() {
    for window in [vec2(390.0, 640.0), vec2(1440.0, 900.0)] {
        let d = Driver::sized(window);
        let sound = d.node(Text::InstrumentKey.name());
        assert_eq!(sound.role(), Role::Button);
        assert_eq!(sound.value(), None, "an icon, no words");
        let fx = d.node(Text::Fx.name());
        assert_eq!(fx.role(), Role::Button);
        let fx = fx.bounds().expect("bounds");
        let mixer = d.node(Text::ShowMixer.name()).bounds().expect("bounds");
        assert!(
            (fx.height() - mixer.height()).abs() < 1.0,
            "{fx:?} {mixer:?}"
        );
        assert!(fx.y0 > mixer.y1, "the last of the side keys");
        // It ends with the middle: beside the pads, over the tracks.
        let pads = d.pads().into_iter().map(|p| p / d.scale());
        let (right, low) = pads.fold((0.0, 0.0), |(x, y), p| (p.x.max(x), p.y.max(y)));
        assert!(fx.x0 > f64::from(right) && fx.y1 > f64::from(low), "{fx:?}");
        let track = d.node(&d.app.session().project().tracks()[0].name);
        assert!(fx.y1 < track.bounds().expect("bounds").y0, "{fx:?}");
    }
}

/// Play, Stop and Record set their glyphs as tall as the instrument key's
/// on every layout, as the first version's image boxes were, and arming
/// turns Record's dark on its light; disarming takes it back.
#[test]
fn the_transport_glyphs_match_the_instrument_key_and_record_lights() {
    let icons = Icons::built_in().expect("icons");
    for window in [vec2(390.0, 640.0), vec2(1440.0, 900.0)] {
        let mut d = Driver::sized(window);
        // The box each glyph is set in, in pixels, from the part of it
        // the art inks.
        let set = |d: &Driver, text: Text, icon: &Icon| {
            let (drawn, _) = d.ink(text.name());
            drawn.height() * icon.view.height() / icon.inked().height() * d.scale()
        };
        let keyboard = set(&d, Text::InstrumentKey, &icons.keys);
        assert!(keyboard > 8.0, "{keyboard}");
        for (text, icon) in [
            (Text::Play, &icons.play),
            (Text::Stop, &icons.stop),
            (Text::Record, &icons.record),
        ] {
            let glyph = set(&d, text, icon);
            assert!(
                (glyph - keyboard).abs() < 2.0,
                "{}: {glyph} against {keyboard}",
                text.name()
            );
        }
        let dark = |c: Color32| c.r().max(c.g()).max(c.b()) < 64;
        let glyph = |d: &Driver| {
            let (drawn, colours) = d.ink(Text::Record.name());
            let ink = *colours.last().expect("a glyph");
            (drawn, ink)
        };
        let record = Text::Record.name();
        assert!(!dark(glyph(&d).1), "dark before it is armed");
        let idle = glyph(&d).0;
        d.tap(record);
        d.frame(Vec::new());
        let (drawn, ink) = glyph(&d);
        assert!(dark(ink) && ink.a() == 255, "{ink:?}");
        assert!(
            (drawn.height() - idle.height()).abs() < 0.5,
            "{drawn:?} {idle:?}"
        );
        d.tap(record);
        d.frame(Vec::new());
        assert!(!dark(glyph(&d).1), "dark once disarmed");
    }
}

#[test]
fn the_side_tabs_bring_up_their_views() {
    let mut d = Driver::new();
    let mixer = Text::ShowMixer.name();
    assert!(!d.on(mixer) && d.on(Text::ShowSequencer.name()));
    d.tap(mixer);
    assert!(d.on(mixer) && d.shows(&d.level(0)));
    d.tap(Text::ShowSequencer.name());
    assert!(!d.on(mixer) && !d.shows(&d.level(0)));
}

/// D4 on a wide window: the instrument key and the FX key open their side
/// panels, both at once, out beside a device that never moves. The key
/// shuts its panel again, or the panel's X, which hands the focus back to
/// the key; Escape shuts both, and none of it is an undo step.
#[test]
fn portrait_drawers_open_at_native_size_without_moving_the_device() {
    let window = vec2(390.0, 640.0);
    let mut d = Driver::sized(window);
    let (instrument, rack) = (Text::InstrumentPanel.name(), Text::EffectsRack.name());
    let (sound, fx) = (Text::InstrumentKey.name(), Text::Fx.name());
    let device = |d: &Driver| [d.centre(Text::Play.name()), d.centre(fx)];
    let still = device(&d);
    // In pixels, as the page measures.
    let bounds = |d: &Driver, name| {
        let b = d.node(name).bounds().expect("bounds");
        let k = f64::from(d.scale());
        (b.x0 * k, b.x1 * k)
    };

    d.tap(sound);
    d.frame(Vec::new());
    let drawer = Text::InstrumentDrawer.name();
    assert_eq!(d.node(drawer).role(), Role::Dialog);
    let (left, right) = bounds(&d, instrument);
    assert!(left.abs() < 0.5, "from the window's left: {left}");
    assert!(
        right - left > 300.0,
        "at the window's own size: {}",
        right - left
    );
    // The drawer holds the fingers under it: a pad there stays dark.
    let under = d.pads().into_iter().find(|p| f64::from(p.x) < right - 8.0);
    d.tap_at(under.expect("a pad under the drawer"));
    d.frame(Vec::new());
    assert!(!d.can_undo() && d.shows(drawer), "the device is held still");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(drawer) && !d.shows(instrument), "Escape shuts it");
    assert_eq!(d.focused().as_deref(), Some(sound), "the focus goes back");

    d.tap(fx);
    d.frame(Vec::new());
    assert_eq!(d.node(Text::EffectsDrawer.name()).role(), Role::Dialog);
    let (_, right) = bounds(&d, rack);
    let (key, _) = bounds(&d, fx);
    assert!(
        right <= key + 0.5,
        "short of the side keys: {right} > {key}"
    );
    d.key("KeyI", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(
        d.shows(instrument) && !d.shows(rack),
        "one drawer at a time"
    );
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(rack) && !d.shows(instrument));
    // The veil over the rest shuts the drawer: above the side keys.
    d.tap_at(pos2(window.x - 6.0, 6.0));
    d.frame(Vec::new());
    assert!(!d.shows(rack) && !d.on(fx), "a tap on the veil shuts it");
    assert_eq!(d.focused().as_deref(), Some(fx));
    assert!(!d.can_undo(), "no undo step");
    assert_eq!(device(&d), still, "the device never moves");
}

#[test]
fn landscape_touch_viewport_keeps_instrument_controls() {
    let window = vec2(1180.0, 820.0);
    let mut d = Driver::sized(window);
    d.app.coarse_pointer(true);
    d.key("Insert", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap("PolyPragmon");
    d.frame(Vec::new());
    let drawer = Text::InstrumentDrawer.name();
    assert_eq!(d.node(drawer).role(), Role::Dialog);
    assert!(d.shows("Audition track Poly"));

    d.wheel(pos2(285.0, 710.0), vec2(0.0, -1800.0));
    d.frame(Vec::new());
    let release = d.node("Release").bounds().expect("Release bounds");
    let scale = f64::from(d.scale());
    let width = (release.x1 - release.x0) * scale;
    let height = (release.y1 - release.y0) * scale;
    assert!(
        width >= 44.0 && height >= 185.0,
        "{width} × {height} CSS pixels"
    );
    assert!(release.y0 * scale >= 56.0 && release.y1 * scale <= f64::from(window.y));

    let close = Text::ClosePanel.name();
    assert!(Rect::from_min_size(Pos2::ZERO, window).contains(d.centre(close)));
    d.tap(close);
    d.frame(Vec::new());
    assert!(!d.shows(drawer));

    // The same viewport can switch back to two bench panels with a mouse.
    d.app.coarse_pointer(false);
    d.tap(Text::InstrumentKey.name());
    d.tap(Text::Fx.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::InstrumentPanel.name()) && d.shows(Text::EffectsRack.name()));
    assert!(!d.shows(drawer));
    d.app.coarse_pointer(true);
    d.frame(Vec::new());
    assert!(d.shows(drawer) && !d.shows(Text::EffectsRack.name()));
}

#[test]
fn phone_gear_tabs_stay_in_reach_beside_an_open_drawer() {
    let mut d = Driver::sized(vec2(412.0, 915.0));
    let (drawer, mixer) = (Text::InstrumentDrawer.name(), Text::ShowMixer.name());
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    assert!(d.shows(drawer) && !d.on(mixer));
    d.tap(mixer);
    d.frame(Vec::new());
    assert!(d.on(mixer), "the tab answers above the veil");
    assert!(!d.shows(drawer), "and the drawer shuts");
    assert!(!d.can_undo(), "no undo step");
}

#[test]
fn side_panels_open_on_their_keys_and_close_on_the_key_or_their_x() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let (instrument, rack) = (Text::InstrumentPanel.name(), Text::EffectsRack.name());
    let (sound, fx) = (Text::InstrumentKey.name(), Text::Fx.name());
    let device = |d: &Driver| [d.centre(Text::Play.name()), d.centre(fx)];
    let still = device(&d);
    assert!(!d.shows(instrument) && !d.shows(rack), "shut at start");
    assert!(!d.on(sound) && !d.on(fx));

    d.tap(sound);
    d.tap(fx);
    d.frame(Vec::new());
    assert!(d.on(sound) && d.on(fx), "both keys read pressed");
    for name in [instrument, rack] {
        assert_eq!(d.node(name).role(), Role::Region, "{name}");
    }
    assert_eq!(device(&d), still, "the device never moves");
    let bounds = |d: &Driver, name| d.node(name).bounds().expect("bounds");
    let (left, right) = (bounds(&d, instrument), bounds(&d, rack));
    let play = d.node(Text::Play.name()).bounds().expect("bounds");
    let key = bounds(&d, fx);
    assert!(left.x1 < play.x0, "the instrument at the left: {left:?}");
    assert!(right.x0 > key.x1, "the rack past the side keys: {right:?}");
    let project = d.app.session().project();
    let track = &project.tracks()[0];
    let voice = project.topology().voice(track.target).expect("a voice");
    let machine = descriptor(voice.instrument.module)
        .expect("registered")
        .name;
    assert!(d.shows(machine), "the panel names the track's machine");
    for pedal in &voice.effects {
        let name = descriptor(pedal.module).expect("registered").name;
        assert!(d.shows(name), "the rack lists {name}");
    }

    d.tap(sound);
    d.frame(Vec::new());
    assert!(
        !d.shows(instrument) && d.shows(rack),
        "the key shuts its own"
    );
    assert!(!d.on(sound) && d.on(fx));

    d.tap(Text::CloseEffects.name());
    d.frame(Vec::new());
    assert!(!d.shows(rack) && !d.on(fx), "the X shuts the rack");
    assert_eq!(
        d.focused().as_deref(),
        Some(fx),
        "the focus goes back to FX"
    );

    d.key("KeyI", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(instrument), "I opens the instrument");
    d.tap(Text::ClosePanel.name());
    d.frame(Vec::new());
    assert!(!d.shows(instrument), "Close panel shuts it");
    assert_eq!(d.focused().as_deref(), Some(sound));

    d.key("KeyI", Modifiers::NONE);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows(instrument) && d.shows(rack), "I and T open both");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(instrument) && !d.shows(rack), "Escape shuts both");
    assert!(!d.can_undo(), "opening and shutting is no undo step");
    assert_eq!(device(&d), still);

    // Zoomed in, the panel lies over the device and takes the fingers
    // under it: a tap there lights no pad.
    d.key("KeyI", Modifiers::NONE);
    let under = (0..6).find_map(|_| {
        d.key("Equal", Modifiers::COMMAND);
        d.frame(Vec::new());
        let b = bounds(&d, instrument);
        let inside = |p: &Pos2| {
            let p = *p / d.scale();
            (b.x0..b.x1).contains(&f64::from(p.x)) && (b.y0..b.y1).contains(&f64::from(p.y))
        };
        d.pads().into_iter().find(inside)
    });
    d.tap_at(under.expect("a pad under the panel"));
    d.frame(Vec::new());
    assert!(!d.can_undo(), "the pad under the panel stays dark");
    assert!(d.shows(instrument));
}

/// The keys of the instrument panel's rows keep their share of it in a
/// phone's drawer, whose words are as large as the desk's.
#[test]
fn panels_the_track_keys_grow_with_a_phones_drawer() {
    let shares = |window| {
        let mut d = Driver::sized(window);
        d.tap(Text::InstrumentKey.name());
        d.idle(500.0);
        d.unfold();
        let width = |name: &str| {
            let b = d.node(name).bounds().expect("bounds");
            b.x1 - b.x0
        };
        let whole = width(Text::ReplaceInstrument.name());
        [
            Text::TrackName.name().to_owned(),
            Text::TrackColourOf.with("Auto"),
            Text::SavePreset.with("Kick"),
        ]
        .map(|name| width(&name) / whole)
    };
    let desk = shares(vec2(1440.0, 900.0));
    let phone = shares(vec2(393.0, 852.0));
    for (d, p) in desk.into_iter().zip(phone) {
        assert!((d - p).abs() < 0.05, "{desk:?} {phone:?}");
    }
}

/// A drum's panel, which has no face of its own, is as large in a phone's
/// drawer as its keys are, and no key's words touch the key's ends.
#[test]
fn panels_a_drums_knobs_grow_with_a_phones_drawer() {
    let look = |window| {
        let mut d = Driver::sized(window);
        d.focus_track("Kick");
        d.tap(Text::InstrumentKey.name());
        d.idle(500.0);
        d.unfold();
        let of = |name: &str| {
            let b = d.node(name).bounds().expect("bounds");
            Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            )
        };
        let delete = of(Text::DeleteTrack.name());
        // Letters are what is drawn from the font's picture.
        let letters = (d.painted().iter())
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => Some(&mesh.vertices),
                _ => None,
            })
            .flatten()
            .filter(|v| v.uv != egui::epaint::WHITE_UV && delete.contains(v.pos))
            .map(|v| (v.pos.x - delete.center().x).abs());
        let words = letters.fold(0.0, f32::max);
        assert!(words > 0.0, "words on the key");
        let room = (delete.width() / 2.0 - words) / delete.height();
        assert!(
            room > 0.15,
            "{window}: Delete track has {room} of its height"
        );
        of("Kick Tune").width() / of(Text::ReplaceInstrument.name()).width()
    };
    let (desk, phone) = (look(vec2(1440.0, 900.0)), look(vec2(390.0, 664.0)));
    assert!((desk - phone).abs() < 0.02, "a knob is {desk} and {phone}");
}

/// The decks stand where a console's panels were, so opening them shuts
/// both panels; the side keys open one again.
#[test]
fn panels_shut_when_the_decks_open() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    let panels = [Text::InstrumentPanel.name(), Text::EffectsRack.name()];
    d.tap(Text::InstrumentKey.name());
    d.tap(Text::Fx.name());
    d.frame(Vec::new());
    assert!(panels.iter().all(|p| d.shows(p)), "both panels are open");
    d.tap(Text::DecksView.name());
    d.frame(Vec::new());
    assert!(d.shows("Channel 1 fader"), "the mixer shows");
    assert!(!panels.iter().any(|p| d.shows(p)), "no panel lies over it");
    let play = d.centre(Text::Play.name());
    d.tap_at(play);
    d.frame(Vec::new());
    assert!(d.shows(Text::Pause.name()), "Play is in reach");
    d.tap(Text::Fx.name());
    d.frame(Vec::new());
    assert!(
        d.shows(Text::EffectsRack.name()),
        "a side key opens its panel"
    );
}

/// A drawer lies over the consoles' tapes, whose tops it reaches on a tall
/// phone: every key of it takes its press.
#[test]
fn device_a_drawer_covers_the_tapes() {
    let mut d = Driver::sized(vec2(390.0, 844.0));
    d.focus_track("Lead");
    d.tap(Text::InstrumentKey.name());
    d.unfold();
    for key in [Text::ReplaceInstrument, Text::Sampler, Text::ConfirmReplace] {
        d.tap(key.name());
        d.idle(50.0);
    }
    assert!(d.shows(Text::NoSoundYet.name()), "the track is a sampler");
}

/// The instrument's panel stays as another console is taken in hand, and is
/// there as the first is taken again: the track in focus is the same.
#[test]
fn the_instrument_panel_stays_on_another_console() {
    // On the pads it has keys of its own, at the side the folded actions.
    let there =
        |d: &Driver| [Text::ReplaceInstrument, Text::ShowTrackActions].map(|t| d.shows(t.name()));
    let there = |d: &Driver| there(d).contains(&true);
    let open = |window: Vec2, on_pads: bool| {
        let mut d = Driver::sized(window);
        if on_pads {
            d.app.settings(super::bay::ON);
        }
        d.focus_track("Bass");
        d.tap(Text::InstrumentKey.name());
        d.frame(Vec::new());
        d
    };
    let take = |d: &mut Driver, key: &str| {
        d.tap(key);
        d.frame(Vec::new());
        d.frame(Vec::new());
    };
    for on_pads in [false, true] {
        let mut d = open(vec2(1800.0, 1000.0), on_pads);
        assert!(there(&d));
        for console in ["MIXER", "PLAYER", "GROOVER"] {
            take(&mut d, console);
            assert!(there(&d), "on {console}, on the pads: {on_pads}");
        }
        // Side by side, one that covers no neighbour stays.
        take(&mut d, Text::DecksView.name());
        assert_eq!(there(&d), on_pads);
    }

    // On a phone nothing lies over the other console, and the keys under it
    // stay.
    let mut d = open(vec2(390.0, 844.0), true);
    take(&mut d, "MIXER");
    assert!(d.shows(Text::ZoomIn.name()) && !there(&d));
}
