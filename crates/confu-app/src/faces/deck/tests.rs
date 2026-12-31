//! The player's keys, pressed on a drawn face: what its deck is told.

use super::super::prints::Print;
use super::*;
use crate::product::{DECKS, Product};
use confu_widgets::board::{Label, Look};
use confu_widgets::tokens::Rgba;
use egui::Pos2;

/// A player and a mixer drawn, a take in.
struct Bench(State);

const MIXER: usize = DECKS as usize + 1;

impl Bench {
    fn new() -> Self {
        let look = crate::look::Looks::new(confu_widgets::tokens::STUDIO, &[])
            .unwrap()
            .all;
        let ctx = egui::Context::default();
        crate::fonts::dress(&ctx, &look.tokens, true);
        let mut state = State::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for (slot, product) in [(1, Product::Pl1), (MIXER, Product::Mx1(2))] {
                let live = crate::product::face(ui, &look, (1.0, 0.0), (product, 0));
                let place = (Some(slot), egui::Vec2::ZERO);
                let asks = &mut crate::asks::Asks::default();
                crate::faces::show(ui, &look.tokens, place, live, &mut state, asks);
            }
        });
        output.textures_delta.clear();
        state.prepare_take(1, 1, &Cues::default());
        assert_eq!(state.lead(&[1], 0.5), None);
        Self(state)
    }

    /// Presses `key`, and lets go if asked: what the deck is told.
    fn press(&mut self, key: Key, lets_go: bool) -> Transport {
        let face = &mut self.0.slots[1];
        let (lamp, _) = *face.live.keys.iter().find(|(_, k)| *k == key).unwrap();
        drop(face.press(lamp));
        if lets_go {
            face.let_go(lamp);
        }
        self.0.transport(1, 0.5, 1.0)
    }
}

#[test]
fn pl1_screen_the_wheels_middle_says_the_take_and_how_far_it_is() {
    let board = include_str!("../../../../../assets/boards/pl1.json");
    let examples = ["TRACK NAME · ARTIST", "124.0", "+1.92%", "stroke-dasharray"];
    for example in examples {
        assert_eq!(board.matches(example).count(), 1, "{example} on the board");
    }
    let name = Look::Curved(confu_widgets::board::Curved {
        centre: Pos2::ZERO,
        radius: 1.0,
        at: 0.0,
        text: "TRACK NAME · ARTIST".to_owned(),
        face: confu_widgets::board::Face::Sans,
        size: 1.0,
        spacing: 0.0,
        ink: confu_widgets::tokens::Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        },
    });
    let print = Print::of("jog", &name).unwrap();
    let mut face = Console::default();
    let inks = [Rgba::default(); 2];
    assert!(
        print.says(&name, &face, inks).is_none(),
        "no take has no name"
    );
    let mut says = |take: &str| {
        face.lap = Some((take.into(), 0.5));
        match print.says(&name, &face, inks) {
            Some(Look::Curved(over)) => over.text,
            _ => String::new(),
        }
    };
    assert_eq!(says("Night drive"), "NIGHT DRIVE");
    assert_eq!(says("A very long name for a take"), "A VERY LONG NAME …");
}

/// The system may take a finger away from any key, also from one that
/// sleeps while the take knows no beats.
#[test]
fn pl1_keys_a_finger_taken_off_a_sleeping_key_changes_nothing() {
    use crate::mode::Finger;
    let mut b = Bench::new();
    let face = &mut b.0.slots[1];
    let lamp = face.live.sync.unwrap();
    assert!(face.idle(lamp), "no beat yet");
    let (hold, owner) = (1, face.zones[lamp]);
    let was = face.values.clone();
    let at = Pos2::ZERO;
    face.touch(Finger::Down { hold, owner, at });
    face.touch(Finger::Cancel { hold });
    assert!(face.held.is_empty() && face.values == was);
}

