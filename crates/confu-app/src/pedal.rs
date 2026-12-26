//! A pedal's face in the effects rack, laid out as the first version drew
//! it at the rack's width (`tests/oracle/faces.json` holds its measures):
//! the enclosure, a slot for its art, its name, its knobs, the LED and the
//! footswitch. A knob turns with a finger drawn up or down, and the arrow
//! keys; the footswitch switches the pedal off and on. Each art slot shows
//! a plain plate until the art is drawn.

use confu_song::{Block, Command, Project, Topology, TopologyEdit, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::Role;
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};

mod duck;
pub mod eq;
mod heads;
mod key;
mod lamps;
mod loudness;
pub mod missing;
pub(crate) mod screen;

use crate::action::Action;
use crate::asks::{Asks, pressed, steer};
use crate::caps::{self, Place};
use crate::control::{Control, Locks, Param, Sideways, Target};
use crate::mode::Cx;
use crate::trips;

/// A pedal's width, in the rack's units.
pub const WIDTH: f32 = 283.0;
/// From the enclosure's edge to its printed face.
const RIM: f32 = 5.5;
/// The enclosure's corners, and the one round corner at its bottom right.
const RADIUS: f32 = 9.0;
const FILLET: f32 = 32.0;
/// The name's decal and the kind's under it: their left, tops and
/// height, their text's inset and type size.
const TITLE_X: f32 = 14.0;
const TITLE_Y: [f32; 2] = [42.5, 63.0];
const DECAL: f32 = 17.5;
const DECAL_PAD: f32 = 7.0;
const TITLE_TYPE: f32 = 12.0;
/// The ON or OFF under the LED: its gap below the LED and its height.
const STATE_GAP: f32 = 4.0;
const STATE: f32 = 15.0;
/// The trails toggle's box, on the pedals that ring out.
const TRAILS: [f32; 4] = [14.0, 424.0, 56.5, 24.5];
/// The screws: their size, their inset, and the bottom right's extra.
const SCREW: f32 = 7.0;
const SCREW_INSET: f32 = 9.0;
const SCREW_BR: f32 = 5.5;
/// Each screw's slot, turned as the first version turned it, clockwise
/// from top left.
const SLOTS: [f32; 4] = [24.0, 62.0, 108.0, 151.0];
/// A knob's legend: below its body, its height and type size.
const LEGEND_GAP: f32 = 2.5;
const LEGEND: f32 = 23.0;
const LEGEND_TYPE: f32 = 11.0;
/// From a knob to the decal on its left.
const BESIDE: f32 = 5.5;
/// The footswitch's left and size, and the LED's size.
const SWITCH_X: f32 = 111.5;
const SWITCH: f32 = 60.0;
const LED: f32 = 17.5;
/// How far a finger goes to turn a knob through its whole travel.
pub(crate) const TURN: f32 = 240.0;
/// A knob's sweep either side of straight up, in radians.
pub(crate) const SWEEP: f32 = 2.356;

/// A pedal's face, in the rack's units from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Its module.
    pub module: &'static str,
    /// What it does, printed under its name.
    pub kind: Text,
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
    /// Or words on a decal to its left, where knobs stand in a column.
    pub beside: Option<&'static str>,
}

impl Knob {
    const fn new(param: &'static str, at: [f32; 2], size: f32, legend: bool) -> Self {
        Self {
            param,
            at,
            size,
            legend,
            beside: None,
        }
    }

    /// One in a column, its `words` on a decal to its left.
    const fn stacked(param: &'static str, at: [f32; 2], size: f32, words: &'static str) -> Self {
        Self {
            beside: Some(words),
            ..Self::new(param, at, size, false)
        }
    }
}

