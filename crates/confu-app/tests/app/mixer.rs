//! Tests of the mixer: which strips show and where, the rail they slide
//! on, what a finger moves, and the live mute and solo keys.

use super::*;

/// A tablet lying down, and a phone standing.
const TABLET: Vec2 = vec2(1180.0, 820.0);
const PHONE: Vec2 = vec2(412.0, 915.0);

/// The heaviest demo: twelve tracks, each on its own channel, in groups
/// that stand open, and two returns, which show.
fn heavy(window: Vec2) -> Driver {
    let song = include_str!("../../../../examples/gb1-stress.confu-song.json");
    let song = confu_legacy::open(song).expect("the heaviest demo opens");
    let mut d = Driver::with(song, window);
    d.key("KeyE", Modifiers::NONE);
    d.open_returns();
    d
}

/// Where the control named `label` shows, in the page's pixels.
fn place(d: &Driver, label: &str) -> Rect {
    let b = d.node(label).bounds().expect("a control has bounds");
    let at = |x, y| pos2(x as f32, y as f32) * d.scale();
    Rect::from_min_max(at(b.x0, b.y0), at(b.x1, b.y1))
}

/// The mixer's param `what` of the track named `name`: its tracks do not
/// play through the channels in order.
fn channel(d: &Driver, name: &str, what: &str) -> f32 {
    let project = d.app.session().project();
    let target = project.tracks()[d.track(name)].target;
    let voice = project.topology().voice(target).expect("a voice");
    d.mixer(&format!("ch{}_{what}", voice.channel + 1))
}

/// The first six strips of the heaviest demo, by the names of their keys:
/// a group's before its first track.
fn six(d: &Driver) -> Vec<String> {
    let (project, mut names) = (d.app.session().project(), Vec::new());
    let topology = project.topology();
    for track in project.tracks() {
        let group = topology.voice(track.target).and_then(|v| v.group);
        let group = group.and_then(|strip| topology.group(strip));
        let group = group.map(|group| Text::GroupOf.with(&group.name));
        names.extend(group.filter(|name| !names.contains(name)));
        names.push(track.name.clone());
    }
    names.truncate(6);
    names
}

/// The labels of the nine strips' faders as the heaviest demo opens.
fn nine(d: &Driver) -> Vec<String> {
    let master = Text::Level.with(Text::Master.name());
    let returns = ["Delay", "Reverb"].map(|r| Text::Level.with(Text::ReturnOf.with(r)));
    (six(d).into_iter())
        .map(|name| Text::Level.with(name))
        .chain(returns)
        .chain([master])
        .collect()
}

/// Whether the engine holds the track named `name` muted.
fn silent(d: &Driver, name: &str) -> bool {
    d.silent(d.track(name))
}

/// D1, D2: nine whole strips stand side by side, six channels each above
/// its track's key, then the returns and the master, on a tablet and on a
/// phone. Tab goes on to the last channel, which slides in whole, its key
/// with it.
#[test]
fn nine_whole_strips_show_and_the_keyboard_reaches_the_rest() {
    for window in [TABLET, PHONE] {
        let mut d = heavy(window);
        let strips = nine(&d);
        let mut last: Option<Rect> = None;
        for (n, label) in strips.iter().enumerate() {
            let at = place(&d, label);
            let gap = last.map_or(0.0, |last| at.left() - last.right());
            assert!(gap.abs() < 0.1, "{label} is next to the last: {gap}");
            assert!(at.width() >= 23.0 && at.height() > 150.0, "{label}: {at}");
            assert!(at.right() <= window.x && at.bottom() <= window.y, "{at}");
            if n < 6 {
                let name = &six(&d)[n];
                let key = place(&d, name).center().x;
                assert!((at.center().x - key).abs() < 0.5, "{name} over its key");
            }
            last = Some(at);
        }
        let whole = place(&d, &strips[0]).width();

        let last = Text::MuteOf.with("Synth 7");
        for _ in 0..200 {
            if d.focused().as_deref() == Some(&last) {
                break;
            }
            d.key("Tab", Modifiers::NONE);
        }
        assert_eq!(d.focused().as_deref(), Some(&*last), "Tab reaches it");
        d.frame(Vec::new());
        let (at, fixed) = (place(&d, &last), place(&d, &strips[6]));
        assert!((at.width() - whole).abs() < 0.1, "whole: {at}");
        assert!(at.right() <= fixed.left() + 0.1, "clear of the returns");
        let key = place(&d, "Synth 7").center().x;
        assert!((at.center().x - key).abs() < 0.5, "over its key still");
        assert!(!d.can_undo(), "nothing was edited");
    }
}

