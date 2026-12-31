use super::*;
use crate::fittings::plain::print_ink;
use crate::mode::tests::Harness;
use crate::mode::{Cx, Mode};
use crate::seq::Focus;
use confu_json::Value;
use confu_session::Actor;
use confu_song::{BlockId, Chain};
use confu_widgets::tokens::{STAGE, STUDIO};
use egui::{Event, Modifiers, PointerButton, accesskit, pos2};

/// The rack's inside at a point a unit, tall enough for any pedal.
const RACK: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 1200.0));
/// How far a drawn box may stray from the first version's.
pub(crate) const SLACK: f64 = 1.0;

/// One pedal drawn at the rack's top left, a point a unit.
struct One(BlockId, Form, Pedals);

impl Mode for One {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let block = (project.topology().blocks())
            .find(|b| b.id == self.0)
            .expect("the pedal is in the song");
        let light = cx.tokens.colours.led;
        let place = (rect.min, 1.0, rect);
        self.2.pedal(ui, place, (cx, &block, self.1), light, asks);
    }
}

/// Puts `module` first on the chain of the track in focus.
fn insert(h: &mut Harness, module: &'static str) -> BlockId {
    let focus = Focus::of(&h.session).expect("a track in focus");
    let project = h.session.project();
    let id = project.fresh_ids().next().expect("a free id");
    let voice = (project.topology().voice(focus.track.target)).expect("a voice");
    let edit = TopologyEdit::InsertBlock {
        chain: Chain::Voice(voice.instrument.id),
        index: 0,
        block: Block {
            id,
            module,
            bypass: false,
            trails: false,
            key: None,
        },
    };
    (h.session
        .apply(Actor::User, None, Command::Topology(edit), 0.0))
    .expect("the pedal goes in");
    id
}

/// An `[x, y, width, height]` box.
pub(crate) fn sides(v: &Value) -> [f64; 4] {
    let n: Vec<f64> = (v.as_array().expect("a box").iter())
        .map(|n| n.as_f64().expect("a number"))
        .collect();
    [n[0], n[1], n[2], n[3]]
}

/// `node`'s box from `origin`.
pub(crate) fn drawn(node: &accesskit::Node, origin: accesskit::Point) -> [f64; 4] {
    let b = node.bounds().expect("a drawn control has bounds");
    [b.x0 - origin.x, b.y0 - origin.y, b.width(), b.height()]
}

/// Every control of `module` the design measured in `form`: its param, its
/// role, the name it is found by and its box; a stepped one's keys each.
pub(crate) fn measured(module: &str, form: &Value) -> Vec<(accesskit::Role, String, [f64; 4])> {
    let params = descriptor(module).expect("a module").params;
    let Some(Value::Object(controls)) = form.get("controls") else {
        panic!("{module}: no controls");
    };
    let mut all = Vec::new();
    for (id, boxes) in controls {
        // An EQ's knobs turn the band in hand, at first the fourth.
        let id = id.replace("{n}", "4");
        let param = (params.iter().find(|p| p.id == id)).unwrap_or_else(|| panic!("no {id}"));
        let boxes = boxes.as_array().expect("boxes");
        for (n, box_) in boxes.iter().enumerate() {
            let (role, label) = match param.labels.get(n) {
                Some(word) if boxes.len() > 1 => (
                    accesskit::Role::RadioButton,
                    format!("{}: {word}", param.name),
                ),
                _ => (accesskit::Role::Slider, param.name.to_owned()),
            };
            all.push((role, label, sides(box_)));
        }
    }
    all
}

/// Asserts that everything in `want` is drawn in `h` where it says, from
/// the top left of `whole`, itself `size`.
pub(crate) fn stands(
    h: &Harness,
    (whole, size): (&str, &Value),
    want: &[(accesskit::Role, String, [f64; 4])],
) {
    let find = |label: &str, role| {
        (h.find(label, role)).unwrap_or_else(|| panic!("{whole}: no {role:?} named {label:?}"))
    };
    let bounds = (find(whole, accesskit::Role::Group).bounds()).expect("bounds");
    let size = size.as_array().and_then(|size| size[1].as_f64());
    let tall = size.expect("a height");
    assert!(
        (bounds.height() - tall).abs() <= SLACK,
        "{whole}: {bounds:?}"
    );
    for (role, label, want) in want {
        let got = drawn(find(label, *role), bounds.origin());
        let near = (got.iter().zip(want)).all(|(g, w)| (g - w).abs() <= SLACK);
        assert!(near, "{whole} {label}: drawn {got:?}, designed {want:?}");
    }
}

/// The measures of the approved designs under `key`.
pub(crate) fn designs(key: &str) -> Vec<Value> {
    let text = include_str!("../../../../tests/oracle/faces.json");
    let oracle = confu_json::parse(text).expect("the measures read");
    (oracle.get(key).and_then(Value::as_array))
        .expect("measures")
        .to_vec()
}

#[test]
fn a_pedals_print_reads_in_both_looks() {
    for theme in [STUDIO, STAGE] {
        let tokens = Tokens::built_in(theme).expect("the built-in tokens read");
        let ink = print_ink(&tokens);
        for under in [
            tokens.pedal.paper,
            tokens.pedal.decal,
            tokens.colours.grey_300,
        ] {
            assert!(ink.contrast(under) >= 4.5, "{theme}: {ink:?} on {under:?}");
        }
    }
}

