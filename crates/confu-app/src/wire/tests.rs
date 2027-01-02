use super::*;
use egui::epaint::{Mesh, Primitive, Vertex};
use egui::{ClippedPrimitive, Color32, PlatformOutput, TexturesDelta};

/// Input records, as the page writes them.
#[derive(Default)]
struct Records(Vec<u8>);

impl Records {
    fn push(&mut self, kind: u16, body: &[u8]) -> &mut Self {
        self.0.extend_from_slice(&kind.to_le_bytes());
        self.0.extend_from_slice(&0_u16.to_le_bytes());
        self.0.extend_from_slice(&(body.len() as u32).to_le_bytes());
        self.0.extend_from_slice(body);
        self.0.resize(self.0.len().next_multiple_of(4), 0);
        self
    }

    fn pointer(&mut self, phase: u32, id: u32, kind: u32, x: f32, y: f32) -> &mut Self {
        self.button(phase, id, kind, 0, x, y)
    }

    fn button(&mut self, phase: u32, id: u32, kind: u32, button: u32, x: f32, y: f32) -> &mut Self {
        let mut b = Vec::new();
        for n in [phase, id, kind, button] {
            b.extend_from_slice(&n.to_le_bytes());
        }
        for f in [x, y, 0.5] {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b.extend_from_slice(&0_u32.to_le_bytes());
        self.push(input::POINTER, &b)
    }
}

fn read(page: &mut Page, records: &Records) -> (RawInput, Vec<Host>, Option<usize>) {
    let mut host = Vec::new();
    let (input, malformed) = page.read(&records.0, 1.5, &|at| at.x > 900.0, &mut host);
    (input, host, malformed)
}

fn presses(input: &RawInput) -> Vec<bool> {
    input
        .events
        .iter()
        .filter_map(|e| match e {
            Event::PointerButton { pressed, .. } => Some(*pressed),
            _ => None,
        })
        .collect()
}

/// The contacts the gesture kernel gets.
fn contacts(host: &[Host]) -> Vec<(u64, Phase)> {
    host.iter()
        .filter_map(|h| match h {
            Host::Touch(t) => Some((t.contact, t.phase)),
            _ => None,
        })
        .collect()
}

fn touches(input: &RawInput) -> Vec<(u64, TouchPhase)> {
    input
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Touch { id, phase, .. } => Some((id.0, *phase)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_finger_is_a_touch_and_the_first_drives_the_pointer() {
    let mut page = Page::default();
    let mut r = Records::default();
    r.pointer(input::DOWN, 7, input::TOUCH, 10.0, 20.0)
        .pointer(input::DOWN, 8, input::TOUCH, 50.0, 20.0)
        .pointer(input::MOVE, 8, input::TOUCH, 60.0, 20.0);
    let (first, host, malformed) = read(&mut page, &r);
    assert_eq!(malformed, None);
    assert_eq!(
        contacts(&host),
        [(7, Phase::Down), (8, Phase::Down), (8, Phase::Move)],
        "the kernel gets every finger"
    );
    assert_eq!(
        touches(&first),
        [
            (7, TouchPhase::Start),
            (8, TouchPhase::Start),
            (8, TouchPhase::Move)
        ]
    );
    assert_eq!(presses(&first), [true], "the second finger presses nothing");
    assert!(
        !first
            .events
            .contains(&Event::PointerMoved(pos2(60.0, 20.0)))
    );

    let mut r = Records::default();
    r.pointer(input::UP, 7, input::TOUCH, 12.0, 20.0)
        .pointer(input::UP, 8, input::TOUCH, 60.0, 20.0)
        .pointer(input::DOWN, 8, input::TOUCH, 70.0, 20.0);
    let (second, _, _) = read(&mut page, &r);
    assert_eq!(
        presses(&second),
        [false, true],
        "the next finger down leads"
    );
    let gone = second.events.iter().position(|e| *e == Event::PointerGone);
    let pressed = second
        .events
        .iter()
        .rposition(|e| matches!(e, Event::PointerButton { pressed: true, .. }));
    assert!(
        gone < pressed,
        "a lifted finger leaves before the next lands"
    );
}

/// A finger that holds a key leaves the pointer to the one that plays.
#[test]
fn a_finger_that_rests_on_a_key_leaves_the_pointer_to_the_next() {
    let mut page = Page::default();
    let mut r = Records::default();
    r.pointer(input::DOWN, 7, input::TOUCH, 950.0, 20.0)
        .pointer(input::DOWN, 8, input::TOUCH, 50.0, 20.0)
        .pointer(input::UP, 8, input::TOUCH, 50.0, 20.0);
    let (first, host, _) = read(&mut page, &r);
    assert_eq!(contacts(&host).len(), 3, "the kernel gets both");
    assert_eq!(presses(&first), [true, false]);
    assert!(
        !first
            .events
            .contains(&Event::PointerMoved(pos2(950.0, 20.0)))
    );
}

#[test]
fn a_mouse_hovers_and_a_cancel_lets_go() {
    let mut page = Page::default();
    let mut r = Records::default();
    r.pointer(input::MOVE, 1, input::MOUSE, 5.0, 5.0)
        .pointer(input::DOWN, 1, input::MOUSE, 5.0, 5.0)
        .pointer(input::MOVE, 1, input::MOUSE, 6.0, 5.0)
        .pointer(input::CANCEL, 1, input::MOUSE, 5.0, 5.0);
    let (input, host, _) = read(&mut page, &r);
    assert!(touches(&input).is_empty());
    assert_eq!(
        contacts(&host),
        [(1, Phase::Down), (1, Phase::Move), (1, Phase::Cancel)],
        "a hover is no finger"
    );
    assert_eq!(
        input.events.first(),
        Some(&Event::PointerMoved(pos2(5.0, 5.0)))
    );
    assert_eq!(input.events.last(), Some(&Event::PointerGone));
    assert_eq!(page.primary, None);

    let mut r = Records::default();
    r.button(input::DOWN, 1, input::MOUSE, 1, 5.0, 5.0)
        .button(input::MOVE, 1, input::MOUSE, 1, 9.0, 5.0)
        .button(input::UP, 1, input::MOUSE, 1, 9.0, 5.0);
    let (input, host, _) = read(&mut page, &r);
    assert!(contacts(&host).is_empty(), "nor is another button");
    assert_eq!(presses(&input), [true, false], "egui still gets it");
}

#[test]
fn size_clock_status_and_transport_records_reach_their_owners() {
    let mut page = Page::default();
    let mut r = Records::default();
    let mut resize = Vec::new();
    for f in [400.0_f32, 300.0, 2.0] {
        resize.extend_from_slice(&f.to_le_bytes());
    }
    let mut clock = 96_000_u64.to_le_bytes().to_vec();
    clock.extend_from_slice(&48_000.0_f64.to_le_bytes());
    clock.extend_from_slice(&1_u32.to_le_bytes());
    let sample = confu_assets::canonical(48_000, &[&[0.5; 64]]).unwrap();
    let study = Study::of(&confu_assets::Sample::from_canonical(&sample).unwrap());
    let status = Status {
        load: 0.25,
        xruns: 3,
        ..Status::default()
    };
    r.push(input::RESIZE, &resize)
        .push(input::CLOCK, &clock)
        .push(input::STATUS, &status.encode())
        .push(input::TRANSPORT, &input::STOP.to_le_bytes())
        .push(input::WORK, &1.5f32.to_le_bytes())
        .push(input::MOTION, &1_u32.to_le_bytes())
        .push(input::COARSE, &1_u32.to_le_bytes())
        .push(input::READER, &1_u32.to_le_bytes())
        .push(input::CLOSING, &[])
        .push(
            input::NOTE,
            &[&2_u32.to_le_bytes()[..], "MIDI: Keys.".as_bytes()].concat(),
        )
        .push(
            input::PORTS,
            &[
                &[1_u32, 3, 4].map(u32::to_le_bytes).concat()[..],
                b"Keys",
                &[0_u32, 0, 0].map(u32::to_le_bytes).concat(),
            ]
            .concat(),
        )
        .push(
            input::OUTPUTS,
            &[
                &[48_000.0_f32, 12.5].map(f32::to_le_bytes).concat()[..],
                &[1_u32, 2].map(u32::to_le_bytes).concat(),
                b"a1",
                &4_u32.to_le_bytes(),
                b"Desk",
            ]
            .concat(),
        )
        .push(input::EXPORT, &[1_u32, 42].map(u32::to_le_bytes).concat())
        .push(input::SHARE, &[2_u32, 3].map(u32::to_le_bytes).concat())
        .push(input::MIC, &[2_u32, 73, 500].map(u32::to_le_bytes).concat())
        .push(
            input::INPUT,
            &[1_u32.to_le_bytes(), 12.5_f32.to_le_bytes()].concat(),
        )
        .push(input::INPUT, &[0; 8])
        .push(input::ELSEWHERE, &[])
        .push(input::STUDIED, &[0xab; 32])
        .push(input::STUDIED, &[&[0xcd; 32][..], &study.bytes()].concat())
        .push(
            input::PRESS,
            &[990.0, 256.0, 48_000.0, 0.5, 1000.0, 0.012_f64]
                .map(f64::to_le_bytes)
                .concat(),
        );
    let (input, host, malformed) = read(&mut page, &r);
    assert_eq!(malformed, None);
    let port = |input, port, name: &str| Port {
        input,
        port,
        name: name.to_owned(),
    };
    assert_eq!(
        input.screen_rect,
        Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)))
    );
    assert_eq!(input.viewport().native_pixels_per_point, Some(2.0));
    assert_eq!(input.time, Some(1.5));
    assert_eq!(
        host,
        [
            Host::Clock {
                frame: 96_000,
                rate: 48_000.0,
                playing: true
            },
            Host::Status(Box::new(status)),
            Host::Transport(Input::Stop),
            Host::Work(1.5),
            Host::Motion(true),
            Host::Coarse(true),
            Host::Reader(true),
            Host::Closing,
            Host::Note(2, "MIDI: Keys.".to_owned()),
            Host::Ports(vec![port(true, 3, "Keys"), port(false, 0, "")]),
            Host::Outputs(Outputs {
                rate: 48_000.0,
                delay: 12.5,
                chooses: true,
                list: vec![("a1".to_owned(), "Desk".to_owned())],
            }),
            Host::Export(Export::Running(42)),
            Host::Share(Share::Bar(3)),
            Host::Mic(Mic::On {
                seconds: 7.3,
                level: 0.5,
            }),
            Host::Input(Some(12.5)),
            Host::Input(None),
            Host::Elsewhere,
            Host::Studied("ab".repeat(32), None),
            Host::Studied("cd".repeat(32), Some(Box::new(study))),
            Host::Press(Timing {
                pressed: 990.0,
                frame: 256.0,
                rate: 48_000.0,
                context: 0.5,
                performance: 1000.0,
                latency: 0.012,
            }),
        ]
    );
}

