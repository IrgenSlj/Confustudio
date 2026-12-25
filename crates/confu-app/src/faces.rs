//! The controls of a face drawn from its board, under a finger: keys, switches that
//! stay down, keys that light one of a row and hot cue pads, which light;
//! faders, switches and levers, which slide; digital sliders, whose
//! segments light as the screen's do; knobs, which turn and light their
//! ring of dots. Each draws live over the
//! face as it stands, from the looks its board and control sheet give
//! it. Where they stand lives here, one set per product, kept while
//! another shows and never saved.

use std::sync::Arc;

use egui::emath::Rot2;
use egui::epaint::Shape;
use egui::{Context, Id, Pos2, Rangef, Rect, TextureHandle, Ui, Vec2, vec2};

use confu_widgets::board::{Board, Faces, Fill, Kind, Look, Placed, UNLIT};
use confu_widgets::sort_few;
use confu_widgets::tokens::Tokens;

use crate::asks::Asks;
use crate::seq::mix;
use crate::sliders;

mod blend;
mod input;
mod semantic;
mod wheel;

/// How far a cap goes down under a finger, in points.
const PRESS: f32 = 2.0;

/// How near its centre a fader with a centre detent falls into it, in
/// points.
const DETENT: f32 = 5.0;

/// How far a finger goes up or down to turn a knob through its whole
/// sweep, in points, as on the groovebox's pedals.
const TURN: f32 = 240.0;

/// A knob's sweep each side of the top, in radians.
const SWEEP: f32 = 135.0 * std::f32::consts::PI / 180.0;

/// The dots round a knob.
const DOTS: usize = 21;

/// How wide a knob's dot is at most, in points.
const DOT: f32 = 10.0;

/// How much lighter a digital slider is at its top, as the lit keys round
/// it are at their middles.
const LIGHTER: f32 = 0.5;

/// The key that plays and pauses, and the switch of the wheel's vinyl
/// mode, in which a hand on top holds the record.
const PLAY: &str = "play";
const VINYL: &str = "jog_mode";

/// The knob that sets how heavy the wheel is, from 0, light, to 1.
const WEIGHT: &str = "jog_weight";

/// The controls a finger works on a board-drawn face, painted for one
/// place and zoom.
#[derive(Clone, Default)]
pub struct Live {
    lamps: Vec<Lamp>,
    slides: Vec<Slide>,
    knobs: Vec<Knob>,
    /// The paint list's items the slides move, in order.
    moved: Vec<u16>,
    /// The board's looks the knobs and the wheel turn or light, in order.
    turned: Vec<usize>,
    jog: Option<Jog>,
    /// The lamps of play and of the wheel's vinyl mode.
    play: Option<usize>,
    vinyl: Option<usize>,
    /// The knob that sets how heavy the wheel is.
    weight: Option<usize>,
    controls: Vec<semantic::Control>,
    blend: blend::Bindings,
}

/// The wheel as drawn live, in app points.
#[derive(Clone)]
struct Jog {
    rect: Rect,
    centre: Pos2,
    /// The radius inside which a finger is on top.
    top: f32,
    edge: f32,
    /// The grip ring, which turns, repeating every `period` radians.
    ring: Vec<Shape>,
    period: f32,
}

impl Live {
    /// Whether the look `p`, the board's look `i`, draws live, not on the
    /// face.
    pub fn hides(&self, i: usize, p: &Placed) -> bool {
        p.control
            .is_some_and(|c| self.lamps.iter().any(|l| l.control == c))
            || self.moved.binary_search(&p.item).is_ok()
            || self.turned.binary_search(&i).is_ok()
    }

    pub(crate) fn relabel(&mut self, fonts: &mut egui::epaint::text::FontsView<'_>) {
        let lamps = self
            .lamps
            .iter_mut()
            .flat_map(|lamp| &mut lamp.looks)
            .flat_map(|(_, base, cap)| base.iter_mut().chain(cap));
        let slides = self
            .slides
            .iter_mut()
            .flat_map(|slide| slide.cap.iter_mut().chain(&mut slide.socket));
        let knobs = self.knobs.iter_mut().flat_map(|knob| {
            knob.pointer
                .iter_mut()
                .chain(knob.dots.iter_mut().flatten())
                .chain(knob.off.iter_mut().flatten())
        });
        let jog = self.jog.iter_mut().flat_map(|jog| &mut jog.ring);
        for shape in lamps.chain(slides).chain(knobs).chain(jog) {
            relabel(shape, fonts);
        }
    }

