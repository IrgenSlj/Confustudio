//! The controls of a face drawn from its board, under a finger: keys, switches that
//! stay down, keys that light one of a row and hot cue pads, which light;
//! faders, switches and levers, which slide; knobs, which turn and light
//! their ring of dots. Each draws live over the
//! face as it stands, from the looks its board and control sheet give
//! it. Where they stand lives here, one set per product, kept while
//! another shows and never saved.

use std::sync::Arc;

use egui::emath::Rot2;
use egui::epaint::Shape;
use egui::{Context, Id, Pos2, Rangef, Rect, TextureHandle, Ui, Vec2, vec2};

use confu_widgets::board::{Board, Faces, Fill, Kind, Look, Placed, UNLIT};

use crate::app::Action;
use crate::mode::{Cx, Finger, Mode};
use crate::view::Asks;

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

/// The key that plays and pauses, and the switch of the wheel's vinyl
/// mode, in which a hand on top holds the record.
const PLAY: &str = "play";
const VINYL: &str = "jog_mode";

/// The knob that sets how heavy the wheel is, from 0, light, to 1.
const WEIGHT: &str = "jog_weight";

/// The controls a finger works on a board-drawn face, painted for one
/// place and zoom.
#[derive(Default)]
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
}

/// The wheel as drawn live, in app points.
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

    /// Whether `lamp`, a switch, is on in `states`.
    fn on(&self, lamp: Option<usize>, states: &[u8]) -> bool {
        lamp.is_some_and(
            |i| matches!(self.lamps[i].act, Act::Light { on, .. } if states.get(i) == Some(&on)),
        )
    }
}

/// A control that lights.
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
struct Slide {
    /// Where a finger takes it, in points.
    rect: Rect,
    travel: Travel,
    /// What moves, drawn where it starts: the cap, its line, its light.
    cap: Vec<Shape>,
    /// An unlit light drawn where the cap's light starts, for when the
    /// light goes.
    socket: Vec<Shape>,
}

