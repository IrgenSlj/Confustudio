//! The controls on an instrument's face: its knobs, faders, keys and lamps,
//! printed as its [`Coat`] has them, or plain on a face without a print.

use confu_song::Project;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, Color32, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

use super::coat::Coat;
use super::{Item, Kind};
use crate::action::Action;
use crate::asks::{Asks, pressed, steer};
use crate::caps::Place;
use crate::control::{Control, Param, Sideways, Target};
use crate::fittings::knob::{Cap, Look, Make, ring, turn};
use crate::fittings::plain::{legend_of, print_ink};
use crate::fittings::{INK, Name, Pen, key, words as font};

/// A legend's height under a plain control, and its type.
pub const LEGEND: f32 = 23.0;
pub const LEGEND_TYPE: f32 = 11.0;
/// A plain cap's share of its knob.
const PLAIN: f32 = 0.66;
/// A name's baseline under the top of its plate.
const BASE: f32 = 10.8;
/// The type of keys.
const KEY_TYPE: f32 = 11.8;
/// From a lamp's room to its name.
const LAMP_NAME: f32 = 6.0;

/// How a face's controls look where they stand.
#[derive(Clone, Copy)]
pub struct Set<'a> {
    /// What the face wears, if it is printed.
    pub coat: Option<&'a Coat>,
    pub ink: Color32,
    /// The track's light.
    pub light: Color32,
    /// The scale of the names, and of the keys' and their names.
    pub scale: [f32; 2],
    /// How wide a name may be.
    pub room: f32,
    /// How far under its keys a name's baseline is.
    pub under: f32,
    pub tokens: &'a Tokens,
}

impl<'a> Set<'a> {
    /// A face without a print, in `ink`.
    pub fn plain(ink: Color32, tokens: &'a Tokens) -> Self {
        Self {
            coat: None,
            ink,
            light: ink,
            scale: [1.0; 2],
            room: f32::INFINITY,
            under: LEGEND,
            tokens,
        }
    }

    /// Its knobs, their plain caps in `fill` where it has no print.
    pub fn look(&self, fill: Color32) -> Look {
        let (make, [fill, ink]) = match self.coat {
            Some(coat) => (coat.make, coat.cap),
            None => (Make::Plain(PLAIN), [fill, self.ink]),
        };
        let cap = Cap {
            make,
            fill,
            ink,
            place: Place::Instruments,
        };
        Look {
            cap,
            ink: self.ink,
            light: self.light,
        }
    }

    fn name(&self, words: &'static str, scale: f32) -> Name<'static> {
        Name {
            room: Some(self.room),
            ..Name::new(words, Some(self.ink), scale)
        }
    }
}

/// Draws the control `item` over `rect`, its first key's if it has keys, and
/// asks for its edits.
pub fn show(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (project, param, item): (&Project, Param, &Item),
    set: &Set<'_>,
    asks: &mut Asks,
) {
    let called = item.name.unwrap_or(param.descriptor.name);
    let name = set.name(called, set.scale[0]);
    let place = (rect, clip, u);
    let of = (project, param);
    match item.kind {
        Kind::Knob => {
            let id = Id::unique(("knob", param.block, param.descriptor.name));
            let look = set.look(colour(set.tokens.pedal.strings_cap));
            turn(
                ui,
                (id, rect, clip, u),
                (project, param, Some(&name)),
                (&look, set.tokens),
                asks,
            );
        }
        Kind::Fader => fader(ui, place, of, (&name, set), asks),
        Kind::Lamp => lamp(ui, place, of, (&name, set), asks),
        Kind::Keys(across, gap) => {
            let apart = rect.size() + vec2(gap, gap) * u;
            let across = usize::from(across);
            let at = |n: usize| {
                let place = vec2((n % across) as f32, (n / across) as f32);
                rect.translate(place * apart)
            };
            let count = param.descriptor.labels.len();
            keys(
                ui,
                (&at, count, clip, u),
                (project, param, called),
                set,
                asks,
            );
        }
    }
}

/// A key for each setting of a stepped param, `count` of them where `at`
/// says, and its name `called` under them.
pub fn keys(
    ui: &mut Ui,
    (at, count, clip, u): (&dyn Fn(usize) -> Rect, usize, Rect, f32),
    (project, param, called): (&Project, Param, &'static str),
    set: &Set<'_>,
    asks: &mut Asks,
) {
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    let all = (0..count).map(at).fold(Rect::NOTHING, Rect::union);
    let target = Target::Param(param);
    let stands = asks.curves.shown(&target, project).0 - f64::from(param.descriptor.min);
    if set.coat.is_some() {
        key::bed(pen, all);
    }
    for (n, words) in param.descriptor.labels.iter().enumerate().take(count) {
        let on = (stands - n as f64).abs() < 0.5;
        let rect = at(n);
        match set.coat {
            Some(coat) => {
                let size = KEY_TYPE * set.scale[1];
                let lit = on.then(|| (coat.key(param.descriptor.id), INK));
                key::key(pen, (rect, coat.make), (words, size), lit);
            }
            None => plain(pen, rect, (on, words), set),
        }
        option(
            ui,
            (rect, clip, u),
            (project, param, n),
            (on, words),
            set,
            asks,
        );
    }
    let held = param.in_scene(project);
    if set.coat.is_some() {
        let name = set.name(called, set.scale[1]);
        let foot = all.center_bottom() + vec2(0.0, set.under - BASE * name.scale) * u;
        name.show(pen, foot, (None, 0.0), held);
    } else {
        let u = u * set.scale[0];
        legend_of(&painter, (all, called, held), u, (set.ink, set.tokens));
    }
    asks.curves.mark(&painter, all, u, set.ink, &target);
}

/// An upright fader over `rect`, its name under it.
fn fader(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (project, param): (&Project, Param),
    (name, set): (&Name<'_>, &Set<'_>),
    asks: &mut Asks,
) {
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    let target = Target::Param(param);
    let value = target.value(project);
    let travel = target.travel(project);
    let (reads, stands) = asks.curves.shown(&target, project);
    let line = set.coat.map_or(set.ink, |coat| coat.cap[1]);
    key::fader(pen, (rect, stands as f32), line, set.light);
    asks.curves.mark(&painter, rect, u, set.ink, &target);
    let write = |value: Option<&str>| {
        let foot = rect.center_bottom() + vec2(0.0, key::under(rect, u, name.scale) * u);
        name.show(pen, foot, (value, 0.0), param.in_scene(project));
    };
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return write(None);
    }
    let called = param.descriptor.name;
    let id = Id::unique(("face fader", param.block, called));
    let r = ui.interact(shown, id, Sense::drag() | Sense::focusable_noninteractive());
    r.widget_info(|| WidgetInfo::slider(true, value, called));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_value(target.reads(project, value));
    });
    steer(ui, &r, target, travel, Sideways::Scrolls, asks);
    focus(ui, &r, 4.0 * u, set.tokens);
    let value = asks.reads(&r).then(|| target.reads(project, reads));
    write(value.as_deref());
    asks.controls.push(Control {
        owner: r.id.value(),
        rect: shown,
        policy: confu_surface::Policy::Newest,
        per_point: [0.0, -1.0 / f64::from(key::run(rect, u).max(u))],
        target,
        also: None,
        sideways: Sideways::Scrolls,
        resets: true,
        layer: r.layer_id,
    });
}