    /// Whether `lamp`, a switch, is on in `states`.
    fn on(&self, lamp: Option<usize>, states: &[u8]) -> bool {
        lamp.is_some_and(
            |i| matches!(self.lamps[i].act, Act::Light { on, .. } if states.get(i) == Some(&on)),
        )
    }
}

pub(crate) fn relabel(shape: &mut Shape, fonts: &mut egui::epaint::text::FontsView<'_>) {
    if let Shape::Text(text) = shape {
        let galley = fonts.layout_job((*text.galley.job).clone());
        let turn = Rot2::from_angle(text.angle);
        text.pos += turn * ((text.galley.size() - galley.size()) / 2.0);
        text.galley = galley;
    }
}

/// A control that lights.
#[derive(Clone)]
struct Lamp {
    /// Its place in the board's controls.
    control: u16,
    /// Where a finger takes it, in points.
    rect: Rect,
    /// What a finger does to it.
    act: Act,
    /// The state it starts in, as [`Placed::state`].
    start: u8,
    /// Each state's shapes: the socket, which stays, and the cap, which
    /// goes down under a finger.
    looks: Vec<(u8, Vec<Shape>, Vec<Shape>)>,
}

/// What a finger does to a control that lights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// It goes down while held, into its own pressed state if it has one.
    Key { pressed: Option<u8> },
    /// It lights, or goes out when lit unless it `stays`. Lit in a `row`,
    /// it puts the others in the row out.
    Light {
        off: u8,
        on: u8,
        row: Option<u8>,
        stays: bool,
    },
    /// An empty pad stores; a stored one calls.
    Pad { empty: u8, stored: u8 },
}

/// How a control slides: a fader, a switch, a lever.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Travel {
    /// 0 when it slides across, 1 when up and down.
    axis: usize,
    /// How far its cap travels from one end to the other, in points.
    span: f32,
    /// Its places, if it clicks into them, or 0 for any place.
    stops: u8,
    /// Whether it falls into its centre, as a tempo fader does.
    centre: bool,
    /// Where it starts, from 0 at the top or left to 1.
    start: f32,
}

impl Travel {
    /// The place `t` comes to rest at.
    fn settle(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self.stops {
            0 if self.centre && (t - 0.5).abs() * self.span < DETENT => 0.5,
            0 | 1 => t,
            n => {
                let last = f32::from(n - 1);
                (t * last).round() / last
            }
        }
    }

    /// How far the cap stands from where it starts, at `t`.
    fn offset(&self, t: f32) -> Vec2 {
        let mut by = Vec2::ZERO;
        by[self.axis] = (t - self.start) * self.span;
        by
    }
}

/// A control whose cap slides along a rail.
#[derive(Clone)]
struct Slide {
    /// Where a finger takes it, in points.
    rect: Rect,
    travel: Travel,
    /// What moves, drawn where it starts: the cap, its line, its light.
    cap: Vec<Shape>,
    /// An unlit light drawn where the cap's light starts, for when the
    /// light goes.
    socket: Vec<Shape>,
    /// A digital slider's well, which it lights instead of moving a cap.
    well: Option<Rect>,
}

/// A control that turns, its ring of dots lit from its first dot or, if
/// it is `bipolar`, from its top dot to where it points.
#[derive(Clone)]
struct Knob {
    /// Where a finger takes it, in points.
    rect: Rect,
    /// What it turns about, in points.
    centre: Pos2,
    bipolar: bool,
    /// Where it starts, from 0 fully left to 1.
    start: f32,
    /// Its pointer, drawn where it starts.
    pointer: Vec<Shape>,
    /// Each dot lit, from the first.
    dots: Vec<Vec<Shape>>,
    /// Each dot unlit, if it draws them, or none.
    off: Vec<Vec<Shape>>,
}

impl Knob {
    /// The dots lit at `t`: those its pointer has reached, from where
    /// it lights.
    fn lit(&self, t: f32) -> std::ops::RangeInclusive<usize> {
        // A dot's width short of one, in steps, counts as reached.
        let at = t.clamp(0.0, 1.0) * (DOTS - 1) as f32;
        let mid = DOTS / 2;
        match self.bipolar {
            true if at < mid as f32 => ((at - 1e-3).ceil() as usize)..=mid,
            true => mid..=((at + 1e-3) as usize),
            false => 0..=((at + 1e-3) as usize),
        }
    }

