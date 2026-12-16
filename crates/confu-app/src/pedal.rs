//! A pedal's face in the effects rack, laid out as the first version drew
//! it at the rack's width (`tests/oracle/faces.json` holds its measures):
//! the enclosure, a slot for its art, its name, its knobs, the LED and the
//! footswitch. A knob turns with a finger drawn up or down, and the arrow
//! keys; the footswitch switches the pedal off and on. Each art slot shows
//! a plain plate until the art is drawn.

use confu_song::{Block, Command, Project, TopologyEdit, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Pos2, Rect, Response, Sense, Stroke, Ui, WidgetInfo,
    pos2, vec2,
};

use crate::app::Action;
use crate::control::{Control, Param, Target};
use crate::view::{Asks, Sideways, pressed, steer};

/// A pedal's width, in the rack's units.
pub const WIDTH: f32 = 283.0;
/// From the enclosure's edge to its printed face.
const RIM: f32 = 5.5;
/// The enclosure's corners, and the one round corner at its bottom right.
const RADIUS: f32 = 9.0;
const FILLET: f32 = 32.0;
/// The name's top left and type size.
const NAME: [f32; 2] = [14.0, 42.5];
const NAME_TYPE: f32 = 15.0;
/// A knob's legend: below its body, its height and type size.
const LEGEND_GAP: f32 = 2.5;
const LEGEND: f32 = 23.0;
const LEGEND_TYPE: f32 = 11.0;
/// The footswitch's left and size, and the LED's size.
const SWITCH_X: f32 = 111.5;
const SWITCH: f32 = 60.0;
const LED: f32 = 17.5;
/// How far a finger goes to turn a knob through its whole travel.
const TURN: f32 = 240.0;
/// A knob's sweep either side of straight up, in radians.
const SWEEP: f32 = 2.356;

/// A pedal's face, in the rack's units from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Its module.
    pub module: &'static str,
    /// Its height.
    pub height: f32,
    /// A dark print, with light ink.
    pub dark: bool,
    /// The LED's top left.
    pub led: [f32; 2],
    /// The footswitch's top, if it has one: a pedal that guards the
    /// output stays on.
    pub footswitch: Option<f32>,
    /// Its knobs.
    pub knobs: &'static [Knob],
}

/// A knob on a face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knob {
    /// The param it turns.
    pub param: &'static str,
    /// Its body's top left.
    pub at: [f32; 2],
    /// Its body's size across.
    pub size: f32,
    /// Its name printed below it.
    pub legend: bool,
}

impl Knob {
    const fn new(param: &'static str, at: [f32; 2], size: f32, legend: bool) -> Self {
        Self {
            param,
            at,
            size,
            legend,
        }
    }
}