/// The key for setting `n` of a stepped param, `on` or not: a press sets it.
fn option(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (project, param, n): (&Project, Param, usize),
    (on, words): (bool, &str),
    set: &Set<'_>,
    asks: &mut Asks,
) {
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let label = format!("{}: {words}", param.descriptor.name);
    let id = Id::unique(("face option", param.block, param.descriptor.id, n as u8));
    let r = ui.interact(shown, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &label));
    asks.curves.say(ui, &r, &Target::Param(param));
    if pressed(ui, &r) {
        let setting = f64::from(param.descriptor.min) + n as f64;
        asks.actions
            .push(Action::Edit(param.press(project, setting)));
    }
    focus(ui, &r, 6.0 * u, set.tokens);
}

/// A lamp: lit while its param is on; a press turns it over.
fn lamp(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (project, param): (&Project, Param),
    (name, set): (&Name<'_>, &Set<'_>),
    asks: &mut Asks,
) {
    let target = Target::Param(param);
    let (min, max) = target.range();
    let on = asks.curves.shown(&target, project).0 > min;
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.lamp(rect.center(), on.then_some(set.light));
    let foot = rect.center_bottom() + vec2(0.0, LAMP_NAME * u);
    name.show(pen, foot, (None, 0.0), param.in_scene(project));
    asks.curves.mark(&painter, rect, u, set.ink, &target);
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let called = param.descriptor.name;
    let id = Id::unique(("face lamp", param.block, called));
    let r = ui.interact(shown, id, Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, called));
    asks.curves.say(ui, &r, &target);
    if pressed(ui, &r) {
        let to = if on { min } else { max };
        asks.actions.push(Action::Edit(param.press(project, to)));
    }
    ring(ui, &r, set.tokens);
}

/// A key on a face without a print, lit when `on`.
fn plain(pen: Pen<'_>, rect: Rect, (on, words): (bool, &str), set: &Set<'_>) {
    let (painter, u, tokens) = (pen.painter, pen.u, set.tokens);
    let corner = round(6.0 * u);
    let body = rect.shrink(u);
    let ink = if on {
        painter.rect_filled(body, corner, colour(tokens.pedal.paper));
        let edge = Stroke::new(u, colour(tokens.colours.led_red));
        painter.rect_stroke(body.shrink(u), corner, edge, StrokeKind::Inside);
        colour(print_ink(tokens))
    } else {
        let edge = Stroke::new(u, colour(tokens.pedal.chrome_edge));
        painter.rect_stroke(body, corner, edge, StrokeKind::Inside);
        set.ink.gamma_multiply(0.7)
    };
    let size = font(LEGEND_TYPE * set.scale[1] * u);
    painter.text(rect.center(), Align2::CENTER_CENTER, words, size, ink);
}

/// A ring round a key or a fader that has the keyboard's focus.
fn focus(ui: &Ui, r: &Response, corner: f32, tokens: &Tokens) {
    if r.has_focus() {
        let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
        let rect = r.rect.expand(2.0);
        (ui.painter()).rect_stroke(rect, round(corner), stroke, StrokeKind::Outside);
    }
}