    /// The place `t` comes to rest at: a bipolar knob falls into its
    /// centre.
    fn settle(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self.bipolar && (t - 0.5).abs() * TURN < DETENT {
            true => 0.5,
            false => t,
        }
    }

    /// How far its pointer has turned from where it starts, at `t`.
    fn turn(&self, t: f32) -> Rot2 {
        Rot2::from_angle((t - self.start) * 2.0 * SWEEP)
    }
}

/// Turns `shape` by `turn` about `centre`: the meshes and lines a board
/// draws.
fn turned(shape: &mut Shape, turn: Rot2, centre: Pos2) {
    match shape {
        Shape::Mesh(mesh) => Arc::make_mut(mesh).rotate(turn, centre),
        Shape::Path(path) => {
            for p in &mut path.points {
                *p = centre + turn * (*p - centre);
            }
        }
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|s| turned(s, turn, centre)),
        _ => {}
    }
}

/// The dot nearest `t`.
fn nearest(t: f32) -> usize {
    (t.clamp(0.0, 1.0) * (DOTS - 1) as f32).round() as usize
}

/// The controls of `board` a finger works, painted from `origin` at
/// `ppp` pixels a point with its ramps in `atlas`.
pub fn live(
    ctx: &Context,
    board: &Board,
    faces: &Faces,
    (origin, ppp, atlas): (Pos2, f32, &TextureHandle),
) -> Live {
    let at = (origin, ppp, atlas);
    let paint = |keep: &dyn Fn(usize, &Placed) -> bool| board.shapes(ctx, faces, at, keep);
    let mut live = Live::default();
    for kind in &board.kinds {
        use semantic::Binding;
        let name = &board.controls[usize::from(kind.control)];
        let (binding, rect) = if let Some(lamp) = lamp(board, &paint, kind, name) {
            let i = live.lamps.len();
            let rect = lamp.rect;
            match &**name {
                PLAY => live.play = Some(i),
                VINYL => live.vinyl = Some(i),
                "cue" => live.blend.cue_key = Some(i),
                "ch1_cue" => live.blend.channel_cue[0] = Some(i),
                "ch2_cue" => live.blend.channel_cue[1] = Some(i),
                _ => {}
            }
            live.lamps.push(lamp);
            (Binding::Lamp(i), rect)
        } else if let Some(plan) = wheel::plan(board, kind) {
            let rect = wheel::rect(&plan);
            live.jog = Some(Jog {
                rect: rect.translate(origin.to_vec2()),
                centre: plan.centre + origin.to_vec2(),
                top: plan.top,
                edge: plan.edge,
                ring: paint(&|i, _| plan.ring.binary_search(&i).is_ok()),
                period: plan.period,
            });
            live.turned.extend(plan.ring);
            (Binding::Jog, rect)
        } else if let Some(rig) = rig(board, kind, name) {
            let moved = |_, p: &Placed| p.state == 0 && rig.moved.binary_search(&p.item).is_ok();
            let socket = rig.socket.map_or_else(Vec::new, |(item, by)| {
                let mut shapes = paint(&|_, p| p.state == 0 && p.item == item);
                shapes.iter_mut().for_each(|s| s.translate(by));
                shapes
            });
            let i = live.slides.len();
            match &**name {
                "ch2_fader" => live.blend.fader = Some(i),
                "phones_mono" => live.blend.mode = Some(i),
                _ => {}
            }
            live.slides.push(Slide {
                rect: rig.rect,
                travel: rig.travel,
                cap: paint(&moved),
                socket,
                well: None,
            });
            live.moved.extend(rig.moved);
            (Binding::Slide(i), rig.rect)
        } else if let Some((well, travel, items)) = digital(board, kind) {
            let i = live.slides.len();
            live.slides.push(Slide {
                rect: well,
                travel,
                cap: Vec::new(),
                socket: Vec::new(),
                well: Some(well.translate(origin.to_vec2())),
            });
            live.moved.extend(items);
            (Binding::Slide(i), well)
        } else if let Some(dial) = dial(board, kind) {
            // One drawn dot, copied to every place round the knob.
            let ring = |(look, at): (usize, Pos2)| -> Vec<Vec<Shape>> {
                let dot = paint(&|j, _| j == look);
                (0..DOTS)
                    .map(|k| {
                        let mut copy = dot.clone();
                        copy.iter_mut()
                            .for_each(|s| s.translate(dial.place(k) - at));
                        copy
                    })
                    .collect()
            };
            let i = live.knobs.len();
            match &**name {
                WEIGHT => live.weight = Some(i),
                "phones_mixing" => live.blend.mix = Some(i),
                "phones_level" => live.blend.level = Some(i),
                _ => {}
            }
            live.knobs.push(Knob {
                rect: dial.rect,
                centre: dial.centre,
                bipolar: dial.bipolar || &**name == "phones_mixing",
                start: dial.start,
                pointer: paint(&|i, _| dial.pointer.contains(&i)),
                dots: ring(dial.dot),
                off: dial.off.map_or_else(Vec::new, ring),
            });
            live.turned.extend(dial.hidden);
            (Binding::Knob(i), dial.rect)
        } else {
            live.controls
                .extend(semantic::Control::readout(board, kind, name, origin));
            continue;
        };
        if let Some(control) =
            semantic::Control::new(name, binding, rect.translate(origin.to_vec2()))
        {
            live.controls.push(control);
        }
    }
    let shift = origin.to_vec2();
    for rect in (live.lamps.iter_mut().map(|l| &mut l.rect))
        .chain(live.slides.iter_mut().map(|s| &mut s.rect))
        .chain(live.knobs.iter_mut().map(|k| &mut k.rect))
    {
        *rect = rect.translate(shift);
    }
    for knob in &mut live.knobs {
        knob.centre += shift;
    }
    sort_few(&mut live.moved);
    sort_few(&mut live.turned);
    live
}