/// Each pedal's face.
pub const FACES: &[Face] = &[
    Face {
        module: "confu.delay",
        height: 479.0,
        dark: false,
        led: [33.5, 385.0],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("time", [34.0, 252.5], 84.5, true),
            Knob::new("feedback", [99.0, 142.5], 84.5, true),
            Knob::new("tone", [164.5, 252.5], 84.5, true),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.reverb",
        height: 479.0,
        dark: false,
        led: [33.5, 385.0],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("size", [34.0, 142.5], 84.5, true),
            Knob::new("decay", [99.0, 252.5], 84.5, true),
            Knob::new("damping", [164.5, 142.5], 84.5, true),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.punch",
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("repeat_div", [85.0, 123.5], 113.0, false),
            Knob::new("tape_time", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.eq",
        height: 556.5,
        dark: true,
        led: [18.0, 477.0],
        footswitch: Some(464.5),
        knobs: &[
            Knob::new("b4_q", [201.5, 87.5], 67.0, true),
            Knob::new("b4_dyn", [201.5, 162.0], 67.0, true),
            Knob::new("b4_thresh", [201.5, 236.0], 67.0, true),
            Knob::new("output", [209.0, 464.5], 60.0, false),
        ],
    },
    Face {
        module: "confu.compressor",
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("suppress", [32.0, 212.0], 70.5, true),
            Knob::new("output", [106.0, 212.0], 70.5, true),
            Knob::new("regime", [180.5, 212.0], 70.5, true),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.echo",
        height: 479.0,
        dark: true,
        led: [33.5, 385.0],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("intensity", [132.5, 99.5], 81.5, true),
            Knob::new("time", [214.5, 98.0], 54.5, true),
            Knob::new("wear", [214.5, 182.5], 54.5, true),
            Knob::new("echo", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.saturator",
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("mode", [14.0, 266.0], 70.5, true),
            Knob::new("drive", [78.5, 266.0], 70.5, true),
            Knob::new("tone", [143.0, 266.0], 70.5, true),
            Knob::new("output", [207.5, 266.0], 70.5, true),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.overdrive",
        height: 479.0,
        dark: false,
        led: [18.0, 417.0],
        footswitch: Some(404.5),
        knobs: &[
            Knob::new("drive", [32.0, 301.0], 70.5, true),
            Knob::new("tone", [106.0, 301.0], 70.5, true),
            Knob::new("level", [180.5, 301.0], 70.5, true),
        ],
    },
    Face {
        module: "confu.distortion",
        height: 479.0,
        dark: true,
        led: [18.0, 417.0],
        footswitch: Some(404.5),
        knobs: &[
            Knob::new("dist", [32.0, 301.0], 70.5, true),
            Knob::new("tone", [106.0, 301.0], 70.5, true),
            Knob::new("level", [180.5, 301.0], 70.5, true),
        ],
    },
    Face {
        module: "confu.fuzz",
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("fuzz", [14.0, 266.0], 70.5, true),
            Knob::new("bias", [78.5, 266.0], 70.5, true),
            Knob::new("tone", [143.0, 266.0], 70.5, true),
            Knob::new("octave", [207.5, 266.0], 70.5, true),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.ensemble",
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("mode", [14.0, 266.0], 70.5, true),
            Knob::new("rate", [78.5, 266.0], 70.5, true),
            Knob::new("depth", [143.0, 266.0], 70.5, true),
            Knob::new("shimmer", [207.5, 266.0], 70.5, true),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.ducker",
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("depth", [19.0, 142.5], 81.5, false),
            Knob::new("rate", [100.5, 142.5], 81.5, false),
            Knob::new("shape", [182.5, 142.5], 81.5, false),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.limiter",
        height: 479.0,
        dark: false,
        led: [43.0, 417.0],
        footswitch: None,
        knobs: &[Knob::new("ceiling", [106.0, 247.0], 70.5, true)],
    },
];

/// `module`'s face, if it is a pedal.
pub fn face(module: &str) -> Option<&'static Face> {
    FACES.iter().find(|f| f.module == module)
}

/// Draws `block`'s pedal with its top left at `at`, `u` points a unit,
/// clipped to `clip`; asks for the edits its knobs and footswitch make.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (project, block, face): (&Project, &Block, &Face),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    let place = |x: f32, y: f32| at + vec2(x, y) * u;
    let size = vec2(WIDTH, face.height) * u;
    let rect = Rect::from_min_size(at, size);
    let name = descriptor(block.module).map_or(block.module, |d| d.name);
    let painter = ui.painter_at(clip);
    let (body, print, ink) = if face.dark {
        (c.ink_950, c.ink_800, c.milk_100)
    } else {
        (c.grey_400, tokens.pedal.paper, c.ink)
    };
    let corners = egui::CornerRadius {
        nw: round(RADIUS * u),
        ne: round(RADIUS * u),
        sw: round(RADIUS * u),
        se: round(FILLET * u),
    };
    painter.rect_filled(rect, corners, colour(body));
    let inner = egui::CornerRadius {
        se: round((FILLET - RIM) * u),
        ..egui::CornerRadius::same(round((RADIUS - RIM) * u))
    };
    let art = rect.shrink(RIM * u);
    painter.rect_filled(art, inner, colour(print));
    let ink = colour(ink);
    painter.text(
        place(NAME[0], NAME[1]),
        Align2::LEFT_TOP,
        name,
        FontId::new(NAME_TYPE * u, FontFamily::Proportional),
        ink,
    );
    if !clip.intersects(rect) {
        return;
    }
    crate::sliders::node(ui, rect.intersect(clip), name, (Role::Group, name));
    for knob in face.knobs {
        let Some(param) = Param::of(project, block.id, knob.param) else {
            continue;
        };
        let body = Rect::from_min_size(
            place(knob.at[0], knob.at[1]),
            vec2(knob.size, knob.size) * u,
        );
        turn(
            ui,
            (body, clip, u),
            (project, param, knob.legend),
            (ink, tokens),
            asks,
        );
    }
    let lit = !block.bypass;
    let led = Rect::from_min_size(place(face.led[0], face.led[1]), vec2(LED, LED) * u);
    let light = if lit { c.led_red } else { c.led_socket };
    painter.circle_filled(led.center(), LED / 2.0 * u, colour(light));
    if let Some(top) = face.footswitch {
        let switch = Rect::from_min_size(place(SWITCH_X, top), vec2(SWITCH, SWITCH) * u);
        let p = tokens.pedal.clone();
        painter.circle(
            switch.center(),
            SWITCH / 2.0 * u,
            colour(p.chrome),
            Stroke::new(u, colour(p.chrome_edge)),
        );
        painter.circle_filled(switch.center(), SWITCH / 4.0 * u, colour(p.chrome_hi));
        let id = Id::unique(("footswitch", block.id));
        let r = ui.interact(switch.intersect(clip), id, Sense::click());
        let label = Text::Footswitch.with(name);
        r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, lit, &label));
        if pressed(ui, &r) {
            asks.actions
                .push(Action::Edit(Command::Topology(TopologyEdit::SetBypass {
                    block: block.id,
                    bypass: lit,
                })));
        }
        ring(ui, &r, tokens);
    }
}

