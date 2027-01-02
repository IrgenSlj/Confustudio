//! The performance strip: what its parts hold reaches the engine while
//! they are held, and never the song.

use super::*;

const REPEAT: &str = "Repeat 1/16";
pub(super) const STICK: &str = "Expression";

impl Driver {
    /// Where the control named `label` lies, in the device's points.
    pub(super) fn place(&self, label: &str) -> Rect {
        let b = self.node(label).bounds().expect("bounds");
        Rect::from_min_max(
            pos2(b.x0 as f32, b.y0 as f32),
            pos2(b.x1 as f32, b.y1 as f32),
        )
    }

    /// The engine's value of `param` on the first `kind` of module it holds.
    fn heard(&self, kind: &str, param: &str) -> f32 {
        let patch = self.loaded.as_ref().expect("a patch");
        let module = (patch.modules.iter()).find(|m| m.descriptor.id == kind);
        self.value(module.expect("the module").slot, param)
    }

    /// The engine's value of `param` on the module in `slot`.
    fn value(&self, slot: usize, param: &str) -> f32 {
        let patch = self.loaded.as_ref().expect("a patch");
        let module = (patch.modules.iter()).find(|m| m.slot == slot);
        let index = module.expect("a module").descriptor.param_index(param);
        self.engine.params(slot).expect("the slot")[index.expect("the param")]
    }

    /// The selected track, and its instrument's slot.
    fn instrument(&self) -> (&confu_song::Track, usize) {
        let project = self.app.session().project();
        let seq = self.app.session().selection().track();
        let track = (project.tracks().iter()).find(|t| Some(t.seq) == seq);
        let track = track.expect("a track");
        let slot = confu_song::slot_of(project, track.target);
        (track, slot.expect("a slot") as usize)
    }

    /// What pushes the selected track's params in the engine, by how much
    /// of their range.
    pub(super) fn pushes(&self) -> Vec<(&'static str, f32)> {
        let (track, slot) = self.instrument();
        (track.target_descriptor().params.iter().enumerate())
            .map(|(k, p)| (p.id, self.engine.pushed(slot, k)))
            .filter(|(_, by)| *by != 0.0)
            .collect()
    }

    /// Every param's own value in the engine on the selected instrument.
    fn values(&self) -> Vec<f32> {
        let slot = self.instrument().1;
        self.engine.params(slot).expect("the slot").to_vec()
    }