/// A wheel turned to scroll down moves the content up.
#[test]
fn the_wheel_moves_the_content_the_other_way() {
    let mut page = Page::default();
    let mut r = Records::default();
    let mut wheel = 0_u32.to_le_bytes().to_vec();
    for f in [3.0_f32, 40.0] {
        wheel.extend_from_slice(&f.to_le_bytes());
    }
    wheel.extend_from_slice(&0_u32.to_le_bytes());
    r.push(input::WHEEL, &wheel);
    let (input, _, malformed) = read(&mut page, &r);
    assert_eq!(malformed, None);
    assert!(matches!(
        input.events[..],
        [Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. }] if delta == vec2(-3.0, -40.0)
    ));
}

/// egui reads the modifiers held from their changes alone: a key that
/// brings Shift tells it once, and leaving the page lets go of it.
#[test]
fn the_modifiers_held_reach_egui_when_they_change() {
    let shift = |down: u32, mods: u32| {
        let mut b = Vec::new();
        for n in [down, 0, mods, 0] {
            b.extend_from_slice(&n.to_le_bytes());
        }
        b.extend_from_slice(b"Shift");
        b
    };
    let mut page = Page::default();
    let mut r = Records::default();
    r.push(input::KEY, &shift(1, input::SHIFT))
        .push(input::KEY, &shift(1, input::SHIFT))
        .push(input::FOCUS, &0_u32.to_le_bytes())
        .push(input::KEY, &shift(0, 0));
    let (input, _, malformed) = read(&mut page, &r);
    assert_eq!(malformed, None);
    let held: Vec<_> = (input.events.iter())
        .filter_map(|e| match e {
            Event::ModifiersChanged(m) => Some(m.shift),
            _ => None,
        })
        .collect();
    assert_eq!(held, [true], "once, and egui itself lets go on leaving");
}