/// A control that turns, its ring of dots lit from its first dot or, if
/// it is `bipolar`, from its top dot to where it points.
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
        let name = &board.controls[usize::from(kind.control)];
        if let Some(lamp) = lamp(board, &paint, kind, name) {
            match &**name {
                PLAY => live.play = Some(live.lamps.len()),
                VINYL => live.vinyl = Some(live.lamps.len()),
                _ => {}
            }
            live.lamps.push(lamp);
        } else if let Some(plan) = wheel::plan(board, kind) {
            live.jog = Some(Jog {
                rect: wheel::rect(&plan).translate(origin.to_vec2()),
                centre: plan.centre + origin.to_vec2(),
                top: plan.top,
                edge: plan.edge,
                ring: paint(&|i, _| plan.ring.binary_search(&i).is_ok()),
                period: plan.period,
            });
            live.turned.extend(plan.ring);
        } else if let Some(rig) = rig(board, kind, name) {
            let moved = |_, p: &Placed| p.state == 0 && rig.moved.binary_search(&p.item).is_ok();
            let socket = rig.socket.map_or_else(Vec::new, |(item, by)| {
                let mut shapes = paint(&|_, p| p.state == 0 && p.item == item);
                shapes.iter_mut().for_each(|s| s.translate(by));
                shapes
            });
            live.slides.push(Slide {
                rect: rig.rect,
                travel: rig.travel,
                cap: paint(&moved),
                socket,
            });
            live.moved.extend(rig.moved);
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
            if **name == *WEIGHT {
                live.weight = Some(live.knobs.len());
            }
            live.knobs.push(Knob {
                rect: dial.rect,
                centre: dial.centre,
                bipolar: dial.bipolar,
                start: dial.start,
                pointer: paint(&|i, _| dial.pointer.contains(&i)),
                dots: ring(dial.dot),
                off: dial.off.map_or_else(Vec::new, ring),
            });
            live.turned.extend(dial.hidden);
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
    live.moved.sort_unstable();
    live.turned.sort_unstable();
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
    drawn.sort_unstable();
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
    states.sort_unstable();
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
    moved.sort_unstable();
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

/// The board-drawn faces' controls: where they stand and the fingers on
/// them.
#[derive(Default)]
pub struct State {
    /// Each slot's lamps' states, set on first showing.
    states: [Vec<u8>; SLOTS],
    /// Each slot's slides' places, set on first showing.
    places: [Vec<f32>; SLOTS],
    /// Each slot's knobs' places, set on first showing.
    turns: [Vec<f32>; SLOTS],
    /// The slot shown last frame.
    shown: usize,
    /// Its controls, as last drawn.
    live: Arc<Live>,
    /// Each control's zone, lamps, slides then knobs, by owner.
    zones: Vec<u64>,
    /// The fingers on them.
    held: Vec<Held>,
    /// PL-1's wheel as it turns.
    spin: wheel::Spin,
    /// Where the face's corner stands: its controls are drawn and found
    /// from there.
    corner: Vec2,
}

/// Where controls keep their states: a place for each PL-1 deck, then
/// one for each width of the mixer (see [`Set::slot`](crate::product::Set::slot)).
const SLOTS: usize = 2 * crate::product::DECKS as usize;

/// Draws the controls in `slot` over their face as they stand, its corner
/// at `corner`, and asks for a zone each. None for a device whose controls
/// are not drawn here. `live` stands at the origin: the face moves without
/// being built again.
pub fn show(
    ui: &Ui,
    (slot, corner): (Option<usize>, Vec2),
    live: Arc<Live>,
    state: &mut State,
    asks: &mut Asks,
) {
    let Some(slot) = slot else {
        return;
    };
    state.corner = corner;
    if slot != state.shown {
        // Another device: fingers on the old one go.
        state.held.clear();
        state.spin = wheel::Spin::default();
        state.shown = slot;
    }
    state.live = live;
    let live = &*state.live;
    let values = &mut state.states[slot];
    if values.len() != live.lamps.len() {
        *values = live.lamps.iter().map(|l| l.start).collect();
    }
    let places = &mut state.places[slot];
    if places.len() != live.slides.len() {
        *places = live.slides.iter().map(|s| s.travel.start).collect();
    }
    let turns = &mut state.turns[slot];
    if turns.len() != live.knobs.len() {
        *turns = live.knobs.iter().map(|k| k.start).collect();
    }
    let painter = ui.painter();
    fn moved(shapes: &[Shape], by: Vec2) -> impl Iterator<Item = Shape> + '_ {
        shapes.iter().cloned().map(move |mut s| {
            s.translate(by);
            s
        })
    }
    for (i, lamp) in live.lamps.iter().enumerate() {
        let held =
            (state.held.iter()).any(|h| matches!(h.grip, Grip::Lamp { lamp, .. } if lamp == i));
        let (value, down) = match (held, lamp.act) {
            (true, Act::Key { pressed: Some(p) }) => (p, false),
            _ => (values[i], held),
        };
        if let Some((_, base, cap)) = lamp.looks.iter().find(|(s, ..)| *s == value) {
            painter.extend(base.iter().cloned());
            painter.extend(moved(cap, vec2(0.0, if down { PRESS } else { 0.0 })));
        }
    }
    for (slide, &t) in live.slides.iter().zip(places.iter()) {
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
        let owner = Id::unique(("face control", i)).value();
        state.zones.push(owner);
        asks.zones.push((owner, rect.translate(corner)));
    }
}

impl State {
    /// A deck left the set: its slot starts again at rest when next shown.
    pub fn forget(&mut self, slot: usize) {
        self.states[slot].clear();
        self.places[slot].clear();
        self.turns[slot].clear();
    }