    /// `key` going down or up, and nothing else.
    pub(super) fn keyed(&mut self, key: Key, pressed: bool) {
        self.frame(vec![Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }

    /// The repeats sent the engine since the last call.
    fn repeats(&mut self) -> Vec<(u16, f32, u16)> {
        std::mem::take(&mut self.repeated)
    }

    fn tempo(&self) -> f64 {
        let session = self.app.session();
        let song = session.project().song(session.cue().song);
        song.expect("the cued song").tempo
    }
}

#[test]
fn the_strip_sits_centred_over_the_pads_with_the_stick_under_the_transport() {
    for size in [vec2(1024.0, 1400.0), vec2(1024.0, 768.0)] {
        let mut d = Driver::sized(size);
        d.focus_track("Bass");
        d.frame(Vec::new());
        let at = |label: &str| d.place(label);
        let near = |a: f32, b: f32| (a - b).abs() < 0.1;
        let (stick, tempo, swing) = (at(STICK), at("Tempo"), at(Text::TrackSwing.name()));
        // The round parts share an axis, and so do the keys and the fader.
        for round in [stick, tempo, swing] {
            assert!(near(round.center().y, stick.center().y));
            assert!(near(round.width(), 88.0) && near(round.height(), 88.0));
        }
        let fill = at("Fill");
        let keys = [
            REPEAT,
            "Arp UP 1/16",
            "Share 4 bars",
            "Scene A",
            "Crossfader",
            "Scene B",
        ];
        let mut right = fill.right();
        for label in keys {
            let key = at(label);
            assert!(near(key.left(), right), "{label} follows the one before");
            assert!(near(key.center().y, fill.center().y) && near(key.height(), 60.0));
            right = key.right();
        }
        assert!(fill.width() >= 44.0 && near(fill.width(), at("Share 4 bars").width()));
        // All of it on one line, halfway from the screen to the pads.
        assert!(near(stick.center().y, fill.center().y));
        // The stick stands under the transport's keys.
        assert!((stick.center().x - at("Record").center().x).abs() <= 1.5);
        // The functions keep a column of their own beside the pads.
        let pads = at("Step 4").right();
        for function in ["Previous bar", "Hold notes", "Velocity key"] {
            assert!(at(function).left() > pads);
            assert!(at(function).top() > stick.bottom());
        }
    }
}

#[test]
fn repeat_switches_the_selected_track_and_holds_the_selected_mix() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    // On a track a tap switches it for the notes played, stopped or not.
    d.tap(REPEAT);
    assert!(d.on(REPEAT));
    assert_eq!(d.status().as_deref(), Some("REPEAT 1/16"));
    let on = d.repeats();
    assert!(matches!(on[..], [(_, 240.0, 0)]), "{on:?}");
    d.key("Space", Modifiers::NONE);
    assert!(d.playing() && d.on(REPEAT), "playing leaves it on");
    assert!(d.repeats().is_empty());
    // ARP turns it off and itself on, from its first style.
    d.tap("Arp UP 1/16");
    assert!(!d.on(REPEAT) && d.on("Arp UP 1/16"));
    assert!(matches!(d.repeats()[..], [(_, 240.0, 1)]));
    assert_eq!(d.heard("confu.punch", "repeat"), 0.0, "the mix plays on");
    // On the master a key holds the mix, and the track's waits.
    d.key("Digit0", Modifiers::NONE);
    assert!(!d.on("Arp UP 1/16"));
    assert!(matches!(d.repeats()[..], [(_, 0.0, _)]));
    let at = d.centre(REPEAT);
    d.down(at);
    assert!(d.on(REPEAT));
    assert_eq!(d.heard("confu.punch", "repeat"), 1.0);
    assert_eq!(d.heard("confu.punch", "repeat_div"), 1.0);
    d.up(at);
    assert!(!d.on(REPEAT));
    assert_eq!(d.heard("confu.punch", "repeat"), 0.0);
    // Another selection lets go of the mix, though the key is down.
    d.keyed(Key::G, true);
    assert_eq!(d.heard("confu.punch", "repeat"), 1.0);
    d.focus_track("Bass");
    d.frame(Vec::new());
    assert_eq!(d.heard("confu.punch", "repeat"), 0.0);
    assert!(d.on("Arp UP 1/16"), "the track's is back");
    assert!(!d.can_undo(), "the song never heard of it");
}

#[test]
fn a_drag_steps_the_rate_and_the_style_without_switching() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    d.drag(REPEAT, 50.0);
    assert!(!d.on("Repeat 1/32"), "a drag is no tap");
    d.drag("Arp UP 1/16", 30.0);
    assert!(!d.on("Arp DOWN 1/16"));
    d.drag_by("Arp DOWN 1/16", vec2(0.0, -30.0));
    d.node("Arp DOWN 1/16T");
    // Held on the master, a drag changes the rate as it plays.
    d.key("Digit0", Modifiers::NONE);
    d.key("Space", Modifiers::NONE);
    let at = d.centre("Repeat 1/32");
    d.down(at);
    assert_eq!(d.heard("confu.punch", "repeat_div"), 0.0);
    d.moved(at + vec2(0.0, 30.0));
    assert_eq!(d.heard("confu.punch", "repeat_div"), 4.0);
    d.up(at + vec2(0.0, 30.0));
    assert!(!d.on("Repeat 1/16T"));
    assert_eq!(d.heard("confu.punch", "repeat"), 0.0);
}

