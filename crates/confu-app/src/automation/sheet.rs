//! What the sixteen pads show in the glass's place: the shapes a curve can
//! start from with what else can be done to it, or the controls, to draw a
//! curve for one, copy this one to it, or have the LFO move it.

use confu_song::automation::Breakpoint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::PathStroke;
use egui::{Id, Rect, Response, Sense, Ui, pos2, vec2};

use super::line::{Kind, LETS_GO, Later, Line, Shape};
use super::page::{Points, Tab, Track};
use super::range::Range;
use super::{Over, State};
use crate::action::Action;
use crate::asks::Asks;
use crate::control::Param;
use crate::mode::Cx;
use crate::pads::{COLUMNS, Grid};
use crate::seq::{self, Cap, PAD_SHADOW};
use crate::tile::{self, Says, Tile};
use crate::{pull, wheel};
use confu_widgets::paint::hang;

/// Between two pads, on the design's device.
const APART: f32 = 3.4;
/// The pads there are, and the one for a new LFO: the first page's last.
const PADS: usize = 16;
const LFO: usize = PADS - 1;
/// The room under the pads for the dots of their pages.
const DOTS: f32 = 13.0;
/// How much light a control with a curve gives its pad, and the picked one.
const DRAWN: f32 = 0.12;
/// A swipe this far, of the pads' width, turns the page.
const SWIPE: f32 = 0.12;
/// A shape's sign: its size, how far its middle stands over the pad's, its
/// line, and the spots it is read at.
const SIGN: (f32, f32) = (86.0, 34.0);
const SIGN_UP: f32 = 0.17;
const SIGN_LINE: f32 = 3.3;
const SPOTS: usize = 64;
/// The heights a random shape's sign has.
const DICE: u64 = 0x2545_f491;
/// How much further from its mean MORE takes a curve, and LESS.
const MORE: f64 = 1.25;
const LESS: f64 = 0.75;

/// What the pads show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sheet {
    Shapes,
    /// The controls, for a new curve.
    Add,
    /// The controls, for this curve again.
    Copy,
    /// The controls, for this LFO to move.
    Aim,
}

/// What can be done to a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Flip,
    Reverse,
    Faster,
    Slower,
    More,
    Less,
    Smooth,
    Tidy,
}

const SHAPES: [(Shape, Text); 8] = [
    (Shape::Rise, Text::ShapeRise),
    (Shape::Fall, Text::ShapeFall),
    (Shape::Hill, Text::ShapeHill),
    (Shape::Dip, Text::ShapeDip),
    (Shape::Wave, Text::ShapeWave),
    (Shape::Pulse, Text::ShapePulse),
    (Shape::Steps, Text::ShapeSteps),
    (Shape::Random, Text::ShapeRandom),
];

const CHANGES: [(Change, Text, &str); 8] = [
    (Change::Flip, Text::FlipLine, "FLIP"),
    (Change::Reverse, Text::ReverseLine, "REVERSE"),
    (Change::Faster, Text::FasterLine, "FASTER"),
    (Change::Slower, Text::SlowerLine, "SLOWER"),
    (Change::More, Text::MoreLine, "MORE"),
    (Change::Less, Text::LessLine, "LESS"),
    (Change::Smooth, Text::SmoothLine, "SMOOTH"),
    (Change::Tidy, Text::TidyLine, "TIDY"),
];

impl Change {
    /// The points of one stretch, changed.
    fn on(self, kind: Kind, points: &[Breakpoint]) -> Vec<Breakpoint> {
        match self {
            Self::Flip => kind.flipped(points),
            Self::Reverse => kind.reversed(points),
            Self::Faster => (kind.twice(points)).unwrap_or_else(|| points.to_vec()),
            Self::Slower => kind.half(points),
            Self::More => kind.spread(points, MORE),
            Self::Less => kind.spread(points, LESS),
            Self::Smooth => kind.smoothed(points),
            Self::Tidy => kind.tidied(points),
        }
    }
}