/// Each pedal's face.
pub const FACES: &[Face] = &[
    Face {
        module: "confu.delay",
        kind: Text::HouseDelay,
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
        kind: Text::HouseReverb,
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
        kind: Text::PerformanceFx,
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
        kind: Text::EightBandEq,
        height: 556.5,
        dark: true,
        led: [18.0, 477.0],
        footswitch: Some(464.5),
        knobs: eq::KNOBS[eq::FIRST],
    },
    Face {
        module: "confu.compressor",
        kind: Text::Compressor,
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
        kind: Text::TapeEcho,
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
        kind: Text::Saturator,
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
        kind: Text::Overdrive,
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
        kind: Text::Distortion,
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
        kind: Text::Fuzz,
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
        kind: Text::EnsembleChorus,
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
        kind: Text::Ducker,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("depth", [19.0, 142.5], 81.5, true),
            Knob::new("rate", [100.5, 142.5], 81.5, true),
            Knob::new("shape", [182.5, 142.5], 81.5, true),
            Knob::new("mix", [209.0, 387.0], 60.0, false),
        ],
    },
    Face {
        module: "confu.autopan",
        kind: Text::Autopan,
        height: 479.0,
        dark: false,
        led: [18.0, 399.5],
        footswitch: Some(387.0),
        knobs: &[
            Knob::new("rate", [14.0, 266.0], 70.5, true),
            Knob::new("depth", [78.5, 266.0], 70.5, true),
            Knob::new("width", [143.0, 266.0], 70.5, true),
            Knob::new("wave", [207.5, 266.0], 70.5, true),
        ],
    },
    Face {
        module: "confu.limiter",
        kind: Text::Limiter,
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

/// What `block`'s keys call it: its name, and its number from the second of
/// its kind in the chain on.
pub fn called(topology: &Topology, block: &Block) -> String {
    let name = descriptor(block.module).map_or(block.module, |d| d.name);
    let chain = topology.chain_of(block.id).and_then(|c| topology.chain(c));
    let before = (chain.unwrap_or_default().iter())
        .take_while(|b| b.id != block.id)
        .filter(|b| b.module == block.module)
        .count();
    match before {
        0 => name.to_owned(),
        n => format!("{name} {}", n + 1),
    }
}

/// Draws `block`'s pedal with its top left at `at`, `u` points a unit,
/// clipped to `clip`, its lamps in `light`; asks for the edits its knobs
/// and footswitch make.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, face): (&Cx, &Block, &Face),
    light: Rgba,
    asks: &mut Asks,
) {
    let (project, tokens) = (cx.session.project(), cx.tokens);
    let c = &tokens.colours;
    let place = |x: f32, y: f32| at + vec2(x, y) * u;
    let size = vec2(WIDTH, face.height) * u;
    let rect = Rect::from_min_size(at, size);
    let title = descriptor(block.module).map_or(block.module, |d| d.name);
    let name = &*called(project.topology(), block);
    let painter = ui.painter_at(clip);
    let (body, print, ink) = if face.dark {
        (c.ink_950, c.ink_800, c.milk_100)
    } else {
        (c.grey_400, tokens.pedal.paper, print_ink(tokens))
    };
    plate(&painter, rect, u, (body, print), tokens);
    let ink = colour(ink);
    let kind = face.kind.name();
    for (words, top) in [(title, TITLE_Y[0]), (kind, TITLE_Y[1])] {
        let at = place(TITLE_X, top);
        decal(
            &painter,
            (at, words.to_uppercase()),
            (u, TITLE_TYPE, DECAL),
            tokens,
        );
    }
    if !clip.intersects(rect) {
        return;
    }
    let group = crate::sliders::node(ui, rect.intersect(clip), name, (Role::Group, name));
    if face.footswitch.is_none() {
        let always = Text::LimiterLast.name();
        (ui.ctx()).accesskit_node_builder(group.unique_id(), |node| node.set_description(always));
    }
    for knob in face.knobs {
        let Some(param) = Param::of(project, block.id, knob.param) else {
            continue;
        };
        let body = Rect::from_min_size(
            place(knob.at[0], knob.at[1]),
            vec2(knob.size, knob.size) * u,
        );
        let param = param.within(cx.scene);
        // The knob in one place is one knob, whichever band it turns.
        let id = Id::unique(("pedal knob", block.id, knob.at.map(f32::to_bits)));
        turn(
            ui,
            (id, body, clip, u),
            (project, param, knob.legend.then_some(param.descriptor.name)),
            (ink, Cap(CAP, colour(c.ink_900), Place::Pedals), tokens),
            asks,
        );
        if let Some(words) = knob.beside {
            let words = words.to_owned();
            let drawn = painter.layout_no_wrap(words.clone(), font(LEGEND_TYPE * u), ink);
            let width = drawn.size().x + 2.0 * DECAL_PAD * u;
            let at = pos2(
                body.left() - BESIDE * u - width,
                body.center().y - LEGEND / 2.0 * u,
            );
            decal(&painter, (at, words), (u, LEGEND_TYPE, LEGEND), tokens);
        }
    }
    lamps::show(ui, (at, u, clip), (cx, block, name), light);
    if face.footswitch.is_none() {
        loudness::show(ui, (at, u, clip), cx, asks);
    }
    if block.module == confu_modules::echo::DESCRIPTOR.id {
        heads::show(ui, (at, u, clip), (cx, block, name), light, asks);
    }
    if block.module == confu_modules::ducker::DESCRIPTOR.id {
        duck::show(ui, (at, u, clip), (cx, block, name), light, asks);
    }
    let lit = !block.bypass;
    let led = Rect::from_min_size(place(face.led[0], face.led[1]), vec2(LED, LED) * u);
    let fault = cx.trips.of(block.id);
    let light = match fault {
        Some(lamp) => lamp.ink(tokens),
        None => colour(if lit { c.led_red } else { c.led_socket }),
    };
    painter.circle_filled(led.center(), LED / 2.0 * u, light);
    let state = match face.footswitch {
        None => Text::AlwaysOn,
        Some(_) if lit => Text::On,
        Some(_) => Text::Off,
    };
    let state = state.name().to_uppercase();
    let size = painter
        .layout_no_wrap(
            state.clone(),
            font(LEGEND_TYPE * u),
            colour(print_ink(tokens)),
        )
        .size();
    let under = pos2(
        led.center().x - size.x / 2.0 - DECAL_PAD / 2.0 * u,
        led.bottom() + STATE_GAP * u,
    );
    decal(&painter, (under, state), (u, LEGEND_TYPE, STATE), tokens);
    if confu_song::has_trails(block.module) {
        trails(
            ui,
            (place(TRAILS[0], TRAILS[1]), u, clip),
            (block, name),
            (ink, tokens),
            asks,
        );
    }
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
        let label = Text::OnSaid.with(name);
        r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, lit, &label));
        if let Some(said) = trips::said(fault.filter(|_| !lit)) {
            (ui.ctx()).accesskit_node_builder(r.id, |node| node.set_description(said));
        }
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