#[test]
fn a_drum_repeats_while_its_key_is_held() {
    let mut d = Driver::new();
    d.focus_track("Kick");
    d.tap(REPEAT);
    assert!(d.on(REPEAT));
    let project = d.app.session().project();
    let kit = confu_song::slot_of(project, project.tracks()[0].target).expect("a slot");
    let on = d.repeats();
    assert!(
        matches!(on[..], [(slot, 240.0, 0)] if u32::from(slot) == kit),
        "{on:?}"
    );
    // It moves to the next track selected.
    d.focus_track("Bass");
    assert!(d.on(REPEAT));
    let ticks: Vec<f32> = d.repeats().iter().map(|r| r.1).collect();
    assert_eq!(ticks, [0.0, 240.0]);
}

#[test]
fn a_mix_without_punch_says_what_it_needs() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.key("Digit0", Modifiers::NONE);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    let punch = descriptor("confu.punch").expect("registered").name;
    d.tap(&Text::RemoveSaid.with(punch));
    d.frame(Vec::new());
    d.keyed(Key::G, true);
    assert!(!d.on(REPEAT));
    assert_eq!(d.status().as_deref(), Some("ADD PUNCH FX TO THIS MIX"));
}

#[test]
fn fill_plays_while_it_is_held_by_a_finger_a_key_or_a_click() {
    let mut d = Driver::new();
    let at = d.centre("Fill");
    d.fingers(&[(7, Phase::Down, at)]);
    assert_eq!(d.heard("confu.seq", "fill"), 1.0);
    // A key holds it too: the finger lifts and it stays.
    d.keyed(Key::F, true);
    d.fingers(&[(7, Phase::Up, at)]);
    assert_eq!(d.heard("confu.seq", "fill"), 1.0);
    d.keyed(Key::F, false);
    assert_eq!(d.heard("confu.seq", "fill"), 0.0);
    for held in [1.0, 0.0] {
        d.assist("Fill", Action::Click, None);
        assert_eq!(d.heard("confu.seq", "fill"), held);
    }
}

#[test]
fn perform_stick_routes_pushes_a_synth_a_drum_and_a_mix_and_springs_back() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    d.frame(Vec::new());
    let rest = d.values();
    let at = d.centre(STICK);
    let reach = 44.0 * d.scale();
    d.fingers(&[(7, Phase::Down, at)]);
    d.fingers(&[(7, Phase::Move, at - vec2(0.0, 2.0 * reach))]);
    assert_eq!(d.pushes(), [("bend", 0.5)], "two semitones of four");
    d.fingers(&[(7, Phase::Move, at + vec2(0.0, reach))]);
    // A whole reach, but for what rounding takes off the finger's place.
    let pushed = |d: &Driver, id: &str, by: f32| {
        let pushes = d.pushes();
        let near = |p: &(&str, f32)| p.0 == id && (p.1 - by).abs() < 1e-5;
        assert!(
            pushes.len() == 1 && near(&pushes[0]),
            "{id} {by}: {pushes:?}"
        );
    };
    pushed(&d, "bend", -0.5);
    d.fingers(&[(7, Phase::Move, at - vec2(reach / 2.0, 0.0))]);
    let [("vibrato", by)] = d.pushes()[..] else {
        panic!("{:?}", d.pushes());
    };
    assert!((by - 0.5).abs() < 1e-3);
    d.fingers(&[(7, Phase::Move, at + vec2(2.0 * reach, 0.0))]);
    assert_eq!(d.pushes(), [("vibrato", 1.0)]);
    d.fingers(&[(7, Phase::Up, at)]);
    assert_eq!((d.pushes(), d.values()), (vec![], rest));
    // A drum: its tune and its decay, and the other drums stay.
    d.focus_track("Kick");
    d.frame(Vec::new());
    let rest = d.values();
    d.fingers(&[(7, Phase::Down, at)]);
    d.fingers(&[(7, Phase::Move, at + vec2(0.0, reach))]);
    pushed(&d, "kick_tune", -0.25);
    d.fingers(&[(7, Phase::Move, at + vec2(2.0 * reach, 0.0))]);
    assert_eq!(d.pushes(), [("kick_decay", 0.5)]);
    d.fingers(&[(7, Phase::Cancel, at)]);
    assert_eq!((d.pushes(), d.values()), (vec![], rest));
    // The master when it is selected, whichever track was.
    d.focus_track("Bass");
    d.key("Digit0", Modifiers::NONE);
    d.frame(Vec::new());
    d.fingers(&[(7, Phase::Down, at)]);
    d.fingers(&[(7, Phase::Move, at - vec2(0.0, 2.0 * reach))]);
    assert_eq!(d.heard("confu.punch", "filter"), 1.0);
    assert_eq!(d.pushes(), []);
    d.fingers(&[(7, Phase::Up, at)]);
    assert_eq!(d.heard("confu.punch", "filter"), 0.0);
    assert!(!d.can_undo());
}

