//! The picture under the screen's lines: what the mode in the middle is
//! about, as the first version showed it. The sequencer shows the pattern
//! while stopped, and the track's sound and every track's hits while it
//! plays; a held step shows its own values; the mixer shows the EQ over
//! the spectrum, with the levels under it; a page of the instrument's
//! sound shows the curve its knobs shape; and PROJECT says what plays.
//!
//! The engine measures only the one module that shows, as a waveform or a
//! spectrum, and only while it does.

use confu_engine::status::{self, Status};
use confu_sdk::ModuleDescriptor;
use confu_session::Session;
use confu_song::{BlockId, Chain, Project, Slot, Step, Track, TrackKind, descriptor, slot_of};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::epaint::{Mesh, StrokeKind, Vertex, WHITE_UV};
use egui::{
    Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2,
};
use std::sync::Arc;

use crate::banks::{self, BankId, Page};
use crate::chains;
use crate::control::{Control, Field, Held, Param};
use crate::locks::Lock;
use crate::mixer::meters::{Meters, Source};
use crate::mode::Area;
use crate::seq::{Focus, light};
use crate::sliders::node;
use crate::view::Asks;

/// The lines' type, their height, and the space between the parts.
const TYPE: f32 = 13.0;
const LINE: f32 = 17.0;
const GAP: f32 = 6.0;
/// The held step's value.
const VALUE: f32 = 40.0;
/// How opaque a ruled line is, and a line of facts.
const RULE: f32 = 0.18;
const FACT: f32 = 0.85;
/// A step's bar is this share of its column.
const BAR: f32 = 0.56;
/// A track's light: at least this wide, this tall, this far apart; a hit
/// lights it this long, in milliseconds.
const LIGHT: f32 = 19.0;
const LIGHT_GAP: f32 = 3.0;
const HIT_MS: f64 = 115.0;
/// Where the display's frequencies are ruled, and its ends.
const HZ: [f32; 2] = [20.0, 20_000.0];
const RULED: [(f32, &str); 5] = [
    (20.0, "20"),
    (100.0, "100"),
    (1_000.0, "1K"),
    (10_000.0, "10K"),
    (20_000.0, "20K"),
];
/// The EQ curve's range up and down, the filter's, and the quietest band
/// the spectrum shows, in decibels.
const EQ_DB: f32 = 18.0;
const FILTER_DB: [f32; 2] = [-48.0, 18.0];
const QUIET: f32 = -72.0;
/// Points a curve has.
const POINTS: usize = 96;
const RATE: f32 = 48_000.0;

/// The waveform and the map it takes turns with are one widget: egui draws
/// a widget new to it twice.
const PICTURE: &str = "picture";

/// What the picture reads.
pub struct Scene<'a> {
    /// The song, its selection and its transport.
    pub session: &'a Session,
    /// The engine's status, while fresh.
    pub engine: Option<&'a Status>,
    /// The mode in the middle.
    pub area: Area,
    /// The step held.
    pub held: Option<usize>,
    /// The sliders beside it.
    pub bank: BankId,
    /// What a finger turns now.
    pub touched: Option<&'a Control>,
    /// How long ago each track last hit, in milliseconds.
    pub hit: &'a dyn Fn(BlockId) -> f64,
    /// The mixer's levels.
    pub meters: &'a Meters,
    /// Motion is reduced: no light flashes.
    pub calm: bool,
    /// The look.
    pub tokens: &'a Tokens,
}

/// What a page of the instrument's sound shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shapes {
    /// The filter, at rest and at its envelope's peak.
    Filter,
    /// The loudness of a note, held then let go.
    Envelope,
    /// The loudness of one drum voice.
    Voice(i32),
}