/// Twenty minutes in, one float no longer names every frame.
#[test]
fn pl1_media_a_late_cue_comes_back_on_its_own_frame() {
    let mut b = Bench::new();
    let mut cues = Cues::default();
    let late = |at, length| Some(confu_sdk::track::Point { at, length });
    (cues.at[0], cues.at[2]) = (late(57_499_999, 0), late(33_333_333, 96_000));
    b.0.cue_up(1, &cues);
    let presses = b.0.transport(1, 0.5, 1.0).presses;
    let of = |offset| presses.iter().filter(move |p| p.0 == offset).map(|p| &p.1);
    let sum = |parts: &[f32]| parts.iter().map(|&x| x as u32).sum::<u32>();
    assert_eq!(sum(of(deck::SEEK).next_back().unwrap()), 57_499_999);
    let [i, at, length, more, longer] = of(deck::RESTORE).nth_back(6).unwrap()[..] else {
        panic!("a frame and a length in two parts");
    };
    assert_eq!(
        (i, sum(&[at, more]), sum(&[length, longer])),
        (2.0, 33_333_333, 96_000)
    );
}

#[test]
fn pl1_keys_a_take_comes_in_paused_at_its_start_with_no_cues() {
    let mut b = Bench::new();
    let t = b.0.transport(1, 0.5, 1.0);
    assert_eq!(
        t.settings[..7],
        [0.0, 1.0, 0.0, 500.0, 0.0, 0.0, 0.0],
        "paused, at its own speed"
    );
    assert_eq!(
        t.presses[..2],
        [(deck::SEEK, vec![0.0]), (deck::MARK, vec![0.0])]
    );
    assert_eq!(t.presses.len(), 2 + 8);
    assert!(b.0.transport(1, 0.5, 1.0).presses.is_empty(), "told once");
}

#[test]
fn pl1_keys_cue_plays_while_held_and_brings_a_playing_deck_back() {
    let mut b = Bench::new();
    drop(b.0.transport(1, 0.5, 1.0));
    let held = b.press(Key::Cue, false);
    assert_eq!((held.settings[0], held.presses), (1.0, vec![]));
    let cue = b.0.slots[1].live.keys.iter().find(|(_, k)| *k == Key::Cue);
    let cue = cue.unwrap().0;
    b.0.slots[1].let_go(cue);
    let t = b.0.transport(1, 0.5, 1.0);
    assert_eq!(
        (t.settings[0], t.presses),
        (0.0, vec![(deck::GO, vec![0.0, 0.0])])
    );
    // PLAY while CUE is held keeps it going.
    b.press(Key::Cue, false);
    b.press(Key::Play, true);
    b.0.slots[1].let_go(cue);
    let t = b.0.transport(1, 0.5, 1.0);
    assert_eq!((t.settings[0], t.presses), (1.0, vec![]));
    let t = b.press(Key::Cue, true);
    assert_eq!(
        (t.settings[0], t.presses),
        (0.0, vec![(deck::GO, vec![0.0, 0.0])])
    );
    // Paused away from it, CUE sets it there.
    b.press(Key::Jump(1.0), true);
    let t = b.press(Key::Cue, true);
    assert_eq!(
        (t.settings[0], t.presses),
        (0.0, vec![(deck::MARK, vec![0.0])])
    );
}

/// A finger the system takes away started nothing; a deck that played
/// already goes on.
#[test]
fn pl1_keys_a_pad_taken_back_leaves_a_paused_deck_paused() {
    let mut b = Bench::new();
    b.press(Key::Hot(3), true);
    for plays in [0.0, 1.0] {
        let t = b.press(Key::Hot(3), false);
        assert_eq!(t.settings[0], 1.0);
        let face = &mut b.0.slots[1];
        let pad = face.live.keys.iter().find(|(_, k)| *k == Key::Hot(3));
        let pad = pad.unwrap().0;
        let stored = face.values[pad];
        face.take_back(pad, stored);
        assert_eq!(b.0.transport(1, 0.5, 1.0).settings[0], plays);
        b.press(Key::Play, true);
    }
}