#[test]
fn perform_stick_routes_a_push_holds_through_a_graph_change() {
    let mut d = pedals::with_pedal("Bass", "Psychotonic");
    let pedal = descriptor("confu.fuzz").expect("registered").name;
    let at = d.centre(STICK);
    let up = at - vec2(0.0, 200.0);
    d.fingers(&[(7, Phase::Down, at)]);
    d.fingers(&[(7, Phase::Move, up)]);
    assert_eq!(d.pushes(), [("bend", 0.5)]);
    d.loads = 0;
    d.tap(&Text::RemoveSaid.with(pedal));
    d.frame(Vec::new());
    assert_eq!((d.loads, d.pushes()), (1, vec![("bend", 0.5)]));
    d.fingers(&[(7, Phase::Up, up)]);
    assert_eq!(d.pushes(), []);
}

#[test]
fn perform_stick_routes_its_middle_opens_what_each_way_moves() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    d.frame(Vec::new());
    let at = d.centre(STICK);
    let reach = 44.0 * d.scale();
    // A tap at its edge, a slide through its middle and a rest there play.
    d.fingers(&[(7, Phase::Down, at + vec2(0.0, reach * 0.8))]);
    d.fingers(&[(7, Phase::Up, at + vec2(0.0, reach * 0.8))]);
    d.fingers(&[(7, Phase::Down, at)]);
    d.fingers(&[(7, Phase::Move, at + vec2(reach, 0.0))]);
    d.fingers(&[(7, Phase::Move, at)]);
    d.fingers(&[(7, Phase::Up, at)]);
    d.fingers(&[(7, Phase::Down, at)]);
    d.idle(400.0);
    d.fingers(&[(7, Phase::Up, at)]);
    d.frame(Vec::new());
    assert!(!d.shows(Text::StickReset.name()));
    d.fingers(&[(7, Phase::Down, at)]);
    d.fingers(&[(7, Phase::Up, at)]);
    // A sheet sizes itself unseen in its first frame.
    d.frame(Vec::new());
    assert!(d.shows("Up: Pitch Bend 50%") && d.shows("Down: Pitch Bend \u{2212}50%"));
    d.tap("Up: Pitch Bend 50%");
    d.frame(Vec::new());
    assert!(d.on("Pitch Bend") && !d.on("Off"));
    d.tap("Cutoff");
    d.tap(Text::Less.name());
    d.tap(Text::Less.name());
    d.frame(Vec::new());
    assert!(d.on("Cutoff") && d.shows("Amount: 30%"));
    d.tap(Text::Close.name());
    d.frame(Vec::new());
    d.tap("Left: Vibrato 100%");
    d.frame(Vec::new());
    d.tap("Off");
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.shows("Up: Cutoff 30%") && d.shows("Left: Off"));
    d.key("Escape", Modifiers::NONE);
    d.frame(Vec::new());
    // It plays so, and the song keeps it.
    d.fingers(&[(7, Phase::Down, at)]);
    d.fingers(&[(7, Phase::Move, at - vec2(0.0, 2.0 * reach))]);
    let [("cutoff", by)] = d.pushes()[..] else {
        panic!("{:?}", d.pushes());
    };
    assert!((by - 0.3).abs() < 1e-6);
    d.fingers(&[(7, Phase::Move, at - vec2(reach, 0.0))]);
    assert_eq!(d.pushes(), []);
    d.fingers(&[(7, Phase::Up, at)]);
    let project = d.app.session().project();
    let saved = confu_song::Project::from_json(&project.to_json()).expect("it reads");
    assert_eq!(&saved, project);
    // Enter opens it too, and Start over takes the track's own back.
    d.focus_on(STICK);
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::StickReset.name());
    d.frame(Vec::new());
    assert!(d.shows("Up: Pitch Bend 50%") && d.shows("Left: Vibrato 100%"));
}