impl Shapes {
    /// What `page` of `track` shapes, if its instrument can draw it.
    fn of(project: &Project, track: &Track, page: Page) -> Option<Self> {
        let module = project.topology().voice(track.target)?.instrument.module;
        let shapes = match (page, &track.kind) {
            (Page::Sound | Page::Amp, TrackKind::Drum { note }) if module == "confu.drums" => {
                Self::Voice(*note as i32)
            }
            (Page::Filter, _) => Self::Filter,
            (Page::Amp, _) => Self::Envelope,
            _ => return None,
        };
        let draws = matches!(
            module,
            "confu.synth" | "confu.poly" | "confu.mono" | "confu.acid"
        );
        (draws || matches!(shapes, Self::Voice(_))).then_some(shapes)
    }
}

/// Draws the picture in `rect`, and asks the engine for what it shows.
pub fn show(ui: &mut Ui, rect: Rect, scene: &Scene, asks: &mut Asks) {
    let Some(focus) = Focus::of(scene.session) else {
        return;
    };
    let project = scene.session.project();
    // In a scope of its own: what it draws comes and goes, and must not
    // shift the ids of what stands after it.
    let scope = egui::UiBuilder::new()
        .id_salt("screen picture")
        .max_rect(rect);
    let ui = &mut ui.new_child(scope);
    let ink = colour(light(focus.track, &scene.tokens.colours)[1]);
    let mut left = rect;
    if scene.area == Area::Mixer {
        mixer(ui, left, scene, ink, asks);
        return;
    }
    let playing = scene.engine.is_some_and(|s| s.flags & status::PLAYING != 0);
    if let Some(held) = scene.held.and_then(|at| Held::of(scene.session, at)) {
        let at = scene.held.unwrap_or_default();
        step(ui, &mut left, scene, (&focus, held, at), ink);
        let map = left.with_max_y(left.top() + left.height() * if playing { 0.6 } else { 1.0 });
        pattern(ui, map, scene, &focus, Some(at), ink);
        if playing {
            wave(
                ui,
                left.with_min_y(map.bottom() + GAP),
                scene,
                &focus,
                ink,
                asks,
            );
        }
        return;
    }
    // A knob a finger turns shows its curve, whatever the page.
    let page = (scene.touched)
        .and_then(|touched| banks::page(project, focus.track, &touched.target))
        .unwrap_or(scene.bank.page);
    let facts = match scene.area {
        Area::Project => song(scene.session),
        _ => steps(&focus, scene.session),
    };
    fact(
        ui,
        take(&mut left, LINE),
        "context",
        &facts,
        colour(scene.tokens.colours.led),
    );
    if let Some(shapes) = Shapes::of(project, focus.track, page) {
        preview(ui, left, (project, focus.track, shapes), ink);
    } else if playing {
        let (row, rows) = laid(left, project.tracks().len());
        let top = left.bottom() - rows as f32 * (LINE + LIGHT_GAP) + LIGHT_GAP;
        wave(ui, left.with_max_y(top - GAP), scene, &focus, ink, asks);
        lights(ui, left.with_min_y(top), scene, &focus, row);
    } else {
        pattern(ui, left, scene, &focus, None, ink);
    }
}

/// Takes `high` points off the top of `left`.
fn take(left: &mut Rect, high: f32) -> Rect {
    let row = left.with_max_y(left.top() + high);
    left.min.y = row.bottom() + GAP;
    row
}

fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// One line of facts, cut at the display's edge, read out as one label.
fn fact(ui: &mut Ui, row: Rect, salt: &str, facts: &[String], ink: Color32) {
    let words = facts.join("  ");
    let ui = node(ui, row, salt, (Role::Label, &words));
    let ink = ink.gamma_multiply(FACT);
    let clip = row.expand2(vec2(0.0, 3.0)).intersect(ui.clip_rect());
    (ui.painter().with_clip_rect(clip)).text(
        row.left_center(),
        Align2::LEFT_CENTER,
        words.to_uppercase(),
        mono(TYPE),
        ink,
    );
}

