//! The tools of the automation view: what the curves are over, what the
//! curve moves, what can be made of its line, the picked point's dials, and
//! an LFO's own.

use confu_sdk::Curve;
use confu_sdk::curve::{HOLD, REST};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::{Id, Painter, Rect, Stroke, Ui};
use std::cell::Cell;

use super::line::{Line, Wave};
use super::*;
use crate::bar::Look;
use crate::black;
use crate::control::Param;
use crate::dial::{self, Dial};

/// Points of drag that turn a dial of many places by one, and of a few.
const MANY: f32 = 2.0;
const FEW: f32 = 14.0;

/// The lengths of a wave the rate dial offers, in steps.
const RATES: [(f64, &str); 7] = [
    (1.0, "1/16"),
    (2.0, "1/8"),
    (4.0, "1/4"),
    (8.0, "1/2"),
    (16.0, "1 BAR"),
    (32.0, "2 BAR"),
    (64.0, "4 BAR"),
];

/// The page's track and the points of the curve on show.
type On<'a> = (&'a Track<'a>, &'a [Breakpoint]);

/// The steps between the places a point falls on, and what the dial says of
/// them.
const GRIDS: [&str; 5] = ["1/4", "1/2", "STEP", "BEAT", "BAR"];

pub(super) fn grid(track: &Track, grid: usize) -> (f64, &'static str) {
    let pages = track.pages();
    let beat = (1..pages.bar()).find(|&step| pages.beat(step).is_some());
    let steps = match grid {
        0 => STEP,
        1 => 0.5,
        2 => 1.0,
        3 => beat.unwrap_or(pages.bar()) as f64,
        _ => pages.bar() as f64,
    };
    (steps, GRIDS[grid.min(GRIDS.len() - 1)])
}

/// A ribbon cut into cells of one width, taken from the left: keys, which
/// touch, and screens.
struct Cells<'a> {
    painter: &'a Painter,
    look: &'a Look<'a>,
    wide: f32,
    left: f32,
    /// The cell before was a key; and the keys after one.
    key: bool,
    lined: Vec<Rect>,
}

impl<'a> Cells<'a> {
    fn of(ui: &'a Ui, row: Rect, many: usize, look: &'a Look<'a>) -> Self {
        black::ribbon(ui.painter(), row, look.tokens);
        Self {
            painter: ui.painter(),
            look,
            wide: row.width() / many as f32,
            left: row.left(),
            key: false,
            lined: Vec::new(),
        }
    }

    fn next(&mut self, many: usize) -> Rect {
        let left = self.left;
        self.left += many as f32 * self.wide;
        Rect::from_x_y_ranges(left..=self.left, self.look.ribbon.y_range())
    }

    /// The next key's place.
    fn key(&mut self) -> Rect {
        let rect = self.next(1);
        if std::mem::replace(&mut self.key, true) {
            self.lined.push(rect);
        }
        rect
    }

    /// Draws the lines between the keys, once they lie there.
    fn part(self) {
        black::parted(self.painter, &self.lined, self.look.tokens);
    }

    /// The next screen's, over `many` cells.
    fn glass(&mut self, many: usize) -> Rect {
        self.key = false;
        black::inset(self.next(many))
    }
}

/// Turns the page's own `dial`, no edit of the song: where to, if it was.
fn turned(ui: &Ui, at: (Rect, Id), dial: &Dial, look: &Look, asks: &mut Asks) -> Option<i32> {
    let to = Cell::new(None);
    let turn = |v: i32| {
        to.set(Some(v));
        None
    };
    dial::show(ui, at, dial, &turn, look, asks);
    to.get().filter(|_| to.get() != dial.value)
}

/// The dial that says what the curves are over: the pattern's loop, or a
/// section of the song.
pub(super) fn over(
    ui: &Ui,
    rect: Rect,
    track: &Track,
    state: &mut State,
    look: &Look,
    asks: &mut Asks,
) {
    let project = track.session.project();
    let song = project.song(track.session.selection().song());
    let rows = song.map_or(&[][..], |s| &s.rows);
    let named = |v: i32| {
        let row = v.checked_sub(1).and_then(|row| rows.get(row as usize));
        let pattern = row.map_or(track.focus.pattern, |r| r.pattern);
        let name = project.pattern(pattern).map_or("", |p| &p.name);
        match row {
            Some(_) => (format!("{v}  {name}"), Text::OverSection.with(v)),
            None => (name.to_owned(), Text::OverLoop.with(name)),
        }
    };
    let dial = Dial {
        name: Text::CurvesOver,
        caption: Text::OverBox,
        value: Some(state.row.map_or(0, |row| row as i32 + 1)),
        range: 0..=rows.len() as i32,
        unit: FEW,
        stride: 4,
        shown: &named,
        dim: false,
    };
    let at = (rect, Id::unique("automation over"));
    if let Some(to) = turned(ui, at, &dial, look, asks) {
        state.row = to.checked_sub(1).and_then(|row| usize::try_from(row).ok());
    }
}