/// A pedal's enclosure in `body` with its printed face in `print`, screwed
/// down at the corners.
fn plate(painter: &Painter, rect: Rect, u: f32, (body, print): (Rgba, Rgba), tokens: &Tokens) {
    let corners = egui::CornerRadius {
        se: round(FILLET * u),
        ..egui::CornerRadius::same(round(RADIUS * u))
    };
    painter.rect_filled(rect, corners, colour(body));
    let inner = egui::CornerRadius {
        se: round((FILLET - RIM) * u),
        ..egui::CornerRadius::same(round((RADIUS - RIM) * u))
    };
    painter.rect_filled(rect.shrink(RIM * u), inner, colour(print));
    screws(painter, rect, u, tokens);
}

/// The face's type.
pub(crate) fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// The ink printed on paper and light metal: the same in both looks,
/// because it is printed.
pub(crate) const fn print_ink(tokens: &Tokens) -> Rgba {
    tokens.colours.ink_900
}

/// `words` on a paper decal `tall` units high with its top left at `at`,
/// in `size` type.
pub(crate) fn decal(
    painter: &Painter,
    (at, words): (Pos2, String),
    (u, size, tall): (f32, f32, f32),
    tokens: &Tokens,
) {
    let ink = colour(print_ink(tokens));
    let galley = painter.layout_no_wrap(words, font(size * u), ink);
    let rect = Rect::from_min_size(at, vec2(galley.size().x + 2.0 * DECAL_PAD * u, tall * u));
    let corner = round(5.0 * u);
    painter.rect_filled(
        rect.translate(vec2(0.0, 2.0 * u)),
        corner,
        Color32::from_black_alpha(51),
    );
    painter.rect_filled(rect, corner, colour(tokens.pedal.paper));
    let text = pos2(
        rect.left() + DECAL_PAD * u,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(text, galley, ink);
}

/// The four screws at the face's corners, the bottom right's in from the
/// round corner.
fn screws(painter: &Painter, rect: Rect, u: f32, tokens: &Tokens) {
    let near = (SCREW_INSET + SCREW / 2.0) * u;
    let far = near + SCREW_BR * u;
    let centres = [
        pos2(rect.left() + near, rect.top() + near),
        pos2(rect.right() - near, rect.top() + near),
        pos2(rect.left() + near, rect.bottom() - near),
        pos2(rect.right() - far, rect.bottom() - far),
    ];
    for (centre, turned) in centres.into_iter().zip(SLOTS) {
        screw(painter, (centre, SCREW * u, turned), u, tokens);
    }
}

/// A screw `across` points wide at `centre`, its slot `turned` degrees.
pub(crate) fn screw(
    painter: &Painter,
    (centre, across, turned): (Pos2, f32, f32),
    u: f32,
    tokens: &Tokens,
) {
    painter.circle(
        centre,
        across / 2.0,
        colour(tokens.pedal.nut),
        Stroke::new(0.5 * u, colour(tokens.pedal.chrome_edge)),
    );
    let slot = Stroke::new(u.max(1.0) * 1.2, colour(tokens.colours.ink_800));
    let way = vec2(turned.to_radians().cos(), turned.to_radians().sin()) * across * 0.31;
    painter.line_segment([centre - way, centre + way], slot);
}

/// The trails toggle at `at`: lit, a bypass lets the tail ring out.
fn trails(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (block, name): (&Block, &str),
    (ink, tokens): (Color32, &Tokens),
    asks: &mut Asks,
) {
    let rect = Rect::from_min_size(at, vec2(TRAILS[2], TRAILS[3]) * u);
    let on = block.trails;
    let painter = ui.painter_at(clip);
    let pill = round(rect.height() / 2.0);
    let edge = Stroke::new(u, colour(tokens.pedal.chrome_edge));
    if on {
        painter.rect_filled(rect, pill, colour(tokens.pedal.paper));
        painter.rect_stroke(
            rect.shrink(u),
            pill,
            Stroke::new(u, colour(tokens.colours.led_red)),
            egui::StrokeKind::Inside,
        );
    } else {
        painter.rect_stroke(rect, pill, edge, egui::StrokeKind::Inside);
    }
    let words = Text::Trails.name().to_uppercase();
    let faded = if on {
        colour(tokens.colours.ink)
    } else {
        ink.gamma_multiply(0.62)
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        words,
        font(10.0 * u),
        faded,
    );
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let r = ui.interact(shown, Id::unique(("trails", block.id)), Sense::click());
    let label = Text::TrailsOf.with(name);
    r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, on, &label));
    if pressed(ui, &r) {
        asks.actions
            .push(Action::Edit(Command::Topology(TopologyEdit::SetTrails {
                block: block.id,
                trails: !on,
            })));
    }
    ring(ui, &r, tokens);
}