#[test]
fn pattern_d5_each_pedal_stands_as_designed() {
    let pedals = designs("pedals");
    assert_eq!(pedals.len(), FACES.len(), "a design for each pedal");
    for p in pedals {
        let module = (p.get("module").and_then(Value::as_str)).expect("a module");
        let face = face(module).unwrap_or_else(|| panic!("no face for {module}"));
        // On the track in focus, or the master's own limiter.
        let mut h = Harness::new();
        let id = match module {
            "confu.limiter" => h.session.project().topology().limiter,
            _ => insert(&mut h, face.module),
        };
        let name = descriptor(module).expect("a module").name;
        for (form, key) in [(Form::Tall, "pads"), (Form::Short, "side")] {
            h.frame_in(&mut One(id, form, Pedals::default()), RACK, Vec::new());
            let form = p.get(key).expect("a form");
            let mut want = measured(module, form);
            for (key, label) in [("footswitch", Text::OnSaid), ("trails", Text::TrailsOf)] {
                let of = |v| (accesskit::Role::CheckBox, label.with(name), sides(v));
                want.extend(form.get(key).map(of));
            }
            stands(&h, (name, form.get("size").expect("a size")), &want);
        }
    }
}

/// In a side panel a pedal is only as tall as its controls: every one it
/// has on the pads is there, on the face and clear of the others.
#[test]
fn a_short_pedal_keeps_every_control_of_the_tall() {
    for face in FACES {
        let mut h = Harness::new();
        let id = match face.module {
            "confu.limiter" => h.session.project().topology().limiter,
            module => insert(&mut h, module),
        };
        let mut drawn = |form| {
            h.frame_in(&mut One(id, form, Pedals::default()), RACK, Vec::new());
            let has = |n: &accesskit::Node, role| n.role() == role;
            let pedal = (h.nodes.iter())
                .find(|(_, n)| has(n, accesskit::Role::Group))
                .and_then(|(_, n)| n.bounds())
                .expect("the pedal has bounds");
            let controls: Vec<(String, accesskit::Rect)> = (h.nodes.iter())
                .filter(|(_, n)| {
                    has(n, accesskit::Role::Slider) || has(n, accesskit::Role::CheckBox)
                })
                .filter_map(|(_, n)| Some((h.name(n)?, n.bounds()?)))
                .collect();
            (pedal, controls)
        };
        let (_, mut tall) = drawn(Form::Tall);
        let (pedal, mut short) = drawn(Form::Short);
        let module = face.module;
        assert!(
            pedal.height() <= f64::from(TALL) - 170.0,
            "{module}: {} units",
            pedal.height()
        );
        for (i, (name, a)) in short.iter().enumerate() {
            assert!(
                a.x0 >= pedal.x0 && a.x1 <= pedal.x1 && a.y0 >= pedal.y0 && a.y1 <= pedal.y1,
                "{module}: {name} is off the face"
            );
            // An EQ's points lie on its curve, and may meet.
            if module == "confu.eq" {
                continue;
            }
            for (other, b) in &short[i + 1..] {
                let over = a.intersect(*b);
                assert!(
                    over.width() < 1.0 || over.height() < 1.0,
                    "{module}: {name} lies on {other}"
                );
            }
        }
        for list in [&mut tall, &mut short] {
            list.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let names = |list: &[(String, accesskit::Rect)]| {
            list.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>()
        };
        assert_eq!(names(&short), names(&tall), "{module}");
    }
}

#[test]
fn the_rack_scrolls_by_a_drag_not_by_where_a_finger_lands() {
    let mut h = Harness::new();
    for module in ["confu.eq", "confu.compressor", "confu.echo", "confu.delay"] {
        insert(&mut h, module);
    }
    let mut rack = crate::rack::Effects::default();
    // The keys that turn the rack take the first sixty points.
    let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 1260.0));
    let mut top = |h: &mut Harness, events: Vec<Event>| {
        h.frame_in(&mut rack, rect, events);
        // The third pedal: the first is clipped once the rack scrolls.
        let third = descriptor("confu.compressor").expect("a module").name;
        let group = |n: &&accesskit::Node| n.role() == accesskit::Role::Group;
        let pedal = (h.nodes.iter().map(|(_, n)| n).filter(group))
            .find(|n| h.name(n).as_deref() == Some(third));
        pedal
            .expect("the third pedal is drawn")
            .bounds()
            .expect("bounds")
            .y0
    };
    let at = |y: f32| pos2(300.0, y);
    let button = |y: f32, pressed: bool| Event::PointerButton {
        pos: at(y),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    };
    let first = top(&mut h, vec![Event::PointerMoved(at(1180.0))]);
    // A finger lands far from where the pointer was: nothing moves.
    top(
        &mut h,
        vec![Event::PointerMoved(at(100.0)), button(100.0, true)],
    );
    let landed = top(&mut h, vec![button(100.0, false)]);
    assert_eq!(landed, first, "a tap leaves the rack where it was");
    // A finger drawn up scrolls it by as far as the finger went.
    top(
        &mut h,
        vec![Event::PointerMoved(at(500.0)), button(500.0, true)],
    );
    for y in [450.0, 400.0, 350.0, 300.0] {
        top(&mut h, vec![Event::PointerMoved(at(y))]);
    }
    let dragged = top(&mut h, vec![button(300.0, false)]);
    assert!(
        (first - dragged - 200.0).abs() < 1.0,
        "drawn up 200, moved {}",
        first - dragged
    );
}