#[test]
fn pl1_keys_a_pad_stores_then_jumps_and_loops_count_in_beats() {
    let mut b = Bench::new();
    drop(b.0.transport(1, 0.5, 1.0));
    let release = (deck::RELEASE, vec![0.0]);
    let t = b.press(Key::Hot(3), true);
    assert_eq!(t.presses, [(deck::MARK, vec![3.0]), release.clone()]);
    assert_eq!(t.settings[0], 0.0, "it stores, and stays paused");
    let t = b.press(Key::Hot(3), true);
    assert_eq!(t.presses, [(deck::GO, vec![3.0, 1.0]), release]);
    assert_eq!(t.settings[0], 1.0, "stored, it plays from there on");
    assert_eq!(
        b.press(Key::Loop(4.0), true).presses,
        [(deck::LOOP, vec![2.0, 0.5])]
    );
    assert_eq!(
        b.press(Key::Jump(-1.0), true).presses,
        [(deck::JUMP, vec![-0.5, -1.0])]
    );
    // A take that knows its own beat counts in that.
    b.0.follow(1, Default::default(), None, Some(0.4), (Light::Off, false));
    assert_eq!(
        b.press(Key::Loop(4.0), true).presses,
        [(deck::LOOP, vec![1.6, 0.5])]
    );
    let face = &mut b.0.slots[1];
    let (tempo, slip) = (face.live.tempo.unwrap(), face.live.slip.unwrap());
    face.places[tempo] = 1.0;
    drop(face.press(slip));
    assert_eq!(
        b.0.transport(1, 0.5, 1.0).settings[..7],
        [1.0, 0.9, 1.0, 500.0, 0.0, 0.0, 0.0]
    );
    // SYNC takes the song's tempo, a beat of 0.5 s, whatever the fader.
    let face = &mut b.0.slots[1];
    let (sync, quantize) = (face.live.sync.unwrap(), face.live.quantize.unwrap());
    drop(face.press(sync));
    assert_eq!(face.speed(), 0.8);
    assert_eq!(b.0.transport(1, 0.5, 1.0).settings[4..7], [1.0, 0.0, 0.0]);
    // A take without beats has nothing to keep to.
    b.0.follow(1, Default::default(), None, None, (Light::Off, false));
    b.0.beatless(1);
    let face = &mut b.0.slots[1];
    drop(face.press(quantize));
    assert_eq!(face.speed(), 0.9);
    assert_eq!(b.0.transport(1, 0.5, 1.0).settings[4..7], [0.0, 0.0, 0.0]);
}

/// In a loop the 4 key halves and the 8 key doubles; IN and OUT trim their
/// own end by the wheel and SEARCH, until pressed again, the loop is left
/// or ten seconds go by.
#[test]
fn pl1_keys_in_a_loop_cut_double_and_trim_it() {
    let mut b = Bench::new();
    b.press(Key::Play, true);
    drop(b.0.transport(1, 0.5, 1.0));
    let turning = |b: &mut Bench, beats| {
        (b.0).follow(
            1,
            (beats, Default::default()),
            None,
            None,
            (Light::Off, false),
        );
    };
    let lit = |b: &Bench, key: Key| {
        let face = &b.0.slots[1];
        face.looped(face.live.keys.iter().find(|(_, k)| *k == key).unwrap().0)
    };
    let quarter = std::f32::consts::TAU / 4.0;
    let wheel = |b: &mut Bench| {
        let face = &mut b.0.slots[1];
        let touch = face.grip(true);
        face.grab(1, touch, 0.0);
        face.spin.drag(1, quarter);
        face.feel();
        face.spin.release();
        face.feel();
        b.0.transport(1, 0.5, 1.0).presses
    };
    // No loop plays: IN and OUT mark one, and stay dark.
    assert_eq!(
        b.press(Key::LoopIn, true).presses,
        [(deck::LOOP_IN, vec![0.0])]
    );
    assert_eq!(
        b.press(Key::LoopOut, true).presses,
        [(deck::LOOP_OUT, vec![0.0])]
    );
    assert!(!lit(&b, Key::LoopIn));
    turning(&mut b, Some(8.0));
    assert!(lit(&b, Key::LoopIn) && lit(&b, Key::LoopOut));
    let cut = |beats: f32, times| [(deck::LOOP, vec![beats, times])];
    assert_eq!(b.press(Key::Loop(4.0), true).presses, cut(2.0, 0.5));
    assert_eq!(b.press(Key::Loop(8.0), true).presses, cut(4.0, 2.0));
    for (key, other, end) in [
        (Key::LoopIn, Key::LoopOut, 0.0),
        (Key::LoopOut, Key::LoopIn, 1.0),
    ] {
        b.0.slots[1].now = 0.0;
        // The deck feels no hand while the wheel trims.
        assert_eq!(b.press(key, true).presses, [(deck::HAND, vec![0.0, 0.0])]);
        assert!(lit(&b, key) && !lit(&b, other));
        b.0.slots[1].now = 1.5 * trim::FLASH;
        assert!(!lit(&b, key), "it flashes");
        assert_eq!(wheel(&mut b), [(deck::TRIM, vec![0.45, end])]);
        let step = b.press(Key::Search(-1.0), false);
        assert_eq!(step.presses, [(deck::TRIM, vec![-STEP, end])]);
        assert_eq!(step.settings[9], 0.0, "it scans nothing");
        // The key again gives the wheel back to the record.
        b.press(key, true);
        assert!(lit(&b, key) && lit(&b, other));
        assert!(wheel(&mut b).contains(&(deck::HAND, vec![1.0, 0.45])));
        for (round, later) in [(None, 0.0), (Some(8.0), trim::IDLE + 1.0)] {
            turning(&mut b, Some(8.0));
            b.0.slots[1].now = 0.0;
            b.press(key, true);
            b.0.slots[1].now = later;
            turning(&mut b, round);
            assert!(b.0.slots[1].hands.trims.is_none());
        }
    }
}