/// The pattern edited: how many of its steps are on, and the bar showing.
fn steps(focus: &Focus, session: &Session) -> Vec<String> {
    let length = focus.length();
    let on = (0..length).filter(|&s| focus.step(s).is_some()).count();
    let mut facts = vec![Text::StepsOn.with(format!("{on}/{length}"))];
    let pages = focus.pages.count(length);
    if pages > 1 {
        let bar = focus.pages.name(session.selection().bar());
        let bars = focus.pages.name(pages - 1);
        facts.push(Text::BarOf.with(format!("{bar}/{bars}")));
    }
    let picks = session.selection().picks().iter().count();
    if picks > 0 {
        facts.push(Text::PickedSteps.with(picks));
    }
    facts
}

/// The song: what plays, its rows and its length.
fn song(session: &Session) -> Vec<String> {
    let cue = session.cue();
    let mode = if cue.song_mode {
        Text::PlaysSong
    } else {
        Text::PlaysPattern
    };
    let mut facts = vec![mode.name().to_owned()];
    if let Some(song) = session.project().song(cue.song) {
        let bars: u32 = song.rows.iter().map(|row| row.bars).sum();
        facts.push(song.name.clone());
        facts.push(Text::SongRows.with(song.rows.len()));
        facts.push(Text::SongBars.with(bars));
    }
    facts
}

/// The held step: its number, its note or its velocity in large, and what
/// else makes it play.
fn step(
    ui: &mut Ui,
    left: &mut Rect,
    scene: &Scene,
    (focus, held, at): (&Focus, Held, usize),
    ink: Color32,
) {
    let (project, track) = (scene.session.project(), focus.track);
    let read = |lock| {
        let value = Field::of(track, held, lock).value(project);
        lock.shown(track, value).0
    };
    let on = focus.step(at);
    let number = Text::StepOf.with(format!("{:02} / {:02}", at + 1, focus.length()));
    let melodic = matches!(track.kind, TrackKind::Melodic { .. });
    let large = match on {
        None => Text::StepOff.name().to_owned(),
        Some(_) if melodic => read(Lock::Note),
        Some(_) => read(Lock::Velocity),
    };
    let head = take(left, VALUE);
    let words = format!("{number} {large}");
    let group = node(ui, head, "held step", (Role::Label, &words));
    let painter = group.painter();
    let led = colour(scene.tokens.colours.led).gamma_multiply(FACT);
    painter.text(
        head.left_center(),
        Align2::LEFT_CENTER,
        number.to_uppercase(),
        mono(TYPE),
        led,
    );
    painter.text(
        head.right_center(),
        Align2::RIGHT_CENTER,
        large,
        mono(VALUE),
        ink,
    );
    let facts = on.map_or_else(Vec::new, |step| {
        let mut facts = Vec::new();
        if melodic {
            facts.push(Text::VelIs.with(read(Lock::Velocity)));
            if !step.chord.is_empty() {
                facts.push(read(Lock::Chord));
            }
            facts.push(Text::LengthIs.with(read(Lock::Length)));
        }
        facts.push(read(Lock::Condition));
        if step.chance < 1.0 {
            facts.push(format!("{}%", read(Lock::Chance)));
        }
        if step.ratchet > 1 {
            facts.push(read(Lock::Ratchet));
        }
        if step.micro != 0.0 {
            facts.push(Text::MicroIs.with(read(Lock::Micro)));
        }
        if step.accent {
            facts.push(Text::Accent.name().to_owned());
        }
        if !step.locks.is_empty() {
            facts.push(Text::LocksOn.with(step.locks.len()));
        }
        facts
    });
    if !facts.is_empty() {
        fact(ui, take(left, LINE), "held facts", &facts, led);
    }
}

