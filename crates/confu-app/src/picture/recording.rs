//! The recording a sampler plays: its wave, what of it sounds lit, and the
//! cuts between its pieces with their pads.

use confu_assets::study::Study;
use confu_song::Track;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::Role;
use egui::epaint::Mesh;
use egui::{Align2, Color32, Id, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::hand::{self, Point, way};
use super::{GAP, LINE, PICTURE, Scene, TYPE, fact, mono, take};
use crate::action::Action;
use crate::asks::Asks;
use crate::banks::Page;
use crate::control::{Locks, Param, Target};
use crate::cuts::{self, Cuts};
use crate::pull::{self, State};
use crate::sliders::node;
use crate::studies::Known;
use crate::taps::Taps;

/// A bar of the wave and the space after it.
const BAR: f32 = 2.0;
const STEP: f32 = 3.0;
/// How opaque what does not sound is, and a piece that is not in hand.
const REST: f32 = 0.28;
const OTHER: f32 = 0.6;
/// How opaque a cut is that is not in hand.
const FAINT: f32 = 0.54;
/// A cut's room for a finger each way, and how near a hit catches it.
const GRIP: f32 = 22.0;
const CATCH: f32 = 4.0;
/// A drag of this many points moves a point from end to end at least, and a
/// cut's number needs this much room.
const REACH: f32 = 120.0;
const ROOM: f32 = 20.0;
/// The picture fits the recording's peak, at least this loud, of 127.
const LOUD: f32 = 32.0;

/// The cuts `page` of `track` shows; none when it plays no sound.
pub fn of<'a>(scene: &Scene<'a>, track: &'a Track, page: Page) -> Option<Cuts<'a>> {
    if !matches!(page, Page::Main | Page::Sound) {
        return None;
    }
    Cuts::of(scene.session.project(), track, scene.modes)
}

/// The line under the picture of `cuts`.
pub fn hint(cuts: &Cuts) -> Text {
    if cuts.pieces.len() > 1 {
        Text::HintCuts
    } else {
        Text::HintRecording
    }
}

/// Shows `cuts` in `rect`; `held` is what its points lock.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    scene: &Scene,
    (track, cuts, held): (&Track, &Cuts, Option<Locks>),
    ink: Color32,
    asks: &mut Asks,
) {
    let c = &scene.tokens.colours;
    let mut plot = rect
        .shrink2(vec2(GAP, 0.0))
        .with_max_y(rect.bottom() - LINE);
    let line = take(&mut plot, LINE);
    let hash = &cuts.file.hash;
    let known = scene.studies.of(hash);
    if known.is_none() {
        asks.study = Some(hash.clone());
    }
    let study = scene.studies.get(hash);
    let mut facts = vec![cuts.file.name.clone()];
    match (known, study) {
        (Some(Known::Missing), _) => facts.push(Text::NotInBrowser.name().to_owned()),
        (_, Some(study)) => {
            let seconds = f64::from(study.frames) / f64::from(study.rate.max(1));
            facts.push(format!("{seconds:.2} s"));
        }
        _ => {}
    }
    if cuts.pieces.len() > 1 {
        facts.push(Text::PiecesOf.with(cuts.pieces.len()));
    }
    fact(ui, line, "recording", &facts, colour(c.led));

    let name = Text::RecordingOf.with(&cuts.file.name);
    let ui = node(ui, plot, PICTURE, (Role::Image, &name));
    let painter = ui.painter();
    let middle = plot.center().y;
    let Some(study) = study.filter(|s| s.frames > 0) else {
        painter.hline(plot.x_range(), middle, Stroke::new(1.0, ink));
        return;
    };
    let frames = study.frames as f32;
    let x = |frame: f32| plot.left() + frame / frames * plot.width();

    // START and LENGTH are shares of every piece.
    let param = |id| {
        let found = Param::of(scene.session.project(), track.target, id);
        found.map(|p| Param { lock: held, ..p })
    };
    let project = scene.session.project();
    let along = |p: &Option<Param>, rest: f32| {
        p.as_ref()
            .map_or(rest, |p| asks.curves.along(p, project) as f32)
    };
    let (start, length) = (param("start"), param("length"));
    let (skip, plays) = (along(&start, 0.0), along(&length, 1.0));
    let spans: Vec<[f32; 2]> = (cuts.pieces.iter())
        .map(|r| {
            let (from, to) = (r.start as f32, r.end.map_or(frames, |e| e as f32));
            let first = from + (to - from) * skip;
            [first, first + (to - first) * plays]
        })
        .collect();

    let columns = &study.columns;
    let bars = (plot.width() / STEP).max(1.0) as usize;
    let peak = columns.iter().flatten().map(|l| l.unsigned_abs()).max();
    let tall = plot.height() * 0.46 / f32::from(peak.unwrap_or(0)).max(LOUD);
    let mut mesh = Mesh::default();
    for bar in 0..bars {
        let from = bar * columns.len() / bars;
        let to = ((bar + 1) * columns.len() / bars).clamp(from + 1, columns.len());
        let (low, high) = (columns[from..to].iter()).fold((127, -127), |(l, h), &[low, high]| {
            (l.min(low), h.max(high))
        });
        let at = (bar as f32 + 0.5) / bars as f32 * frames;
        let piece = spans.iter().position(|[a, b]| (*a..*b).contains(&at));
        let shade = match piece {
            Some(n) if n == cuts.hand => 1.0,
            Some(_) => OTHER,
            None => REST,
        };
        let y = |level: i8| middle - f32::from(level) * tall;
        let left = plot.left() + bar as f32 * STEP;
        let bar = Rect::from_min_max(
            pos2(left, y(high) - 0.5),
            pos2(left + BAR, y(low).max(y(high)) + 0.5),
        );
        mesh.add_colored_rect(bar, ink.gamma_multiply(shade));
    }
    painter.add(mesh);

    if let Some(taps) = scene.taps {
        tapped(&ui, plot, taps, &x, colour(c.milk_50), asks);
        return;
    }
    if cuts.pieces.len() > 1 {
        pieces(&ui, plot, (cuts, study), &x, colour(c.milk_50), asks);
        return;
    }
    // One piece alone has a point at each end.
    let [first, last] = spans[cuts.hand].map(x);
    let piece = &cuts.pieces[cuts.hand];
    let whole = piece.end.map_or(frames, |e| e as f32) - piece.start as f32;
    let span = (plot.width() * whole / frames).max(REACH);
    let point = |at, param: Option<Param>, span: f32| Point {
        at: pos2(at, middle),
        ways: [param.and_then(|p| way(Target::Param(p), span)), None],
        ink: colour(c.milk_50),
    };
    let points = [
        point(first, start, span),
        point(last, length, (span * (1.0 - skip)).max(REACH)),
    ];
    for at in [first, last] {
        painter.vline(at, plot.y_range(), Stroke::new(1.0, ink));
    }
    hand::show(&ui, (plot, "recording"), scene, &points, &|_| middle, asks);
}

