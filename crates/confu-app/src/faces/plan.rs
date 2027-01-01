//! Reads a board's controls: which of its looks are a knob, a lamp or a
//! slide, where a finger takes it and how it travels.

use egui::epaint::Shape;
use egui::{Pos2, Rangef, Rect, Vec2, vec2};

use confu_widgets::board::{Board, Fill, Kind, Look, Placed, UNLIT};
use confu_widgets::sort_few;

use super::{Act, DOT, DOTS, Lamp, PLAY, SWEEP, Travel, nearest};
use crate::sliders;

/// Where a knob lies on its board, in the board's points.
#[derive(Debug)]
pub(super) struct Dial {
    pub(super) rect: Rect,
    pub(super) centre: Pos2,
    /// How far its dots stand from its centre.
    pub(super) radius: f32,
    pub(super) bipolar: bool,
    pub(super) start: f32,
    /// The board's looks of its pointer.
    pub(super) pointer: Vec<usize>,
    /// One lit dot's look, and its centre.
    pub(super) dot: (usize, Pos2),
    /// One unlit dot's look and centre, if it draws its dots unlit too.
    pub(super) off: Option<(usize, Pos2)>,
    /// The looks it draws live: its dots, then its pointer.
    pub(super) hidden: Vec<usize>,
}

impl Dial {
    /// The centre of its dot `k`.
    pub(super) fn place(&self, k: usize) -> Pos2 {
        let a = -SWEEP + 2.0 * SWEEP * k as f32 / (DOTS - 1) as f32;
        self.centre + self.radius * vec2(a.sin(), -a.cos())
    }
}

/// The control of `kind` as a knob, if it turns. Its body is its item of
/// most looks, a picture whose last line, with its round ends, is the
/// pointer; its small boxes are its lit dots and its largest other box,
/// if any, its cap. An endless knob starts where its dots are lit to:
/// those in the first dot's colour.
pub(super) fn dial(board: &Board, kind: &Kind) -> Option<Dial> {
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
pub(super) type Paint<'a> = dyn Fn(&dyn Fn(usize, &Placed) -> bool) -> Vec<Shape> + 'a;

/// The screen of `kind` as a key: it stays where it is under a finger, and
/// its number follows the deck.
fn screen(board: &Board, paint: &Paint, kind: &Kind) -> Option<Lamp> {
    let own = |p: &Placed| p.control == Some(kind.control) && p.state == 0;
    let rect = (board.looks.iter().filter(|p| own(p))).map(|p| p.bounds);
    let still = paint(&|_, p| {
        own(p)
            && super::prints::Print::of(&board.controls[usize::from(kind.control)], &p.look)
                .is_none()
    });
    Some(Lamp {
        control: kind.control,
        rect: rect.reduce(Rect::union)?,
        act: Act::Key { pressed: None },
        start: 0,
        looped: None,
        looks: vec![(0, still, Vec::new())],
    })
}

/// The control of `kind` as a lamp, if it lights.
pub(super) fn lamp(board: &Board, paint: &Paint, kind: &Kind, name: &str) -> Option<Lamp> {
    if name == "tempo_range" || super::source::channel(name).is_some() {
        return screen(board, paint, kind);
    }
    let (mut act, mut start) = act(kind, name)?;
    let waits = super::deck::waits(name);
    if waits || matches!(name, "sync" | "quantize" | "tempo_master") {
        // Dark: its off, as the board draws it.
        start = match act {
            Act::Light { off, .. } | Act::Pad { empty: off, .. } => off,
            _ => start,
        };
    }
    if waits {
        act = Act::Key { pressed: None };
    }
    let own = || (board.looks.iter()).filter(|p| p.control == Some(kind.control));
    let rect = own().map(|p| p.bounds).reduce(Rect::union)?;
    // A pad waits empty, and shows no time but its cue's.
    let (start, time) = match act {
        Act::Pad { empty, .. } => (empty, true),
        _ => (start, false),
    };
    // The strip's keys lie flush: plain, and lit under a finger. Those over
    // a loop are lit while it plays too.
    let named = |names: &[&str]| {
        let at = kind.states.iter().position(|s| names.contains(&&**s))?;
        u8::try_from(at + 1).ok()
    };
    let plain = named(&["plain"]);
    let lit = plain.and_then(|_| named(&["lit"]));
    if lit.is_some() {
        act = Act::Key { pressed: lit };
    }
    let looped = lit.filter(|_| name.contains("loop"));
    let start = plain.unwrap_or(start);
    let mut states = vec![start];
    states.extend(looped);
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
                p.control == Some(kind.control)
                    && p.state == state
                    && !socket_only(p)
                    && !(time && matches!(&p.look, Look::Text(t) if t.text.contains(':')))
            });
            (state, base, cap)
        })
        .collect();
    Some(Lamp {
        control: kind.control,
        rect,
        act,
        start,
        looped,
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
pub(super) fn act(kind: &Kind, name: &str) -> Option<(Act, u8)> {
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
        "slide3" => (16.0, 3, false),
        _ => return None,
    })
}

/// Where a slide lies on its board, in the board's points.
#[derive(Debug)]
pub(super) struct Rig {
    pub(super) travel: Travel,
    /// Where a finger takes it.
    pub(super) rect: Rect,
    /// The items that move, in order.
    pub(super) moved: Vec<u16>,
    /// An unlit light to copy where the cap's light starts, and by how
    /// far.
    pub(super) socket: Option<(u16, Vec2)>,
}

/// The control of `kind` as a slide, if it slides. Its rail is its
/// longest thin box; its cap, the largest box across the rail and shorter
/// than half of it, with what is drawn on the cap after it, and a light
/// in line with it beside the rail.
pub(super) fn rig(board: &Board, kind: &Kind, name: &str) -> Option<Rig> {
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
pub(super) fn digital(board: &Board, kind: &Kind) -> Option<(Rect, Travel, [u16; 2])> {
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