/// The pattern: a bar a step as tall as its velocity and as opaque as its
/// chance, moved by its timing, with a tick a ratchet over it and a dot
/// under a condition. Beats are ruled; the playhead runs under them.
fn pattern(
    ui: &mut Ui,
    rect: Rect,
    scene: &Scene,
    focus: &Focus,
    held: Option<usize>,
    ink: Color32,
) {
    let length = focus.length().max(1);
    let on = (0..length).filter(|&s| focus.step(s).is_some()).count();
    let label = Text::PatternMap.with(format!("{on}/{length}"));
    let salt = held.map_or(PICTURE, |_| "pattern map");
    let ui = node(ui, rect, salt, (Role::Image, &label));
    let painter = ui.painter();
    let wide = rect.width() / length as f32;
    let floor = rect.bottom() - 10.0;
    let rule = Stroke::new(1.0, ink.gamma_multiply(RULE));
    let milk = colour(scene.tokens.colours.milk_100);
    let head = (scene.engine).and_then(|s| focus.playing(scene.session.project(), s));
    for at in 0..length {
        let left = rect.left() + at as f32 * wide;
        if at % 4 == 0 {
            painter.vline(left, rect.top()..=floor, rule);
        }
        if let Some(step) = focus.step(at) {
            bar(painter, (left, wide), (rect.top() + 14.0, floor), step, ink);
        }
        let cell = |top, bottom| {
            Rect::from_min_max(pos2(left + 1.0, top), pos2(left + wide - 1.0, bottom))
        };
        if head == Some(at) {
            painter.rect_filled(cell(rect.bottom() - 2.0, rect.bottom()), 0.0, milk);
        }
        if held == Some(at) {
            let line = Stroke::new(1.0, milk);
            painter.rect_stroke(cell(rect.top(), floor), 0.0, line, StrokeKind::Inside);
        }
    }
    painter.hline(rect.x_range(), floor, rule);
}

/// One step's bar in its column, between its tallest and the floor.
fn bar(
    painter: &Painter,
    (left, wide): (f32, f32),
    (top, floor): (f32, f32),
    step: &Step,
    ink: Color32,
) {
    let width = (wide * BAR).max(2.0);
    let x = left + (wide - width) / 2.0 + step.micro as f32 * wide;
    let up = (step.velocity as f32 * (floor - top)).max(3.0);
    let lit = |top: f32, high: f32| Rect::from_min_size(pos2(x, top), vec2(width, high));
    let shown = ink.gamma_multiply(0.3 + 0.7 * step.chance as f32);
    painter.rect_filled(lit(floor - up, up), 0.0, shown);
    // Hits kept as played show as a ratchet's do; a chord's are one.
    let struck = step.hits.chunk_by(|a, b| a.time == b.time).count() as u32;
    for tick in 1..step.ratchet.max(struck).min(5) {
        painter.rect_filled(lit(floor - up - 3.0 * tick as f32, 1.5), 0.0, ink);
    }
    if step.condition != 0 {
        painter.circle_filled(pos2(left + wide / 2.0, floor + 5.0), 2.0, ink);
    }
}

/// The last module `track`'s sound goes through before the mixer.
fn ends(project: &Project, track: &Track) -> Option<BlockId> {
    let voice = project.topology().voice(track.target)?;
    Some(voice.effects.last().map_or(voice.instrument.id, |b| b.id))
}

/// What the engine heard of `block`.
fn sight<'a>(scene: &Scene<'a>, block: BlockId) -> Option<&'a status::Sight> {
    let slot = slot_of(scene.session.project(), block);
    let sight = scene.engine?.sight.as_ref()?;
    (Some(u32::from(sight.slot)) == slot).then_some(sight)
}