    /// A finger lands on the lamp `lamp`: what it does to the states, and
    /// what they were before, for a cancel to put back.
    fn press(&mut self, lamp: usize) -> Vec<(usize, u8)> {
        let lamps = &self.live.lamps;
        let values = &mut self.states[self.shown];
        let mut before = vec![(lamp, values[lamp])];
        match lamps[lamp].act {
            Act::Key { .. } => {}
            Act::Light {
                off,
                on,
                row,
                stays,
            } => {
                let lit = values[lamp] == on && !stays;
                values[lamp] = if lit { off } else { on };
                if row.is_some() && !lit {
                    for (i, l) in lamps.iter().enumerate().filter(|&(i, _)| i != lamp) {
                        if let Act::Light { off, row: r, .. } = l.act
                            && r == row
                        {
                            before.push((i, values[i]));
                            values[i] = off;
                        }
                    }
                }
            }
            Act::Pad { empty, stored } => {
                if values[lamp] == empty {
                    values[lamp] = stored;
                }
            }
        }
        before
    }

    /// What `finger` does to the controls.
    fn touch(&mut self, finger: Finger) {
        let lamps = self.live.lamps.len();
        let slides = self.live.slides.len();
        let held = |s: &Self, hold| s.held.iter().position(|h| h.hold == hold);
        match finger {
            Finger::Down { hold, owner, at } => {
                let Some(n) = self.zones.iter().position(|&o| o == owner) else {
                    return;
                };
                let grip = if n < lamps {
                    let before = self.press(n);
                    Grip::Lamp { lamp: n, before }
                } else if n == lamps + slides + self.live.knobs.len() {
                    let Some(jog) = &self.live.jog else {
                        return;
                    };
                    let r = (at - jog.centre).length();
                    if r > jog.edge {
                        Grip::Let
                    } else {
                        let vinyl = self.live.on(self.live.vinyl, &self.states[self.shown]);
                        let touch = if r < jog.top && vinyl {
                            wheel::Touch::Hold
                        } else {
                            wheel::Touch::Nudge
                        };
                        self.spin.grab(hold, touch, wheel::bearing(jog.centre, at));
                        Grip::Jog
                    }
                } else if n >= lamps + slides {
                    // A newer finger takes the knob where it points.
                    let knob = n - lamps - slides;
                    for h in &mut self.held {
                        if matches!(h.grip, Grip::Knob { knob: k, .. } if k == knob) {
                            h.grip = Grip::Let;
                        }
                    }
                    let from = self.turns[self.shown][knob];
                    Grip::Knob {
                        knob,
                        at: at.y,
                        from,
                    }
                } else {
                    // A newer finger takes the slide where it stands.
                    let slide = n - lamps;
                    for h in &mut self.held {
                        if matches!(h.grip, Grip::Slide { slide: s, .. } if s == slide) {
                            h.grip = Grip::Let;
                        }
                    }
                    let Some(s) = self.live.slides.get(slide) else {
                        return;
                    };
                    let from = self.places[self.shown][slide];
                    let at = at[s.travel.axis];
                    Grip::Slide { slide, at, from }
                };
                self.held.push(Held { hold, grip });
            }
            Finger::Move { hold, at } => {
                let Some(h) = held(self, hold) else {
                    return;
                };
                match self.held[h].grip {
                    Grip::Slide {
                        slide,
                        at: landed,
                        from,
                    } => {
                        let t = &self.live.slides[slide].travel;
                        let to = t.settle(from + (at[t.axis] - landed) / t.span);
                        self.places[self.shown][slide] = to;
                    }
                    Grip::Knob {
                        knob,
                        at: landed,
                        from,
                    } => {
                        let k = &self.live.knobs[knob];
                        self.turns[self.shown][knob] = k.settle(from + (landed - at.y) / TURN);
                    }
                    Grip::Jog => {
                        if let Some(jog) = &self.live.jog {
                            self.spin.drag(hold, wheel::bearing(jog.centre, at));
                        }
                    }
                    Grip::Lamp { .. } | Grip::Let => {}
                }
            }
            Finger::Up { hold } => {
                self.spin.free(hold);
                self.held.retain(|h| h.hold != hold);
            }
            Finger::Cancel { hold } => {
                let Some(h) = held(self, hold) else {
                    return;
                };
                match self.held.remove(h).grip {
                    Grip::Lamp { before, .. } => {
                        for (i, v) in before {
                            self.states[self.shown][i] = v;
                        }
                    }
                    Grip::Slide { slide, from, .. } => self.places[self.shown][slide] = from,
                    Grip::Knob { knob, from, .. } => self.turns[self.shown][knob] = from,
                    Grip::Jog => self.spin.free(hold),
                    Grip::Let => {}
                }
            }
        }
    }
}