#[test]
fn a_key_brings_its_place_on_the_keyboard() {
    let key = |code: &str, name: &str| {
        let mut b = Vec::new();
        for n in [1, 0, input::SHIFT, code.len() as u32] {
            b.extend_from_slice(&n.to_le_bytes());
        }
        b.extend_from_slice(code.as_bytes());
        b.extend_from_slice(name.as_bytes());
        b
    };
    let mut r = Records::default();
    // A layout that puts Z where Y is, keys with no place, and an
    // arrow whose name names no key.
    r.push(input::KEY, &key("KeyY", "Z"))
        .push(input::KEY, &key("", "Enter"))
        .push(input::KEY, &key("Unidentified", " "))
        .push(input::KEY, &key("ArrowRight", "\u{1d}"));
    let (input, _, malformed) = read(&mut Page::default(), &r);
    assert_eq!(malformed, None);
    let keys: Vec<_> = (input.events.iter())
        .filter_map(|e| match e {
            Event::Key {
                key,
                physical_key,
                modifiers,
                ..
            } => Some((*key, *physical_key, modifiers.shift)),
            _ => None,
        })
        .collect();
    assert_eq!(
        keys,
        [
            (Key::Z, Some(Key::Y), true),
            (Key::Enter, Some(Key::Enter), true),
            (Key::Space, Some(Key::Space), true),
            (Key::ArrowRight, Some(Key::ArrowRight), true)
        ]
    );
    let mut r = Records::default();
    r.push(input::KEY, &key("KeyY", "Z")[..18]);
    assert_eq!(
        read(&mut Page::default(), &r).2,
        Some(0),
        "a code past the end"
    );
}