/// The row under the glass: what the curve moves, the grid, what follows
/// the picked point, and what the keys make of the whole line.
pub(super) fn line(
    ui: &Ui,
    row: Rect,
    (track, points): On,
    place: Place,
    state: &mut State,
    look: &Look,
    asks: &mut Asks,
) {
    // The two dials of what it moves are twice as wide as the rest.
    let mut cells = Cells::of(ui, row, 12, look);
    let aims = [cells.glass(2), cells.glass(2)];
    aim(ui, aims, track, place.tab, look, asks);

    let lane = matches!(place.tab, Tab::Lane(_));
    let steps = |v: i32| {
        let name = grid(track, v as usize).1;
        (name.to_owned(), name.to_owned())
    };
    let dial = Dial {
        name: Text::PointGrid,
        caption: Text::GridBox,
        value: lane.then_some(state.grid as i32),
        range: 0..=GRIDS.len() as i32 - 1,
        unit: FEW,
        stride: 1,
        shown: &steps,
        dim: false,
    };
    let at = (cells.glass(1), Id::unique("automation grid"));
    if let Some(to) = turned(ui, at, &dial, look, asks) {
        state.grid = to.max(0) as usize;
    }

    // What follows a point: a switch has no lines.
    let kinds = [0.0, f64::from(HOLD), f64::from(REST)];
    let on = state.picked.filter(|&i| lane && i < points.len());
    let is = on.map(|i| kinds[1..].iter().rposition(|k| *k == points[i].tension));
    let after = |v: i32| {
        let text = [Text::AfterLine, Text::AfterHold, Text::AfterRest][v.clamp(0, 2) as usize];
        (text.name().to_uppercase(), text.name().to_owned())
    };
    let dial = Dial {
        name: Text::PointAfter,
        caption: Text::AfterBox,
        value: is.map(|k| k.map_or(0, |k| k as i32 + 1)),
        range: i32::from(place.kind.stepped)..=2,
        unit: FEW,
        stride: 1,
        shown: &after,
        dim: false,
    };
    let turn = |v: i32| {
        let mut points = points.to_vec();
        points[on?].tension = kinds[v.clamp(0, 2) as usize];
        Some(track.set(place.tab, points))
    };
    let at = (cells.glass(1), Id::unique("automation after"));
    dial::show(ui, at, &dial, &turn, look, asks);

    let kind = place.kind;
    let at = (cells.key(), Id::unique("automation copy"));
    if black::key(ui, at, (Text::CopyLine, "COPY"), true, look).clicked() {
        state.copied = Some((points.to_vec(), kind));
    }
    let pasted = (state.copied.as_ref()).map(|(points, from)| kind.taking(points, *from));
    let changed = |new: Vec<Breakpoint>| Some(new).filter(|new| new != points);
    let made = [
        (Text::PasteLine, "PASTE", pasted.and_then(changed)),
        (Text::FlipLine, "FLIP", changed(kind.flipped(points))),
        (Text::ReverseLine, "REVERSE", changed(kind.reversed(points))),
        (Text::TwiceLine, "TWICE", kind.twice(points)),
        (Text::TidyLine, "TIDY", changed(kind.tidied(points))),
    ];
    for (text, face, new) in made {
        let at = (cells.key(), Id::unique(("automation line", text)));
        let r = black::key(ui, at, (text, face), new.is_some(), look);
        if let Some(new) = new.filter(|_| r.clicked()) {
            state.picked = None;
            let command = track.set(place.tab, new);
            asks.actions.push(Action::Edit(command));
        }
    }
    cells.part();
}

