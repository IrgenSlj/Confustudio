//! The gesture kernel from outside: scripts of touches in, records out.

use std::collections::{BTreeMap, BTreeSet};

use confu_surface::{
    FINGER, Hold, MAX_CONTACTS, Out, Phase, Point, Policy, Rect, Surface, Touch, Zone, landing,
};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn point(&mut self) -> Point {
        Point::new(self.below(600) as f32, self.below(400) as f32)
    }
}

fn zone(owner: u64, x: f32, y: f32, w: f32, h: f32, policy: Policy) -> Zone {
    Zone {
        owner,
        rect: Rect {
            min: Point::new(x, y),
            max: Point::new(x + w, y + h),
        },
        policy,
    }
}

/// Four pads, a fader, a knob, a crossfader and an XY pad over a 600 × 400
/// bench, with the knob drawn over a corner of the fader.
fn device() -> Vec<Zone> {
    let mut zones: Vec<Zone> = (0..4)
        .map(|n| {
            zone(
                n,
                20.0 + 70.0 * n as f32,
                20.0,
                60.0,
                60.0,
                Policy::EachFinger,
            )
        })
        .collect();
    zones.push(zone(10, 320.0, 20.0, 40.0, 200.0, Policy::Newest));
    zones.push(zone(11, 340.0, 20.0, 60.0, 60.0, Policy::Newest));
    zones.push(zone(12, 20.0, 300.0, 300.0, 40.0, Policy::Newest));
    zones.push(zone(13, 420.0, 20.0, 160.0, 160.0, Policy::First));
    zones
}

fn down(contact: u64, x: f32, y: f32) -> Touch {
    Touch {
        contact,
        phase: Phase::Down,
        at: Point::new(x, y),
        reach: 0.0,
    }
}

fn to(contact: u64, x: f32, y: f32) -> Touch {
    Touch {
        contact,
        phase: Phase::Move,
        at: Point::new(x, y),
        reach: 0.0,
    }
}

fn up(contact: u64) -> Touch {
    Touch {
        contact,
        phase: Phase::Up,
        at: Point::default(),
        reach: 0.0,
    }
}

fn cancel(contact: u64) -> Touch {
    Touch {
        contact,
        phase: Phase::Cancel,
        at: Point::default(),
        reach: 0.0,
    }
}

/// Plays `touches` and returns what each did.
fn play(surface: &mut Surface, zones: &[Zone], touches: &[Touch]) -> Vec<Vec<Out>> {
    touches
        .iter()
        .map(|t| {
            let mut out = Vec::new();
            surface.touch(*t, zones, &mut out);
            out
        })
        .collect()
}

fn begun(out: &[Out]) -> Hold {
    match out {
        [Out::Begin { hold, .. }] => *hold,
        _ => panic!("one begin: {out:?}"),
    }
}

/// The example of the touch rules: a four-finger chord on the pads while a
/// fader, a knob and the crossfader move at once. Each owner hears only its
/// own fingers, and each gesture is one hold.
#[test]
fn a_chord_and_three_controls_move_at_once() {
    let zones = device();
    let mut s = Surface::new();
    let landing = [
        down(1, 30.0, 30.0),
        down(2, 100.0, 30.0),
        down(3, 170.0, 30.0),
        down(4, 240.0, 30.0),
        down(5, 330.0, 150.0),
        down(6, 380.0, 40.0),
        down(7, 100.0, 320.0),
    ];
    let holds: Vec<(Hold, u64)> = play(&mut s, &zones, &landing)
        .iter()
        .map(|out| match out[..] {
            [Out::Begin { hold, owner, .. }] => (hold, owner),
            _ => panic!("{out:?}"),
        })
        .collect();
    let owners: Vec<u64> = holds.iter().map(|h| h.1).collect();
    assert_eq!(owners, [0, 1, 2, 3, 10, 11, 12]);
    for step in 1..=5 {
        let d = 4.0 * step as f32;
        for (n, (hold, _)) in holds.iter().enumerate() {
            let contact = n as u64 + 1;
            let Touch { at, .. } = landing[n];
            let moved = play(&mut s, &zones, &[to(contact, at.x + d, at.y - d)]);
            let at = Point::new(at.x + d, at.y - d);
            assert_eq!(moved, [vec![Out::Move { hold: *hold, at }]]);
        }
    }
    let ended: Vec<Vec<Out>> = play(&mut s, &zones, &(1..=7).map(up).collect::<Vec<_>>());
    let expected: Vec<Vec<Out>> = holds
        .iter()
        .map(|(hold, _)| vec![Out::End { hold: *hold }])
        .collect();
    assert_eq!(ended, expected);
    assert_eq!((s.holds().count(), s.contacts()), (0, 0));
}