/// Where a knob lies on its board, in the board's points.
#[derive(Debug)]
struct Dial {
    rect: Rect,
    centre: Pos2,
    /// How far its dots stand from its centre.
    radius: f32,
    bipolar: bool,
    start: f32,
    /// The board's looks of its pointer.
    pointer: Vec<usize>,
    /// One lit dot's look, and its centre.
    dot: (usize, Pos2),
    /// One unlit dot's look and centre, if it draws its dots unlit too.
    off: Option<(usize, Pos2)>,
    /// The looks it draws live: its dots, then its pointer.
    hidden: Vec<usize>,
}

impl Dial {
    /// The centre of its dot `k`.
    fn place(&self, k: usize) -> Pos2 {
        let a = -SWEEP + 2.0 * SWEEP * k as f32 / (DOTS - 1) as f32;
        self.centre + self.radius * vec2(a.sin(), -a.cos())
    }
}

/// The control of `kind` as a knob, if it turns. Its body is its item of
/// most looks, a picture whose last line, with its round ends, is the
/// pointer; its small boxes are its lit dots and its largest other box,
/// if any, its cap. An endless knob starts where its dots are lit to:
/// those in the first dot's colour.
fn dial(board: &Board, kind: &Kind) -> Option<Dial> {
    if &*kind.kind != "knob" {
        return None;
    }
    let own: Vec<(usize, &Placed)> = (board.looks.iter().enumerate())
        .filter(|(_, p)| p.control == Some(kind.control) && p.state == 0)
        .collect();
    let looks_of = |item| own.iter().filter(|(_, p)| p.item == item).count();
    let body = (own.iter().map(|(_, p)| p.item)).max_by_key(|&i| looks_of(i))?;
    let looks: Vec<(usize, &Placed)> = (own.iter().copied())
        .filter(|(_, p)| p.item == body)
        .collect();
    let others = || (own.iter().copied()).filter(|(_, p)| p.item != body);
    let boxes = || others().filter(|(_, p)| matches!(p.look, Look::Box(_)));
    // A look's bounds are its item's; a box's own rect is its own.
    let rect_of = |p: &Placed| match &p.look {
        Look::Box(b) => Some(b.rect),
        _ => None,
    };
    let cap = boxes()
        .filter_map(|(_, p)| rect_of(p))
        .filter(|b| b.width() >= DOT)
        .max_by(|a, b| a.area().total_cmp(&b.area()));
    let centre = cap
        .or_else(|| (looks.iter().map(|(_, p)| p.bounds)).reduce(Rect::union))?
        .center();
    let [.., (line, l), (_, a), (_, b)] = looks[..] else {
        return None;
    };
    if !matches!(l.look, Look::Art(_)) {
        return None;
    }
    let (a, b) = (rect_of(a)?.center(), rect_of(b)?.center());
    let (inner, outer) = if a.distance(centre) < b.distance(centre) {
        (a, b)
    } else {
        (b, a)
    };
    let along = outer - inner;
    let start = (along.x.atan2(-along.y) + SWEEP) / (2.0 * SWEEP);
    let dots: Vec<(usize, &Placed)> = boxes().filter(|(_, p)| p.bounds.width() < DOT).collect();
    let &(dot, first) = dots.first()?;
    let dot_at = first.bounds.center();
    let radius = dot_at.distance(centre);
    let index = |at: Pos2| {
        let v = at - centre;
        nearest((v.x.atan2(-v.y) + SWEEP) / (2.0 * SWEEP))
    };
    // A dot is drawn lit when it wears the first dot's colour.
    let ink = |p: &Placed| match &p.look {
        Look::Box(b) => match b.fills.first() {
            Some(Fill::Solid(c)) => Some(*c),
            _ => None,
        },
        _ => None,
    };
    let (lit, unlit): (Vec<_>, Vec<_>) = dots.iter().partition(|(_, p)| ink(p) == ink(first));
    let mut drawn: Vec<usize> = (lit.iter())
        .map(|(_, p)| index(p.bounds.center()))
        .collect();
    let off = unlit.first().map(|&(i, p)| (i, p.bounds.center()));
    sort_few(&mut drawn);
    let bipolar = drawn.contains(&(DOTS / 2)) && !drawn.contains(&0);
    let rect = (own.iter().map(|(_, p)| p.bounds)).reduce(Rect::union)?;
    let pointer = vec![line, line + 1, line + 2];
    let hidden = (dots.iter().map(|&(i, _)| i))
        .chain(pointer.iter().copied())
        .collect();
    Some(Dial {
        rect: rect.union(Rect::from_center_size(
            centre,
            Vec2::splat(2.0 * radius + first.bounds.width()),
        )),
        centre,
        radius,
        bipolar,
        start: start.clamp(0.0, 1.0),
        pointer,
        dot: (dot, dot_at),
        off,
        hidden,
    })
}

