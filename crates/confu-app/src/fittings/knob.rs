//! A knob: its cap by its make, the lights round it and the name under it.
//! The kernel turns it with a finger drawn up or down.

use confu_sdk::Curve;
use confu_song::Project;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::RectShape;
use egui::{Color32, CornerRadius, Id, Pos2, Rect, Response, Sense, Stroke, Ui, WidgetInfo, vec2};

use super::cell::Cell;
use super::plain::legend_of;
use super::{INK, MILK, Name, Pen, black, hex};
use crate::asks::{Asks, steer};
use crate::caps::{self, Place};
use crate::control::{Control, Locks, Param, Sideways, Target};

/// How far a finger goes to turn a knob through its whole travel.
pub const TURN: f32 = 240.0;
/// A knob's sweep either side of straight up, in radians.
pub const SWEEP: f32 = 2.356;
/// A cap's radius, and where the lights stand round it, as shares of the
/// knob's width.
const CAP: f32 = 0.355;
const LIGHTS: f32 = 0.43;
/// The lights of a knob without steps.
const COUNT: usize = 11;
/// A light no brighter than this is off.
const DARK: f32 = 0.12;
/// The dot of a light that is off on a knob that keeps quiet.
const QUIET: Color32 = hex(0x77_736f);

/// What a knob's cap is made of, and a face's keys and faders with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Make {
    /// A plain disc, this share of the knob wide, without lights: the
    /// instruments whose face is not printed.
    Plain(f32),
    /// A pedal's: its colour, with a bar across where it goes in steps.
    Pedal,
    /// Grey in two storeys, with a printed scale round it.
    Silver,
    /// Brass round an ivory top.
    Brass,
    /// Silver on a fluted black skirt.
    Fluted,
    /// Dark in two storeys, with a pointed cap where it goes in steps.
    Step,
}

impl Make {
    /// Whether the lights that are off are only small dots.
    pub const fn quiet(self) -> bool {
        matches!(self, Self::Fluted | Self::Step)
    }
}

/// A knob's cap, and where it is, for one a person puts on it.
#[derive(Clone, Copy, Debug)]
pub struct Cap {
    pub make: Make,
    pub fill: Color32,
    /// Its pointer.
    pub ink: Color32,
    pub place: Place,
}

/// How a knob looks: its cap, the ink of its face, and its lights'.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub cap: Cap,
    pub ink: Color32,
    pub light: Color32,
}

/// Where a knob's lights and pointer stand.
#[derive(Clone, Copy, Debug)]
struct Stand {
    travel: f32,
    /// Its settings, if it goes in steps.
    steps: usize,
    /// Where zero is, on a knob that goes both ways from it.
    zero: Option<f32>,
}

impl Stand {
    fn of(param: &Param, travel: f32) -> Self {
        let d = param.descriptor;
        let both = d.min < 0.0 && d.max > 0.0 && d.curve == Curve::Linear;
        Self {
            travel,
            steps: d.labels.len(),
            zero: (both && d.labels.is_empty()).then(|| -d.min / (d.max - d.min)),
        }
    }

    fn lights(&self) -> usize {
        match self.steps {
            0 => COUNT,
            steps => steps,
        }
    }

    /// How bright light `n` is.
    fn on(&self, n: usize) -> f32 {
        let last = (self.lights() - 1).max(1) as f32;
        let nearest = |share: f32| (share * last).round() as usize;
        let whole = |on: bool| f32::from(u8::from(on));
        if self.steps > 0 {
            return whole(nearest(self.travel) == n);
        }
        if let Some(zero) = self.zero {
            let (a, b) = (nearest(zero), nearest(self.travel));
            return whole((a.min(b)..=a.max(b)).contains(&n));
        }
        let first = if n == 0 { 1.0 } else { 0.5 };
        let on = (self.travel * last - n as f32 + first).clamp(0.0, 1.0);
        if on > DARK { on } else { 0.0 }
    }
}

/// The way out from a knob's middle at `share` of its travel.
fn way(share: f32) -> egui::Vec2 {
    let angle = SWEEP * (2.0 * share - 1.0);
    vec2(angle.sin(), -angle.cos())
}

/// The lights round a knob `across` points wide at `at`.
fn lights(pen: Pen<'_>, (at, across): (Pos2, f32), stand: &Stand, look: &Look) {
    let count = stand.lights();
    let last = (count - 1).max(1) as f32;
    if look.cap.make == Make::Silver {
        return scale(pen, (at, across), stand, look);
    }
    let r = (across / pen.u * 0.031).max(1.7);
    for n in 0..count {
        let place = at + way(n as f32 / last) * across * LIGHTS;
        match stand.on(n) {
            0.0 if look.cap.make.quiet() => pen.disc(place, r * 0.62, QUIET),
            on => pen.light(place, [r, r * 1.42], (look.light, on)),
        }
    }
}

