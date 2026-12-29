//! Scenes A and B: holding one locks the knobs turned into it, and the
//! fader goes from one to the other.

use confu_song::{End, Slot};

use super::*;

const A: &str = "Scene A";
const B: &str = "Scene B";
const FADER: &str = "Crossfader";
const LOCKED: &str = "Locked in this scene";

impl Driver {
    /// What scene `n` holds, by block, param and value.
    fn scene(&self, n: usize) -> Vec<(u32, String, f64)> {
        let scene = &self.app.session().project().scenes()[n];
        let all = scene.params.iter();
        all.flat_map(|(b, ids)| ids.iter().map(|(id, v)| (*b, id.clone(), *v)))
            .collect()
    }

    /// The control named `label` turned by finger `n`, `up` pixels.
    fn turned(&mut self, n: u64, label: &str, up: f32) {
        let at = self.centre(label);
        self.fingers(&[(n, Phase::Down, at)]);
        self.fingers(&[(n, Phase::Move, at - vec2(0.0, up / 2.0))]);
        self.fingers(&[(n, Phase::Move, at - vec2(0.0, up))]);
        self.fingers(&[(n, Phase::Up, at - vec2(0.0, up))]);
        self.frame(Vec::new());
    }

    /// A short touch of finger `n` on the control named `label`.
    fn touched(&mut self, n: u64, label: &str) {
        let at = self.centre(label);
        self.fingers(&[(n, Phase::Down, at)]);
        self.fingers(&[(n, Phase::Up, at)]);
        self.frame(Vec::new());
    }

    /// Finger 9 on `end`, or off it.
    fn hold(&mut self, end: &str, on: bool) {
        let at = self.centre(end);
        let phase = if on { Phase::Down } else { Phase::Up };
        self.fingers(&[(9, phase, at)]);
        self.frame(Vec::new());
    }

    fn undo(&mut self) {
        self.key("KeyZ", Modifiers::COMMAND);
    }

    /// Locks strip `n`'s level into the scene on `end` by turning it `up`.
    fn lock_level(&mut self, end: &str, n: usize, up: f32) {
        self.hold(end, true);
        self.turned(2, &self.level(n), up);
        self.hold(end, false);
    }

    fn fader(&self) -> f64 {
        self.node(FADER).numeric_value().expect("a position")
    }

    fn fade(&mut self, percent: f64) {
        let to = ActionData::NumericValue(percent);
        self.assist(FADER, Action::SetValue, Some(to));
        self.idle(100.0);
    }
}

#[test]
fn perform_scene_hold_ownership_a_hold_locks_what_it_turns_in_one_undo() {
    let mut d = Driver::in_mixer();
    let song = d.app.session().project().clone();
    let (kit, bass) = (d.level(0), Text::Level.with("Bass"));
    d.hold(A, true);
    d.turned(2, &kit, -30.0);
    d.turned(3, &bass, -30.0);
    let held = d.scene(0);
    assert_eq!(held.len(), 2, "{held:?}");
    assert!(held.iter().all(|(block, ..)| *block == Slot::MIXER));
    assert_eq!(d.node(&kit).description(), Some(LOCKED));
    let own = |d: &Driver| d.app.session().project().param(Slot::MIXER, "ch1_gain");
    assert_eq!(own(&d), song.param(Slot::MIXER, "ch1_gain"));
    d.hold(A, false);
    assert_ne!(d.node(&kit).description(), Some(LOCKED));
    // The hold over, a turn is the song's again.
    d.turned(2, &kit, -30.0);
    assert_eq!(d.scene(0), held);
    d.undo();
    d.undo();
    assert_eq!(*d.app.session().project(), song, "one step for the hold");
}

/// A locked level shows inverted: its words lie on a pill of their ink.
#[test]
fn perform_scene_hold_ownership_a_locked_level_shows_inverted() {
    let mut d = Driver::in_mixer();
    let bass = Text::Level.with("Bass");
    d.hold(A, true);
    d.turned(2, &bass, -30.0);
    d.hold(A, false);
    let level = d.place(&bass);
    let inked = |d: &Driver| {
        let ink = d.app.tokens().colours.ink;
        let ink = confu_widgets::style::colour(ink);
        let foot = pos2(level.center().x, level.bottom());
        let near = (-30..30).flat_map(|x| (-30..40).map(move |y| (x, y)));
        near.filter(|&(x, y)| d.colour_at(foot + vec2(x as f32, y as f32)) == ink)
            .count()
    };
    let plain = inked(&d);
    d.hold(A, true);
    let locked = inked(&d);
    assert!(locked > plain + 100, "{plain} points of ink, then {locked}");
}