/// Paints the looks a test keeps.
type Paint<'a> = dyn Fn(&dyn Fn(usize, &Placed) -> bool) -> Vec<Shape> + 'a;

/// The control of `kind` as a lamp, if it lights.
fn lamp(board: &Board, paint: &Paint, kind: &Kind, name: &str) -> Option<Lamp> {
    let (act, start) = act(kind, name)?;
    let own = || (board.looks.iter()).filter(|p| p.control == Some(kind.control));
    let rect = own().map(|p| p.bounds).reduce(Rect::union)?;
    let mut states = vec![start];
    match act {
        Act::Key { pressed } => states.extend(pressed),
        Act::Light { off, on, .. } => states.extend([off, on]),
        Act::Pad { empty, stored } => states.extend([empty, stored]),
    }
    sort_few(&mut states);
    states.dedup();
    let looks = (states.into_iter())
        .map(|state| {
            let socket = own().find(|p| p.state == state);
            let socket_only = |p: &Placed| socket.is_some_and(|s| std::ptr::eq(s, p));
            let base = paint(&|_, p| socket_only(p));
            let cap = paint(&|_, p| {
                p.control == Some(kind.control) && p.state == state && !socket_only(p)
            });
            (state, base, cap)
        })
        .collect();
    Some(Lamp {
        control: kind.control,
        rect,
        act,
        start,
        looks,
    })
}

/// Rows of keys of which one lights at a time, by control name, after
/// the sheet's own row of radio keys: the sound colour effects, which may
/// all be out, and the beat effects, of which one is always picked.
const ROWS: [(&[&str], bool); 2] = [
    (
        &["scfx_dub_echo", "scfx_sweep", "scfx_noise", "scfx_filter"],
        false,
    ),
    (
        &[
            "bfx_delay",
            "bfx_echo",
            "bfx_reverb",
            "bfx_trans",
            "bfx_flanger",
            "bfx_phaser",
        ],
        true,
    ),
];