/// A knob's cap: its share of the knob's width, its colour, and where it
/// is, for one put on it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cap(pub f32, pub Color32, pub Place);

/// A pedal knob's cap, inset a little over a tenth of the knob each side.
const CAP: f32 = 1.0 - 2.0 * 0.106;

/// A knob: its body, its cap with a pointer at its value, its `legend`
/// below, which reads the value while the knob is in use; the kernel turns
/// it with a finger drawn up or down.
pub(crate) fn turn(
    ui: &mut Ui,
    (id, body, clip, u): (Id, Rect, Rect, f32),
    (project, param, legend): (&Project, Param, Option<&str>),
    (ink, Cap(share, fill, place), tokens): (Color32, Cap, &Tokens),
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    let painter = ui.painter_at(clip);
    let target = Target::Param(param);
    let value = target.value(project);
    let travel = target.travel(project);
    let (reads, stands) = asks.curves.shown(&target, project);
    let centre = body.center();
    let radius = body.width() / 2.0;
    painter.circle_filled(centre, radius, Color32::from_black_alpha(46));
    let cap = radius * share;
    if !caps::wear(&painter, place, (centre, cap), stands as f32) {
        painter.circle(
            centre,
            cap,
            fill,
            Stroke::new(u, colour(tokens.pedal.chrome_edge)),
        );
        let angle = -SWEEP + 2.0 * SWEEP * stands as f32;
        let way = vec2(angle.sin(), -angle.cos());
        // The pointer is light on a dark cap and dark on a light one.
        let light = egui::Rgba::from(fill).intensity() < 0.5;
        let pointer = colour(if light { c.milk_50 } else { print_ink(tokens) });
        painter.line_segment(
            [centre + way * cap * 0.35, centre + way * cap * 0.9],
            Stroke::new(2.0 * u, pointer),
        );
    }
    asks.curves.mark(&painter, body, u, ink, &target);
    let name = param.descriptor.name;
    let shown = body.intersect(clip);
    if !shown.is_positive() {
        if let Some(legend) = legend {
            under(&painter, (body, legend), u, ink);
        }
        return;
    }
    let r = ui.interact(shown, id, Sense::drag() | Sense::focusable_noninteractive());
    r.widget_info(|| {
        if matches!(param.lock, Some(Locks::Step(_))) {
            WidgetInfo::slider(true, value, Text::StepLockOf.with(name))
        } else {
            WidgetInfo::slider(true, value, name)
        }
    });
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_value(target.reads(project, value));
        if let Some(said) = param.lock_said(project) {
            node.set_description(said);
        }
    });
    steer(ui, &r, target, travel, Sideways::Turns, asks);
    ring(ui, &r, tokens);
    let inverted = param.in_scene(project);
    if let Some(legend) = legend {
        let value = asks.reads(&r).then(|| target.reads(project, reads));
        let words = value.as_deref().unwrap_or(legend);
        legend_of(&painter, (body, words, inverted), u, (ink, tokens));
    }
    asks.controls.push(Control {
        owner: r.id.value(),
        rect: shown,
        policy: confu_surface::Policy::Newest,
        per_point: [0.0, -1.0 / f64::from(asks.turn.unwrap_or(TURN * u))],
        target,
        also: None,
        sideways: Sideways::Turns,
        resets: true,
        layer: r.layer_id,
    });
}