#[test]
fn perform_stick_routes_a_drums_page_lists_its_own_params() {
    let mut d = Driver::new();
    d.focus_track("Kick");
    d.focus_on(STICK);
    d.key("Enter", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap("Right: Kick Decay 50%");
    d.frame(Vec::new());
    // The screen under the sheet names them too, but as sliders.
    let keys = |d: &Driver| -> Vec<(String, bool)> {
        (d.nodes.iter().map(|(_, n)| n))
            .filter(|n| n.role() == Role::CheckBox)
            .filter_map(|n| Some((d.name(n)?, n.toggled()? == Toggled::True)))
            .filter(|(name, _)| name == "Off" || name.contains("Kick") || name.contains("Snare"))
            .collect()
    };
    let key = |name: &str, on| (name.to_owned(), on);
    let mut listed = keys(&d);
    listed.sort();
    assert_eq!(
        listed,
        [
            key("Kick Decay", true),
            key("Kick Punch", false),
            key("Kick Tune", false),
            key("Off", false)
        ],
        "and no other drum's"
    );
}

#[test]
fn perform_stick_mix_effects_are_picked_from_its_middle_and_spring_back() {
    let mut d = Driver::new();
    d.key("Digit0", Modifiers::NONE);
    d.frame(Vec::new());
    let at = d.centre(Text::StickMix.name());
    let reach = 44.0 * d.scale();
    let right = at + vec2(reach, 0.0);
    for (name, moved) in [
        ("Echo throw", [("echo", 1.0), ("echo_feedback", 1.0)]),
        ("Reverb wash", [("wash", 1.0), ("wash_decay", 1.0)]),
        ("Crush", [("crush", 0.0), ("filter", 0.6)]),
        ("Gate", [("gate", 1.0), ("gate_div", 0.0)]),
        ("Filter", [("filter", 0.0), ("resonance", 1.0)]),
    ] {
        let rest = d.values();
        d.fingers(&[(7, Phase::Down, at)]);
        d.fingers(&[(7, Phase::Up, at)]);
        d.frame(Vec::new());
        assert!(!d.on(name), "{name} is not the one picked yet");
        d.tap(name);
        d.frame(Vec::new());
        assert!(!d.shows(Text::Close.name()), "a pick closes the list");
        d.fingers(&[(7, Phase::Down, at)]);
        d.fingers(&[(7, Phase::Move, right)]);
        for (param, value) in moved {
            let heard = d.heard("confu.punch", param);
            assert!((heard - value).abs() < 1e-3, "{name} {param}: {heard}");
        }
        d.fingers(&[(7, Phase::Up, right)]);
        assert_eq!(d.values(), rest, "{name} springs back");
    }
    assert!(!d.can_undo(), "the choice is no edit of the song");
}

#[test]
fn arrows_push_the_focused_stick() {
    let mut d = Driver::new();
    d.focus_track("Bass");
    d.focus_on(STICK);
    d.keyed(Key::ArrowUp, true);
    assert_eq!(d.pushes(), [("bend", 0.5)]);
    assert_eq!(d.focused().as_deref(), Some(STICK), "the focus stays");
    d.keyed(Key::ArrowUp, false);
    assert_eq!(d.pushes(), []);
}

#[test]
fn a_resync_after_a_burst_of_edits_lets_go_of_what_is_held() {
    let mut d = Driver::new();
    d.key("Digit0", Modifiers::NONE);
    d.key("Space", Modifiers::NONE);
    d.keyed(Key::G, true);
    assert!(d.on(REPEAT));
    assert_eq!(d.heard("confu.punch", "repeat"), 1.0);
    // Forty live edits go over the held repeat, and it holds on.
    let at = d.centre("Tempo");
    d.down(at);
    for k in 0..40 {
        d.moved(at - vec2(0.0, 12.0 + k as f32));
    }
    d.up(at - vec2(0.0, 51.0));
    let tempo = d.tempo();
    assert_eq!(d.heard("confu.punch", "repeat"), 1.0);
    d.loads = 0;
    d.app.resync();
    d.frame(Vec::new());
    assert_eq!(d.loads, 1, "one load for them all");
    assert!(!d.on(REPEAT), "let go, though G is still down");
    assert_eq!(d.heard("confu.punch", "repeat"), 0.0);
    assert_eq!(d.engine.tempo(), tempo);
    assert!(d.playing() && d.engine.playing());
    // G let go and pressed again holds it again.
    d.keyed(Key::G, false);
    d.keyed(Key::G, true);
    assert!(d.on(REPEAT));
}

#[test]
fn losing_the_window_lets_go_of_what_is_held() {
    let mut d = Driver::new();
    d.keyed(Key::F, true);
    assert_eq!(d.heard("confu.seq", "fill"), 1.0);
    d.frame(vec![Event::WindowFocused(false)]);
    assert_eq!(d.heard("confu.seq", "fill"), 0.0);
}

#[test]
fn what_is_held_goes_on_through_a_new_graph() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.focus_track("Clap");
    d.tap(Text::InstrumentKey.name());
    for label in [Text::DeleteTrack, Text::ConfirmDelete] {
        d.frame(Vec::new());
        d.tap(label.name());
    }
    d.focus_track("Bass");
    d.tap(REPEAT);
    d.keyed(Key::F, true);
    d.repeats();
    // Undo brings the track back: a new graph under what is held.
    let loads = d.loads;
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.loads, loads + 1);
    assert_eq!(d.heard("confu.seq", "fill"), 1.0);
    assert_eq!(d.repeats().len(), 1, "the new graph is told again");
    d.keyed(Key::F, false);
    assert_eq!(d.heard("confu.seq", "fill"), 0.0);
}