/// Draws the open sheet in `room`.
pub(super) fn show(
    ui: &Ui,
    room: Rect,
    (cx, track): (&Cx, &Track),
    tab: Tab,
    state: &mut State,
    asks: &mut Asks,
) {
    let Some((sheet, page)) = state.sheet else {
        return;
    };
    let id = Id::unique("automation pads");
    let board = ui.interact(room, id, Sense::DRAG);
    if sheet == Sheet::Shapes {
        return shapes(ui, &pads(room), (cx, track, tab), state, asks);
    }
    let mut all: Vec<_> = (track.targets(sheet == Sheet::Aim).into_iter())
        .map(Some)
        .collect();
    if sheet == Sheet::Add {
        all.resize(all.len().max(LFO), None);
        all.insert(LFO, None);
    }
    let last = all.len().div_ceil(PADS).max(1) - 1;
    let under = if last > 0 { DOTS * unit(room) } else { 0.0 };
    let grid = pads(room.with_max_y(room.bottom() - under));
    let page = (page as i32 + turned(ui, &board)).clamp(0, last as i32) as usize;
    state.sheet = Some((sheet, page));
    let from = page * PADS;
    let now = track.target(tab).map(|p| (p.block, p.descriptor.id));
    for at in 0..PADS {
        let Some(Some((part, param))) = all.get(from + at) else {
            let plus = sheet == Sheet::Add && from + at == LFO;
            let tile = if plus {
                new_lfo(track)
            } else {
                Tile::default()
            };
            let r = tile::show(ui, (&grid, at), tile, &mut state.faces, cx.tokens);
            if plus && r.clicked() {
                add_lfo(track, state, asks);
            }
            continue;
        };
        let control = (param.block, param.descriptor.id);
        let over = match tab {
            Tab::Lane(_, over) => over,
            Tab::Lfo(_) => Over::Pattern,
        };
        let new = Tab::Lane(control, over);
        let (name, part) = (Track::control_name(param), track.named(*part));
        let picked = now == Some(control);
        let drawn = track.has(new);
        let [word, under] = [name, &part].map(str::to_uppercase);
        let light = seq::light(track.focus.track, cx.tokens)[1];
        let tile = Tile {
            label: format!("{part} {name}"),
            on: Some(picked),
            enabled: sheet != Sheet::Copy || !picked,
            says: Says::Word(&word, Some(&under)),
            cap: match (picked, drawn) {
                (true, _) => tile::light(light, 1.0),
                (_, true) => tile::light(light, DRAWN),
                _ => Cap::default(),
            },
            ..Tile::default()
        };
        let r = tile::show(ui, (&grid, at), tile, &mut state.faces, cx.tokens);
        if r.clicked() {
            choose((sheet, tab, new), param, track, state, asks);
        }
    }
    if last > 0 {
        let r = ui.interact(board.rect, id.with("page"), Sense::hover());
        let said = Text::PageOf.with(format!("{} / {}", page + 1, last + 1));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
        dots(ui, room, (page, last + 1), cx.tokens);
    }
}

/// One of the design's points in `room`.
fn unit(room: Rect) -> f32 {
    room.width() / 814.8
}

/// The sixteen pads in `room`, as the design has them.
fn pads(room: Rect) -> Grid {
    let apart = APART * unit(room);
    let rows = PADS / COLUMNS;
    let wide = (room.width() - apart * (COLUMNS - 1) as f32) / COLUMNS as f32;
    let tall = (room.height() - apart * (rows - 1) as f32) / rows as f32;
    let slot = vec2(wide, tall + hang(&PAD_SHADOW));
    let at = |i: usize| {
        let (col, row) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
        room.min + vec2(col * (wide + apart), row * (tall + apart))
    };
    Grid {
        bar: Rect::NOTHING,
        pads: core::array::from_fn(|i| Rect::from_min_size(at(i), slot)),
        tray: Rect::NOTHING,
    }
}

/// The pages a swipe or the wheel turned.
fn turned(ui: &Ui, board: &Response) -> i32 {
    let far = board.rect.width() * SWIPE;
    let swipe = pull::of(ui, board).filter(|p| p.slides && p.state == pull::State::Dropped);
    let swipe = swipe.filter(|p| p.gone.x.abs() > far.max(p.gone.y.abs()));
    swipe.map_or(0, |p| if p.gone.x < 0.0 { 1 } else { -1 }) + wheel::pages(ui, board)
}

/// Which of the pages shows: dots in the space under the last row.
fn dots(ui: &Ui, room: Rect, (page, pages): (usize, usize), tokens: &Tokens) {
    let u = unit(room);
    let y = room.bottom() - DOTS * u / 2.0;
    let c = &tokens.colours;
    for i in 0..pages {
        let x = room.center().x + (i as f32 - (pages - 1) as f32 / 2.0) * 14.0 * u;
        let ink = colour(if i == page { c.led } else { c.grey_400 });
        ui.painter().circle_filled(pos2(x, y), 3.4 * u, ink);
    }
}

fn new_lfo<'a>(track: &Track) -> Tile<'a> {
    Tile {
        label: Text::AddLfo.name().to_owned(),
        enabled: track.add_lfo().is_some(),
        says: Says::Word("+ LFO", Some("A WAVE")),
        ..Tile::default()
    }
}

fn add_lfo(track: &Track, state: &mut State, asks: &mut Asks) {
    if let Some((tab, edit)) = track.add_lfo() {
        asks.actions.push(Action::Edit(edit));
        state.sheet = None;
        state.show_tab(Some(tab));
    }
}

/// A press on the control `param`, whose own curve is `new`.
fn choose(
    (sheet, tab, new): (Sheet, Tab, Tab),
    param: &Param,
    track: &Track,
    state: &mut State,
    asks: &mut Asks,
) {
    state.sheet = None;
    match (sheet, tab) {
        (Sheet::Aim, Tab::Lfo(lfo)) => {
            asks.actions.push(Action::Edit(track.aim(lfo, param)));
        }
        (Sheet::Copy, _) => {
            let (from, to) = (track.stretches(tab), track.stretches(new));
            let points = track.all(tab);
            let copied = from.iter().zip(&to).zip(&points).enumerate();
            let copied = copied.map(|(n, ((from, to), p))| (n, to.kind.taking(p, from.kind)));
            let edit = track.set(new, copied.collect());
            asks.actions.extend(edit.map(Action::Edit));
            state.show_tab(Some(new));
        }
        _ => state.show_tab(Some(new)),
    }
}