/// The track's sound now, a column at a time.
fn wave(ui: &mut Ui, rect: Rect, scene: &Scene, focus: &Focus, ink: Color32, asks: &mut Asks) {
    let Some(block) = ends(scene.session.project(), focus.track) else {
        return;
    };
    asks.look = Some((block, false));
    let ui = node(ui, rect, PICTURE, (Role::Image, Text::Waveform.name()));
    let painter = ui.painter();
    let y = |x: f32| rect.center().y - x * rect.height() * 0.45;
    let Some(sight) = sight(scene, block) else {
        painter.hline(rect.x_range(), y(0.0), Stroke::new(1.0, ink));
        return;
    };
    let count = sight.picture.columns().count().max(1);
    let wide = rect.width() / count as f32;
    let mut mesh = Mesh::default();
    for (n, [low, high]) in sight.picture.columns().enumerate() {
        let left = rect.left() + (n as f32 + 0.2) * wide;
        let (top, bottom) = (y(high), y(low));
        let bar = Rect::from_min_max(
            pos2(left, top - 0.5),
            pos2(left + 0.6 * wide, bottom.max(top) + 0.5),
        );
        mesh.add_colored_rect(bar, ink);
    }
    painter.add(mesh);
}

/// How many lights stand in a row across `rect`, and the rows `count` take.
fn laid(rect: Rect, count: usize) -> (usize, usize) {
    let row = (((rect.width() + LIGHT_GAP) / (LIGHT + LIGHT_GAP)) as usize).max(1);
    (row, count.div_ceil(row))
}