#[test]
fn four_taps_set_the_tempo_and_a_stray_one_counts_for_nothing() {
    let mut d = Driver::new();
    let was = d.tempo();
    let tap = |d: &mut Driver, ms: f64| {
        // A tap takes two frames; the rest of the beat goes by after it.
        d.tap("Tempo");
        d.time += (ms - 2000.0 / 60.0) / 1000.0;
    };
    for _ in 0..3 {
        tap(&mut d, 400.0);
    }
    assert_eq!(d.tempo(), was, "three are too few");
    // One between two beats, then on in time.
    tap(&mut d, 170.0);
    tap(&mut d, 230.0);
    tap(&mut d, 400.0);
    assert_eq!(d.tempo(), 150.0);
    assert_eq!(d.status().as_deref(), Some("TEMPO 150. GOT IT"));
    assert_eq!(d.engine.tempo(), 150.0);
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(d.tempo(), was, "one step back");
}

#[test]
fn the_tempo_and_swing_knobs_turn_the_song() {
    let mut d = Driver::new();
    let was = d.tempo();
    d.drag_by("Tempo", vec2(0.0, -60.0));
    let up = d.tempo();
    assert!(up > was && up.fract() == 0.0, "{up}");
    d.tap(Text::MasterKey.name());
    d.frame(Vec::new());
    d.drag_by(Text::Swing.name(), vec2(0.0, -60.0));
    let session = d.app.session();
    let swing = session.project().song(session.cue().song).unwrap().swing;
    assert!(swing > 0.2, "{swing}");
    d.key("KeyZ", Modifiers::COMMAND);
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(!d.can_undo(), "a step each");
}