/// A scale printed round a knob, its long lines the lights.
fn scale(pen: Pen<'_>, (at, across): (Pos2, f32), stand: &Stand, look: &Look) {
    let count = stand.lights();
    let last = (count - 1).max(1) as f32;
    let wide = (across * 0.019).max(1.3 * pen.u);
    let line = |share: f32, [from, to]: [f32; 2], wide: f32, ink| {
        let way = way(share) * across;
        (pen.painter).line_segment([at + way * from, at + way * to], Stroke::new(wide, ink));
    };
    for n in 0..count {
        let share = n as f32 / last;
        let long = [0.405, if n % 5 == 0 { 0.485 } else { 0.462 }];
        let on = stand.on(n);
        if on > 0.0 {
            line(
                share,
                long,
                wide * 3.4,
                look.light.gamma_multiply(0.32 * on),
            );
        }
        line(share, long, wide, look.ink);
        if on > 0.0 {
            line(share, long, wide * 1.75, look.light.gamma_multiply(on));
        }
        if n + 1 < count {
            let between = (n as f32 + 0.5) / last;
            line(between, [0.405, 0.435], wide * 0.7, look.ink);
        }
    }
}

/// A bar on a cap, turned to `angle`: from `from` points over the middle to
/// `to`, `wide` across.
fn bar(pen: Pen<'_>, at: Pos2, angle: f32, ([from, to], wide): ([f32; 2], f32), ink: Color32) {
    let rect = Rect::from_min_max(at + vec2(-wide / 2.0, -from), at + vec2(wide / 2.0, -to));
    let corner = CornerRadius::same((wide / 2.0).round() as u8);
    let bar = RectShape::filled(rect, corner, ink).with_angle_and_pivot(angle, at);
    pen.painter.add(bar);
}

/// A cap `across` points a knob's width at `at`, its pointer at `travel`.
fn cap(pen: Pen<'_>, (at, across): (Pos2, f32), stand: &Stand, cap: &Cap) {
    let angle = SWEEP * (2.0 * stand.travel - 1.0);
    let steps = stand.steps > 0;
    let place = (at, across);
    let (d, r) = (across, across * CAP);
    let u = pen.u;
    let down = |by: f32| at + vec2(0.0, d * by);
    let point = |reach: [f32; 2], wide: f32, ink| {
        bar(
            pen,
            at,
            angle,
            (reach.map(|share| share * r), d * wide),
            ink,
        );
    };
    match cap.make {
        Make::Plain(_) => {}
        Make::Pedal => {
            pen.disc(down(0.04), r / u, black(0.55));
            pen.disc(at, r / u, cap.fill);
            pen.part(Cell::Shade, place, 0.0);
            if steps {
                let long = r * 1.06;
                let wide = d * 0.2;
                let under = at + vec2(u, 1.4 * u);
                bar(pen, under, angle, ([long, -long], wide), black(0.4));
                bar(
                    pen,
                    at,
                    angle,
                    ([long, -long], wide),
                    cap.fill.lerp_to_gamma(MILK, 0.32),
                );
                let inside = 0.9 * u;
                let reach = [long - inside, inside - long];
                bar(pen, at, angle, (reach, wide - 2.0 * inside), cap.fill);
                bar(
                    pen,
                    at,
                    angle,
                    ([long * 0.88, long * 0.38], d * 0.044),
                    cap.ink,
                );
            } else {
                point([0.93, 0.38], 0.052, cap.ink);
            }
        }
        Make::Silver => {
            pen.disc(down(0.055), r * 1.055 / u, black(0.5));
            pen.disc(at, r * 1.05 / u, hex(0x2f_2f30));
            pen.disc(at, r * 0.96 / u, hex(0xe4_e4e2));
            pen.part(Cell::Silver, place, 0.0);
            point([0.97, 0.4], 0.034, hex(0x2f_2f30));
        }
        Make::Brass => {
            pen.disc(down(0.055), r * 1.055 / u, black(0.5));
            pen.disc(at, r * 1.05 / u, hex(0x8a_5a1c));
            pen.disc(at, r * 0.77 / u, cap.fill);
            pen.part(Cell::BrassSkirt, place, angle);
            pen.part(Cell::Brass, place, 0.0);
            point([0.72, 0.14], 0.045, INK);
        }
        Make::Fluted => {
            pen.disc(down(0.055), r * 1.055 / u, black(0.5));
            let (skirt, top, wide, short) = if steps {
                (Cell::LobedSkirt, Cell::Lobed, 1.12, 0.4)
            } else {
                (Cell::FlutedSkirt, Cell::Fluted, 1.06, 0.56)
            };
            pen.disc(at, r * (wide - 0.06) / u, hex(0x1d_1c1d));
            pen.disc(at, r * short / u, hex(0xcf_ceca));
            pen.part(skirt, place, angle);
            pen.part(top, place, 0.0);
            point([wide - 0.04, short + 0.05], 0.042, cap.ink);
        }
        Make::Step => {
            pen.disc(down(0.055), r * 1.055 / u, black(0.5));
            pen.disc(at, r * 1.04 / u, hex(0x1b_1a1c));
            pen.part(Cell::StepSkirt, place, angle);
            if steps {
                bar(pen, at, angle, ([r * 0.9, r * 0.3], d * 0.044), cap.ink);
                pen.part(Cell::Beak, place, angle);
            } else {
                pen.disc(at, r * 0.68 / u, hex(0x3b_3a3e));
                pen.part(Cell::Step, place, 0.0);
                point([1.0, 0.1], 0.05, cap.ink);
            }
        }
    }
}