/// `words` as the legend of `body`: `inverted` on a pill of its own ink
/// while the held scene has a lock on it.
pub(crate) fn legend_of(
    painter: &Painter,
    (body, words, inverted): (Rect, &str, bool),
    u: f32,
    (ink, tokens): (Color32, &Tokens),
) {
    if !inverted {
        return under(painter, (body, words), u, ink);
    }
    let at = pos2(
        body.center().x,
        body.bottom() + (LEGEND_GAP + LEGEND / 2.0) * u,
    );
    self::inverted(painter, (at, words), u, (ink, tokens));
}

/// What reads on a fill of `ink`.
pub(crate) fn against(ink: Color32, tokens: &Tokens) -> Color32 {
    let light = egui::Rgba::from(ink).intensity() > 0.5;
    let c = &tokens.colours;
    colour(if light { c.ink_900 } else { c.milk_50 })
}

/// `words` centred at `at` on a pill of `ink`: locked in the held scene.
pub(crate) fn inverted(
    painter: &Painter,
    (at, words): (Pos2, &str),
    u: f32,
    (ink, tokens): (Color32, &Tokens),
) {
    let on = against(ink, tokens);
    let text = painter.layout_no_wrap(words.to_owned(), font(LEGEND_TYPE * u), on);
    let pill = Rect::from_center_size(at, text.size() + vec2(2.0 * DECAL_PAD, 1.0) * u);
    painter.rect_filled(pill, round(2.0 * u), ink);
    painter.galley(at - text.size() / 2.0, text, on);
}