/// The lowest row: the waves the curve can start from, the picked point's
/// dials, and the keys that take away.
pub(super) fn tools(
    ui: &Ui,
    row: Rect,
    (track, points): On,
    place: Place,
    state: &mut State,
    look: &Look,
    asks: &mut Asks,
) {
    // Five waves, three dials, two keys.
    let mut cells = Cells::of(ui, row, 10, look);
    for wave in Wave::ALL {
        let text = match wave {
            Wave::Sine => Text::WaveSine,
            Wave::Triangle => Text::WaveTriangle,
            Wave::Saw => Text::WaveSaw,
            Wave::Square => Text::WaveSquare,
            Wave::Steps => Text::WaveSteps,
        };
        let points = match place.tab {
            Tab::Lane(_) => wave.lane(place.kind.end),
            Tab::Lfo(_) => wave.shape(),
        };
        let rect = cells.key();
        let at = (rect, Id::unique(("automation wave", text)));
        let r = black::key(ui, at, (text, ""), true, look);
        glyph(ui.painter(), rect, wave, look);
        if r.clicked() {
            state.picked = None;
            let command = track.set(place.tab, points);
            asks.actions.push(Action::Edit(command));
        }
    }
    let dials = [cells.glass(1), cells.glass(1), cells.glass(1)];
    picked(ui, dials, (track, points), place, state, look, asks);
    let (text, face) = match place.tab {
        Tab::Lane(_) => (Text::RemoveLane, "− LANE"),
        Tab::Lfo(_) => (Text::RemoveLfo, "− LFO"),
    };
    let removal = state.removal(track.session);
    let at = (cells.key(), Id::unique("automation remove point"));
    let label = (Text::RemovePoint, "− POINT");
    let r = black::key(ui, at, label, removal.is_some(), look);
    if let Some(command) = removal.filter(|_| r.clicked()) {
        state.picked = None;
        asks.actions.push(Action::Edit(command));
    }
    let at = (cells.key(), Id::unique("automation remove"));
    if black::key(ui, at, (text, face), true, look).clicked() {
        let command = track.remove(place.tab);
        asks.actions.push(Action::Edit(command));
    }
    cells.part();
}

/// A wave's picture on its key.
fn glyph(painter: &Painter, key: Rect, wave: Wave, look: &Look) {
    let room = Rect::from_center_size(key.center(), vec2(26.0, 14.0));
    let kind = Kind {
        cycle: true,
        stepped: false,
        end: 1.0,
        low: -1.0,
    };
    let shape = Line::of(&wave.shape(), kind);
    let line = (0..=52).filter_map(|i| {
        let at = f64::from(i) / 52.0;
        let up = shape.read(at.min(0.9999))? as f32 / 2.0;
        let x = room.left() + at as f32 * room.width();
        Some(pos2(x, room.center().y - up * room.height()))
    });
    let ink = colour(look.tokens.colours.dark_key_ink);
    painter.line(line.collect(), Stroke::new(1.5, ink));
}

/// The dials that say what the curve moves: the part it is on, and which
/// of its controls.
fn aim(ui: &Ui, cells: [Rect; 2], track: &Track, tab: Tab, look: &Look, asks: &mut Asks) {
    let now = track.target(tab);
    let on = now.map(|p| track.part((p.block, p.descriptor.id)));
    let homes = track.homes(tab);
    let home = homes.iter().position(|part| Some(*part) == on);
    let here = home.unwrap_or(0) as i32;
    let part = |i: i32| homes.get(i as usize).copied();
    let named = |i: i32| {
        // One it cannot turn back to shows as it is.
        let part = if i == here { on.or(part(i)) } else { part(i) };
        let name = part.map_or_else(String::new, |part| track.named(part));
        (name.to_uppercase(), name)
    };
    let dial = Dial {
        name: Text::CurvePart,
        caption: Text::PartBox,
        value: (!homes.is_empty()).then_some(here),
        range: 0..=homes.len().saturating_sub(1) as i32,
        unit: FEW,
        stride: 4,
        shown: &named,
        dim: false,
    };
    let turn = |to: i32| {
        let part = part(to).filter(|part| Some(*part) != on)?;
        Some(track.aim(tab, &track.first(Some(tab), part)?))
    };
    let at = (cells[0], Id::unique("automation part"));
    dial::show(ui, at, &dial, &turn, look, asks);

    let all = on.map_or(Vec::new(), |part| track.targets(Some(tab), part));
    let same = |p: &Param| now.is_some_and(|n| n.descriptor.id == p.descriptor.id);
    let at = all.iter().position(same).unwrap_or(0) as i32;
    let name = |i: i32| {
        let param = all.get(i as usize).copied();
        let param = if i == at { now.or(param) } else { param };
        param.map_or("--", |p| Track::control_name(&p))
    };
    let dial = Dial {
        name: Text::CurveTarget,
        caption: Text::TargetBox,
        value: (!all.is_empty()).then_some(at),
        range: 0..=all.len().saturating_sub(1) as i32,
        unit: FEW,
        stride: 4,
        shown: &|i| (name(i).to_uppercase(), name(i).to_owned()),
        dim: false,
    };
    let turn = |to: i32| {
        let param = all.get(to as usize).filter(|_| to != at)?;
        Some(track.aim(tab, param))
    };
    let at = (cells[1], Id::unique("automation target"));
    dial::show(ui, at, &dial, &turn, look, asks);
}