#[test]
fn a_malformed_record_ends_the_read_and_keeps_what_came_before() {
    let mut page = Page::default();
    let mut r = Records::default();
    r.push(input::TEXT, b"ab").push(input::FOCUS, &[1]);
    let at = r.0.len() - 8 - 4;
    let (input, _, malformed) = read(&mut page, &r);
    assert_eq!(malformed, Some(at), "a focus record two bytes short");
    assert_eq!(input.events, [Event::Text("ab".into())]);

    let mut r = Records::default();
    r.push(input::TRANSPORT, &9_u32.to_le_bytes());
    assert_eq!(read(&mut page, &r).2, Some(0), "no such transport key");
    let mut r = Records::default();
    r.push(input::TEXT, b"x");
    r.0[4] = 200;
    assert_eq!(read(&mut page, &r).2, Some(0), "a length past the end");
    let mut r = Records::default();
    r.push(99, b"skipped").push(input::TEXT, b"y");
    let (input, _, malformed) = read(&mut page, &r);
    assert_eq!(
        (input.events, malformed),
        (vec![Event::Text("y".into())], None),
        "an unknown kind is skipped"
    );
}

/// The output records, as `(kind, body)`.
fn records(out: &[u8]) -> Vec<(u16, &[u8])> {
    let mut list = Vec::new();
    let mut at = 0;
    while at < out.len() {
        let kind = u16::from_le_bytes([out[at], out[at + 1]]);
        let len = u32::from_le_bytes(out[at + 4..at + 8].try_into().unwrap()) as usize;
        list.push((kind, &out[at + 8..at + 8 + len]));
        at += 8 + len.next_multiple_of(4);
    }
    list
}

fn u32s(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn mesh(texture: TextureId, triangles: u32) -> Mesh {
    let mut mesh = Mesh::with_texture(texture);
    for i in 0..triangles * 3 {
        mesh.vertices.push(Vertex {
            pos: pos2(i as f32, 0.0),
            uv: pos2(0.0, 0.0),
            color: Color32::RED,
        });
        mesh.indices.push(i);
    }
    mesh
}

#[test]
fn meshes_share_one_buffer_and_draw_in_order() {
    let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));
    let frame = Frame {
        primitives: vec![
            ClippedPrimitive {
                clip_rect: clip,
                primitive: Primitive::Mesh(mesh(TextureId::Managed(0), 1)),
            },
            ClippedPrimitive {
                clip_rect: clip,
                primitive: Primitive::Mesh(mesh(TextureId::User(3), 2)),
            },
        ],
        textures: TexturesDelta::default(),
        prints: vec![(TextureId::User(3), "delay-pads".to_owned())],
        platform: PlatformOutput::default(),
        pixels_per_point: 2.0,
        again: Some(41.5),
        theme: Some("stage"),
        settings: Some("{}".to_owned()),
        studio: None,
        keyed: true,
        full: true,
    };
    let mut out = Vec::new();
    write(frame, &[Message::Records(vec![1, 2, 3, 4])], &[], &mut out);
    let mut list = records(&out);
    let (kind, print) = list.remove(0);
    assert_eq!(
        kind,
        output::PRINT,
        "a picture is asked for before it is drawn"
    );
    assert_eq!(u32s(&print[..4]), [texture(TextureId::User(3))]);
    assert_eq!(&print[4..], b"delay-pads");
    let kinds: Vec<u16> = list.iter().map(|(k, _)| *k).collect();
    assert_eq!(
        kinds,
        [
            output::VERTICES,
            output::INDICES,
            output::DRAWS,
            output::CURSOR,
            output::ENGINE_RECORDS,
            output::THEME,
            output::SETTINGS,
            output::FULL_SCREEN,
            output::FRAME
        ]
    );
    assert_eq!(list[0].1.len(), 9 * 20);
    assert_eq!(
        u32s(list[1].1),
        (0..9).collect::<Vec<_>>(),
        "the second mesh's indices follow the first's vertices"
    );
    let draws = u32s(list[2].1);
    assert_eq!(draws.len(), 16);
    assert_eq!(&draws[5..8], [0, 0, 3], "texture, first index, count");
    assert_eq!(&draws[13..16], [texture(TextureId::User(3)), 3, 6]);
    assert_ne!(draws[5], draws[13]);
    assert_eq!(list[3].1, b"default");
    assert_eq!(list[4].1, [1, 2, 3, 4]);
    assert_eq!(list[5].1, b"stage");
    assert_eq!(list[6].1, b"{}");
    assert!(list[7].1.is_empty());
    assert_eq!(
        list[8].1,
        [
            2.0_f32.to_le_bytes(),
            41.5_f32.to_le_bytes(),
            1_u32.to_le_bytes()
        ]
        .concat()
    );
}