#[test]
fn pl1_jog_a_hand_reaches_the_deck_and_leaves_it() {
    let mut b = Bench::new();
    drop(b.0.transport(1, 0.5, 1.0));
    let turn = std::f32::consts::TAU / 4.0;
    let hand = |b: &mut Bench, on_top: bool| {
        let face = &mut b.0.slots[1];
        let touch = face.grip(on_top);
        face.spin.grab(1, touch, 0.0);
        face.feel();
        face.spin.drag(1, turn / 2.0);
        face.feel();
        face.spin.drag(1, turn);
        face.feel();
        let presses = b.0.transport(1, 0.5, 1.0).presses;
        let face = &mut b.0.slots[1];
        face.spin.release();
        face.feel();
        let left = b.0.transport(1, 0.5, 1.0).presses;
        assert_eq!(left, [(deck::HAND, vec![0.0, 0.0])]);
        presses
    };
    // Paused, the top steps too; a quarter turn is 0.45 s of the track.
    assert_eq!(hand(&mut b, true), [(deck::HAND, vec![2.0, 0.45])]);
    b.press(Key::Play, true);
    assert_eq!(hand(&mut b, true), [(deck::HAND, vec![1.0, 0.45])]);
    assert_eq!(hand(&mut b, false), [(deck::HAND, vec![2.0, 0.45])]);
    // Another take: the hand on the wheel has nothing to do with it.
    b.0.slots[1].spin.grab(1, Touch::Hold, 0.0);
    b.0.prepare_take(1, 1, &Cues::default());
    assert!(b.0.slots[1].spin.hand().is_none());
}

#[test]
fn pl1_search_scans_a_playing_deck_and_steps_a_paused_one() {
    let mut b = Bench::new();
    drop(b.0.transport(1, 0.5, 1.0));
    let t = b.press(Key::Search(-1.0), false);
    assert_eq!(t.presses, [(deck::JUMP, vec![-STEP])]);
    assert_eq!(t.settings[9], 0.0);
    b.press(Key::Play, true);
    for (key, says) in [(Key::Search(-1.0), 1.0), (Key::Search(1.0), 2.0)] {
        let face = &mut b.0.slots[1];
        let (lamp, _) = *face.live.keys.iter().find(|(_, k)| *k == key).unwrap();
        face.tapped = vec![lamp];
        let t = b.0.transport(1, 0.5, 1.0);
        assert_eq!((t.settings[9], t.presses.len()), (says, 0));
        b.0.slots[1].tapped.clear();
    }
    assert_eq!(b.0.transport(1, 0.5, 1.0).settings[9], 0.0);
}