/// The edit a dial's place makes.
type Turn<'a> = &'a dyn Fn(i32) -> Option<Command>;

/// The picked point's value, place and bend.
fn picked(
    ui: &Ui,
    cells: [Rect; 3],
    (track, points): On,
    place: Place,
    state: &State,
    look: &Look,
    asks: &mut Asks,
) {
    let on = state.picked.filter(|&i| i < points.len());
    let p = on.map(|i| points[i]);
    let whole = |v: f64| v.round() as i32;
    let param = track.target(place.tab).filter(|_| !place.kind.cycle);
    let value = |v: i32| {
        let v = f64::from(v) * FINE;
        let percent = format!("{:.0}%", v * 100.0);
        let said = param.map(|p| p.reads(f64::from(p.descriptor.from_normalized(v as f32))));
        (percent.clone(), said.unwrap_or(percent))
    };
    let step = |v: i32| {
        let at = f64::from(v) * place.snap;
        let text = match place.tab {
            Tab::Lane(_) => format!("{}", (at + 1.0) as f32),
            Tab::Lfo(_) => format!("{:.0}%", at * 100.0),
        };
        (text.clone(), text)
    };
    let lines = |p: &Breakpoint| !place.kind.stepped && p.tension.abs() <= 1.0;
    let bend = |v: i32| (format!("{v}%"), format!("{v}%"));
    let edit = |change: &dyn Fn(&mut Breakpoint)| {
        let i = on?;
        let mut points = points.to_vec();
        let mut to = points[i];
        change(&mut to);
        points[i].tension = to.tension;
        moved(&mut points, i, to, &place);
        Some(track.set(place.tab, points))
    };
    let dials: [(Dial, Turn); 3] = [
        (
            Dial {
                name: Text::PointValue,
                caption: Text::ValueBox,
                value: p.map(|p| whole(p.value / FINE)),
                range: whole(place.kind.low / FINE)..=100,
                unit: MANY,
                stride: 10,
                shown: &value,
                dim: false,
            },
            &|v| edit(&|p| p.value = f64::from(v) * FINE),
        ),
        (
            Dial {
                name: Text::PointPlace,
                caption: Text::PlaceBox,
                value: p.map(|p| whole(p.at / place.snap)),
                range: 0..=(place.kind.end / place.snap).ceil() as i32 - 1,
                unit: 2.0 * MANY,
                stride: 4,
                shown: &step,
                dim: false,
            },
            &|v| edit(&|p| p.at = f64::from(v) * place.snap),
        ),
        (
            Dial {
                name: Text::PointBend,
                caption: Text::BendBox,
                value: (p.filter(|p| lines(p))).map(|p| whole(p.tension / FINE)),
                range: -100..=100,
                unit: MANY,
                stride: 10,
                shown: &bend,
                dim: false,
            },
            &|v| edit(&|p| p.tension = f64::from(v) * FINE),
        ),
    ];
    for (rect, (dial, turn)) in cells.into_iter().zip(&dials) {
        let at = (rect, Id::unique(("automation dial", dial.name)));
        dial::show(ui, at, dial, *turn, look, asks);
    }
}