/// Two taps on the tempo count its beat and never reset it; the swing
/// beside it goes back to none.
#[test]
fn a_double_tap_leaves_the_tempo_and_clears_the_swing() {
    let mut d = Driver::new();
    d.drag_by("Tempo", vec2(0.0, -60.0));
    let up = d.tempo();
    d.later(3_000.0);
    d.tap("Tempo");
    d.tap("Tempo");
    assert_eq!(d.tempo(), up);
    d.tap(Text::MasterKey.name());
    d.frame(Vec::new());
    d.drag_by(Text::Swing.name(), vec2(0.0, -60.0));
    let swing = |d: &Driver| {
        let session = d.app.session();
        session.project().song(session.cue().song).unwrap().swing
    };
    assert!(swing(&d) > 0.2);
    d.later(400.0);
    d.tap(Text::Swing.name());
    d.tap(Text::Swing.name());
    assert_eq!(swing(&d), 0.0);
}

/// P7: on a phone a finger's first points move the tempo a beat or two,
/// so one exact value is easy to hit; a long slide still goes far, and the
/// way back is the way out.
#[test]
fn a_finger_sets_the_tempo_finely_at_first() {
    let mut d = Driver::sized(vec2(390.0, 664.0));
    d.frame(Vec::new());
    let (was, at) = (d.tempo(), d.centre("Tempo"));
    let slop = confu_surface::SLOP;
    d.fingers(&[(1, Phase::Down, at)]);
    let to = |d: &mut Driver, up: f32| {
        d.fingers(&[(1, Phase::Move, at - vec2(0.0, slop + up))]);
        d.tempo() - was
    };
    to(&mut d, 0.0);
    let mut last = 0.0;
    for up in 1..=20 {
        let now = to(&mut d, up as f32);
        assert!(
            (0.0..=1.0).contains(&(now - last)),
            "a beat at a time: {now}"
        );
        last = now;
    }
    assert!((2.0..=6.0).contains(&last), "{last} beats in 20 points");
    let far = to(&mut d, 100.0);
    assert!(far > 40.0, "{far} beats in 100 points");
    assert_eq!(to(&mut d, 0.0), 0.0, "back where it was");
    d.fingers(&[(1, Phase::Up, at - vec2(0.0, slop))]);
}

/// The swing knob turns what is in hand: a track's own, its group's, or
/// the song's on the master and on a return. Each turn is one undo step,
/// and the three add up in what each track plays.
#[test]
fn the_swing_knob_turns_the_level_in_hand() {
    let mut project = Project::factory();
    let ids: Vec<_> = project.tracks().iter().map(|t| t.seq).collect();
    let strip = project.fresh_ids().next().unwrap();
    let group = confu_song::TopologyEdit::GroupTracks {
        tracks: ids[..2].to_vec(),
        strip,
        name: "Drums".into(),
    };
    Command::Topology(group).apply(&mut project).unwrap();
    let song = project.songs()[0].id;
    let straight = Command::SetSwing { song, swing: 0.0 };
    straight.apply(&mut project).unwrap();
    let clean = project.to_json();
    let mut d = Driver::with(project, super::returns::WIDE);
    let played = |d: &Driver| -> Vec<f64> {
        let project = d.app.session().project();
        let song = &project.songs()[0];
        (project.tracks().iter())
            .map(|t| project.swing(song, t))
            .collect()
    };
    let up = vec2(0.0, -20.0);

    d.tap("Kick");
    d.frame(Vec::new());
    d.drag_by(Text::TrackSwing.name(), up);
    let one = played(&d);
    assert!(
        one[0] > 0.0 && one[1..].iter().all(|&s| s == 0.0),
        "{one:?}"
    );

    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap(Text::TargetGroup.name());
    d.frame(Vec::new());
    d.drag_by(Text::GroupSwing.name(), up);
    let two = played(&d);
    assert!(two[0] > one[0] && two[1] > 0.0, "{two:?}");
    assert!(two[2..].iter().all(|&s| s == 0.0), "{two:?}");

    d.tap(Text::MasterKey.name());
    d.frame(Vec::new());
    d.drag_by(Text::Swing.name(), up);
    let three = played(&d);
    assert!(three.iter().zip(&two).all(|(a, b)| a > b), "{three:?}");

    for _ in 0..3 {
        d.key("KeyZ", Modifiers::COMMAND);
    }
    assert!(!d.can_undo(), "a step each");
    assert_eq!(d.app.session().project().to_json(), clean);
}
