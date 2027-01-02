//! A pedal's face, laid out as [`faces`] says, short in the effects rack
//! and tall on the pads' place (`tests/oracle/faces.json` holds its
//! measures): its print in the enclosure, its name, its screens, its knobs,
//! the lamp and the footswitch, which switches the pedal off and on.

use std::collections::BTreeMap;

use confu_song::{Block, BlockId, Command, Topology, TopologyEdit, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::Role;
use egui::{Color32, Id, Pos2, Rect, Sense, Ui, WidgetInfo, vec2};

mod duck;
mod eq;
mod faces;
mod heads;
mod key;
mod lamps;
mod live;
mod loudness;
mod missing;
pub(crate) mod screen;

pub use faces::{FACES, Face, Form, TALL, face};
use faces::{Knob, Laid};
use key::Key;

use crate::action::Action;
use crate::asks::{Asks, pressed};
use crate::caps::Place;
use crate::control::Param;
use crate::fittings::knob::{Cap, Look, Make, ring, turn};
use crate::fittings::{ENDS, GLASS, INK, Name, Pen};
use crate::mode::Cx;
use crate::{prints, trips};

/// A pedal's width, in the rack's units.
pub const WIDTH: f32 = 283.0;
/// From the enclosure's edge to its printed face.
const RIM: f32 = 5.5;
/// The enclosure's corners, and the one round corner at its bottom right.
const RADIUS: f32 = 9.0;
const FILLET: f32 = 32.0;
/// Those two of the enclosure, and of its face inside the rim.
const OUTER: [f32; 2] = [RADIUS, FILLET];
const INNER: [f32; 2] = [4.5, 27.0];
/// The names' left, and how much larger the type is on the pads.
const TITLE_X: f32 = 14.0;
const LARGE: f32 = 1.18;
/// The ON or OFF under the lamp, from its middle.
const STATE: f32 = 12.5;
/// The trails key's left, width and height, and its type.
const TRAILS: [f32; 3] = [14.0, 56.5, 24.5];
const TRAILS_TYPE: f32 = 12.6;
/// The limiter's own name: its module's says what it does.
const LIMITER: &str = "FireFighter";
/// The screws: their radius, how far in their middles are, the bottom
/// right's from the round corner, and each slot's turn, clockwise from the
/// top left.
const SCREW: f32 = 3.5;
const SCREWS: [f32; 2] = [12.0, 17.5];
const SLOTS: [f32; 4] = [24.0, 62.0, 108.0, 151.0];
/// The footswitch's left and size, and the LED's size.
const SWITCH_X: f32 = 111.5;
const SWITCH: f32 = 60.0;
const LED: f32 = 17.5;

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

/// How tall `module`'s pedal is in a side panel, in units.
pub fn height(module: &str) -> f32 {
    face(module).map_or(missing::HEIGHT, |f| f.laid(Form::Short).height)
}

/// What one place keeps of the pedals it shows.
#[derive(Default)]
pub struct Pedals {
    /// The band each EQ's knobs turn, once one was touched.
    bands: BTreeMap<BlockId, usize>,
    /// The prints that move with the sound.
    live: live::Live,
}

impl Pedals {
    /// Draws `block`'s pedal in `form` with its top left at `at`, `u` points
    /// a unit, clipped to `clip`, its lamps in `light`; asks for the edits
    /// its controls make.
    pub fn pedal(
        &mut self,
        ui: &mut Ui,
        (at, u, clip): (Pos2, f32, Rect),
        (cx, block, form): (&Cx, &Block, Form),
        light: Rgba,
        asks: &mut Asks,
    ) {
        let topology = cx.session.project().topology();
        let place = (at, u, clip);
        let Some(face) = face(block.module) else {
            let tall = match form {
                Form::Short => missing::HEIGHT,
                Form::Tall => TALL,
            };
            return missing::show(ui, place, tall, (topology, block), cx.tokens);
        };
        if block.module != confu_modules::eq::DESCRIPTOR.id {
            let laid = face.laid(form);
            return show(ui, place, (cx, block, &laid), light, (&mut self.live, asks));
        }
        let band = self.bands.entry(block.id).or_insert(eq::FIRST);
        let laid = eq::turned(face, *band).laid(form);
        show(ui, place, (cx, block, &laid), light, (&mut self.live, asks));
        let place = (at + vec2(0.0, laid.screen.unwrap_or(0.0)) * u, u, clip);
        let name = called(topology, block);
        eq::show(ui, place, (cx, block, &name), colour(light), band, asks);
    }
}

/// Draws `block`'s pedal with its top left at `at`, `u` points a unit,
/// clipped to `clip`, its lamps in `light`; asks for the edits its knobs
/// and footswitch make.
fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, laid): (&Cx, &Block, &Laid),
    light: Rgba,
    (live, asks): (&mut live::Live, &mut Asks),
) {
    let (project, tokens) = (cx.session.project(), cx.tokens);
    let face = &laid.face;
    let place = |x: f32, y: f32| at + vec2(x, y) * u;
    let rect = Rect::from_min_size(at, vec2(WIDTH, laid.height) * u);
    let title = match block.module {
        "confu.limiter" => LIMITER,
        module => descriptor(module).map_or(module, |d| d.name),
    };
    let name = &*called(project.topology(), block);
    if !clip.intersects(rect) {
        return;
    }
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    let size = match laid.form {
        Form::Tall => "pads",
        Form::Short => "side",
    };
    let worn = prints::worn(ui.ctx());
    let ground = live::ground(block.module).filter(|_| worn);
    coat(pen, rect, ground.unwrap_or(face.coat), tokens);
    let spot = live::Spot {
        at,
        u,
        form: laid.form,
        height: laid.height,
    };
    if worn {
        live.under(ui, &painter, spot, (cx, block), asks);
    }
    let print = format!("{}-{size}{}", face.print, if worn { "" } else { "-bare" });
    let inner = (rect.shrink(RIM * u), pen.corners(INNER));
    prints::show(&painter, inner, (&print, prints::WHOLE));
    if worn {
        live.over(&painter, spot, (cx, block), asks);
    }
    screws(pen, rect);
    let (top, under) = laid.names;
    let under = under.map(|y| place(0.0, y).y);
    let scale = match laid.form {
        Form::Tall => LARGE,
        Form::Short => 1.0,
    };
    let titled = (place(TITLE_X, top), under, scale);
    pen.title(
        titled,
        [title, face.kind.name()],
        worn.then_some(face.plate.unwrap_or(face.coat)),
    );
    let group = crate::node::node(ui, rect.intersect(clip), name, (Role::Group, name));
    if laid.footswitch.is_none() {
        let always = Text::LimiterLast.name();
        (ui.ctx()).accesskit_node_builder(group.unique_id(), |node| node.set_description(always));
    }
    let light = colour(light);
    let look = Look {
        cap: Cap {
            make: Make::Pedal,
            fill: face.cap,
            ink: face.ink,
            place: Place::Pedals,
        },
        ink: INK,
        light,
    };
    if let Some(top) = laid.lamps {
        let at = (place(0.0, top), u, clip);
        match block.module {
            "confu.multiband" => {
                let over = [0, 1, 2].map(|n| laid.knobs[n].at[0] + laid.knobs[n].size / 2.0);
                lamps::bands(ui, at, (cx, block, name), over, light);
            }
            _ => lamps::show(ui, at, (cx, block, name), light),
        }
    }
    if let Some(top) = laid.screen {
        let at = (place(0.0, top), u, clip);
        match block.module {
            "confu.limiter" => loudness::show(ui, at, (cx, light), asks),
            "confu.echo" => heads::show(ui, at, (cx, block, name), face, asks),
            "confu.ducker" => duck::show(ui, at, (cx, block, name), light, asks),
            // The EQ's is shown by whoever keeps its band.
            _ => {}
        }
    }
    if let Some(top) = laid.trails {
        let at = (place(TRAILS[0], top), u, clip);
        trails(ui, at, (block, name), (face, tokens), asks);
    }
    let lit = !block.bypass;
    let fault = cx.trips.of(block.id);
    let state = match laid.footswitch {
        None => Text::AlwaysOn,
        Some(_) if lit => Text::On,
        Some(_) => Text::Off,
    };
    let led = place(laid.led[0] + LED / 2.0, laid.led[1] + LED / 2.0);
    let burns = lit.then_some(light);
    pen.lamp(led, fault.map(|lamp| lamp.ink(tokens)).or(burns));
    let state = state.name().to_uppercase();
    let name_of = |words, scale, near| Name {
        near,
        ..Name::new(words, None, scale)
    };
    let under = led + vec2(0.0, STATE * u);
    name_of(&state, scale, false).show(pen, under, (None, 0.0), false);
    if let Some(top) = laid.footswitch {
        let switch = Rect::from_min_size(place(SWITCH_X, top), vec2(SWITCH, SWITCH) * u);
        pen.foot(switch.center(), SWITCH);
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
    // Last, so a name under a knob lies over what is near it.
    for knob in &laid.knobs {
        let Some(param) = Param::of(project, block.id, knob.param) else {
            continue;
        };
        let body = vec2(knob.size, knob.size) * u;
        let body = Rect::from_min_size(place(knob.at[0], knob.at[1]), body);
        let param = param.within(cx.scene);
        // The knob in one place is one knob, whichever band it turns.
        let id = Id::unique(("pedal knob", block.id, knob.at.map(f32::to_bits)));
        let words = knob.words.unwrap_or(param.descriptor.name);
        let scale = if knob.near { 1.0 } else { scale };
        // A name ends before the pedal does.
        let middle = knob.at[0] + knob.size / 2.0;
        let room = 2.0 * (middle.min(WIDTH - middle) - RIM - EDGE) - ENDS * scale;
        let words = Name {
            room: Some(room),
            ..name_of(words, scale, knob.near)
        };
        let mut look = look;
        look.cap.fill = knob.cap.unwrap_or(face.cap);
        let what = (project, param, Some(&words));
        turn(ui, (id, body, clip, u), what, (&look, tokens), asks);
    }
}

/// The least between a name and the rim.
const EDGE: f32 = 1.5;

/// A pedal's enclosure over `rect` round its face in `fill`.
fn coat(pen: Pen<'_>, rect: Rect, fill: Color32, tokens: &Tokens) {
    pen.shell(rect, OUTER, tokens);
    let inner = rect.shrink(RIM * pen.u);
    pen.fill(inner, INNER, fill);
}

/// The four screws at the face's corners, the bottom right's in from the
/// round corner.
fn screws(pen: Pen<'_>, rect: Rect) {
    let [near, far] = SCREWS.map(|inset| inset * pen.u);
    let centres = [
        rect.left_top() + vec2(near, near),
        rect.right_top() + vec2(-near, near),
        rect.right_bottom() - vec2(far, far),
        rect.left_bottom() + vec2(near, -near),
    ];
    for (at, turned) in centres.into_iter().zip(SLOTS) {
        pen.screw(at, SCREW, turned);
    }
}

/// The trails key at `at`: lit, a bypass lets the tail ring out.
fn trails(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (block, name): (&Block, &str),
    (face, tokens): (&Face, &Tokens),
    asks: &mut Asks,
) {
    let rect = Rect::from_min_size(at, vec2(TRAILS[1], TRAILS[2]) * u);
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.fill(rect, [4.0, 9.0], GLASS);
    let key = Key {
        words: Text::Trails.name().to_owned(),
        label: Text::TrailsOf.with(name),
        on: block.trails,
        edit: Some(Command::Topology(TopologyEdit::SetTrails {
            block: block.id,
            trails: !block.trails,
        })),
    };
    let id = (Id::unique(("trails", block.id)), egui::Role::CheckBox);
    let look = ((face.keys(), INK), TRAILS_TYPE, tokens);
    key.show(ui, (rect, u, clip), 1.6, id, look, asks);
}

/// A pedal's corners, `u` points a unit.
pub(crate) fn corners(u: f32) -> egui::CornerRadius {
    egui::CornerRadius {
        se: round(FILLET * u),
        ..egui::CornerRadius::same(round(RADIUS * u))
    }
}

#[cfg(test)]
pub(crate) mod tests;