/// The LFO's own dials: its clock, rate and depth, where it starts and
/// what starts it again, and how it comes in.
pub(super) fn clock(ui: &Ui, row: Rect, track: &Track, lfo: BlockId, look: &Look, asks: &mut Asks) {
    let project = track.session.project();
    let param = |id: &str| Param::of(project, lfo, id);
    let synced = param("sync").is_none_or(|p| p.value(project) >= 0.5);
    let rate = if synced { "rate" } else { "hz" };
    let cells = [
        (Text::LfoSync, Text::SyncBox, "sync"),
        (Text::LfoRate, Text::RateBox, rate),
        (Text::LfoDepth, Text::DepthBox, ""),
        (Text::LfoPhase, Text::PhaseBox, "phase"),
        (Text::LfoRestart, Text::RestartBox, "restart"),
        (Text::LfoFade, Text::FadeBox, "fade"),
        (Text::LfoSlew, Text::SlewBox, "slew"),
    ];
    let mut places = Cells::of(ui, row, cells.len(), look);
    for (name, caption, id) in cells {
        let at = (places.glass(1), Id::unique(("automation lfo", name)));
        let Some(param) = param(id) else {
            depth(ui, at, track, lfo, look, asks);
            continue;
        };
        let scale = Scale::of(&param);
        let dial = Dial {
            name,
            caption,
            value: Some(scale.place(&param, param.value(project))),
            range: 0..=scale.last(),
            unit: if scale.last() < 20 { FEW } else { MANY },
            stride: 10,
            shown: &|v| {
                let read = scale.reads(&param, v);
                (read.to_uppercase(), read)
            },
            dim: false,
        };
        let turn = |v: i32| Some(param.set(scale.value(&param, v)));
        dial::show(ui, at, &dial, &turn, look, asks);
    }
}

fn depth(ui: &Ui, at: (Rect, Id), track: &Track, lfo: BlockId, look: &Look, asks: &mut Asks) {
    let route = track.route(lfo);
    let percent = |v: i32| (format!("{v}%"), format!("{v}%"));
    let dial = Dial {
        name: Text::LfoDepth,
        caption: Text::DepthBox,
        value: route.map(|r| (r.amount / FINE).round() as i32),
        range: -100..=100,
        unit: MANY,
        stride: 10,
        shown: &percent,
        dim: false,
    };
    let turn = |v: i32| {
        let route = route?;
        Some(Command::SetRoute {
            from: lfo,
            output: route.output,
            to: route.to,
            param: route.param.clone(),
            amount: Some(f64::from(v) * FINE),
        })
    };
    dial::show(ui, at, &dial, &turn, look, asks);
}

/// The places a dial of an LFO's param has.
#[derive(Clone, Copy)]
enum Scale {
    /// One a choice.
    Choices(i32),
    /// The [`RATES`].
    Rates,
    /// One a whole number up to this.
    Whole(i32),
    /// A hundredth of its travel each.
    Travel,
}

impl Scale {
    fn of(param: &Param) -> Self {
        let d = param.descriptor;
        match d.curve {
            Curve::Stepped(n) => Self::Choices(n as i32 - 1),
            _ if d.id == "rate" => Self::Rates,
            _ if d.id == "fade" => Self::Whole(d.max as i32),
            _ => Self::Travel,
        }
    }

    fn last(self) -> i32 {
        match self {
            Self::Choices(last) | Self::Whole(last) => last,
            Self::Rates => RATES.len() as i32 - 1,
            Self::Travel => 100,
        }
    }

    /// The place nearest `value`.
    fn place(self, param: &Param, value: f64) -> i32 {
        match self {
            Self::Choices(_) | Self::Whole(_) => {
                (value - f64::from(param.descriptor.min)).round() as i32
            }
            Self::Rates => {
                let off = |r: &(f64, &str)| (r.0.max(value) / r.0.min(value)).abs();
                let near =
                    (0..RATES.len()).min_by(|&a, &b| off(&RATES[a]).total_cmp(&off(&RATES[b])));
                near.unwrap_or(0) as i32
            }
            Self::Travel => (param.descriptor.to_normalized(value as f32) * 100.0).round() as i32,
        }
    }

    fn value(self, param: &Param, place: i32) -> f64 {
        match self {
            Self::Choices(_) | Self::Whole(_) => f64::from(param.descriptor.min) + f64::from(place),
            Self::Rates => RATES[(place.max(0) as usize).min(RATES.len() - 1)].0,
            Self::Travel => f64::from(param.descriptor.from_normalized(place as f32 / 100.0)),
        }
    }

    fn reads(self, param: &Param, place: i32) -> String {
        match self {
            Self::Rates => RATES[(place.max(0) as usize).min(RATES.len() - 1)]
                .1
                .to_owned(),
            _ => param.reads(self.value(param, place)),
        }
    }
}
