//! The recording a sampler plays: its wave, what of it sounds lit, and the
//! cuts between its pieces with their pads.

use confu_song::{Region, SampleRef, Track};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::Role;
use egui::epaint::Mesh;
use egui::{Align2, Color32, Rect, Stroke, Ui, pos2, vec2};

use super::hand::{self, Point, way};
use super::{GAP, LINE, PICTURE, RULE, Scene, TYPE, fact, mono, take};
use crate::banks::Page;
use crate::control::{Locks, Param, Target};
use crate::sliders::node;
use crate::studies::Known;
use crate::view::Asks;

/// A bar of the wave and the space after it.
const BAR: f32 = 2.0;
const STEP: f32 = 3.0;
/// How opaque what does not sound is, and a piece that is not in hand.
const REST: f32 = 0.28;
const OTHER: f32 = 0.6;
/// A drag of this many points moves a point from end to end at least, and a
/// cut's number needs this much room.
const REACH: f32 = 120.0;
const ROOM: f32 = 20.0;
/// The picture fits the recording's peak, at least this loud, of 127.
const LOUD: f32 = 32.0;

/// The recording a track's picture is of.
pub struct Recorded<'a> {
    file: &'a SampleRef,
    /// Its pieces, in order.
    pieces: Vec<&'a Region>,
    /// The one in hand.
    hand: usize,
}

impl<'a> Recorded<'a> {
    /// What `page` of `track` shows; none when it plays no sound.
    pub fn of(scene: &Scene<'a>, track: &Track, page: Page) -> Option<Self> {
        if !matches!(page, Page::Main | Page::Sound) {
            return None;
        }
        let project = scene.session.project();
        let sound = &project.sounds()[&project.sound_of(track.target)?];
        let pad = scene.modes.in_hand(track);
        let pad = pad.and_then(|pad| u32::try_from(pad).ok());
        let struck = sound.regions.iter().find(|r| r.pad == pad);
        let struck = struck.or(sound.regions.first())?;
        let mut pieces: Vec<&Region> = (sound.regions.iter())
            .filter(|r| r.recording == struck.recording)
            .collect();
        pieces.sort_by_key(|r| r.start);
        Some(Self {
            file: &project.recordings()[&struck.recording],
            hand: pieces.iter().position(|r| *r == struck)?,
            pieces,
        })
    }
}

/// Shows `recorded` in `rect`; `held` is what its points lock.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    scene: &Scene,
    (track, recorded, held): (&Track, &Recorded, Option<Locks>),
    ink: Color32,
    asks: &mut Asks,
) {
    let c = &scene.tokens.colours;
    let mut plot = rect
        .shrink2(vec2(GAP, 0.0))
        .with_max_y(rect.bottom() - LINE);
    let line = take(&mut plot, LINE);
    let hash = &recorded.file.hash;
    let known = scene.studies.of(hash);
    if known.is_none() {
        asks.study = Some(hash.clone());
    }
    let study = scene.studies.get(hash);
    let mut facts = vec![recorded.file.name.clone()];
    match (known, study) {
        (Some(Known::Missing), _) => facts.push(Text::NotInBrowser.name().to_owned()),
        (_, Some(study)) => {
            let seconds = f64::from(study.frames) / f64::from(study.rate.max(1));
            facts.push(format!("{seconds:.2} s"));
        }
        _ => {}
    }
    if recorded.pieces.len() > 1 {
        facts.push(Text::PiecesOf.with(recorded.pieces.len()));
    }
    fact(ui, line, "recording", &facts, colour(c.led));

    let name = Text::RecordingOf.with(&recorded.file.name);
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
    let spans: Vec<[f32; 2]> = (recorded.pieces.iter())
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
            Some(n) if n == recorded.hand => 1.0,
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

    if recorded.pieces.len() > 1 {
        let white = colour(c.milk_50);
        for (n, piece) in recorded.pieces.iter().enumerate() {
            let at = x(piece.start as f32);
            let hand = n == recorded.hand;
            let faint = if hand { 1.0 } else { 3.0 * RULE };
            let rule = Stroke::new(1.0, white.gamma_multiply(faint));
            painter.vline(at, plot.y_range(), rule);
            let next = piece.end.map_or(plot.right(), |e| x(e as f32));
            if let Some(pad) = piece.pad.filter(|_| hand || next - at >= ROOM) {
                painter.text(
                    pos2(at + 3.0, plot.top()),
                    Align2::LEFT_TOP,
                    pad + 1,
                    mono(TYPE - 2.0),
                    white.gamma_multiply(faint),
                );
            }
        }
        return;
    }
    // One piece alone has a point at each end.
    let [first, last] = spans[recorded.hand].map(x);
    let span = plot.width().max(REACH);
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