/// A knob of a face whose caps are plain.
fn plain(pen: Pen<'_>, body: Rect, share: f32, (stands, look): (f32, &Look), tokens: &Tokens) {
    let (at, radius) = (body.center(), body.width() / 2.0);
    let c = &tokens.colours;
    pen.painter
        .circle_filled(at, radius, Color32::from_black_alpha(46));
    let r = radius * share;
    if caps::wear(pen.painter, look.cap.place, (at, r), stands) {
        return;
    }
    let fill = look.cap.fill;
    let edge = Stroke::new(pen.u, colour(tokens.pedal.chrome_edge));
    pen.painter.circle(at, r, fill, edge);
    // The pointer is light on a dark cap and dark on a light one.
    let light = egui::Rgba::from(fill).intensity() < 0.5;
    let pointer = if light { colour(c.milk_50) } else { INK };
    let way = way(stands);
    let line = [at + way * r * 0.35, at + way * r * 0.9];
    (pen.painter).line_segment(line, Stroke::new(2.0 * pen.u, pointer));
}

/// A knob: its body, its cap with a pointer at its value, its `name` below,
/// which reads the value while the knob is in use; the kernel turns it with
/// a finger drawn up or down.
pub fn turn(
    ui: &mut Ui,
    (id, body, clip, u): (Id, Rect, Rect, f32),
    (project, param, name): (&Project, Param, Option<&Name<'_>>),
    (look, tokens): (&Look, &Tokens),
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
    let place = (body.center(), body.width());
    let stands = stands as f32;
    if let Make::Plain(share) = look.cap.make {
        plain(pen, body, share, (stands, look), tokens);
    } else {
        let stand = Stand::of(&param, stands);
        lights(pen, place, &stand, look);
        let worn = (place.0, place.1 * CAP);
        if !caps::wear(&painter, look.cap.place, worn, stands) {
            cap(pen, place, &stand, &look.cap);
        }
    }
    asks.curves.mark(&painter, body, u, look.ink, &target);
    let held = param.in_scene(project);
    let write = |value: Option<&str>| {
        let Some(name) = name else { return };
        if let Make::Plain(_) = look.cap.make {
            let words = value.unwrap_or(name.words);
            return legend_of(&painter, (body, words, held), u, (look.ink, tokens));
        }
        name.show(
            pen,
            name.under(place, u),
            (value, body.width() * 0.42),
            held,
        );
    };
    let shown = body.intersect(clip);
    if !shown.is_positive() {
        return write(None);
    }
    let r = ui.interact(shown, id, Sense::drag() | Sense::focusable_noninteractive());
    let called = param.descriptor.name;
    r.widget_info(|| {
        if matches!(param.lock, Some(Locks::Step(_))) {
            WidgetInfo::slider(true, value, Text::StepLockOf.with(called))
        } else {
            WidgetInfo::slider(true, value, called)
        }
    });
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_value(target.reads(project, value));
        if let Some(said) = param.lock_said(project) {
            node.set_description(said);
        }
    });
    steer(ui, &r, target, travel, Sideways::Scrolls, asks);
    ring(ui, &r, tokens);
    let value = asks.reads(&r).then(|| target.reads(project, reads));
    write(value.as_deref());
    asks.controls.push(Control {
        owner: r.id.value(),
        rect: shown,
        policy: confu_surface::Policy::Newest,
        per_point: [0.0, -1.0 / f64::from(asks.turn.unwrap_or(TURN * u))],
        target,
        also: None,
        sideways: Sideways::Scrolls,
        resets: true,
        layer: r.layer_id,
    });
}

/// A ring round a round control that has the keyboard's focus.
pub fn ring(ui: &Ui, r: &Response, tokens: &Tokens) {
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

    fn lit(stand: Stand) -> Vec<f32> {
        (0..stand.lights()).map(|n| stand.on(n)).collect()
    }

    #[test]
    fn a_knob_lights_up_to_its_value_from_its_zero_or_only_its_step() {
        let stand = |travel, steps, zero| {
            lit(Stand {
                travel,
                steps,
                zero,
            })
        };
        assert_eq!(stand(0.0, 0, None)[..3], [1.0, 0.0, 0.0]);
        // The last light is half as bright, as the design draws it.
        let full = stand(1.0, 0, None);
        assert_eq!((&full[..10], full[10]), (&[1.0; 10][..], 0.5));
        assert_eq!(stand(0.2, 0, None)[..4], [1.0, 1.0, 0.5, 0.0]);
        assert_eq!(stand(1.0 / 3.0, 4, None), [0.0, 1.0, 0.0, 0.0]);
        let both = stand(0.3, 0, Some(0.5));
        assert_eq!(both[..7], [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0]);
    }
}