/// TOUCH: a finger that goes sideways from a strip's keys or its screen
/// slides the strips and their keys with it, and does nothing else. On the
/// fader and the knob the strips stay: going up or down moves the value, and
/// sideways nothing. The wheel turns the value, and sideways slides the
/// strips.
#[test]
fn a_sideways_finger_slides_the_strips_and_an_upright_one_moves_a_level() {
    let mut d = heavy(TABLET);
    let label = d.level(4);
    let (kick, before) = (d.level(0), channel(&d, "Open", "gain"));
    let pan = channel(&d, "Open", "pan");
    let from = place(&d, &kick).left();
    let key = place(&d, "Kick").left();
    for grip in [
        Text::MuteOf.with("Open"),
        Text::SoloOf.with("Open"),
        Text::SelectTrack.with("Open"),
    ] {
        d.drag_by(&grip, vec2(-30.0, 2.0));
        d.frame(Vec::new());
        let gone = place(&d, "Kick").left() - key;
        assert!((gone + 30.0).abs() < 0.5, "{grip} slid the keys by {gone}");
        d.drag_by(&grip, vec2(60.0, 2.0));
        d.frame(Vec::new());
        assert!((place(&d, "Kick").left() - key).abs() < 0.1, "to its end");
    }
    for grip in [&label, &Text::PanOf.with("Open")] {
        d.drag_by(grip, vec2(-30.0, 2.0));
        d.frame(Vec::new());
        assert_eq!(place(&d, "Kick").left(), key, "{grip} leaves the strips");
    }
    assert_eq!(channel(&d, "Open", "gain").to_bits(), before.to_bits());
    assert_eq!(channel(&d, "Open", "pan").to_bits(), pan.to_bits());
    assert!(!d.can_undo() && !silent(&d, "Open") && !silent(&d, "Kick"));

    d.drag_by(&label, vec2(1.0, -22.0));
    let up = channel(&d, "Open", "gain");
    assert!(up > before + 0.5, "{before} → {up}");
    d.drag_by(&Text::PanOf.with("Open"), vec2(1.0, -22.0));
    assert!(channel(&d, "Open", "pan") > pan, "the knob turns");
    let at = d.centre(&label);
    d.wheel(at, vec2(0.0, 40.0));
    let turned = channel(&d, "Open", "gain");
    assert!(turned > up, "{up} → {turned}");
    d.frame(Vec::new());
    assert_eq!(place(&d, &kick).left(), from, "the strips stayed");
    d.wheel(at, vec2(-40.0, 0.0));
    d.frame(Vec::new());
    assert!(
        place(&d, "Kick").left() < key - 1.0,
        "the wheel slides them"
    );
    assert_eq!(channel(&d, "Open", "gain").to_bits(), turned.to_bits());
}

/// The mute and solo keys add up, and one takes the other's place: a mute
/// clears the solos, a solo the mutes. They are live: no undo step, and no
/// change to the song.
#[test]
fn mutes_and_solos_add_up_and_take_each_others_place() {
    let mut d = heavy(TABLET);
    let song = d.app.session().project().clone();
    let mute = |name: &str| Text::MuteOf.with(name);
    let solo = |name: &str| Text::SoloOf.with(name);
    d.tap(&solo("Kick"));
    d.tap(&solo("Snare"));
    assert!(d.on(&solo("Kick")) && d.on(&solo("Snare")), "both");
    assert!(silent(&d, "Clap") && !silent(&d, "Snare"));
    d.tap(&mute("Clap"));
    assert!(!d.on(&solo("Kick")) && !d.on(&solo("Snare")), "no solo");
    assert!(d.on(&mute("Clap")) && silent(&d, "Clap") && !silent(&d, "Hat"));
    d.tap(&mute("Kick"));
    assert!(d.on(&mute("Clap")) && d.on(&mute("Kick")), "both");
    d.tap(&solo("Snare"));
    assert!(!d.on(&mute("Clap")) && !d.on(&mute("Kick")), "no mute");
    assert!(silent(&d, "Kick") && !silent(&d, "Snare"));
    d.tap(&solo("Snare"));
    assert!(!silent(&d, "Kick"), "all play");

    // While the music plays a key waits for the bar, or with Shift not.
    d.key("Space", Modifiers::NONE);
    d.hear(4800);
    d.tap(&mute("Kick"));
    assert!(!silent(&d, "Kick"), "waits");
    d.frame(vec![Event::ModifiersChanged(Modifiers::SHIFT)]);
    d.tap(&mute("Clap"));
    assert!(silent(&d, "Clap"), "at once");
    assert!(!d.can_undo() && *d.app.session().project() == song);
}