/// `words` under `body`, as a knob's legend.
pub(crate) fn under(painter: &Painter, (body, words): (Rect, &str), u: f32, ink: Color32) {
    let below = pos2(
        body.center().x,
        body.bottom() + (LEGEND_GAP + LEGEND / 2.0) * u,
    );
    let font = font(LEGEND_TYPE * u);
    painter.text(below, Align2::CENTER_CENTER, words, font, ink);
}

/// A ring round a round control that has the keyboard's focus.
pub(crate) fn ring(ui: &Ui, r: &Response, tokens: &Tokens) {
    if r.has_focus() {
        let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
        let rect = r.rect;
        ui.painter()
            .circle_stroke(rect.center(), rect.width() / 2.0 + 2.0, stroke);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use crate::mode::{Cx, Mode};
    use crate::seq::Focus;
    use confu_json::Value;
    use confu_session::Actor;
    use confu_song::{BlockId, Chain};
    use confu_widgets::tokens::{STAGE, STUDIO};
    use egui::{Event, Modifiers, PointerButton, accesskit};

    /// The rack's inside at a point a unit, tall enough for any pedal.
    const RACK: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 1200.0));
    /// How far a drawn box may stray from the first version's.
    pub(crate) const SLACK: f64 = 1.0;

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
                (cx, &block, face),
                cx.tokens.colours.led,
                asks,
            );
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
    fn pattern_d5_each_pedal_keeps_the_first_versions_controls() {
        let text = include_str!("../../../tests/oracle/faces.json");
        let oracle = confu_json::parse(text).expect("the oracle reads");
        let pedals = (oracle.get("pedals").and_then(Value::as_array)).expect("pedals");
        // The first version had no autopan.
        let since = ["confu.autopan"];
        let kept = FACES.iter().filter(|f| !since.contains(&f.module));
        assert_eq!(pedals.len(), kept.count(), "a face for each pedal measured");
        for p in pedals {
            let module = (p.get("module").and_then(Value::as_str)).expect("a module");
            let face = face(module).unwrap_or_else(|| panic!("no face for {module}"));
            // On the track in focus, or the master's own limiter.
            let mut h = Harness::new();
            let id = match module {
                "confu.limiter" => h.session.project().topology().limiter,
                _ => insert(&mut h, face.module),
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
                let label = Text::OnSaid.with(name);
                measured.push((label, accesskit::Role::CheckBox, sides(switch)));
            }
            if let Some(box_) = p.get("trails").filter(|v| v.as_array().is_some()) {
                let label = Text::TrailsOf.with(name);
                measured.push((label, accesskit::Role::CheckBox, sides(box_)));
            }
            for (label, role, want) in measured {
                let got = drawn(find(&label, role), origin);
                let near = (got.iter().zip(want)).all(|(g, w)| (g - w).abs() <= SLACK);
                assert!(near, "{module} {label}: drawn {got:?}, legacy {want:?}");
            }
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
}