#[test]
fn perform_scene_hold_ownership_a_press_on_a_locked_knob_lets_it_go() {
    let mut d = Driver::in_mixer();
    let song = d.app.session().project().clone();
    let kit = d.level(0);
    d.lock_level(A, 0, -30.0);
    let held = d.scene(0);
    d.hold(A, true);
    // One called off puts back what the scene held.
    let at = d.centre(&kit);
    d.fingers(&[(2, Phase::Down, at)]);
    d.fingers(&[(2, Phase::Move, at + vec2(0.0, 40.0))]);
    assert_ne!(d.scene(0), held);
    d.fingers(&[(2, Phase::Cancel, at)]);
    assert_eq!(d.scene(0), held);
    d.touched(2, &kit);
    assert_eq!(d.scene(0), []);
    d.touched(2, &kit);
    assert_eq!(d.scene(0), [], "a press on a free one locks nothing");
    d.hold(A, false);
    assert_eq!(*d.app.session().project(), song);
}

#[test]
fn perform_scene_hold_ownership_the_hold_is_its_fingers_and_a_double_tap_latches() {
    let mut d = Driver::in_mixer();
    d.hold(A, true);
    assert!(d.on(A));
    // Another finger lets go of its own knob, not of the hold.
    d.turned(2, &d.level(0), -30.0);
    assert!(d.on(A));
    // The hold ends under a finger still on its knob: it moves no more.
    let at = d.centre(&d.level(0));
    d.fingers(&[(2, Phase::Down, at)]);
    d.hold(A, false);
    assert!(!d.on(A));
    let was = d.app.session().project().clone();
    d.fingers(&[(2, Phase::Move, at + vec2(0.0, 60.0))]);
    d.fingers(&[(2, Phase::Up, at + vec2(0.0, 60.0))]);
    assert_eq!(*d.app.session().project(), was);

    d.idle(600.0);
    d.tap(A);
    d.tap(A);
    assert!(d.on(A), "two taps latch it");
    d.idle(5_000.0);
    d.turned(2, &Text::Level.with("Bass"), -30.0);
    assert_eq!(d.scene(0).len(), 2, "and it holds past its lease");
    d.tap(A);
    assert!(!d.on(A), "one lets it go");
    d.idle(600.0);
    d.tap(A);
    assert!(!d.on(A), "and one alone latches nothing");
}

#[test]
fn perform_scene_sixteen_saved_ab_a_pad_puts_a_scene_on_the_end_held() {
    let mut d = Driver::new();
    let song = d.app.session().project().clone();
    assert_eq!(song.ends(), [0, 1]);
    d.hold(B, true);
    d.touched(2, "Scene 16");
    d.hold(B, false);
    let project = d.app.session().project();
    assert_eq!(project.ends(), [0, 15]);
    assert_eq!(project.scenes(), song.scenes(), "no value goes with it");
    assert_eq!(project.scenes().len(), 16);
    let text = project.to_json();
    let read = confu_song::Project::from_json(&text).expect("a song");
    assert_eq!(read.ends(), [0, 15]);
    // The fader is the player's: it changes nothing a save would write.
    d.fade(70.0);
    assert_eq!(d.fader(), 70.0);
    assert_eq!(d.app.session().project().to_json(), text);
    d.undo();
    assert_eq!(*d.app.session().project(), song);
    // An old song opens with them.
    let old = include_str!("../../../../tests/project/v21.json");
    let old = confu_legacy::open(old).expect("an old song");
    assert_eq!((old.scenes().len(), old.ends()), (16, [0, 1]));
}

#[test]
fn perform_scene_sixteen_saved_ab_the_hold_goes_on_with_the_scene_it_took() {
    let mut d = Driver::in_mixer();
    d.key("KeyQ", Modifiers::NONE);
    d.hold(A, true);
    d.touched(2, "Scene 9");
    assert_eq!(d.node(A).description(), Some("Scene 9"));
    d.key("KeyE", Modifiers::NONE);
    d.turned(2, &d.level(0), -30.0);
    d.hold(A, false);
    assert_eq!((d.scene(0).len(), d.scene(8).len()), (0, 1));
    assert_eq!(d.app.session().project().ends()[End::A.index()], 8);
}