/// A second finger on a fader takes over from the value it has, and the
/// first goes idle until it lifts; the hold ends with the last finger.
#[test]
fn the_newest_finger_drives_a_fader() {
    let zones = device();
    let mut s = Surface::new();
    let hold = begun(&play(&mut s, &zones, &[down(1, 330.0, 150.0)])[0]);
    let out = play(
        &mut s,
        &zones,
        &[
            to(1, 330.0, 140.0),
            down(2, 335.0, 200.0),
            to(1, 330.0, 100.0),
            to(2, 335.0, 190.0),
            up(2),
            to(1, 330.0, 90.0),
            down(3, 325.0, 120.0),
            up(1),
            to(3, 325.0, 110.0),
            up(3),
        ],
    );
    let at = Point::new;
    assert_eq!(
        out,
        [
            vec![Out::Move {
                hold,
                at: at(330.0, 140.0)
            }],
            vec![Out::Drive {
                hold,
                at: at(335.0, 200.0)
            }],
            vec![],
            vec![Out::Move {
                hold,
                at: at(335.0, 190.0)
            }],
            vec![],
            vec![],
            vec![Out::Drive {
                hold,
                at: at(325.0, 120.0)
            }],
            vec![],
            vec![Out::Move {
                hold,
                at: at(325.0, 110.0)
            }],
            vec![Out::End { hold }],
        ]
    );
}

/// An XY pad belongs to its first finger; a finger that slides off its
/// control still drives it.
#[test]
fn the_first_finger_keeps_an_xy_pad_wherever_it_goes() {
    let zones = device();
    let mut s = Surface::new();
    let hold = begun(&play(&mut s, &zones, &[down(1, 500.0, 100.0)])[0]);
    let out = play(
        &mut s,
        &zones,
        &[
            down(2, 450.0, 50.0),
            to(2, 460.0, 60.0),
            to(1, 590.0, 390.0),
            up(1),
            to(2, 470.0, 70.0),
            up(2),
        ],
    );
    let away = Point::new(590.0, 390.0);
    assert_eq!(
        out,
        [
            vec![],
            vec![],
            vec![Out::Move { hold, at: away }],
            vec![],
            vec![],
            vec![Out::End { hold }]
        ]
    );
}

/// The system taking one finger away cancels the hold it was in; the other
/// fingers on that control stay quiet until they lift.
#[test]
fn a_cancel_takes_the_whole_hold_back() {
    let zones = device();
    let mut s = Surface::new();
    let fader = begun(&play(&mut s, &zones, &[down(1, 330.0, 150.0)])[0]);
    let pad = begun(&play(&mut s, &zones, &[down(9, 30.0, 30.0)])[0]);
    let out = play(
        &mut s,
        &zones,
        &[
            down(2, 330.0, 100.0),
            cancel(1),
            to(2, 330.0, 90.0),
            up(2),
            to(9, 31.0, 31.0),
        ],
    );
    let at = Point::new;
    assert_eq!(
        out,
        [
            vec![Out::Drive {
                hold: fader,
                at: at(330.0, 100.0)
            }],
            vec![Out::Cancel { hold: fader }],
            vec![],
            vec![],
            vec![Out::Move {
                hold: pad,
                at: at(31.0, 31.0)
            }],
        ]
    );
    let mut all = Vec::new();
    s.cancel_all(&mut all);
    assert_eq!(all, [Out::Cancel { hold: pad }]);
    assert_eq!(
        play(&mut s, &zones, &[to(9, 40.0, 40.0), up(9)]),
        [vec![], vec![]]
    );
    assert_eq!((s.holds().count(), s.contacts()), (0, 0));
}