/// A song saved with a channel's own mute on shows it on, and the key
/// takes it off as an edit; the next tap is live.
#[test]
fn a_mute_saved_in_the_song_shows_and_comes_off() {
    let song = include_str!("../../../../examples/gb1-stress.confu-song.json");
    let song = song.replacen("\"ch1_gain\"", "\"ch1_mute\": 1, \"ch1_gain\"", 1);
    let song = confu_legacy::open(&song).expect("a song with a mute");
    let mut d = Driver::with(song, TABLET);
    d.key("KeyE", Modifiers::NONE);
    let mute = Text::MuteOf.with("Kick");
    assert!(d.on(&mute) && d.mixer("ch1_mute") == 1.0);
    d.tap(&mute);
    assert!(!d.on(&mute) && d.mixer("ch1_mute") == 0.0);
    assert!(d.can_undo() && !silent(&d, "Kick"));
    d.tap(&mute);
    assert!(d.on(&mute) && d.mixer("ch1_mute") == 0.0 && silent(&d, "Kick"));
}

/// Tracks on one channel share one strip, the kit's, as wide as their
/// keys: its keys act on them all, its name selects the first. A track
/// apart from the others has a strip that only names it.
#[test]
fn tracks_on_one_channel_share_a_strip() {
    let mut d = Driver::in_mixer();
    let tracks = d.app.session().project().tracks().to_vec();
    let kit: Vec<_> = (tracks.iter())
        .filter(|t| t.target == tracks[0].target)
        .map(|t| t.name.clone())
        .collect();
    assert!(kit.len() > 2, "{kit:?}");
    let level = place(&d, &d.level(0));
    let keys = [&kit[0], &kit[kit.len() - 1]].map(|name| place(&d, name));
    assert!((level.left() - keys[0].left()).abs() < 10.0);
    assert!((level.right() - keys[1].right()).abs() < 10.0);
    d.tap(&Text::MuteOf.with(Text::Kit.name()));
    assert!(kit.iter().all(|name| silent(&d, name)) && !silent(&d, "Bass"));
    d.tap(&Text::MuteOf.with(Text::Kit.name()));
    assert!(!kit.iter().any(|name| silent(&d, name)));

    let selected = |d: &Driver| d.app.session().selection().track();
    d.focus_track("Bass");
    d.tap(&Text::SelectTrack.with(Text::Kit.name()));
    assert_eq!(selected(&d), Some(tracks[0].seq));

    let edit = Command::Topology(confu_song::TopologyEdit::MoveTrack {
        track: tracks[1].seq,
        index: kit.len(),
    });
    let mut song = d.app.session().project().clone();
    edit.apply(&mut song).expect("a move");
    let mut d = Driver::with(song, vec2(1024.0, 768.0));
    d.key("KeyE", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(!d.shows(&Text::Level.with(&tracks[1].name)), "no fader");
    d.tap(&Text::SelectTrack.with(&tracks[1].name));
    assert_eq!(selected(&d), Some(tracks[1].seq));
}

/// Every control of the mixer in view is at least the tokens' least target
/// across and down, and no two share a point.
#[test]
fn every_mixer_control_takes_a_finger() {
    let d = heavy(TABLET);
    let least = Tokens::built_in(STUDIO).expect("tokens").sizes.touch_min;
    let faders = nine(&d);
    let edge = place(&d, &faders[6]).left();
    let name = place(&d, &Text::GroupStrip.with("Drums"));
    let middle = Rect::from_min_max(name.min, place(&d, &faders[8]).max).expand(0.1);
    let mut seen: Vec<(String, Rect)> = Vec::new();
    for (_, node) in &d.nodes {
        let Some(name) = d.name(node).filter(|_| node.supports_action(Action::Focus)) else {
            continue;
        };
        let at = place(&d, &name);
        let scrolled = (5..12).any(|n| name.contains(d.strip(n)));
        if !middle.contains_rect(at) || scrolled && at.left() >= edge - 0.1 {
            continue;
        }
        let size = at.size() / d.scale();
        let (w, h) = (size.x + 1e-3, size.y + 1e-3);
        assert!(w >= least && h >= least, "{name} is {w} by {h}");
        for (other, there) in &seen {
            let both = at.intersect(*there);
            let clear = both.width() <= 0.1 || both.height() <= 0.1;
            assert!(clear, "{name} overlaps {other}");
        }
        seen.push((name, at));
    }
    assert_eq!(seen.len(), 6 * 5 + 2 * 4 + 5, "controls");
}

/// D1: a phone and a tablet show the whole device, the mixer's faders long
/// and its strips down to the track keys in view, the pads near square and
/// a finger wide.
#[test]
fn the_mixer_and_the_pads_fit_a_phone_and_a_tablet() {
    for window in [vec2(414.0, 715.0), vec2(1280.0, 800.0)] {
        let mut d = heavy(window);
        let page = Rect::from_min_size(Pos2::ZERO, window);
        let fader = place(&d, &d.level(0));
        assert!(page.contains_rect(fader) && fader.height() > 150.0);
        assert!(page.contains_rect(place(&d, Text::Play.name())), "the top");
        assert!(page.contains_rect(place(&d, "Synth 3")), "the track keys");
        d.key("KeyQ", Modifiers::NONE);
        d.frame(Vec::new());
        // From a pad to the next across and to the one below.
        let pads = d.pads();
        let (across, down) = (pads[1].x - pads[0].x, pads[4].y - pads[0].y);
        assert!(down >= 44.0 && down / across > 0.6, "{across} by {down}");
        assert!(page.contains(pads[0]) && page.contains(pads[15]));
    }
}

/// The colours of the thirteen lights beside the fader named `label`, from
/// the top: the clip light, then the level's.
fn lights(d: &Driver, label: &str) -> Vec<Color32> {
    let b = d.node(label).bounds().expect("bounds");
    let (x, top) = ((b.x0 + b.x1) as f32 / 2.0 + 30.25, b.y0 as f32 + 8.25);
    let long = (b.y1 - b.y0) as f32 - 39.0 - 16.0;
    let vertices = |p: &egui::ClippedPrimitive| match &p.primitive {
        egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.clone(),
        _ => Vec::new(),
    };
    let painted: Vec<_> = d.painted.iter().flat_map(vertices).collect();
    (0..13)
        .map(|i| {
            let light = pos2(x, top + long * i as f32 / 12.0);
            // Its right half: the cap ends short of it.
            let light = Rect::from_min_size(light - vec2(-2.0, 7.0), vec2(6.0, 14.0));
            let near = |v: &&egui::epaint::Vertex| v.color.a() == 255 && light.contains(v.pos);
            painted.iter().rfind(near).expect("a light").color
        })
        .collect()
}

/// Each strip lights up as it sounds, in its track's colour, the master in
/// amber, and all go dark once the engine is no longer heard. No report is
/// an edit.
#[test]
fn the_lights_show_each_channels_level() {
    let mut d = Driver::in_mixer();
    d.frame(Vec::new());
    let c = Tokens::built_in(STUDIO).expect("tokens").colours;
    let of = |rgb| confu_widgets::style::colour(rgb);
    let master = Text::Level.with(Text::Master.name());
    let on = |d: &Driver, label: &str, light| {
        let all = lights(d, label);
        all.iter().filter(|&&at| at == light).count()
    };
    let (kit, green, amber) = (d.level(0), of(c.track_drums_led), of(c.led));
    assert_eq!((on(&d, &kit, green), on(&d, &master, amber)), (0, 0));
    let socket = lights(&d, &kit)[12];
    let odd: Vec<_> = lights(&d, &kit).iter().map(|&at| at != socket).collect();
    assert_eq!(odd.iter().position(|&o| o), Some(7), "the one to mix at");
    assert_eq!(odd.iter().filter(|&&o| o).count(), 1);
    let song = d.app.session().project().clone();

    d.tap(Text::Play.name());
    d.hear(4096);
    let (loud, out) = (on(&d, &kit, green), on(&d, &master, amber));
    assert!(loud > 4 && out > 4, "{loud} and {out} lights");
    let [bass, lead] = ["Bass", "Lead"].map(|name| d.level(d.track(name)));
    assert!(on(&d, &bass, of(c.track_bass_led)) > 4, "in its own colour");
    assert!(on(&d, &lead, of(c.track_lead_led)) > 4, "and the lead");
    let again = d.again.expect("a frame to put them out");
    assert!(again <= 1000.0, "{again} ms");
    d.later(1100.0);
    assert_eq!((on(&d, &kit, green), on(&d, &master, amber)), (0, 0));
    assert!(*d.app.session().project() == song && !d.can_undo());
}

/// A switch in Settings has the lights show each channel before its fader,
/// so one that is down still shows what it holds; the switch is kept.
#[test]
fn a_setting_shows_the_levels_before_the_faders() {
    let mut d = Driver::in_mixer();
    d.frame(Vec::new());
    let c = Tokens::built_in(STUDIO).expect("tokens").colours;
    let green = confu_widgets::style::colour(c.track_drums_led);
    let kit = d.level(0);
    let lit = |d: &mut Driver| {
        d.hear(4096);
        lights(d, &kit).iter().filter(|&&at| at == green).count()
    };
    d.assist(
        &kit,
        Action::SetValue,
        Some(ActionData::NumericValue(-60.0)),
    );
    // The gain glides down before the song starts.
    d.hear(4096);
    d.tap(Text::Play.name());
    assert_eq!(lit(&mut d), 0, "down, after its fader");

    let song = d.app.session().project().clone();
    let before = Text::PreFader.name();
    d.tap(Text::ShowSettings.name());
    d.frame(Vec::new());
    assert!(!d.on(before), "after the fader at first");
    d.tap(before);
    assert!(d.on(before));
    d.tap(Text::Close.name());
    d.frame(Vec::new());
    assert!(lit(&mut d) > 4, "down, before its fader");
    assert!(*d.app.session().project() == song, "no edit");

    let mut next = Driver::in_mixer();
    next.app.settings(d.kept.last().expect("kept"));
    next.assist(
        &kit,
        Action::SetValue,
        Some(ActionData::NumericValue(-60.0)),
    );
    next.tap(Text::Play.name());
    next.hear(4096);
    assert!(lit(&mut next) > 4, "the next visit");
}

/// A clip light stays on after the sound: a tap on the master's screen puts
/// every one out, and so does play.
#[test]
fn a_clip_light_waits_for_a_tap_on_the_master_or_play() {
    let mut d = heavy(TABLET);
    let c = Tokens::built_in(STUDIO).expect("tokens").colours;
    let red = confu_widgets::style::colour(c.led_red);
    let master = Text::Level.with(Text::Master.name());
    let clip = |d: &mut Driver, clips, flags| {
        let status = Status {
            flags,
            clips,
            ..Status::default()
        };
        d.app.status(status, d.time * 1000.0);
        d.frame(Vec::new());
        lights(d, &master)[0] == red
    };
    let playing = confu_engine::status::PLAYING;
    assert!(!clip(&mut d, 0, 0));
    assert!(clip(&mut d, 1, playing) && clip(&mut d, 1, 0), "it stays");
    assert!(d.on(Text::ClearClips.name()));
    d.tap(Text::ClearClips.name());
    assert!(!clip(&mut d, 1, 0), "a tap clears it");
    assert!(clip(&mut d, 2, 0));
    assert!(!clip(&mut d, 2, playing), "play clears it");
}

/// The mixer's parts are laid out while the app rests, not once its key is
/// down: their colours, a picture as wide as a ramp is long, went out before.
#[test]
fn mixer_parts_are_ready_before_it_first_opens() {
    let mut app = App::new(Project::legacy_factory());
    let mut colours = |key: Option<Key>| {
        let events = key.map(|key| Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let mut frame = app.frame(RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, TABLET)),
            events: events.into_iter().collect(),
            ..RawInput::default()
        });
        app.messages();
        let new = core::mem::take(&mut frame.textures.set);
        frame.textures.clear();
        let letters = egui::TextureId::default();
        (new.iter().filter(|(id, _)| **id != letters))
            .flat_map(|(_, images)| images)
            .filter(|new| new.image.width() >= 1024)
            .count()
    };
    assert_eq!([None; 4].map(&mut colours), [1, 0, 1, 0], "one frame each");
    let open = [Some(Key::E), None, None].map(&mut colours);
    assert_eq!(open, [0; 3], "nothing is left for the key");
}
