//! The EQ's screen: the curve of all its bands, a point for each band that
//! is on and a switch for every one. A tap on the bare screen puts a bell
//! there. The pedal's knobs turn the band last touched.

use confu_modules::eq::{BANDS, DESCRIPTOR, KINDS, Kind, RANGE_DB, Response};
use confu_song::{Block, Command, slot_of};
use confu_widgets::strings::Text;
use egui::accesskit::Role;
use egui::{Align, Color32, Id, Painter, PointerButton, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::key::Key;
use super::screen::{self, COLUMNS, Handle, Way};
use super::{Face, Knob};
use crate::action::Action;
use crate::asks::Asks;
use crate::control::{Param, Target};
use crate::curved::Curves;
use crate::fittings::{CREAM, INK, IVORY, Pen, SOCKET, figures, white};
use crate::mode::Cx;

/// The band the knobs turn until another is touched: the second bell.
pub const FIRST: usize = 3;

/// The screen: its left, width and height.
const SCREEN: [f32; 3] = [10.5, 261.5, 129.5];
/// The graph's height is the screen's less this; the room at its sides, and
/// over and under the curve.
const LESS: f32 = 36.0;
const PADS: [f32; 2] = [9.0, 7.0];
/// The switches' row: up from the screen's foot, its height, its margin,
/// and the gap between two.
const ROW: [f32; 3] = [31.0, 27.5, 3.5];
const GAP: f32 = 1.5;
const TYPE: f32 = 14.0;
/// The points' radius.
const DOT: f32 = 8.6;
/// The lines' names: their type, and their baseline over the graph's foot.
const HERTZ: [f32; 2] = [9.5, 13.5];
/// What the screen spans, and the lines it is ruled in.
const HZ: [f64; 2] = [20.0, 20_000.0];
const RULED: [f64; 3] = [100.0, 1_000.0, 10_000.0];
/// The rate the curve is drawn for: only its last octave knows.
const RATE: f32 = 48_000.0;
/// The quietest the spectrum shows, in decibels, and how much of its band
/// a bar fills.
const QUIET: f32 = -72.0;
const BAR: f32 = 0.62;
/// The key in the screen's corner that turns the band in hand to the
/// middle or the side of the sound.
const PART: [f32; 2] = [58.0, 24.0];
/// Decibels and octaves an arrow key moves a point, plain and with Shift,
/// and how far one turns its Q.
const DB: [f64; 2] = [0.5, 3.0];
const OCTAVES: [f64; 2] = [1.0 / 12.0, 1.0];
const Q: f64 = 1.1;

/// The column of a band's knobs: its left, their tops and their size.
const COLUMN: f32 = 201.5;
const TOPS: [f32; 3] = [94.2, 168.7, 242.7];
const SIZE: f32 = 67.0;

/// A band's three knobs in their column, and the pedal's output.
macro_rules! bell {
    ($n:literal) => {
        &[
            Knob::stacked(
                concat!("b", $n, "_q"),
                [COLUMN, TOPS[0]],
                SIZE,
                concat!("Q ", $n),
            ),
            Knob::stacked(
                concat!("b", $n, "_dyn"),
                [COLUMN, TOPS[1]],
                SIZE,
                concat!("Dyn ", $n),
            ),
            Knob::stacked(
                concat!("b", $n, "_thresh"),
                [COLUMN, TOPS[2]],
                SIZE,
                concat!("Thresh ", $n),
            ),
            OUTPUT,
        ]
    };
}
/// A cut's: it has a slope and no dynamics.
macro_rules! cut {
    ($n:literal) => {
        &[
            Knob::stacked(
                concat!("b", $n, "_slope"),
                [COLUMN, TOPS[0]],
                SIZE,
                concat!("Slope ", $n),
            ),
            Knob::stacked(
                concat!("b", $n, "_q"),
                [COLUMN, TOPS[1]],
                SIZE,
                concat!("Q ", $n),
            ),
            OUTPUT,
        ]
    };
}
const OUTPUT: Knob = Knob::foot("output", "Output");

/// The knobs for each band, over the output.
pub const KNOBS: [&[Knob]; BANDS] = [
    cut!("1"),
    bell!("2"),
    bell!("3"),
    bell!("4"),
    bell!("5"),
    bell!("6"),
    bell!("7"),
    cut!("8"),
];

/// The EQ's face with its knobs on `band`.
pub(super) fn turned(face: &Face, band: usize) -> Face {
    Face {
        knobs: KNOBS[band],
        ..*face
    }
}

/// The params of one band.
#[derive(Clone, Copy)]
struct Band {
    on: Param,
    freq: Param,
    q: Param,
    /// Stereo, the middle or the side.
    part: Param,
    /// Not a cut's.
    gain: Option<Param>,
}

impl Band {
    fn of(cx: &Cx, block: &Block, band: usize) -> Option<Self> {
        let of = |id: &str| {
            let id = format!("b{}_{id}", band + 1);
            let at = DESCRIPTOR.param_index(&id)?;
            let param = Param::of(cx.session.project(), block.id, DESCRIPTOR.params[at].id)?;
            Some(param.within(cx.scene))
        };
        Some(Self {
            on: of("on")?,
            freq: of("freq")?,
            q: of("q")?,
            part: of("part")?,
            gain: of("gain"),
        })
    }

    /// Whether it is on now.
    fn is_on(&self, cx: &Cx, curves: &Curves) -> bool {
        curves.value(&self.on, cx.session.project()) >= 0.5
    }
}

/// What `band` of the pedal `name` is called.
fn called(name: &str, band: usize) -> String {
    let label = match KINDS[band] {
        Kind::LowCut => Text::LowCutOf,
        Kind::LowShelf => Text::LowShelfOf,
        Kind::Bell => Text::BellOf,
        Kind::HighShelf => Text::HighShelfOf,
        Kind::HighCut => Text::HighCutOf,
    }
    .with(name);
    if KINDS[band] != Kind::Bell {
        return label;
    }
    // Bells count from one.
    let bells = KINDS[..=band].iter().filter(|k| **k == Kind::Bell).count();
    format!("{label} {bells}")
}

/// Draws how loud `block` plays now as bars on `plot`, once the engine
/// measures it.
fn spectrum(painter: &Painter, plot: Rect, (cx, block): (&Cx, &Block), ink: Color32) {
    let slot = slot_of(cx.session.project(), block.id);
    let heard = cx.engine.and_then(|status| status.bands);
    let Some(heard) = heard.filter(|heard| Some(u32::from(heard.slot)) == slot) else {
        return;
    };
    let wide = plot.width() / heard.db().count() as f32;
    for (n, db) in heard.db().enumerate().filter(|(_, db)| *db > QUIET) {
        let up = (1.0 - db / QUIET).min(1.0) * plot.height();
        let left = plot.left() + (n as f32 + (1.0 - BAR) / 2.0) * wide;
        let bar = Rect::from_min_max(
            pos2(left, plot.bottom() - up),
            pos2(left + BAR * wide, plot.bottom()),
        );
        painter.rect_filled(bar, 0.0, ink.gamma_multiply(0.2));
    }
}

/// Draws the screen of `block`, an EQ, `at` its left at the screen's top;
/// the band touched on it becomes `picked`.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    light: Color32,
    picked: &mut usize,
    asks: &mut Asks,
) {
    let glass = Rect::from_min_size(
        at + vec2(SCREEN[0], 0.0) * u,
        vec2(SCREEN[1], SCREEN[2]) * u,
    );
    let (project, tokens) = (cx.session.project(), cx.tokens);
    let settings: Option<Vec<f32>> = (DESCRIPTOR.params.iter())
        .map(|p| {
            let param = Param::of(project, block.id, p.id)?.within(cx.scene);
            Some(asks.curves.value(&param, project) as f32)
        })
        .collect();
    let bands: Option<Vec<Band>> = (0..BANDS).map(|n| Band::of(cx, block, n)).collect();
    let (Some(settings), Some(bands), true) = (settings, bands, glass.intersects(clip)) else {
        return;
    };
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.glass(glass);
    let foot = Rect::from_min_size(
        pos2(glass.left() + ROW[2] * u, glass.bottom() - ROW[0] * u),
        vec2(SCREEN[1] - 2.0 * ROW[2], ROW[1]) * u,
    );
    let graph = glass.with_max_y(glass.bottom() - LESS * u);
    let plot = graph.shrink2(vec2(PADS[0], PADS[1]) * u);
    let octaves = (HZ[1] / HZ[0]).log2();
    let x = |hz: f64| plot.left() + ((hz / HZ[0]).log2() / octaves) as f32 * plot.width();
    let y = |db: f32| plot.center().y - (db / RANGE_DB).clamp(-1.0, 1.0) * plot.height() / 2.0;
    for (hz, said) in RULED.into_iter().zip(["100", "1k", "10k"]) {
        let line = Stroke::new(u, white(0.13));
        painter.vline(x(hz), graph.shrink(u).y_range(), line);
        let at = pos2(x(hz) + 3.0 * u, graph.top() + HERTZ[1] * u);
        pen.say(at, Align::Min, (said, figures(HERTZ[0] * u)), SOCKET);
    }
    // The sound now, behind the curve.
    spectrum(&painter, plot, (cx, block), light);
    let response = Response::new(&settings, RATE);
    let [middle, side]: [Vec<Pos2>; 2] = [0, 1].map(|part| {
        let point = |n| {
            let hz = HZ[0] * (octaves * n as f64 / COLUMNS as f64).exp2();
            pos2(x(hz), y(response.parts_db(hz as f32)[part]))
        };
        (0..=COLUMNS).map(point).collect()
    });
    let label = Text::CurveOf.with(name);
    let shown = graph.intersect(clip);
    let group = crate::sliders::node(
        ui,
        shown,
        &format!("eq {}", block.id),
        (Role::Group, &label),
    );
    if side != middle {
        let faint = Stroke::new(1.5 * u, light.gamma_multiply(0.5));
        painter.line(side, faint);
    }
    screen::curve(&painter, middle, (y(0.0), y(0.0)), light, u);

    // The bare screen, under its points.
    if shown.is_positive() {
        asks.watch = Some(block.id);
        let id = Id::unique(("eq screen", block.id));
        let r = group.interact(shown, id, Sense::click());
        // The points lie on it: a finger just beside one is on the point.
        asks.over.push((r.layer_id, shown, None));
        if let Some(to) = r.interact_pointer_pos().filter(|_| r.clicked()) {
            let along = f64::from(((to.x - plot.left()) / plot.width()).clamp(0.0, 1.0));
            let up = f64::from(((plot.center().y - to.y) / plot.height() * 2.0).clamp(-1.0, 1.0));
            let hz = (HZ[0] * (octaves * along).exp2()).round();
            let db = (up * f64::from(RANGE_DB) * 10.0).round() / 10.0;
            // The nearest bell that is off goes on there.
            let away = |n: &usize| (bands[*n].freq.value(project) / hz).log2().abs();
            let free =
                (0..BANDS).filter(|&n| KINDS[n] == Kind::Bell && !bands[n].is_on(cx, &asks.curves));
            if let Some(n) = free.min_by(|a, b| away(a).total_cmp(&away(b))) {
                let band = &bands[n];
                let mut put = vec![band.on.set(1.0), band.freq.set(hz)];
                put.extend(band.gain.map(|gain| gain.set(db)));
                asks.actions.push(Action::Edit(Command::Batch(put)));
                *picked = n;
                ui.ctx().request_repaint();
            }
        }
    }

    let held = &bands[*picked];
    if held.is_on(cx, &asks.curves) {
        let part = asks.curves.value(&held.part, project).round();
        let next = if part >= 2.0 { 0.0 } else { part + 1.0 };
        let words = held.part.reads(part);
        let key = Key {
            label: format!("{}: {words}", Text::BandPart.with(*picked + 1)),
            words,
            on: part > 0.0,
            edit: Some(held.part.press(project, next)),
        };
        let rect = Rect::from_min_size(graph.min + vec2(3.5, 3.5) * u, vec2(PART[0], PART[1]) * u);
        let id = Id::unique(("eq part", block.id));
        let look = ((CREAM, INK), 11.8, tokens);
        key.show(
            &group,
            (rect, u, clip),
            0.0,
            (id, egui::Role::Button),
            look,
            asks,
        );
    }

    // Its points lie over the key.
    for (n, band) in bands.iter().enumerate() {
        if !band.is_on(cx, &asks.curves) {
            continue;
        }
        let (hz, db) = (
            asks.curves.value(&band.freq, project),
            band.gain.map(|g| asks.curves.value(&g, project)),
        );
        let label = called(name, n);
        let gain = band.gain.map(|g| g.reads(asks.curves.value(&g, project)));
        let reads = [Some(band.freq.reads(hz)), gain];
        let way = |param, span: f32, step: [f64; 2]| Way {
            target: Target::Param(param),
            per_point: 1.0 / f64::from(span),
            steps: step,
        };
        let height = -plot.height();
        let upright = (band.gain)
            .map(|gain| way(gain, height, DB.map(|db| db / (2.0 * f64::from(RANGE_DB)))));
        let sharp = band.q.descriptor;
        let turn = Q.ln() / f64::from(sharp.max / sharp.min).ln();
        let at = pos2(x(hz), y(db.unwrap_or_default() as f32));
        let handle = Handle {
            id: Id::unique(("eq point", block.id, n)),
            at,
            dot: DOT,
            room: screen::reach(at, u),
            says: (
                &label,
                reads.into_iter().flatten().collect::<Vec<_>>().join(", "),
            ),
            ways: [
                Some(way(band.freq, plot.width(), OCTAVES.map(|n| n / octaves))),
                upright,
            ],
            leads: usize::from(upright.is_some()),
            turns: Some((Target::Param(band.q), turn)),
            mark: (&format!("{}", n + 1), *picked == n),
            resets: false,
        };
        let Some(r) = handle.show(&group, (u, clip), (cx.session, cx.tokens, light), asks) else {
            continue;
        };
        if (r.gained_focus() || r.is_pointer_button_down_on() || r.clicked()) && *picked != n {
            *picked = n;
            ui.ctx().request_repaint();
        }
        // Enter, Space or a double click turn it off.
        if r.double_clicked() || (r.clicked() && !r.clicked_by(PointerButton::Primary)) {
            asks.actions.push(Action::Edit(band.on.set(0.0)));
        }
    }

    // A switch for every band.
    let shown = foot.intersect(clip);
    if !shown.is_positive() {
        return;
    }
    let salt = format!("eq bands {}", block.id);
    let label = Text::BandSwitches.name();
    let row = crate::sliders::node(ui, shown, &salt, (Role::Group, label));
    let width = (foot.width() + GAP * u) / BANDS as f32;
    let held = *picked;
    for (n, band) in bands.iter().enumerate() {
        let on = band.is_on(cx, &asks.curves);
        let left = foot.left() + n as f32 * width;
        let rect = Rect::from_min_max(
            pos2(left, foot.top()),
            pos2(left + width - GAP * u, foot.bottom()),
        );
        let key = Key {
            words: format!("{}", n + 1),
            label: Text::BandOn.with(n + 1),
            on,
            edit: Some(band.on.press(project, f64::from(u8::from(!on)))),
        };
        let id = Id::unique(("eq band", block.id, n));
        let look = ((CREAM, INK), TYPE, tokens);
        if key.show(
            &row,
            (rect, u, clip),
            0.0,
            (id, egui::Role::CheckBox),
            look,
            asks,
        ) && !on
        {
            *picked = n;
        }
        if n == held {
            let ink = if on { INK } else { IVORY };
            pen.edge(rect.shrink(1.8 * u), [1.5, 5.5], (1.4, ink));
        }
    }
}