/// Past the limit a finger is ignored from down to up, and the fingers
/// already down carry on.
#[test]
fn a_contact_past_the_limit_is_ignored_cleanly() {
    let zones = device();
    let mut s = Surface::new();
    for n in 0..MAX_CONTACTS as u64 {
        play(&mut s, &zones, &[down(n, 500.0 + n as f32, 390.0)]);
    }
    let extra = MAX_CONTACTS as u64;
    let out = play(
        &mut s,
        &zones,
        &[down(extra, 30.0, 30.0), to(extra, 35.0, 35.0), up(extra)],
    );
    assert_eq!(out, [vec![], vec![], vec![]]);
    assert_eq!(s.contacts(), MAX_CONTACTS);
    play(&mut s, &zones, &[up(0)]);
    let pad = play(&mut s, &zones, &[down(extra, 30.0, 30.0)]);
    begun(&pad[0]);
}

/// A down for a finger already down means its lift was lost: the old hold
/// ends before the new one begins.
#[test]
fn a_lost_lift_ends_the_old_hold() {
    let zones = device();
    let mut s = Surface::new();
    let first = begun(&play(&mut s, &zones, &[down(1, 30.0, 30.0)])[0]);
    let out = &play(&mut s, &zones, &[down(1, 100.0, 30.0)])[0];
    assert!(matches!(out[..], [Out::End { hold }, Out::Begin { owner: 1, .. }] if hold == first));
}

/// One bench finger pans, two pan and pinch, and a new finger joining the
/// bench does not make the view jump.
#[test]
fn the_bench_pans_and_pinches() {
    let zones = device();
    let mut s = Surface::new();
    let out = play(
        &mut s,
        &zones,
        &[
            down(1, 100.0, 200.0),
            to(1, 110.0, 205.0),
            down(2, 210.0, 205.0),
            to(2, 310.0, 205.0),
            up(1),
            to(2, 300.0, 200.0),
        ],
    );
    let view = |x, y, zoom, ax, ay| {
        vec![Out::View {
            pan: Point::new(x, y),
            zoom,
            about: Point::new(ax, ay),
        }]
    };
    assert_eq!(
        out,
        [
            vec![],
            view(10.0, 5.0, 1.0, 110.0, 205.0),
            vec![],
            view(50.0, 0.0, 2.0, 210.0, 205.0),
            vec![],
            view(-10.0, -5.0, 1.0, 300.0, 200.0),
        ]
    );
}

/// What the property knows of each contact from its own script.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Landed {
    Bench,
    Ignored,
    Hold(Hold),
    /// Its hold was cancelled.
    Spent,
}