/// The recording while it plays to be cut: the cuts, where it is heard, and
/// the whole wave to tap.
fn tapped(
    ui: &Ui,
    plot: Rect,
    taps: &Taps,
    x: &dyn Fn(f32) -> f32,
    white: Color32,
    asks: &mut Asks,
) {
    let id = Id::unique("tap the wave");
    asks.zones.push((id.value(), plot));
    let r = ui.interact(plot, id, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::CutHere.name()));
    if pull::of(ui, &r).map_or(r.clicked(), |p| p.began) {
        asks.actions.push(Action::TapCut);
    }
    let painter = ui.painter();
    for cut in taps.cuts() {
        painter.vline(x(cut as f32), plot.y_range(), Stroke::new(1.0, white));
    }
    if let Some(at) = taps.at {
        painter.vline(x(at as f32), plot.y_range(), Stroke::new(2.0, white));
    }
}

/// The pieces, each played by a tap, and the cuts, each moved by a finger of
/// its own; a piece shows its pad where there is room.
fn pieces(
    ui: &Ui,
    plot: Rect,
    (cuts, study): (&Cuts, &Study),
    x: &dyn Fn(f32) -> f32,
    white: Color32,
    asks: &mut Asks,
) {
    let painter = ui.painter();
    let at: Vec<f32> = (cuts.pieces.iter()).map(|p| x(p.start as f32)).collect();
    for (n, piece) in cuts.pieces.iter().enumerate() {
        let next = piece.end.map_or(plot.right(), |e| x(e as f32));
        let place = Rect::from_x_y_ranges(at[n]..=next, plot.y_range());
        let hand = n == cuts.hand;
        let shade = white.gamma_multiply(if hand { 1.0 } else { FAINT });
        if let Some(pad) = piece.pad {
            let name = Text::PieceOf.with(pad + 1);
            let r = ui.interact(place, Id::unique(("piece", pad)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, hand, &name));
            if r.clicked() {
                let notes = vec![pad as i32];
                asks.actions.push(Action::Key {
                    finger: None,
                    notes,
                });
            }
            if hand || place.width() >= ROOM {
                let corner = pos2(at[n] + 3.0, plot.top());
                let font = mono(TYPE - 2.0);
                painter.text(corner, Align2::LEFT_TOP, pad + 1, font, shade);
            }
        }
    }
    let frames = study.frames as f32;
    // The pieces are one sound, so the fingers share one stroke: it ends
    // with the last of them, and calling one off calls off the others.
    let stroke = Id::unique("cuts stroke").value();
    let mut starts = cuts.starts();
    let mut pulls = Vec::new();
    for (n, piece) in cuts.pieces.iter().enumerate() {
        // A finger's room, less where a neighbour's begins.
        let half =
            |other: Option<&f32>| other.map_or(GRIP, |o| ((o - at[n]).abs() / 3.0).min(GRIP));
        let left = at[n] - half(n.checked_sub(1).map(|n| &at[n]));
        let right = at[n] + half(at.get(n + 1));
        let id = Id::unique(("cut", n));
        let place = Rect::from_x_y_ranges(left..=right, plot.y_range());
        let r = ui.interact(place, id, Sense::drag());
        asks.zones.push((id.value(), place));
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Slider, true, Text::CutOf.with(n + 1)));
        let pull = pull::of(ui, &r);
        let bold = pull.is_some() || r.hovered();
        let shade = white.gamma_multiply(if bold || n == cuts.hand { 1.0 } else { FAINT });
        let line = Stroke::new(if bold { 2.0 } else { 1.0 }, shade);
        painter.vline(at[n], plot.y_range(), line);
        let Some(pull) = pull else { continue };
        let landed = ui.data_mut(|d| {
            if pull.began {
                d.insert_temp(id, piece.start);
            }
            d.get_temp::<u32>(id).unwrap_or(piece.start)
        });
        if pull.slides && pull.state != State::Cancelled {
            let to = landed as f32 + pull.gone.x / plot.width() * frames;
            let near = CATCH / plot.width() * frames;
            let hits = study.hits.iter().map(|h| h.0);
            let hit = hits.min_by(|a, b| (*a as f32 - to).abs().total_cmp(&(*b as f32 - to).abs()));
            let hit = hit.filter(|h| (*h as f32 - to).abs() <= near);
            cuts::slide(&mut starts, study, n, hit.unwrap_or(to.max(0.0) as u32));
        }
        pulls.push(pull.state);
    }
    if pulls.contains(&State::Cancelled) {
        asks.actions.push(Action::StrokeCancel(stroke));
        return;
    }
    if starts != cuts.starts()
        && let Some(command) = cuts.cut(&starts)
    {
        let key = stroke;
        asks.actions.push(Action::Stroke { key, command });
    }
    if !pulls.is_empty() && pulls.iter().all(|s| *s == State::Dropped) {
        asks.actions.push(Action::StrokeEnd(stroke));
    }
}