impl Mode for State {
    /// Drawn over its product's face by [`show`].
    fn show(&mut self, _cx: &Cx, _ui: &mut Ui, _rect: Rect, _asks: &mut Asks) {}

    fn owns(&self, owner: u64) -> bool {
        self.zones.contains(&owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.held.iter().any(|h| h.hold == hold)
    }

    fn finger(&mut self, _cx: &Cx, (finger, _): (Finger, f64), _out: &mut Vec<Action>) {
        // From the face's own origin, where its controls stand.
        let finger = match finger {
            Finger::Down { hold, owner, at } => Finger::Down {
                hold,
                owner,
                at: at - self.corner,
            },
            Finger::Move { hold, at } => Finger::Move {
                hold,
                at: at - self.corner,
            },
            other => other,
        };
        self.touch(finger);
    }

    fn idle(&self) -> bool {
        self.held.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::Product;

    /// A fader 100 points long, at the top.
    const FADER: Travel = Travel {
        axis: 1,
        span: 100.0,
        stops: 0,
        centre: false,
        start: 0.0,
    };

    /// A state showing lamps that do `acts`, each in its start state, and
    /// one fader, its zones' owners counted from 0.
    fn shown(acts: &[Act]) -> State {
        let lamps: Vec<Lamp> = (acts.iter())
            .map(|&act| Lamp {
                control: 0,
                rect: Rect::ZERO,
                act,
                start: 1,
                looks: Vec::new(),
            })
            .collect();
        let fader = Slide {
            rect: Rect::ZERO,
            travel: FADER,
            cap: Vec::new(),
            socket: Vec::new(),
        };
        let mut state = State {
            shown: 1,
            zones: (0..=lamps.len() as u64).collect(),
            ..State::default()
        };
        state.states[1] = vec![1; lamps.len()];
        state.places[1] = vec![0.0];
        state.live = Arc::new(Live {
            lamps,
            slides: vec![fader],
            ..Live::default()
        });
        state
    }

    const fn light(row: Option<u8>, stays: bool) -> Act {
        Act::Light {
            off: 1,
            on: 2,
            row,
            stays,
        }
    }

    #[test]
    fn a_key_lit_in_a_row_puts_the_others_out() {
        let mut state = shown(&[light(Some(1), false); 3]);
        state.press(0);
        state.press(1);
        assert_eq!(state.states[1], [1, 2, 1]);
        // Pressed again it goes out, and the row stays dark.
        state.press(1);
        assert_eq!(state.states[1], [1, 1, 1]);
    }

    #[test]
    fn a_radio_key_stays_lit_and_a_cancel_puts_the_row_back() {
        let mut state = shown(&[
            light(Some(0), true),
            light(Some(0), true),
            light(None, false),
        ]);
        state.touch(Finger::Down {
            hold: 1,
            owner: 0,
            at: Pos2::ZERO,
        });
        state.touch(Finger::Up { hold: 1 });
        state.touch(Finger::Down {
            hold: 2,
            owner: 1,
            at: Pos2::ZERO,
        });
        assert_eq!(state.states[1], [1, 2, 1]);
        state.touch(Finger::Cancel { hold: 2 });
        assert_eq!(state.states[1], [2, 1, 1]);
    }

    #[test]
    fn a_fader_follows_its_newest_finger_without_a_jump() {
        let mut state = shown(&[]);
        let at = |y| Pos2::new(0.0, y);
        state.touch(Finger::Down {
            hold: 1,
            owner: 0,
            at: at(500.0),
        });
        state.touch(Finger::Move {
            hold: 1,
            at: at(530.0),
        });
        assert!((state.places[1][0] - 0.3).abs() < 1e-6);
        // A second finger takes it where it stands; the first lets go.
        state.touch(Finger::Down {
            hold: 2,
            owner: 0,
            at: at(0.0),
        });
        state.touch(Finger::Move {
            hold: 1,
            at: at(600.0),
        });
        state.touch(Finger::Move {
            hold: 2,
            at: at(10.0),
        });
        assert!((state.places[1][0] - 0.4).abs() < 1e-6);
        state.touch(Finger::Cancel { hold: 2 });
        assert!((state.places[1][0] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_switch_clicks_into_its_places_and_a_tempo_fader_into_its_centre() {
        let switch = Travel { stops: 3, ..FADER };
        assert_eq!(switch.settle(0.3), 0.5);
        assert_eq!(switch.settle(0.2), 0.0);
        let tempo = Travel {
            centre: true,
            ..FADER
        };
        assert_eq!(tempo.settle(0.53), 0.5);
        assert_eq!(tempo.settle(0.56), 0.56);
    }

    #[test]
    fn every_slide_finds_its_cap_and_starts_where_it_is_drawn() {
        let find = |product, name: &str| {
            let board = crate::product::board(product, false).unwrap();
            let kind = board.kind(board.control(name).unwrap()).unwrap();
            rig(&board, kind, name).unwrap()
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        // The channel fader: its cap, the cap's line, the slot's travel.
        let fader = find(Product::Mx1(4), "ch1_fader");
        assert_eq!(fader.moved.len(), 2);
        assert!(near(fader.travel.span, 275.05) && fader.travel.axis == 1);
        // The assign switch at A carries its light; phones sits at stereo.
        let assign = find(Product::Mx1(4), "ch1_assign");
        assert!(near(assign.travel.start, 0.0) && assign.moved.len() == 3);
        assert!(near(find(Product::Mx1(4), "phones_mono").travel.start, 1.0));
        // The direction lever at forward leaves a socket where its light was.
        let lever = find(Product::Pl1, "direction");
        assert!(near(lever.travel.start, 0.5) && near(lever.travel.span, 56.0));
        assert!(lever.socket.is_some());
        for (product, n) in [(Product::Mx1(4), 15), (Product::Pl1, 2)] {
            let board = crate::product::board(product, false).unwrap();
            let kinds = board.kinds.iter();
            let rigs =
                kinds.filter_map(|k| rig(&board, k, &board.controls[usize::from(k.control)]));
            assert_eq!(rigs.count(), n, "{product:?}");
        }
    }

    #[test]
    fn every_light_of_the_mixer_lies_in_its_row() {
        let board = crate::product::board(Product::Mx1(4), false).unwrap();
        let act = |name: &str| {
            let kind = board.kind(board.control(name).unwrap()).unwrap();
            act(kind, name).unwrap().0
        };
        assert!(matches!(
            act("scfx_noise"),
            Act::Light {
                row: Some(1),
                stays: false,
                ..
            }
        ));
        assert!(matches!(
            act("bfx_echo"),
            Act::Light {
                row: Some(2),
                stays: true,
                ..
            }
        ));
        assert!(matches!(
            act("bfx_ch1"),
            Act::Light {
                row: Some(0),
                stays: true,
                ..
            }
        ));
        assert!(matches!(act("ch1_cue"), Act::Light { row: None, .. }));
    }
}

#[cfg(test)]
mod knobs {
    use super::*;
    use crate::product::Product;

    /// The knob `name` of `product` as drawn.
    fn find(product: Product, name: &str) -> Dial {
        let board = crate::product::board(product, false).unwrap();
        dial(&board, board.kind(board.control(name).unwrap()).unwrap()).unwrap()
    }

    /// As a knob that turns, without its looks.
    fn knob(d: &Dial) -> Knob {
        Knob {
            rect: d.rect,
            centre: d.centre,
            bipolar: d.bipolar,
            start: d.start,
            pointer: Vec::new(),
            dots: Vec::new(),
            off: Vec::new(),
        }
    }

    #[test]
    fn every_knob_points_where_its_dots_are_lit() {
        let board = crate::product::board(Product::Mx1(4), false).unwrap();
        let mut n = 0;
        for kind in &board.kinds {
            let name = &board.controls[usize::from(kind.control)];
            let Some(d) = dial(&board, kind) else {
                continue;
            };
            n += 1;
            // Its dots, the looks before its pointer's three.
            let drawn = d.hidden.len() - 3;
            assert_eq!(knob(&d).lit(d.start).count(), drawn, "{name}");
        }
        assert_eq!(n, 30);
        let trim = find(Product::Mx1(4), "ch1_trim");
        assert!(!trim.bipolar && (trim.start - 0.55).abs() < 0.01);
        for name in ["ch1_eq_hi", "ch1_filter", "master_filter"] {
            let d = find(Product::Mx1(4), name);
            assert!(d.bipolar && (d.start - 0.5).abs() < 0.01, "{name}");
        }
        assert!(!find(Product::Mx1(4), "mic_level").bipolar);
    }

    #[test]
    fn the_weight_knob_lights_its_ring_up_to_its_pointer() {
        let d = find(Product::Pl1, WEIGHT);
        assert!(!d.bipolar && d.hidden.len() == DOTS + 3);
        // It draws its dots unlit too, where the mixer's knobs draw none.
        assert!(d.off.is_some() && find(Product::Mx1(4), "ch1_trim").off.is_none());
        // The cap stands in the middle of its ring of dots.
        let board = crate::product::board(Product::Pl1, false).unwrap();
        let ring: Vec<f32> = (board.looks.iter())
            .filter(|p| (31..=51).contains(&p.item))
            .map(|p| p.bounds.center().distance(d.centre))
            .collect();
        let (lo, hi) = (ring.iter()).fold((f32::MAX, 0f32), |(l, h), &r| (l.min(r), h.max(r)));
        assert!(ring.len() == DOTS && hi - lo < 0.5, "{ring:?}");
        // Its pointer, drawn in its carrier's space, lies on its cap.
        for &i in &d.pointer {
            let r = match &board.looks[i].look {
                Look::Box(b) => b.rect,
                Look::Art(a) => a.icon.view,
                _ => unreachable!(),
            };
            assert!(r.center().distance(d.centre) < 30.0, "{r:?}");
        }
        let k = knob(&d);
        assert_eq!(k.settle(0.52), 0.52);
        assert_eq!(k.lit(0.5), 0..=10);
    }

    #[test]
    fn a_knob_turns_with_a_finger_up_and_a_bipolar_one_falls_into_its_centre() {
        let mut state = State {
            shown: 1,
            zones: vec![0, 1],
            ..State::default()
        };
        let trim = knob(&find(Product::Mx1(4), "ch1_trim"));
        let eq = knob(&find(Product::Mx1(4), "ch1_eq_hi"));
        state.turns[1] = vec![trim.start, eq.start];
        state.live = Arc::new(Live {
            knobs: vec![trim, eq],
            ..Live::default()
        });
        let at = |y| Pos2::new(0.0, y);
        state.touch(Finger::Down {
            hold: 1,
            owner: 0,
            at: at(100.0),
        });
        state.touch(Finger::Move {
            hold: 1,
            at: at(100.0 - TURN / 10.0),
        });
        assert!((state.turns[1][0] - 0.65).abs() < 1e-4);
        state.touch(Finger::Cancel { hold: 1 });
        assert!((state.turns[1][0] - 0.55).abs() < 0.01);
        state.touch(Finger::Down {
            hold: 2,
            owner: 1,
            at: at(100.0),
        });
        state.touch(Finger::Move {
            hold: 2,
            at: at(100.0 + TURN),
        });
        assert_eq!(state.turns[1][1], 0.0);
        assert_eq!(state.live.knobs[1].lit(0.0), 0..=10);
        state.touch(Finger::Move {
            hold: 2,
            at: at(103.0),
        });
        assert_eq!(state.turns[1][1], 0.5);
        state.touch(Finger::Up { hold: 2 });
        assert!(state.held.is_empty());
    }
}