/// A knob: its body, a pointer at its value, its legend below; the
/// kernel turns it with a finger drawn up or down.
fn turn(
    ui: &mut Ui,
    (body, clip, u): (Rect, Rect, f32),
    (project, param, legend): (&Project, Param, bool),
    (ink, tokens): (Color32, &Tokens),
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    let painter = ui.painter_at(clip);
    let target = Target::Param(param);
    let value = target.value(project);
    let travel = target.travel(project) as f32;
    let centre = body.center();
    let radius = body.width() / 2.0;
    painter.circle_filled(centre, radius, Color32::from_black_alpha(46));
    let cap = radius * 0.8;
    painter.circle(
        centre,
        cap,
        colour(c.ink_900),
        Stroke::new(u, colour(tokens.pedal.chrome_edge)),
    );
    let angle = -SWEEP + 2.0 * SWEEP * travel;
    let way = vec2(angle.sin(), -angle.cos());
    painter.line_segment(
        [centre + way * cap * 0.35, centre + way * cap * 0.9],
        Stroke::new(2.0 * u, colour(c.milk_50)),
    );
    let name = param.descriptor.name;
    if legend {
        let below = pos2(centre.x, body.bottom() + (LEGEND_GAP + LEGEND / 2.0) * u);
        painter.text(
            below,
            Align2::CENTER_CENTER,
            name,
            FontId::new(LEGEND_TYPE * u, FontFamily::Proportional),
            ink,
        );
    }
    let shown = body.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let id = Id::unique(("pedal knob", param.block, name));
    let r = ui.interact(shown, id, Sense::drag() | Sense::focusable_noninteractive());
    r.widget_info(|| WidgetInfo::slider(true, value, name));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_value(target.reads(project, value));
    });
    steer(ui, &r, target, f64::from(travel), Sideways::Upright, asks);
    ring(ui, &r, tokens);
    asks.controls.push(Control {
        owner: r.id.value(),
        rect: shown,
        policy: confu_surface::Policy::Newest,
        per_point: [0.0, -1.0 / f64::from(TURN * u)],
        target,
        swipes: false,
    });
}