/// What a finger does to the control `name` of `kind`, and the state it
/// starts in, for a control that lights.
fn act(kind: &Kind, name: &str) -> Option<(Act, u8)> {
    // The states as looks count them, from 1; 0 is as the board draws it.
    let named = |names: &[&str]| {
        (kind.states.iter().position(|s| names.contains(&&**s)))
            .and_then(|n| u8::try_from(n + 1).ok())
    };
    let start = kind.drawn.map_or(0, |n| n + 1);
    let unlit = named(&[UNLIT])?;
    let off = named(&["off", "open", "empty"]).unwrap_or(unlit);
    // A control drawn lit is on as drawn; else the sheet names its on.
    let on = match start {
        s if s != off => s,
        _ => named(&["on", "muted", "stored"]).unwrap_or(0),
    };
    let act = match &*kind.kind {
        // Play lights while the record plays, from stopped.
        "key" if name == PLAY => {
            let act = Act::Light {
                off,
                on,
                row: None,
                stays: false,
            };
            return Some((act, off));
        }
        "key" => Act::Key {
            pressed: named(&["pressed"]),
        },
        "toggle" | "radio" => {
            let row = ROWS.iter().position(|(names, _)| names.contains(&name));
            let radio = kind.kind.as_ref() == "radio";
            Act::Light {
                off,
                on,
                row: if radio {
                    Some(0)
                } else {
                    row.and_then(|r| u8::try_from(r + 1).ok())
                },
                stays: radio || row.is_some_and(|r| ROWS[r].1),
            }
        }
        "pad" => Act::Pad {
            empty: off,
            stored: on,
        },
        _ => return None,
    };
    Some((act, start))
}

/// How a control of `kind` named `name` slides, from its sheet's rules:
/// how far in from its frame's ends its cap stops, in points, its places,
/// and whether it falls into its centre. Faders run their slot's length.
fn stops(kind: &str, name: &str) -> Option<(f32, u8, bool)> {
    Some(match kind {
        "fader" => (0.0, 0, name == "tempo"),
        "xfader" => (0.0, 0, false),
        "switch3" => (12.0, 3, false),
        "lever3" => (14.0, 3, false),
        "slide3" => (16.0, if name == "phones_mono" { 2 } else { 3 }, false),
        _ => return None,
    })
}

/// Where a slide lies on its board, in the board's points.
#[derive(Debug)]
struct Rig {
    travel: Travel,
    /// Where a finger takes it.
    rect: Rect,
    /// The items that move, in order.
    moved: Vec<u16>,
    /// An unlit light to copy where the cap's light starts, and by how
    /// far.
    socket: Option<(u16, Vec2)>,
}

/// The control of `kind` as a slide, if it slides. Its rail is its
/// longest thin box; its cap, the largest box across the rail and shorter
/// than half of it, with what is drawn on the cap after it, and a light
/// in line with it beside the rail.
fn rig(board: &Board, kind: &Kind, name: &str) -> Option<Rig> {
    let (inset, stops, centre) = stops(&kind.kind, name)?;
    let own: Vec<&Placed> = (board.looks.iter())
        .filter(|p| p.control == Some(kind.control) && p.state == 0)
        .collect();
    let boxes = || (own.iter().copied()).filter(|p| matches!(p.look, Look::Box(_)));
    let long = |r: Rect| r.width().max(r.height());
    let short = |r: Rect| r.width().min(r.height());
    let by_area = |a: &&Placed, b: &&Placed| a.bounds.area().total_cmp(&b.bounds.area());
    let rail = boxes()
        .filter(|p| long(p.bounds) >= 10.0 * short(p.bounds))
        .max_by(|a, b| long(a.bounds).total_cmp(&long(b.bounds)))?;
    let axis = usize::from(rail.bounds.height() > rail.bounds.width());
    let along = |r: Rect| if axis == 1 { r.y_range() } else { r.x_range() };
    let across = |r: Rect| if axis == 1 { r.x_range() } else { r.y_range() };
    let line = along(rail.bounds);
    let cap = boxes()
        .filter(|p| {
            p.item != rail.item
                && p.bounds.intersects(rail.bounds)
                && along(p.bounds).span() < line.span() / 2.0
                && across(p.bounds).span() >= across(rail.bounds).span()
        })
        .max_by(by_area)?;
    let ends = match stops {
        0 => line,
        _ => {
            let frame = boxes()
                .filter(|p| {
                    p.item != rail.item
                        && p.bounds.contains_rect(rail.bounds)
                        && along(p.bounds).span() > line.span()
                })
                .min_by(by_area)?;
            let f = along(frame.bounds);
            Rangef::new(f.min + inset, f.max - inset)
        }
    };
    let middle = along(cap.bounds).center();
    let circle = |p: &Placed| {
        matches!(&p.look, Look::Box(b)
            if b.radii.iter().all(|&r| 2.0 * r >= short(b.rect) - 0.01))
    };
    let light = (own.iter().copied()).find(|p| {
        circle(p)
            && !p.bounds.intersects(cap.bounds)
            && (along(p.bounds).center() - middle).abs() < 0.75
    });
    let on_cap = cap.bounds.expand(0.5);
    let mut moved: Vec<u16> = (own.iter())
        .filter(|p| p.item == cap.item || (p.item > cap.item && on_cap.contains_rect(p.bounds)))
        .map(|p| p.item)
        .chain(light.map(|p| p.item))
        .collect();
    sort_few(&mut moved);
    moved.dedup();
    let socket = light.and_then(|l| {
        let other = (own.iter()).find(|p| {
            circle(p) && p.item != l.item && (p.bounds.size() - l.bounds.size()).length() < 0.1
        })?;
        Some((other.item, l.bounds.center() - other.bounds.center()))
    });
    let shift = |to: f32| {
        let mut by = Vec2::ZERO;
        by[axis] = to - middle;
        cap.bounds.translate(by)
    };
    let rect = (own.iter().map(|p| p.bounds))
        .chain([shift(ends.min), shift(ends.max)])
        .reduce(Rect::union)?;
    let travel = Travel {
        axis,
        span: ends.span(),
        stops,
        centre,
        start: ((middle - ends.min) / ends.span()).clamp(0.0, 1.0),
    };
    Some(Rig {
        travel,
        rect,
        moved,
        socket,
    })
}

