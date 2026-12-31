use super::plan::{Dial, act};
use super::*;
use crate::mode::Finger;
use crate::product::Product;
use confu_widgets::board::Look;

/// A fader 100 points long, at the top.
const FADER: Travel = Travel {
    axis: 1,
    span: 100.0,
    stops: 0,
    centre: false,
    start: 0.0,
};

/// A state showing lamps that do `acts`, each in its start state, and
/// one fader, its zones' owners counted from 0.
fn shown(acts: &[Act]) -> Console {
    let lamps: Vec<Lamp> = (acts.iter())
        .map(|&act| Lamp {
            looped: None,
            control: 0,
            rect: Rect::ZERO,
            act,
            start: 1,
            looks: Vec::new(),
        })
        .collect();
    let fader = Slide {
        rest: 0.0,
        rect: Rect::ZERO,
        travel: FADER,
        cap: Vec::new(),
        socket: Vec::new(),
        well: None,
    };
    let mut state = Console {
        zones: (0..=lamps.len() as u64).collect(),
        ..Console::default()
    };
    state.values = vec![1; lamps.len()];
    state.places = vec![0.0];
    state.live = Arc::new(Live {
        lamps,
        slides: vec![fader],
        ..Live::default()
    });
    state
}

const fn light(row: Option<u8>, stays: bool) -> Act {
    Act::Light {
        off: 1,
        on: 2,
        row,
        stays,
    }
}

#[test]
fn a_key_lit_in_a_row_puts_the_others_out() {
    let mut state = shown(&[light(Some(1), false); 3]);
    state.press(0);
    state.press(1);
    assert_eq!(state.values, [1, 2, 1]);
    // Pressed again it goes out, and the row stays dark.
    state.press(1);
    assert_eq!(state.values, [1, 1, 1]);
}

#[test]
fn a_radio_key_stays_lit_and_a_cancel_puts_the_row_back() {
    let mut state = shown(&[
        light(Some(0), true),
        light(Some(0), true),
        light(None, false),
    ]);
    state.touch(Finger::Down {
        hold: 1,
        owner: 0,
        at: Pos2::ZERO,
    });
    state.touch(Finger::Up { hold: 1 });
    state.touch(Finger::Down {
        hold: 2,
        owner: 1,
        at: Pos2::ZERO,
    });
    assert_eq!(state.values, [1, 2, 1]);
    state.touch(Finger::Cancel { hold: 2 });
    assert_eq!(state.values, [2, 1, 1]);
}

#[test]
fn a_fader_follows_its_newest_finger_without_a_jump() {
    let mut state = shown(&[]);
    let at = |y| Pos2::new(0.0, y);
    state.touch(Finger::Down {
        hold: 1,
        owner: 0,
        at: at(500.0),
    });
    state.touch(Finger::Move {
        hold: 1,
        at: at(530.0),
    });
    assert!((state.places[0] - 0.3).abs() < 1e-6);
    // A second finger takes it where it stands; the first lets go.
    state.touch(Finger::Down {
        hold: 2,
        owner: 0,
        at: at(0.0),
    });
    state.touch(Finger::Move {
        hold: 1,
        at: at(600.0),
    });
    state.touch(Finger::Move {
        hold: 2,
        at: at(10.0),
    });
    assert!((state.places[0] - 0.4).abs() < 1e-6);
    state.touch(Finger::Cancel { hold: 2 });
    assert!((state.places[0] - 0.3).abs() < 1e-6);
}

#[test]
fn a_switch_clicks_into_its_places_and_a_tempo_fader_into_its_centre() {
    let switch = Travel { stops: 3, ..FADER };
    assert_eq!(switch.settle(0.3), 0.5);
    assert_eq!(switch.settle(0.2), 0.0);
    let tempo = Travel {
        centre: true,
        ..FADER
    };
    assert_eq!(tempo.settle(0.53), 0.5);
    assert_eq!(tempo.settle(0.56), 0.56);
}