/// A ring round a round control that has the keyboard's focus.
fn ring(ui: &Ui, r: &Response, tokens: &Tokens) {
    if r.has_focus() {
        let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
        let rect = r.rect;
        ui.painter()
            .circle_stroke(rect.center(), rect.width() / 2.0 + 2.0, stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use crate::mode::{Cx, Mode};
    use crate::seq::Focus;
    use confu_json::Value;
    use confu_session::Actor;
    use confu_song::{BlockId, Chain};
    use egui::accesskit;

    /// The rack's inside at a point a unit, tall enough for any pedal.
    const RACK: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 1200.0));
    /// How far a drawn box may stray from the first version's.
    const SLACK: f64 = 1.0;

    /// One pedal drawn at the rack's top left, a point a unit.
    struct One(BlockId);

    impl Mode for One {
        fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
            let project = cx.session.project();
            let block = (project.topology().blocks())
                .find(|b| b.id == self.0)
                .expect("the pedal is in the song");
            let face = face(block.module).expect("a face");
            show(
                ui,
                (rect.min, 1.0, rect),
                (project, &block, face),
                cx.tokens,
                asks,
            );
        }
    }

    /// An `[x, y, width, height]` box.
    fn sides(v: &Value) -> [f64; 4] {
        let n: Vec<f64> = (v.as_array().expect("a box").iter())
            .map(|n| n.as_f64().expect("a number"))
            .collect();
        [n[0], n[1], n[2], n[3]]
    }

    /// `node`'s box from `origin`.
    fn drawn(node: &accesskit::Node, origin: accesskit::Point) -> [f64; 4] {
        let b = node.bounds().expect("a drawn control has bounds");
        [b.x0 - origin.x, b.y0 - origin.y, b.width(), b.height()]
    }

    #[test]
    fn pattern_d5_each_pedal_keeps_the_first_versions_knobs() {
        let text = include_str!("../../../tests/oracle/faces.json");
        let oracle = confu_json::parse(text).expect("the oracle reads");
        let pedals = (oracle.get("pedals").and_then(Value::as_array)).expect("pedals");
        assert_eq!(pedals.len(), FACES.len(), "a face for each pedal measured");
        for p in pedals {
            let module = (p.get("module").and_then(Value::as_str)).expect("a module");
            let face = face(module).unwrap_or_else(|| panic!("no face for {module}"));
            // On the track in focus, or the master's own limiter.
            let mut h = Harness::new();
            let focus = Focus::of(&h.session).expect("a track in focus");
            let topology = h.session.project().topology();
            let id = match module {
                "confu.limiter" => topology.limiter,
                _ => {
                    let id = h.session.project().fresh_ids().next().expect("a free id");
                    let block = Block {
                        id,
                        module: face.module,
                        bypass: false,
                        trails: false,
                        key: None,
                    };
                    let voice = (topology.voice(focus.track.target)).expect("a voice");
                    let chain = Chain::Voice(voice.instrument.id);
                    let edit = TopologyEdit::InsertBlock {
                        chain,
                        index: 0,
                        block,
                    };
                    (h.session
                        .apply(Actor::User, None, Command::Topology(edit), 0.0))
                    .expect("the pedal goes in");
                    id
                }
            };
            h.frame_in(&mut One(id), RACK, Vec::new());
            let name = descriptor(module).expect("a module").name;
            let find = |label: &str, role: accesskit::Role| {
                (h.nodes.iter())
                    .find(|(_, n)| n.role() == role && h.name(n).as_deref() == Some(label))
                    .map(|(_, n)| n)
                    .unwrap_or_else(|| panic!("{module}: no {role:?} named {label:?}"))
            };
            let pedal = find(name, accesskit::Role::Group);
            let bounds = pedal.bounds().expect("the pedal has bounds");
            let size = (p.get("size").and_then(Value::as_array)).expect("a size");
            assert!(
                (bounds.height() - size[1].as_f64().expect("a height")).abs() <= SLACK,
                "{module}: height {}",
                bounds.height()
            );
            let origin = bounds.origin();
            let mut measured = Vec::new();
            for k in (p.get("knobs").and_then(Value::as_array)).expect("knobs") {
                let label = (k.get("name").and_then(Value::as_str)).expect("a name");
                let body = sides(k.get("body").expect("a body"));
                measured.push((label.to_owned(), accesskit::Role::Slider, body));
            }
            if let Some(switch) = p.get("footswitch").filter(|v| v.as_array().is_some()) {
                let label = Text::Footswitch.with(name);
                measured.push((label, accesskit::Role::CheckBox, sides(switch)));
            }
            for (label, role, want) in measured {
                let got = drawn(find(&label, role), origin);
                let near = (got.iter().zip(want)).all(|(g, w)| (g - w).abs() <= SLACK);
                assert!(near, "{module} {label}: drawn {got:?}, legacy {want:?}");
            }
        }
    }
}
