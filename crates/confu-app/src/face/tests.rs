use super::*;
use crate::mode::tests::Harness;
use crate::mode::{Cx, Mode};
use crate::pedal::tests::{SLACK, drawn, sides};
use crate::seq::Focus;
use crate::settings::Settings;
use confu_json::Value;
use confu_session::Actor;
use confu_song::{Command, TopologyEdit};
use egui::{Event, accesskit};

/// The focused track's instrument, drawn at the top left a point a
/// unit, in a rect tall enough for any face.
struct One;

const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(WIDTH, 4000.0));

impl Mode for One {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let focus = Focus::of(cx.session).expect("a track in focus");
        let voice = (project.topology().voice(focus.track.target)).expect("a voice");
        let block = &voice.instrument;
        let face = face(block.module).expect("a face");
        let order = cx.settings.order(block.module);
        let look = (project, block, face);
        if let Some(order) = show(
            ui,
            (rect.min, 1.0, rect),
            look,
            (order, None),
            cx.tokens,
            asks,
        ) {
            let mut settings = cx.settings.clone();
            settings.orders.insert(block.module.to_owned(), order);
            asks.actions.push(Action::Settings(settings));
        }
    }
}

#[test]
fn pattern_d5_each_instrument_keeps_the_first_versions_controls() {
    let text = include_str!("../../../../tests/oracle/faces.json");
    let oracle = confu_json::parse(text).expect("the oracle reads");
    let faces = (oracle.get("faces").and_then(Value::as_array)).expect("faces");
    assert_eq!(
        faces.len() + 1,
        FACES.len(),
        "a face for each instrument measured, and Strings', drawn since"
    );
    let str_of = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_owned);
    for want in faces {
        let name = str_of(want, "name").expect("a name");
        let face = (FACES.iter())
            .find(|f| descriptor(f.module).is_some_and(|d| d.name == name))
            .unwrap_or_else(|| panic!("no face for {name}"));
        let mut h = Harness::new();
        let focus = Focus::of(&h.session).expect("a track in focus");
        let project = h.session.project();
        let voice = (project.topology().voice(focus.track.target)).expect("a voice");
        let edit = TopologyEdit::ReplaceInstrument {
            block: voice.instrument.id,
            module: face.module,
        };
        (h.session
            .apply(Actor::User, None, Command::Topology(edit), 0.0))
        .expect("the instrument goes in");
        h.frame_in(&mut One, TALL, Vec::new());
        let find = |label: &str, role: accesskit::Role| {
            (h.nodes.iter())
                .find(|(_, n)| n.role() == role && h.name(n).as_deref() == Some(label))
                .map(|(_, n)| n)
                .unwrap_or_else(|| panic!("{name}: no {role:?} named {label:?}"))
        };
        let bounds = find(&name, accesskit::Role::Group)
            .bounds()
            .expect("bounds");
        let size = (want.get("size").and_then(Value::as_array)).expect("a size");
        let tall = size[1].as_f64().expect("a height");
        assert!((bounds.height() - tall).abs() <= SLACK, "{name}: height");
        let origin = bounds.origin();
        let mut count = 0;
        for section in (want.get("sections").and_then(Value::as_array)).expect("sections") {
            let title = str_of(section, "name").expect("a section name");
            let box_ = sides(section.get("box").expect("a box"));
            let got = drawn(find(&title, accesskit::Role::Region), origin);
            let near = (got.iter().zip(box_)).all(|(g, w)| (g - w).abs() <= SLACK);
            assert!(near, "{name} {title}: drawn {got:?}, legacy {box_:?}");
            for control in (section.get("controls").and_then(Value::as_array)).expect("controls") {
                let label = str_of(control, "name").expect("a control name");
                let role = match str_of(control, "role").as_deref() {
                    Some("slider") => accesskit::Role::Slider,
                    Some("button") => accesskit::Role::RadioButton,
                    _ => accesskit::Role::CheckBox,
                };
                let box_ = sides(control.get("box").expect("a box"));
                let got = drawn(find(&label, role), origin);
                let near = (got.iter().zip(box_)).all(|(g, w)| (g - w).abs() <= SLACK);
                assert!(near, "{name} {label}: drawn {got:?}, legacy {box_:?}");
                count += 1;
            }
        }
        let items: usize = face.sections.iter().map(|s| s.items.len()).sum();
        assert_eq!(count, items, "{name}: every control measured");
    }
}