/// The control of `kind` as a digital slider, if it is one: its well, how
/// it slides, and the items it draws live. The board draws the well, then
/// a bar in it from where it starts to its foot.
fn digital(board: &Board, kind: &Kind) -> Option<(Rect, Travel, [u16; 2])> {
    if &*kind.kind != "digital" {
        return None;
    }
    let mut own = (board.looks.iter()).filter(|p| p.control == Some(kind.control));
    let (well, bar) = (own.next()?, own.next()?);
    let travel = Travel {
        axis: 1,
        span: sliders::reach(well.bounds),
        stops: 0,
        centre: false,
        start: (bar.bounds.top() - well.bounds.top()) / well.bounds.height(),
    };
    Some((well.bounds, travel, [well.item, bar.item]))
}

/// A finger on a control.
#[derive(Clone, Debug)]
struct Held {
    hold: u64,
    grip: Grip,
}

/// What a finger holds.
#[derive(Clone, Debug)]
enum Grip {
    /// A lamp, and what the lamps were before it, for a cancel.
    Lamp {
        lamp: usize,
        before: Vec<(usize, u8)>,
    },
    /// A slide, from where the finger landed along it, and where the
    /// slide stood then.
    Slide { slide: usize, at: f32, from: f32 },
    /// A knob, from how high the finger landed, and where the knob
    /// pointed then.
    Knob { knob: usize, at: f32, from: f32 },
    /// The wheel, which keeps its hand in its spin.
    Jog,
    /// Nothing: a newer finger took its slide.
    Let,
}

/// The board-drawn faces on the bench, with an independent state and fingers
/// for every deck and mixer width.
#[derive(Default)]
pub struct State {
    slots: [Console; SLOTS],
    drawn: [bool; SLOTS],
    blend: Option<[usize; 2]>,
}

impl State {
    /// A deck left the set: its slot starts at rest when next shown.
    pub fn forget(&mut self, slot: usize) {
        self.slots[slot] = Console::default();
    }

    /// Starts a pass in which the view marks every face it draws.
    pub(crate) fn begin(&mut self) {
        self.drawn.fill(false);
    }

    /// Releases the zones of faces that left the view.
    pub(crate) fn end(&mut self) {
        for (face, drawn) in self.slots.iter_mut().zip(self.drawn) {
            if !drawn {
                face.hide();
            }
        }
    }
}

#[derive(Default)]
struct Console {
    values: Vec<u8>,
    places: Vec<f32>,
    turns: Vec<f32>,
    live: Arc<Live>,
    /// A zone for each control, lamps, slides, knobs, then the wheel.
    zones: Vec<u64>,
    held: Vec<Held>,
    /// Momentary keys activated by keyboard or assistive technology this frame.
    tapped: Vec<usize>,
    spin: wheel::Spin,
    blend_ready: bool,
    seek: bool,
    /// Where the controls stand, for fingers sent in screen points.
    corner: Vec2,
    /// As [`Asks::turn`]; none for [`TURN`].
    turn: Option<f32>,
}

const SLOTS: usize = 2 * crate::product::DECKS as usize;