#[test]
fn pl1_tempo_lights_run_from_the_middle_to_the_cap() {
    let mut b = Bench::new();
    let board = crate::product::board(Product::Pl1, false).unwrap();
    let mut looks = board.looks.iter().map(|p| &p.look);
    let socket = looks.find(|l| matches!(l, Look::Box(_))).unwrap();
    let face = &mut b.0.slots[1];
    let tempo = face.live.tempo.unwrap();
    for (place, lights) in [
        (0.5, vec![]),
        (0.49, vec![-1]),
        (0.31, vec![-4, -3, -2, -1]),
        (0.75, vec![1, 2, 3, 4]),
        (0.0, (-8..0).collect()),
        (1.0, (1..9).collect()),
    ] {
        face.places[tempo] = place;
        let lit = |k: &i8| {
            let said = Print::Step(*k).says(socket, face, [Rgba::default(); 2]);
            said.is_some()
        };
        assert_eq!((-8..=8).filter(lit).collect::<Vec<_>>(), lights, "{place}");
    }
}

#[test]
fn pl1_weight_says_its_name_and_value_only_while_it_shows() {
    let mut b = Bench::new();
    let board = crate::product::board(Product::Pl1, false).unwrap();
    let is = |look: &&Look| Print::of("", look) == Some(Print::Weight);
    let name = board.looks.iter().map(|p| &p.look).find(is).unwrap();
    let face = &mut b.0.slots[1];
    let weight = face.live.weight.unwrap();
    face.turns[weight] = 0.333;
    let said = |face: &Console| match Print::Weight.says(name, face, [Rgba::default(); 2]) {
        Some(Look::Text(label)) => Some((label.text, label.ink.a)),
        _ => None,
    };
    assert_eq!(said(face), None, "nothing at rest");
    face.weigh.1 = 1.0;
    assert_eq!(said(face), Some(("JOG WEIGHT 33%".to_owned(), 255)));
}

#[test]
fn pl1_direction_springs_back_from_slip_rev_and_the_range_goes_round() {
    let mut b = Bench::new();
    let face = &mut b.0.slots[1];
    let (lever, tempo) = (face.live.direction.unwrap(), face.live.tempo.unwrap());
    assert_eq!(face.direction(), 0.0);
    face.places[lever] = 0.0;
    assert_eq!(face.direction(), 2.0);
    face.spring(lever);
    assert_eq!(face.direction(), 0.0);
    face.places[lever] = 1.0;
    face.spring(lever);
    assert_eq!(face.direction(), 1.0, "REV stays");
    assert_eq!(b.0.travels(1).0, -1.0);
    let face = &mut b.0.slots[1];
    face.places[tempo] = 0.0;
    let board = crate::product::board(Product::Pl1, false).unwrap();
    let is = |look: &&Look| Print::of("", look) == Some(Print::Range);
    let ten = board.looks.iter().map(|p| &p.look).find(is);
    let ten = ten.expect("±10% on the board").clone();
    let Look::Text(Label { rect: ten_at, .. }) = ten else {
        panic!("±10% is written")
    };
    let mut ends = Vec::new();
    for _ in 0..5 {
        ends.push((b.0.slots[1].range().1, b.0.slots[1].speed()));
        let said = Print::Range.says(&ten, &b.0.slots[1], [Rgba::default(); 2]);
        let Some(Look::Text(said)) = said else {
            panic!("nothing over the fader")
        };
        assert_eq!(said.text, b.0.slots[1].range().1);
        assert!(
            said.centred && said.rect == ten_at,
            "in the middle, whatever it says"
        );
        b.press(Key::Range, true);
    }
    let all = [("±10%", 1.1), ("±16%", 1.16), ("100%", 2.0), ("±6%", 1.06)];
    assert_eq!(ends[..4], all);
    assert_eq!(ends[4], all[0]);
}