#[test]
fn instruments_synth_face_keeps_section_order_player() {
    let mut h = Harness::new();
    let focus = Focus::of(&h.session).expect("a track in focus");
    let project = h.session.project();
    let voice = (project.topology().voice(focus.track.target)).expect("a voice");
    let block = voice.instrument.id;
    let edit = TopologyEdit::ReplaceInstrument {
        block,
        module: "confu.acid",
    };
    (h.session
        .apply(Actor::User, None, Command::Topology(edit), 0.0))
    .expect("the acid goes in");
    let names = ["Voice", "Filter", "Accent", "Output"];
    // The sections, top to bottom, and where each one's centre is.
    let order = |h: &Harness| {
        let mut at: Vec<(f64, &str)> = (names.iter())
            .map(|&name| {
                let b = (h.find(name, accesskit::Role::Region))
                    .and_then(|n| n.bounds())
                    .expect("drawn");
                (b.y0, name)
            })
            .collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        at.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
    };
    let centre = |h: &Harness, name: &str, role| {
        let b = (h.find(name, role).and_then(|n| n.bounds())).expect("drawn");
        pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    };
    let settle = |h: &mut Harness, actions: &[Action]| {
        let [Action::Settings(settings)] = actions else {
            panic!("asked {actions:?}");
        };
        h.settings = settings.clone();
        h.frame_in(&mut One, TALL, Vec::new());
    };
    h.frame_in(&mut One, TALL, Vec::new());
    assert_eq!(order(&h), names);
    // Alt and an arrow move the focused section, and its knobs with it.
    let cutoff = centre(&h, "Cutoff", accesskit::Role::Slider);
    let grip = Text::MoveSection.with("Filter");
    let on = Event::AccessKitActionRequest(accesskit::ActionRequest {
        action: accesskit::Action::Focus,
        target_tree: accesskit::TreeId::ROOT,
        target_node: h.node(&grip),
        data: None,
    });
    h.frame_in(&mut One, TALL, vec![on]);
    let alt_up = Event::Key {
        key: egui::Key::ArrowUp,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::ALT,
    };
    let actions = h.frame_in(&mut One, TALL, vec![alt_up]);
    settle(&mut h, &actions);
    assert_eq!(order(&h), ["Filter", "Voice", "Accent", "Output"]);
    let voice = centre(&h, "Voice", accesskit::Role::Region);
    assert!(centre(&h, "Cutoff", accesskit::Role::Slider).y < voice.y.min(cutoff.y));
    // A drag drops a section on the one under the pointer.
    let from = centre(
        &h,
        &Text::MoveSection.with("Output"),
        accesskit::Role::Button,
    );
    let to = (h
        .find("Voice", accesskit::Role::Region)
        .and_then(|n| n.bounds()))
    .map(|b| b.y0 as f32 + 10.0)
    .expect("drawn");
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame_in(
        &mut One,
        TALL,
        vec![Event::PointerMoved(from), press(from, true)],
    );
    for step in 1..=6 {
        let y = from.y + (to - from.y) * step as f32 / 6.0;
        h.frame_in(&mut One, TALL, vec![Event::PointerMoved(pos2(from.x, y))]);
    }
    let actions = h.frame_in(&mut One, TALL, vec![press(pos2(from.x, to), false)]);
    settle(&mut h, &actions);
    assert_eq!(order(&h), ["Filter", "Output", "Voice", "Accent"]);
    // The order outlives a reload, and the face keeps its height.
    h.settings = Settings::read(&h.settings.write());
    h.frame_in(&mut One, TALL, Vec::new());
    assert_eq!(order(&h), ["Filter", "Output", "Voice", "Accent"]);
    let module = descriptor("confu.acid").expect("the acid").name;
    let tall = (h
        .find(module, accesskit::Role::Group)
        .and_then(|n| n.bounds()))
    .expect("drawn")
    .height();
    let last = (h
        .find("Accent", accesskit::Role::Region)
        .and_then(|n| n.bounds()))
    .expect("drawn");
    let face = face("confu.acid").expect("a face");
    let bottom = face
        .sections
        .last()
        .map(|s| s.top + s.height)
        .expect("sections");
    assert!(
        (last.y1 - f64::from(bottom)).abs() <= SLACK,
        "ends where it did"
    );
    assert!((tall - f64::from(face.height)).abs() <= SLACK);
}

#[test]
fn instruments_strings_face_has_a_control_for_every_param() {
    let face = face("confu.strings").expect("a face");
    let module = descriptor(face.module).expect("a module");
    let pages = module.block.pages;
    assert_eq!(face.sections.len(), pages.len());
    let mut end = face.sections[0].top;
    for (section, page) in face.sections.iter().zip(pages) {
        let mut shown: Vec<&str> = section.items.iter().map(|i| i.param).collect();
        shown.dedup();
        let mut wanted = page.params.to_vec();
        shown.sort_unstable();
        wanted.sort_unstable();
        assert_eq!(shown, wanted, "{}", page.name);
        // The sections follow each other, and each holds its controls.
        assert_eq!(section.top, end, "{}", page.name);
        end = section.top + section.height;
        for item in section.items {
            let [x, y] = item.at;
            assert!(
                x >= RIM && x + item.size[0] <= WIDTH - RIM,
                "{}",
                item.param
            );
            assert!(y >= section.top + HEAD_Y + HEAD, "{}", item.param);
            assert!(y + item.size[1] + LEGEND <= end, "{}", item.param);
        }
    }
    assert_eq!(face.height, end + RIM);
}