/// `NAME: N` for each `pub const NAME: u16 = N;` in `pub mod module`
/// of `source`.
fn kinds_here(source: &str, module: &str) -> Vec<(String, u16)> {
    let at = source
        .find(&format!("pub mod {module} {{"))
        .expect("the module");
    let body = &source[at..];
    let body = &body[..body.find("\n}").expect("its end")];
    let mut kinds: Vec<_> = (body.lines())
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("pub const ")?;
            let (name, value) = rest.split_once(": u16 = ")?;
            Some((name.to_owned(), value.trim_end_matches(';').parse().ok()?))
        })
        .collect();
    kinds.sort();
    kinds
}

/// `NAME: N` for each entry of `export const table = { .. }` in the
/// page's `source`.
fn kinds_there(source: &str, table: &str) -> Vec<(String, u16)> {
    let at = source
        .find(&format!("export const {table} = {{"))
        .expect("the table");
    let body = &source[at..];
    let body = &body[body.find('{').expect("open") + 1..body.find('}').expect("close")];
    let mut kinds: Vec<_> = (body.split(','))
        .filter_map(|entry| {
            let (name, value) = entry.split_once(':')?;
            Some((name.trim().to_owned(), value.trim().parse().ok()?))
        })
        .collect();
    kinds.sort();
    kinds
}

#[test]
fn the_page_reads_the_record_kinds_written_here() {
    let here = include_str!("../wire.rs");
    let page = include_str!("../../../confu-web/js/wire.js");
    for (module, table, least) in [
        ("input", "IN", 8),
        ("output", "OUT", 8),
        ("note", "NOTE", 5),
    ] {
        let kinds = kinds_here(here, module);
        assert!(kinds.len() > least, "{module}: {kinds:?}");
        assert_eq!(kinds, kinds_there(page, table), "{table}");
    }
}

/// A cap comes whole; one whose picture is not the size it says, or has no
/// size, is left out.
#[test]
fn settings_knob_caps_read_only_whole() {
    let got = |cols: u32, side: u32, bytes: usize| {
        let mut body = [0.25_f32, 0.5, 0.5].map(f32::to_le_bytes).concat();
        body.extend([cols, 3, 1, side, 7, 1].map(u32::to_le_bytes).concat());
        for word in ["die", "Die"] {
            body.extend((word.len() as u32).to_le_bytes());
            body.extend(word.as_bytes());
        }
        body.extend(vec![255; bytes]);
        let mut r = Records::default();
        r.push(input::CAP, &body);
        read(&mut Page::default(), &r).1
    };
    // Three frames in rows of two take two rows.
    let host = got(2, 2, 2 * 2 * 4 * 4);
    let [Host::Cap(cap)] = &host[..] else {
        panic!("a cap: {host:?}");
    };
    assert_eq!((&*cap.id, &*cap.name, cap.frames), ("die", "Die", 3));
    assert_eq!((cap.own, cap.fresh), (7, true));
    assert_eq!(cap.image.resolution(), [4, 4]);
    for (cols, side, bytes) in [(2, 2, 60), (0, 2, 0), (2, 0, 0), (2, 4096, 0)] {
        assert!(got(cols, side, bytes).is_empty(), "{cols} {side}");
    }
}