#[test]
fn every_slide_finds_its_cap_and_starts_where_it_is_drawn() {
    let find = |product, name: &str| {
        let board = crate::product::board(product, false).unwrap();
        let kind = board.kind(board.control(name).unwrap()).unwrap();
        rig(&board, kind, name).unwrap()
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    // The channel fader: its cap, the cap's line, the slot's travel.
    let fader = find(Product::Mx1(4), "ch1_fader");
    assert_eq!(fader.moved.len(), 2);
    assert!(near(fader.travel.span, 275.05) && fader.travel.axis == 1);
    // The assign switch at A carries its light; phones sits at stereo.
    let assign = find(Product::Mx1(4), "ch1_assign");
    assert!(near(assign.travel.start, 0.0) && assign.moved.len() == 3);
    assert!(near(find(Product::Mx1(4), "phones_mono").travel.start, 0.5));
    // The direction lever at forward leaves a socket where its light was.
    let lever = find(Product::Pl1, "direction");
    assert!(near(lever.travel.start, 0.5) && near(lever.travel.span, 56.0));
    assert!(lever.socket.is_some());
    for (product, n) in [(Product::Mx1(4), 15), (Product::Pl1, 2)] {
        let board = crate::product::board(product, false).unwrap();
        let kinds = board.kinds.iter();
        let rigs = kinds.filter_map(|k| rig(&board, k, &board.controls[usize::from(k.control)]));
        assert_eq!(rigs.count(), n, "{product:?}");
    }
}

#[test]
fn every_light_of_the_mixer_lies_in_its_row() {
    let board = crate::product::board(Product::Mx1(4), false).unwrap();
    let act = |name: &str| {
        let kind = board.kind(board.control(name).unwrap()).unwrap();
        act(kind, name).unwrap().0
    };
    assert!(matches!(
        act("scfx_noise"),
        Act::Light {
            row: Some(1),
            stays: false,
            ..
        }
    ));
    assert!(matches!(
        act("bfx_echo"),
        Act::Light {
            row: Some(2),
            stays: true,
            ..
        }
    ));
    assert!(matches!(
        act("bfx_ch1"),
        Act::Light {
            row: Some(0),
            stays: true,
            ..
        }
    ));
    assert!(matches!(act("ch1_cue"), Act::Light { row: None, .. }));
}

/// The keys that switch the effects on wear, while off, the same white as
/// the effects' own keys, their legends as dark.
#[test]
fn an_effects_switch_off_is_as_white_as_the_keys_beside_it() {
    let board = crate::product::board(crate::product::Product::Mx1(2), false).unwrap();
    let off = |name: &str| {
        let control = board.control(name).unwrap();
        let states = &board.kind(control).unwrap().states;
        let state = states.iter().position(|s| &**s == "off").expect(name) + 1;
        let own = || {
            (board.looks.iter())
                .filter(|p| p.control == Some(control) && usize::from(p.state) == state)
        };
        let fills = own().find_map(|p| match &p.look {
            Look::Box(b) => Some(format!("{:?}", b.fills)),
            _ => None,
        });
        let words = own().find_map(|p| match &p.look {
            Look::Text(t) => Some((format!("{:?}", t.ink), t.glow.len())),
            _ => None,
        });
        (fills.unwrap(), words.unwrap())
    };
    let delay = off("bfx_delay");
    assert_eq!(off("bfx_on"), delay);
    assert_eq!(off("sr_on"), delay);
}

/// The beat effects' level is a digital slider: it starts where its bar
/// does, and a finger going up its well raises it as far.
#[test]
fn a_digital_slider_rises_with_a_finger() {
    let board = crate::product::board(crate::product::Product::Mx1(2), false).unwrap();
    let kind = (board.kinds.iter())
        .find(|k| &*k.kind == "digital")
        .unwrap();
    let (well, travel, _) = digital(&board, kind).unwrap();
    assert!((travel.start - 0.4).abs() < 1e-3, "{travel:?}");
    let mut state = shown(&[]);
    state.places = vec![travel.start];
    state.live = Arc::new(Live {
        slides: vec![Slide {
            rest: 0.0,
            rect: well,
            travel,
            cap: Vec::new(),
            socket: Vec::new(),
            well: Some(well),
        }],
        ..Live::default()
    });
    let at = well.center();
    state.touch(Finger::Down {
        hold: 1,
        owner: 0,
        at,
    });
    let up = vec2(0.0, -travel.span / 4.0);
    state.touch(Finger::Move {
        hold: 1,
        at: at + up,
    });
    assert!((state.places[0] - 0.15).abs() < 1e-3, "{:?}", state.places);
}

mod knobs {
    use super::*;
    use crate::product::Product;

    /// The knob `name` of `product` as drawn.
    fn find(product: Product, name: &str) -> Dial {
        let board = crate::product::board(product, false).unwrap();
        dial(&board, board.kind(board.control(name).unwrap()).unwrap()).unwrap()
    }

    /// As a knob that turns, without its looks.
    fn knob(d: &Dial) -> Knob {
        Knob {
            rect: d.rect,
            centre: d.centre,
            bipolar: d.bipolar,
            start: d.start,
            rest: d.start,
            pointer: Vec::new(),
            dots: Vec::new(),
            off: Vec::new(),
        }
    }

    #[test]
    fn every_knob_points_where_its_dots_are_lit() {
        let board = crate::product::board(Product::Mx1(4), false).unwrap();
        let mut n = 0;
        for kind in &board.kinds {
            let name = &board.controls[usize::from(kind.control)];
            let Some(d) = dial(&board, kind) else {
                continue;
            };
            n += 1;
            // Its dots, the looks before its pointer's three.
            let drawn = d.hidden.len() - 3;
            assert_eq!(knob(&d).lit(d.start).count(), drawn, "{name}");
        }
        assert_eq!(n, 29);
        let trim = find(Product::Mx1(4), "ch1_trim");
        assert!(!trim.bipolar && (trim.start - 0.55).abs() < 0.01);
        for name in ["ch1_eq_hi", "ch1_filter", "master_filter"] {
            let d = find(Product::Mx1(4), name);
            assert!(d.bipolar && (d.start - 0.5).abs() < 0.01, "{name}");
        }
        assert!(!find(Product::Mx1(4), "mic_level").bipolar);
    }

    #[test]
    fn the_weight_knob_lights_its_ring_up_to_its_pointer() {
        let d = find(Product::Pl1, WEIGHT);
        assert!(!d.bipolar && d.hidden.len() == DOTS + 3);
        // It draws its dots unlit too, where the mixer's knobs draw none.
        assert!(d.off.is_some() && find(Product::Mx1(4), "ch1_trim").off.is_none());
        // The cap stands in the middle of its ring of dots.
        let board = crate::product::board(Product::Pl1, false).unwrap();
        let ring: Vec<f32> = (board.looks.iter())
            .filter(|p| (29..=49).contains(&p.item))
            .map(|p| p.bounds.center().distance(d.centre))
            .collect();
        let (lo, hi) = (ring.iter()).fold((f32::MAX, 0f32), |(l, h), &r| (l.min(r), h.max(r)));
        assert!(ring.len() == DOTS && hi - lo < 0.5, "{ring:?}");
        // Its pointer, drawn in its carrier's space, lies on its cap.
        for &i in &d.pointer {
            let r = match &board.looks[i].look {
                Look::Box(b) => b.rect,
                Look::Art(a) => a.icon.view,
                _ => unreachable!(),
            };
            assert!(r.center().distance(d.centre) < 30.0, "{r:?}");
        }
        let k = knob(&d);
        assert_eq!(k.settle(0.52), 0.52);
        assert_eq!(k.lit(0.5), 0..=10);
    }

    #[test]
    fn the_players_strip_is_drawn_as_the_grooveboxs() {
        use confu_widgets::board::{Boxed, Fill};
        use confu_widgets::tokens::{STAGE, STUDIO, Tokens};
        let bench = Rect::from_min_size(egui::Pos2::ZERO, crate::stage::DEVICE);
        let under = crate::chassis::Chassis::of(bench).under;
        for theme in [STUDIO, STAGE] {
            let tokens = Tokens::built_in(theme).unwrap();
            let theirs = Board::parse(crate::perform::LIST, &tokens).unwrap();
            let board = crate::product::board(Product::Pl1, theme == STAGE).unwrap();
            let boxes = |board: &Board| -> Vec<_> {
                let looks = board.looks.iter().filter(|p| p.state == 0);
                looks
                    .filter_map(|p| match &p.look {
                        Look::Box(b) if b.rect.width() == 563.0 => Some(b.clone()),
                        _ => None,
                    })
                    .collect()
            };
            let (ours, theirs) = (boxes(&board), boxes(&theirs));
            let ([ours], [theirs]) = (&ours[..], &theirs[..]) else {
                panic!("one block each: {ours:?} {theirs:?}");
            };
            let at = theirs.rect.translate(under.min.to_vec2());
            assert_eq!((ours.rect, ours.radii), (at, theirs.radii));
            let paint = |b: &Boxed| format!("{:?} {:?}", b.fills, b.shadows);
            assert_eq!(paint(ours), paint(theirs), "{theme:?}");
            // EXIT alone is a cap of its own, black in both looks.
            let exit = board.control("loop_exit").unwrap();
            let cap = board.looks.iter().find(|p| p.control == Some(exit));
            let Some(Look::Box(cap)) = cap.map(|p| &p.look) else {
                panic!("EXIT has a cap");
            };
            let Some(Fill::Linear { ramp, .. }) = cap.fills.first() else {
                panic!("{cap:?}");
            };
            let ramp = &board.ramps[usize::from(*ramp)];
            assert!(ramp.stops.iter().all(|(_, c)| c.r < 0x40), "{ramp:?}");
        }
    }

    #[test]
    fn a_knob_turns_with_a_finger_up_and_a_bipolar_one_falls_into_its_centre() {
        let mut state = Console {
            zones: vec![0, 1],
            ..Console::default()
        };
        let trim = knob(&find(Product::Mx1(4), "ch1_trim"));
        let eq = knob(&find(Product::Mx1(4), "ch1_eq_hi"));
        state.turns = vec![trim.start, eq.start];
        state.live = Arc::new(Live {
            knobs: vec![trim, eq],
            ..Live::default()
        });
        let at = |y| Pos2::new(0.0, y);
        state.touch(Finger::Down {
            hold: 1,
            owner: 0,
            at: at(100.0),
        });
        state.touch(Finger::Move {
            hold: 1,
            at: at(100.0 - TURN / 10.0),
        });
        assert!((state.turns[0] - 0.65).abs() < 1e-4);
        state.touch(Finger::Cancel { hold: 1 });
        assert!((state.turns[0] - 0.55).abs() < 0.01);
        state.touch(Finger::Down {
            hold: 2,
            owner: 1,
            at: at(100.0),
        });
        state.touch(Finger::Move {
            hold: 2,
            at: at(100.0 + TURN),
        });
        assert_eq!(state.turns[1], 0.0);
        assert_eq!(state.live.knobs[1].lit(0.0), 0..=10);
        state.touch(Finger::Move {
            hold: 2,
            at: at(103.0),
        });
        assert_eq!(state.turns[1], 0.5);
        state.touch(Finger::Up { hold: 2 });
        assert!(state.held.is_empty());
    }
}