/// Random scripts of up to fourteen fingers over the device: every record
/// is one the rules allow at that touch, so no owner hears another's
/// finger, nothing reaches a hold after it closed, and lifting every finger
/// closes every hold.
#[test]
fn pattern_d2_every_finger_keeps_one_owner() {
    let zones = device();
    let mut kinds = BTreeMap::new();
    for seed in 1..=200u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut s = Surface::new();
        let mut landed: BTreeMap<u64, (Landed, Point)> = BTreeMap::new();
        let mut open: BTreeMap<Hold, (u64, Policy, Option<u64>)> = BTreeMap::new();
        let mut closed: BTreeSet<Hold> = BTreeSet::new();
        for _ in 0..300 {
            let contact = rng.below(14) as u64;
            let live = landed
                .values()
                .filter(|(l, _)| *l != Landed::Ignored)
                .count();
            let touch = match (landed.contains_key(&contact), rng.below(10)) {
                (false, 0..=7) => Touch {
                    contact,
                    phase: Phase::Down,
                    at: rng.point(),
                    reach: 0.0,
                },
                (_, 0..=5) => Touch {
                    contact,
                    phase: Phase::Move,
                    at: rng.point(),
                    reach: 0.0,
                },
                (_, 6..=8) => up(contact),
                _ => cancel(contact),
            };
            let mut out = Vec::new();
            if rng.below(150) == 0 {
                s.cancel_all(&mut out);
                let held: BTreeSet<Hold> = out
                    .iter()
                    .map(|o| match o {
                        Out::Cancel { hold } => *hold,
                        _ => panic!("cancel_all: {o:?}"),
                    })
                    .collect();
                assert_eq!(held, open.keys().copied().collect(), "seed {seed}");
                closed.extend(open.keys());
                open.clear();
                landed.clear();
                continue;
            }
            s.touch(touch, &zones, &mut out);
            *kinds.entry(format!("{:?}", touch.phase)).or_insert(0) += out.len();
            let at = touch.at;
            match touch.phase {
                Phase::Down => {
                    let zone = zones.iter().rev().find(|z| z.rect.contains(at));
                    if live == MAX_CONTACTS {
                        assert!(out.is_empty(), "seed {seed}: past the limit {out:?}");
                        landed.insert(contact, (Landed::Ignored, at));
                        continue;
                    }
                    let Some(zone) = zone else {
                        assert!(out.is_empty(), "seed {seed}: the bench landing {out:?}");
                        landed.insert(contact, (Landed::Bench, at));
                        continue;
                    };
                    let shared = open
                        .iter()
                        .find(|(_, (o, p, _))| *o == zone.owner && *p != Policy::EachFinger);
                    let hold = match (zone.policy, shared) {
                        (Policy::EachFinger, _) | (_, None) => {
                            let [
                                Out::Begin {
                                    hold,
                                    owner,
                                    at: from,
                                },
                            ] = out[..]
                            else {
                                panic!("seed {seed}: a landing begins {out:?}");
                            };
                            assert_eq!((owner, from), (zone.owner, at));
                            assert!(!open.contains_key(&hold) && !closed.contains(&hold));
                            open.insert(hold, (owner, zone.policy, Some(contact)));
                            hold
                        }
                        (Policy::Newest | Policy::Slides, Some((&hold, _))) => {
                            assert_eq!(out, [Out::Drive { hold, at }], "seed {seed}");
                            open.get_mut(&hold).unwrap().2 = Some(contact);
                            hold
                        }
                        (Policy::First | Policy::Ground, Some((&hold, _))) => {
                            assert!(out.is_empty(), "seed {seed}: {out:?}");
                            hold
                        }
                    };
                    landed.insert(contact, (Landed::Hold(hold), at));
                }
                Phase::Move => {
                    let Some((was, from)) = landed.get_mut(&contact) else {
                        assert!(
                            out.is_empty(),
                            "seed {seed}: an unknown finger moved {out:?}"
                        );
                        continue;
                    };
                    let moved = *from != at;
                    *from = at;
                    match *was {
                        Landed::Hold(hold) if moved && open[&hold].2 == Some(contact) => {
                            assert_eq!(out, [Out::Move { hold, at }], "seed {seed}");
                        }
                        Landed::Bench if moved => {
                            assert!(
                                out.iter().all(|o| matches!(o, Out::View { .. })),
                                "seed {seed}"
                            );
                            assert!(out.len() <= 1);
                        }
                        _ => assert!(out.is_empty(), "seed {seed}: {was:?} {out:?}"),
                    }
                }
                Phase::Up | Phase::Cancel => {
                    let Some((was, _)) = landed.remove(&contact) else {
                        assert!(out.is_empty(), "seed {seed}");
                        continue;
                    };
                    let Landed::Hold(hold) = was else {
                        assert!(out.is_empty(), "seed {seed}: {was:?} {out:?}");
                        continue;
                    };
                    let rest = landed.values().any(|(l, _)| *l == Landed::Hold(hold));
                    if touch.phase == Phase::Cancel {
                        assert_eq!(out, [Out::Cancel { hold }], "seed {seed}");
                        for (l, _) in landed.values_mut() {
                            if *l == Landed::Hold(hold) {
                                *l = Landed::Spent;
                            }
                        }
                    } else if rest {
                        assert!(out.is_empty(), "seed {seed}: {out:?}");
                        let driver = &mut open.get_mut(&hold).unwrap().2;
                        if *driver == Some(contact) {
                            *driver = None;
                        }
                        continue;
                    } else {
                        assert_eq!(out, [Out::End { hold }], "seed {seed}");
                    }
                    open.remove(&hold);
                    closed.insert(hold);
                }
            }
            assert!(s.contacts() <= MAX_CONTACTS);
            let held: BTreeSet<Hold> = s.holds().map(|(h, _)| h).collect();
            assert_eq!(held, open.keys().copied().collect(), "seed {seed}");
        }
        let fingers: Vec<u64> = landed.keys().copied().collect();
        let mut out = Vec::new();
        for contact in fingers {
            s.touch(up(contact), &zones, &mut out);
        }
        let ended: BTreeSet<Hold> = out
            .iter()
            .map(|o| match o {
                Out::End { hold } => *hold,
                _ => panic!("seed {seed}: lifting {o:?}"),
            })
            .collect();
        assert_eq!(ended, open.keys().copied().collect(), "seed {seed}");
        assert_eq!((s.holds().count(), s.contacts()), (0, 0));
    }
    // Every kind of touch did something somewhere.
    assert!(kinds.values().all(|&n| n > 100), "{kinds:?}");
}

