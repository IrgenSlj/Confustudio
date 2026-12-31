use super::*;
use crate::action::Action;
use crate::mode::tests::Harness;
use crate::mode::{Cx, Mode};
use crate::pedal::tests::{SLACK, designs, measured, sides, stands};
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
            (order, None, cx.tokens.colours.led),
            cx.tokens,
            asks,
        ) {
            let mut settings = cx.settings.clone();
            settings.orders.insert(block.module.to_owned(), order);
            asks.actions.push(Action::Settings(settings));
        }
    }
}

/// The same on the pads' place.
struct Page;

/// Its page a point a unit.
const PLATE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(coat::WIDE, coat::TALL));

impl Mode for Page {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let focus = Focus::of(cx.session).expect("a track in focus");
        let voice = (project.topology().voice(focus.track.target)).expect("a voice");
        let of = (project, &voice.instrument, &[][..]);
        page::show(ui, rect, of, (None, cx.tokens.colours.led, cx.tokens), asks);
    }
}

/// The track in focus with `module` for its instrument.
fn playing(module: &'static str) -> Harness {
    let mut h = Harness::new();
    let focus = Focus::of(&h.session).expect("a track in focus");
    let project = h.session.project();
    let voice = (project.topology().voice(focus.track.target)).expect("a voice");
    let edit = TopologyEdit::ReplaceInstrument {
        block: voice.instrument.id,
        module,
    };
    (h.session
        .apply(Actor::User, None, Command::Topology(edit), 0.0))
    .expect("the instrument goes in");
    h
}

#[test]
fn pattern_d5_each_instrument_stands_as_designed() {
    let designs = designs("faces");
    let printed = FACES.iter().filter(|face| face.coat.is_some());
    assert_eq!(designs.len(), printed.count(), "a design for each print");
    for design in designs {
        let module = (design.get("module").and_then(Value::as_str)).expect("a module");
        let face = face(module).unwrap_or_else(|| panic!("no face for {module}"));
        let name = descriptor(module).expect("a module").name;
        let mut h = playing(face.module);
        for (key, mode, rect) in [
            ("side", &mut One as &mut dyn Mode, TALL),
            ("pads", &mut Page, PLATE),
        ] {
            h.frame_in(mode, rect, Vec::new());
            let form = design.get(key).expect("a form");
            let mut want = measured(module, form);
            for (role, label, box_) in &mut want {
                // Of a knob that hangs over the side, what is on the face.
                box_[2] += box_[0].min(0.0);
                box_[0] = box_[0].max(0.0);
                // A lamp is one box that is on or off.
                if h.find(label, *role).is_none() {
                    *role = accesskit::Role::CheckBox;
                }
            }
            let sections = form.get("sections").and_then(Value::as_array);
            for section in sections.into_iter().flatten() {
                let name = (section.get("name").and_then(Value::as_str)).expect("a name");
                let box_ = sides(section.get("box").expect("a box"));
                want.push((accesskit::Role::Region, name.to_owned(), box_));
            }
            stands(&h, (name, form.get("size").expect("a size")), &want);
        }
        // Every param has its control in both places.
        let params = |items: &mut dyn Iterator<Item = &Item>| {
            let mut params: Vec<&str> = items.map(|item| item.param).collect();
            params.sort_unstable();
            params
        };
        let side = params(&mut face.sections.iter().flat_map(|s| s.items));
        let coat = face.coat.expect("a coat");
        let pads = params(&mut coat.groups.iter().flat_map(|g| g.items));
        assert_eq!(side, pads, "{name}");
        let mut all: Vec<&str> = (descriptor(module).expect("a module").block.pages.iter())
            .flat_map(|page| page.params.iter().copied())
            .collect();
        all.sort_unstable();
        assert_eq!(side, all, "{name}");
    }
}

#[test]
fn instruments_synth_face_keeps_section_order_player() {
    let mut h = playing("confu.acid");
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
            let param = module.params.iter().find(|p| p.id == item.param);
            let count = param.expect("a param").labels.len();
            let size = item.kind.whole(item.size.into(), count);
            assert!(x >= RIM && x + size.x <= WIDTH - RIM, "{}", item.param);
            assert!(y >= section.top + HEAD_Y + HEAD, "{}", item.param);
            assert!(y + size.y + control::LEGEND <= end, "{}", item.param);
        }
    }
    assert_eq!(face.height, end + RIM);
}