/// The shapes, and under them what can be done to the curve.
fn shapes(
    ui: &Ui,
    grid: &Grid,
    (cx, track, tab): (&Cx, &Track, Tab),
    state: &mut State,
    asks: &mut Asks,
) {
    let stretches = track.stretches(tab);
    let points = track.all(tab);
    let none = points.iter().all(Vec::is_empty);
    let mut set = |points: Points| {
        let edit = track.set(tab, points.into_iter().enumerate().collect());
        asks.actions.extend(edit.map(Action::Edit));
    };
    for (at, (shape, text)) in SHAPES.into_iter().enumerate() {
        let name = text.name().to_uppercase();
        let tile = Tile {
            label: text.name().to_owned(),
            enabled: true,
            says: Says::Low(&name),
            ..Tile::default()
        };
        let r = tile::show(ui, (grid, at), tile, &mut state.faces, cx.tokens);
        sign(ui, r.rect, shape, cx.tokens);
        if r.clicked() {
            // Once over the whole length: each section has its part.
            let seed = ui.input(|i| i.time.to_bits());
            state.sheet = None;
            if let Some(range) = state.range {
                let line = range.kind(&stretches).shape(shape, seed);
                set(range.laid(&stretches, &points, &line));
                continue;
            }
            let whole = whole(track, tab);
            let line = whole.shape(shape, seed);
            let part = stretches.iter().map(|s| match stretches.len() {
                1 => line.clone(),
                _ => whole.part(&line, s.from, s.from + s.kind.end),
            });
            set(part.collect());
        }
    }
    for (at, (change, text, word)) in CHANGES.into_iter().enumerate() {
        let tile = Tile {
            label: text.name().to_owned(),
            enabled: !none,
            says: Says::Word(word, None),
            ..Tile::default()
        };
        let at = (grid, SHAPES.len() + at);
        let r = tile::show(ui, at, tile, &mut state.faces, cx.tokens);
        if r.clicked() {
            set(changed(change, track, (tab, state.range), &points));
        }
    }
}

/// The kind of the whole curve, all its stretches in a row.
fn whole(track: &Track, tab: Tab) -> Kind {
    let stretches = track.stretches(tab);
    let end = stretches.iter().map(|s| s.kind.end).sum();
    let kind = stretches.first().map_or(super::line::WAVE, |s| s.kind);
    Kind { end, ..kind }
}

/// The curve with `change` in the range or, without one, everywhere: what
/// goes along the time goes over all of a song's sections, the rest over
/// each.
fn changed(
    change: Change,
    track: &Track,
    (tab, range): (Tab, Option<Range>),
    points: &Points,
) -> Points {
    let stretches = track.stretches(tab);
    if let Some(range) = range {
        let line = range.cut(&stretches, points);
        let line = change.on(range.kind(&stretches), &line);
        return range.laid(&stretches, points, &line);
    }
    let along = matches!(change, Change::Reverse | Change::Faster | Change::Slower);
    if stretches.len() == 1 || !along {
        let each = stretches
            .iter()
            .zip(points)
            .map(|(s, p)| match p.is_empty() {
                true => Vec::new(),
                false => change.on(s.kind, p),
            });
        return each.collect();
    }
    // A section with none lets the pattern go its own way.
    let mut joined = Vec::new();
    for (s, points) in stretches.iter().zip(points) {
        let own = if points.is_empty() {
            &[LETS_GO][..]
        } else {
            points
        };
        joined.extend(own.iter().map(|p| p.later(s.from)));
    }
    let whole = whole(track, tab);
    let line = change.on(whole, &joined);
    let part = stretches.iter().map(|s| {
        let part = whole.part(&line, s.from, s.from + s.kind.end);
        let rests = part.iter().all(super::line::rests);
        if rests { Vec::new() } else { part }
    });
    part.collect()
}

/// The sign of `shape` over its word.
fn sign(ui: &Ui, pad: Rect, shape: Shape, tokens: &Tokens) {
    let kind = Kind {
        cycle: false,
        stepped: false,
        end: 1.0,
        low: 0.0,
    };
    let unit = (pad.width() / 201.1).min(pad.height() / 114.5);
    let face = pad.with_max_y(pad.bottom() - hang(&PAD_SHADOW));
    let middle = face.center() - vec2(0.0, face.height() * SIGN_UP);
    let room = Rect::from_center_size(middle, vec2(SIGN.0, SIGN.1) * unit);
    let points = kind.shape(shape, DICE);
    let line = Line::of(&points, kind);
    let spots = (0..=SPOTS).filter_map(|i| {
        let at = i as f64 / SPOTS as f64;
        let height = line.read(at.min(0.999))? as f32;
        Some(pos2(
            room.left() + at as f32 * room.width(),
            room.bottom() - height * room.height(),
        ))
    });
    let ink = PathStroke::new(SIGN_LINE * unit, colour(tokens.colours.pad_ink));
    ui.painter().line(spots.collect(), ink);
}