/// A light a track, its number in it, `row` of them across `area`: a hit
/// fills it.
fn lights(ui: &mut Ui, area: Rect, scene: &Scene, focus: &Focus, row: usize) {
    let tracks = scene.session.project().tracks();
    let columns = tracks.len().min(row).max(1) as f32;
    let wide = (area.width() - LIGHT_GAP * (columns - 1.0)) / columns;
    let c = &scene.tokens.colours;
    let label = (Role::Image, Text::TrackHits.name());
    let ui = node(ui, area, "track hits", label);
    for (n, track) in tracks.iter().enumerate() {
        let at = vec2(
            (n % row) as f32 * (wide + LIGHT_GAP),
            (n / row) as f32 * (LINE + LIGHT_GAP),
        );
        let cell = Rect::from_min_size(area.min + at, vec2(wide, LINE));
        let ink = colour(light(track, c)[1]);
        let hit = !scene.calm && (scene.hit)(track.seq) < HIT_MS;
        let edge = if track.seq == focus.track.seq {
            ink
        } else {
            colour(c.milk_100).gamma_multiply(RULE)
        };
        let painter = ui.painter();
        if hit {
            painter.rect_filled(cell, 2.0, ink);
        }
        painter.rect_stroke(cell, 2.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        let words = if hit { colour(c.screen) } else { ink };
        let font = mono(TYPE - 1.0);
        painter.text(cell.center(), Align2::CENTER_CENTER, n + 1, font, words);
    }
}

/// Where `hz` falls across `plot`, by octaves.
fn across(plot: Rect, hz: f32) -> f32 {
    let octaves = |hz: f32| (hz / HZ[0]).log2();
    plot.left() + octaves(hz) / octaves(HZ[1]) * plot.width()
}

/// The frequencies a curve has its points at.
fn heard() -> impl Iterator<Item = f32> + Clone {
    (0..POINTS).map(|n| HZ[0] * (HZ[1] / HZ[0]).powf(n as f32 / (POINTS - 1) as f32))
}

/// Rules `plot` by frequency, the figures under it.
fn axis(painter: &Painter, plot: Rect, ink: Color32, led: Color32) {
    for (n, (hz, name)) in RULED.into_iter().enumerate() {
        let x = across(plot, hz);
        let to = match n {
            0 => Align2::LEFT_TOP,
            n if n + 1 == RULED.len() => Align2::RIGHT_TOP,
            _ => {
                let line = Stroke::new(1.0, ink.gamma_multiply(RULE));
                painter.vline(x, plot.y_range(), line);
                Align2::CENTER_TOP
            }
        };
        painter.text(
            pos2(x, plot.bottom() + 2.0),
            to,
            name,
            mono(TYPE - 1.0),
            led,
        );
    }
}

/// The mixer: the selected strip's spectrum, a channel's EQ over it, and
/// how loud the strip and the master are.
fn mixer(ui: &mut Ui, rect: Rect, scene: &Scene, ink: Color32, asks: &mut Asks) {
    let project = scene.session.project();
    let topology = project.topology();
    let c = &scene.tokens.colours;
    let led = colour(c.led);
    let chain = chains::current(scene.session);
    let last = |blocks: &[confu_song::Block]| blocks.last().map(|b| b.id);
    let mut channel = None;
    let (block, source) = match chain {
        Some(Chain::Master) => (Some(topology.limiter), Some(Source::Output)),
        Some(Chain::Return(send)) => (
            topology.return_on(send).and_then(|r| last(&r.effects)),
            Some(Source::Channel(topology.bus, send as u8)),
        ),
        Some(Chain::Group(strip)) => (topology.group(strip).and_then(|g| last(&g.effects)), None),
        _ => {
            let track = Focus::of(scene.session).map(|f| f.track);
            channel = track
                .and_then(|t| topology.voice(t.target))
                .map(|v| v.channel);
            let source = channel.map(|at| Source::Channel(Slot::MIXER, at as u8));
            (track.and_then(|t| ends(project, t)), source)
        }
    };
    let ink = if channel.is_some() { ink } else { led };
    let sends = channel.map_or_else(Vec::new, |at| sends(project, at));
    let rows = if sends.is_empty() { 2.0 } else { 3.0 };
    let plot = rect.with_max_y(rect.bottom() - rows * LINE - LINE - GAP);
    let label = if channel.is_some() {
        Text::SpectrumEq
    } else {
        Text::Spectrum
    };
    let group = node(ui, plot, "spectrum", (Role::Image, label.name()));
    let painter = group.painter();
    axis(
        &painter.with_clip_rect(rect),
        plot,
        ink,
        led.gamma_multiply(FACT),
    );
    let sight = block.and_then(|block| {
        asks.look = Some((block, true));
        sight(scene, block)
    });
    if let Some(sight) = sight {
        let wide = plot.width() / sight.picture.db().count().max(1) as f32;
        let mut mesh = Mesh::default();
        for (n, db) in sight.picture.db().enumerate().filter(|(_, db)| *db > QUIET) {
            let up = (1.0 - db / QUIET).min(1.0) * plot.height();
            let left = plot.left() + (n as f32 + 0.15) * wide;
            let bar = Rect::from_min_max(
                pos2(left, plot.bottom() - up),
                pos2(left + 0.7 * wide, plot.bottom()),
            );
            mesh.add_colored_rect(bar, ink.gamma_multiply(0.3));
        }
        painter.add(mesh);
    }
    if let Some(at) = channel {
        let eq = crate::mixer::eq(project, at);
        let curve = heard()
            .zip(eq.response_curve(heard(), RATE))
            .map(|(hz, db)| {
                let up = (db / EQ_DB).clamp(-1.0, 1.0) * plot.height() / 2.0;
                pos2(across(plot, hz), plot.center().y - up)
            });
        painter.line(curve.collect(), Stroke::new(2.0, ink));
    }

    asks.loudness = true;
    let mut left = rect.with_min_y(plot.bottom() + LINE + GAP);
    let mut row = || {
        let row = left.with_max_y(left.top() + LINE);
        left.min.y = row.bottom();
        row
    };
    let fresh = scene.engine.is_some();
    let peak = |source| {
        db(if fresh {
            scene.meters.peak(source)
        } else {
            0.0
        })
    };
    let mut strip = Vec::new();
    if let Some(source) = source {
        strip.push(Text::PeakIs.with(peak(source)));
    }
    // A channel's sound is tapped before its fader, its peak read after.
    let rms = if channel.is_some() {
        Text::InputRmsIs
    } else {
        Text::RmsIs
    };
    strip.push(rms.with(db(sight.map_or(0.0, |s| s.rms))));
    fact(ui, row(), "strip levels", &strip, colour(c.milk_100));
    let loud = scene.engine.and_then(|s| s.loudness);
    let lufs = loud
        .map(|l| l.integrated)
        .filter(|&l| f64::from(l) > status::SILENCE_LUFS)
        .map_or_else(|| "−∞".to_owned(), |l| minus(format!("{l:.1}")));
    let limiter = slot_of(project, topology.limiter).and_then(|s| u16::try_from(s).ok());
    let gain = (limiter.zip(scene.engine)).map_or(1.0, |(slot, s)| s.gains.of(slot));
    let master = [
        Text::MasterIs.with(peak(Source::Output)),
        Text::LufsIs.with(lufs),
        Text::LimitIs.with(minus(format!("{:.1}", 20.0 * gain.max(1e-5).log10() + 0.0))),
    ];
    fact(ui, row(), "master levels", &master, led);
    if !sends.is_empty() {
        fact(ui, row(), "sends", &sends, led);
    }
}

/// What the channel `at` sends to each return.
fn sends(project: &Project, at: usize) -> Vec<String> {
    let returns = &project.topology().returns;
    (returns.iter())
        .filter_map(|r| {
            let letter = chains::letter(r.send);
            let id = format!("ch{}_send_{}", at + 1, letter.to_ascii_lowercase());
            let param = Param::of(project, Slot::MIXER, &id)?;
            let reads = param.reads(param.value(project));
            Some(format!(
                "{} {reads}",
                chains::name(r.send, r.effects.first())
            ))
        })
        .collect()
}

/// A gain in decibels, one place after the point.
fn db(gain: f32) -> String {
    if gain < 1e-5 {
        return "−∞".to_owned();
    }
    minus(format!("{:.1}", 20.0 * gain.log10()))
}

/// A figure with a true minus, and no minus before nothing.
fn minus(figure: String) -> String {
    if figure == "-0.0" {
        return "0.0".to_owned();
    }
    figure.replace('-', "−")
}

/// A drawn curve, from 0 at the foot to 1 at the top, with the one it
/// moves to, and what its width spans.
struct Curves {
    of: (BlockId, Shapes, Vec<f32>),
    main: Vec<f32>,
    ghost: Vec<f32>,
    seconds: f32,
}

/// The curve the page's knobs shape, by the instrument's own sound: worked
/// out again only when one of its values changes.
fn preview(
    ui: &mut Ui,
    rect: Rect,
    (project, track, shapes): (&Project, &Track, Shapes),
    ink: Color32,
) {
    let module = project
        .topology()
        .voice(track.target)
        .map(|v| v.instrument.module);
    let Some(descriptor) = module.and_then(descriptor) else {
        return;
    };
    let values = |block| -> Option<Vec<f32>> {
        (descriptor.params.iter())
            .map(|p| Param::of(project, block, p.id).map(|p| p.value(project) as f32))
            .collect()
    };
    let Some(values) = values(track.target) else {
        return;
    };
    let id = egui::Id::unique("sound preview");
    let of = (track.target, shapes, values);
    let kept = ui.data(|d| d.get_temp::<Arc<Curves>>(id));
    let curves = kept.filter(|c| c.of == of).unwrap_or_else(|| {
        let curves = Arc::new(curves(descriptor, of));
        ui.data_mut(|d| d.insert_temp(id, curves.clone()));
        curves
    });
    let (name, plot) = (
        match shapes {
            Shapes::Filter => Text::FilterPreview.name().to_owned(),
            Shapes::Envelope => Text::EnvelopePreview.with(span(curves.seconds)),
            Shapes::Voice(_) => Text::VoicePreview.with(span(curves.seconds)),
        },
        rect.with_min_y(rect.top() + LINE + 2.0)
            .with_max_y(rect.bottom() - if shapes == Shapes::Filter { LINE } else { 0.0 }),
    );
    let group = node(ui, rect, "preview", (Role::Image, &name));
    let painter = group.painter();
    painter.text(
        rect.left_top(),
        Align2::LEFT_TOP,
        name.to_uppercase(),
        mono(TYPE),
        ink.gamma_multiply(FACT),
    );
    if shapes == Shapes::Filter {
        axis(painter, plot, ink, ink.gamma_multiply(FACT));
    } else {
        for quarter in 1..4 {
            let x = plot.left() + plot.width() * quarter as f32 / 4.0;
            let line = Stroke::new(1.0, ink.gamma_multiply(RULE));
            painter.vline(x, plot.y_range(), line);
        }
    }
    let points = |curve: &[f32]| -> Vec<Pos2> {
        (curve.iter().enumerate())
            .map(|(n, up)| {
                let x = plot.left() + plot.width() * n as f32 / (POINTS - 1) as f32;
                pos2(x, plot.bottom() - up * plot.height())
            })
            .collect()
    };
    let main = points(&curves.main);
    painter.add(under(&main, plot.bottom(), ink.gamma_multiply(0.18)));
    painter.line(main, Stroke::new(2.0, ink));
    let ghost = Stroke::new(1.5, ink.gamma_multiply(0.6));
    painter.extend(Shape::dashed_line(&points(&curves.ghost), ghost, 4.0, 4.0));
}

/// A time in words.
fn span(seconds: f32) -> String {
    if seconds < 1.0 {
        format!("{:.0} ms", seconds * 1000.0)
    } else {
        format!("{seconds:.1} s")
    }
}

/// The area from a curve down to `base`.
fn under(curve: &[Pos2], base: f32, ink: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for (n, p) in (0u32..).zip(curve) {
        for y in [p.y, base] {
            mesh.vertices.push(Vertex {
                pos: pos2(p.x, y),
                uv: WHITE_UV,
                color: ink,
            });
        }
        if n > 0 {
            mesh.add_triangle(2 * n - 2, 2 * n - 1, 2 * n);
            mesh.add_triangle(2 * n - 1, 2 * n, 2 * n + 1);
        }
    }
    mesh
}

/// Works the curves out by the instrument's own sound.
fn curves(module: &ModuleDescriptor, of: (BlockId, Shapes, Vec<f32>)) -> Curves {
    use confu_modules::{acid, drums, mono, poly, synth};
    let (_, shapes, values) = &of;
    let (mut main, mut ghost, mut seconds) = (vec![0.0; POINTS], Vec::new(), 0.0);
    match *shapes {
        Shapes::Filter => {
            let response = match module.id {
                "confu.poly" => poly::filter_response_db,
                "confu.mono" => mono::filter_response_db,
                "confu.acid" => acid::filter_response_db,
                _ => synth::filter_response_db,
            };
            let [low, high] = FILTER_DB;
            let drawn = |env| {
                let up = |hz| (response(values, env, hz, RATE) - low) / (high - low);
                heard().map(|hz| up(hz).clamp(0.0, 1.0)).collect()
            };
            (main, ghost) = (drawn(0.0), drawn(1.0));
        }
        Shapes::Envelope => {
            let ms = |id| module.param_index(id).map_or(0.0, |at| values[at]);
            let hold = (ms("attack") + ms("decay")).clamp(100.0, 4_000.0) * 1.3;
            seconds = (hold + ms("release").clamp(50.0, 4_000.0)) / 1000.0;
            let curve = match module.id {
                "confu.poly" => poly::amp_curve,
                "confu.mono" => mono::amp_curve,
                "confu.acid" => acid::amp_curve,
                _ => synth::amp_curve,
            };
            curve(values, hold, seconds, &mut main);
        }
        Shapes::Voice(note) => {
            seconds = drums::voice_seconds(values, note);
            drums::voice_curve(values, note, seconds, &mut main);
        }
    }
    if *shapes != Shapes::Filter {
        let most = main.iter().fold(1.0_f32, |m, x| m.max(*x));
        main.iter_mut().for_each(|x| *x /= most);
    }
    Curves {
        of,
        main,
        ghost,
        seconds,
    }
}