#[test]
fn perform_scene_copy_paste_clear_with_the_edit_keys_each_one_undo() {
    let mut d = Driver::in_mixer();
    d.lock_level(A, 0, -30.0);
    d.key("KeyQ", Modifiers::NONE);
    let (held, song) = (d.scene(0), d.app.session().project().clone());
    assert_eq!(held.len(), 1);
    d.hold(A, true);
    d.tap("Copy");
    d.hold(A, false);
    assert!(
        d.nodes
            .iter()
            .all(|(_, n)| d.name(n).as_deref() != Some("Paste"))
    );
    d.hold(B, true);
    d.tap("Paste");
    assert_eq!(d.scene(1), held);
    d.tap("Clear");
    assert_eq!(d.scene(1), []);
    d.hold(B, false);
    d.undo();
    assert_eq!(d.scene(1), held);
    d.undo();
    assert_eq!(*d.app.session().project(), song, "no step went with them");
}

/// With a scene held the edit keys reach that scene and nothing else, and
/// say so before they act.
#[test]
fn perform_scene_edit_keys_say_the_scene_they_reach() {
    let mut d = Driver::in_mixer();
    d.lock_level(A, 0, -30.0);
    d.key("KeyQ", Modifiers::NONE);
    d.hold(B, true);
    for key in ["Copy", "Clear", "Paste"] {
        if key == "Paste" {
            d.tap("Copy");
            d.frame(Vec::new());
        }
        let at = d.centre(key);
        d.down(at);
        d.frame(Vec::new());
        assert!(d.shows(&format!("{key}: Scene 2")), "{key}: {:?}", d.foot());
        let off = at - vec2(0.0, 60.0 * d.scale());
        d.moved(off);
        d.up(off);
    }
    d.hold(B, false);
}

#[test]
fn perform_scene_mute_plays_the_songs_values_and_the_fader_stays() {
    let mut d = Driver::in_mixer();
    let own = d.mixer("ch1_gain");
    let kit = d.level(0);
    d.lock_level(B, 0, -40.0);
    let far = d.scene(1)[0].2 as f32;
    assert!(far < own - 1.0);
    assert_eq!(d.mixer("ch1_gain"), own, "nothing moves at A");
    d.fade(100.0);
    assert!((d.mixer("ch1_gain") - far).abs() < 1e-3);
    // The mixer still shows and turns the song's own.
    assert_eq!(d.node(&kit).numeric_value(), Some(f64::from(own)));
    d.hold(A, true);
    d.touched(2, FADER);
    d.hold(A, false);
    d.idle(100.0);
    assert_eq!((d.mixer("ch1_gain"), d.fader()), (own, 100.0));
    d.hold(A, true);
    d.key("KeyM", Modifiers::SHIFT);
    d.hold(A, false);
    d.idle(100.0);
    assert!((d.mixer("ch1_gain") - far).abs() < 1e-3, "back where it is");
    d.undo();
    assert!(!d.can_undo(), "the one step is the lock's");
}

/// The cap goes with the finger from where it is, the newest finger has
/// it, and one called off puts it back.
#[test]
fn the_fader_goes_with_the_newest_finger_and_never_jumps() {
    let mut d = Driver::new();
    let (at, s) = (d.centre(FADER), d.scale());
    let right = |by: f32| at + vec2(by * s, 0.0);
    d.fingers(&[(1, Phase::Down, at)]);
    d.frame(Vec::new());
    assert_eq!(d.fader(), 0.0);
    d.fingers(&[(1, Phase::Move, right(60.0))]);
    d.frame(Vec::new());
    let near = d.fader();
    assert!((40.0..=60.0).contains(&near), "{near}");
    d.fingers(&[(2, Phase::Down, at)]);
    d.fingers(&[(1, Phase::Move, right(0.0))]);
    d.frame(Vec::new());
    assert_eq!(d.fader(), near);
    d.fingers(&[(2, Phase::Move, right(30.0))]);
    d.fingers(&[(2, Phase::Cancel, right(30.0))]);
    d.frame(Vec::new());
    assert_eq!(d.fader(), near);
    d.fingers(&[(1, Phase::Up, at)]);
    // Two taps on the cap centre it.
    let cap = d.place(FADER).left() - 8.0 + 11.0 + 14.0 + near as f32;
    let cap = pos2(cap * s, at.y);
    d.tap_at(cap);
    d.tap_at(cap);
    d.frame(Vec::new());
    assert_eq!(d.fader(), 50.0);
    d.idle(600.0);
    let song = d.app.session().project();
    assert_eq!(*song, *Driver::new().app.session().project());
}