/// Draws the controls in `slot` over their face as they stand, its corner
/// at `corner`, and asks for a zone each. None for a device whose controls
/// are not drawn here. `live` stands at the origin: the face moves without
/// being built again.
pub fn show(
    ui: &Ui,
    tokens: &Tokens,
    (slot, corner): (Option<usize>, Vec2),
    live: Arc<Live>,
    state: &mut State,
    asks: &mut Asks,
) {
    let Some(slot) = slot else {
        return;
    };
    state.drawn[slot] = true;
    let blend = state.blend.filter(|slots| slots.contains(&slot));
    let state = &mut state.slots[slot];
    state.corner = corner;
    state.turn = asks.turn;
    state.live = Arc::clone(&live);
    if state.values.len() != live.lamps.len() {
        state.values = live.lamps.iter().map(|l| l.start).collect();
    }
    if state.places.len() != live.slides.len() {
        state.places = live.slides.iter().map(|s| s.travel.start).collect();
    }
    if state.turns.len() != live.knobs.len() {
        state.turns = live.knobs.iter().map(|k| k.start).collect();
    }
    if let Some([incoming, _]) = blend {
        state.ready_for_blend(slot == incoming);
    }
    state.tapped.clear();
    semantic::show(ui, tokens, &live, (slot, state));
    let values = &state.values;
    let places = &state.places;
    let turns = &state.turns;
    let painter = ui.painter();
    fn moved(shapes: &[Shape], by: Vec2) -> impl Iterator<Item = Shape> + '_ {
        shapes.iter().cloned().map(move |mut s| {
            s.translate(by);
            s
        })
    }
    for (i, lamp) in live.lamps.iter().enumerate() {
        let held = state.lamp_down(i);
        let (value, down) = match (held, lamp.act) {
            (true, Act::Key { pressed: Some(p) }) => (p, false),
            _ => (values[i], held),
        };
        if let Some((_, base, cap)) = lamp.looks.iter().find(|(s, ..)| *s == value) {
            painter.extend(base.iter().cloned());
            painter.extend(moved(cap, vec2(0.0, if down { PRESS } else { 0.0 })));
        }
    }
    let c = &tokens.colours;
    let scale = [c.marine_led, mix(c.marine_led, c.milk_100, LIGHTER)];
    for (slide, &t) in live.slides.iter().zip(places.iter()) {
        if let Some(well) = slide.well {
            sliders::slider(painter, well, (1.0 - t, false), (scale, 1.0), tokens);
        }
        let by = slide.travel.offset(t);
        if by != Vec2::ZERO {
            painter.extend(slide.socket.iter().cloned());
        }
        painter.extend(moved(&slide.cap, by));
    }
    for (knob, &t) in live.knobs.iter().zip(turns.iter()) {
        let lit = knob.lit(t);
        for (k, off) in knob.off.iter().enumerate() {
            if !lit.contains(&k) {
                painter.extend(off.iter().cloned());
            }
        }
        for k in lit {
            painter.extend(knob.dots[k].iter().cloned());
        }
        let turn = knob.turn(t);
        painter.extend(knob.pointer.iter().cloned().map(|mut s| {
            if t != knob.start {
                turned(&mut s, turn, knob.centre);
            }
            s
        }));
    }
    if let Some(jog) = &live.jog {
        let weight = live.weight.map_or(0.5, |k| turns[k]);
        let dt = ui.input(|i| i.stable_dt);
        state.spin.step(dt, live.on(live.play, values), weight);
        // The ring repeats every period: turning it by what is left of
        // one draws it at any angle.
        let p = jog.period;
        let turn = state.spin.angle - p * (state.spin.angle / p).round();
        let turn = Rot2::from_angle(turn);
        painter.extend(jog.ring.iter().cloned().map(|mut s| {
            turned(&mut s, turn, jog.centre);
            s
        }));
        if state.spin.moving() {
            ui.ctx().request_repaint();
        }
    }
    let rects = (live.lamps.iter().map(|l| l.rect))
        .chain(live.slides.iter().map(|s| s.rect))
        .chain(live.knobs.iter().map(|k| k.rect))
        .chain(live.jog.as_ref().map(|j| j.rect));
    state.zones.clear();
    for (i, rect) in rects.enumerate() {
        let owner = Id::unique(("face control", slot, i)).value();
        state.zones.push(owner);
        asks.zones.push((owner, rect.translate(corner)));
    }
}

#[cfg(test)]
mod tests;