/// A finger is wide: beside a control it is on it, on the nearest where
/// two are in reach; past its reach it is on the bench. What points
/// exactly lands where it points, and what holds the point comes first.
#[test]
fn a_finger_just_beside_a_control_is_on_it() {
    let zones = device();
    let on = |x, y, reach| landing(&zones, Point::new(x, y), reach).map(|z| z.owner);
    // Ten points apart, pads 0 and 1.
    assert_eq!(on(83.0, 50.0, FINGER), Some(0));
    assert_eq!(on(87.0, 50.0, FINGER), Some(1));
    assert_eq!(on(83.0, 50.0, 0.0), None);
    // Below them.
    assert_eq!(on(50.0, 80.0 + FINGER - 1.0, FINGER), Some(0));
    assert_eq!(on(50.0, 80.0 + FINGER, FINGER), None);
    // As far from a corner as from a side, not a square round it.
    assert_eq!(on(17.0, 280.0 + FINGER, FINGER), Some(12));
    assert_eq!(on(11.0, 291.0, FINGER), None);
    // On the fader, though the knob is a point away.
    assert_eq!(on(339.0, 50.0, FINGER), Some(10));

    let mut s = Surface::new();
    let beside = Touch {
        reach: FINGER,
        ..down(1, 330.0, 225.0)
    };
    let out = play(&mut s, &zones, &[beside, to(1, 330.0, 200.0), up(1)]);
    let hold = begun(&out[0]);
    let at = Point::new(330.0, 200.0);
    assert_eq!(out[1], [Out::Move { hold, at }], "it drives the fader");
    assert_eq!(out[2], [Out::End { hold }]);
}

/// A panel over the device keeps its fingers from what is under it and
/// from the bench, and a finger beside a control on it has that control.
#[test]
fn a_panel_covers_what_is_under_it() {
    let mut zones = device();
    zones.push(zone(20, 0.0, 0.0, 310.0, 200.0, Policy::Ground));
    zones.push(zone(21, 100.0, 100.0, 40.0, 40.0, Policy::Newest));
    let on = |x, y| landing(&zones, Point::new(x, y), FINGER).map(|z| z.owner);
    assert_eq!(on(50.0, 50.0), Some(20), "not the pad under it");
    assert_eq!(on(145.0, 120.0), Some(21), "the control on it");
    assert_eq!(on(309.0, 50.0), Some(20), "nor the fader beside it");

    let mut s = Surface::new();
    let script = [
        down(1, 50.0, 50.0),
        to(1, 90.0, 90.0),
        down(2, 200.0, 50.0),
        to(2, 250.0, 90.0),
        up(1),
        up(2),
    ];
    let out = play(&mut s, &zones, &script);
    assert!(out.iter().all(Vec::is_empty), "{out:?}");
}

/// A list that scrolls keeps its fingers as any panel does, and slides
/// under the newest of them.
#[test]
fn a_list_slides_under_the_newest_finger_on_it() {
    let mut zones = device();
    zones.push(zone(20, 0.0, 0.0, 310.0, 200.0, Policy::Slides));
    zones.push(zone(21, 100.0, 100.0, 40.0, 40.0, Policy::Newest));
    let on = |x, y| landing(&zones, Point::new(x, y), FINGER).map(|z| z.owner);
    assert_eq!(on(145.0, 120.0), Some(21), "the control on it");

    let mut s = Surface::new();
    let script = [
        down(1, 50.0, 50.0),
        to(1, 50.0, 90.0),
        down(2, 200.0, 50.0),
        to(1, 50.0, 95.0),
        up(1),
        up(2),
    ];
    let out = play(&mut s, &zones, &script);
    let hold = begun(&out[0]);
    let at = Point::new;
    assert_eq!(
        out[1],
        [Out::Move {
            hold,
            at: at(50.0, 90.0)
        }]
    );
    assert_eq!(
        out[2],
        [Out::Drive {
            hold,
            at: at(200.0, 50.0)
        }]
    );
    assert!(out[3].is_empty() && out[4].is_empty(), "{out:?}");
    assert_eq!(out[5], [Out::End { hold }]);
}
