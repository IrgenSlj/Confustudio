//! The picture under the screen's lines: what the mode in the middle is
//! about, as the first version showed it. The sequencer shows the pattern
//! while stopped, and the track's sound and every track's hits while it
//! plays; a held step shows its own values; the mixer shows the EQ over
//! the spectrum, with the levels under it; a page of the sliders shows
//! what they shape ([`sound`], [`mix`]), with a point for a finger on each
//! part ([`hand`]); and PROJECT says what plays.
//!
//! The engine measures only the one module that shows, as a waveform or a
//! spectrum, and only while it does.

use confu_engine::status::{self, Show, Status};
use confu_session::Session;
use confu_song::{BlockId, Chain, Project, Slot, Step, Track, TrackKind, slot_of};
use confu_widgets::dots::Font;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Colours, Tokens};
use egui::accesskit::Role;
use egui::epaint::{Mesh, StrokeKind, Vertex, WHITE_UV};
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, Ui, pos2, vec2};

use crate::action::Area;
use crate::asks::Asks;
use crate::banks::{self, Bank, BankId, Page};
use crate::chains;
use crate::control::{Control, Field, Held, Locks, Param};
use crate::cuts::Cuts;
use crate::locks::Lock;
use crate::mixer::meters::{Meters, Source};
use crate::node::node;
use crate::play::Modes;
use crate::seq::{Focus, light};
use crate::studies::Studies;
use crate::taps::Taps;

mod hand;
mod mix;
mod recording;
mod sound;
mod tuner;

use sound::View;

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
/// The ends of the display's frequencies, and the ones it names.
const HZ: [f32; 2] = [20.0, 20_000.0];
const NAMED: [(f32, &str); 4] = [
    (100.0, "100"),
    (600.0, "600"),
    (4_000.0, "4K"),
    (10_000.0, "10K"),
];
/// The low, middle and high bands, end to end.
const SPLIT: [f32; 4] = [HZ[0], 600.0, 4_000.0, HZ[1]];
/// The EQ curve's range up and down, and the quietest band the spectrum
/// shows, in decibels.
const EQ_DB: f32 = 18.0;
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
    /// Whether the instrument lies over it, whose sound shows first.
    pub sound: bool,
    /// The mode in the middle.
    pub area: Area,
    /// What is known of the song's recordings.
    pub studies: &'a Studies,
    /// The recording that plays to be cut where it is tapped.
    pub taps: Option<&'a Taps>,
    /// How the pads play, and the pad of a kit in hand.
    pub modes: &'a Modes,
    /// The step held.
    pub held: Option<usize>,
    /// The scene held.
    pub locking: Option<usize>,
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
    /// The look, and the speaker's letters.
    pub tokens: &'a Tokens,
    pub font: &'a Font,
}

/// What the sliders beside the picture shape.
enum Shows<'a> {
    /// The recording its sampler plays, locked the same way.
    Recording(Cuts<'a>, Option<Locks>),
    /// The instrument's sound, locked by the held step or scene.
    Sound(View, Option<Locks>),
    /// The channel's EQ.
    Eq(usize),
    /// Its pan and its sends, from this one on.
    Sends(usize),
    /// The pitch it plays.
    Tuner,
}

impl<'a> Scene<'a> {
    fn playing(&self) -> bool {
        self.engine.is_some_and(|s| s.flags & status::PLAYING != 0)
    }

    /// What the sliders of `focus`'s track shape now, if a picture shows
    /// it: the bank beside, or the page of a knob a finger turns. PERFORM
    /// leaves the picture to a held step, and PROJECT has the song's.
    fn shows(&self, focus: &Focus<'a>) -> Option<Shows<'a>> {
        let project = self.session.project();
        let track = &*self.modes.sounding(focus.track);
        if !self.sound && matches!(self.area, Area::Mixer | Area::Project) {
            return None;
        }
        let held = self.held.and_then(|at| Held::of(self.session, at));
        let all = banks::of(project, track, false, held);
        let bank: &Bank = all.get(banks::place(&all, self.bank))?;
        let quiet = held.is_some();
        let turned = self
            .touched
            .and_then(|t| banks::page(project, track, &t.target));
        let page = match turned {
            // PERFORM has the filter's knobs in its own picture.
            Some(Page::Filter) if bank.id.page == Page::Main && !quiet => Page::Main,
            Some(page) if held.is_none() => page,
            _ => bank.id.page,
        };
        if page == Page::Mix {
            let channel = project.topology().voice(track.target)?.channel;
            return Some(match bank.name {
                Text::BankSends => {
                    let from = all.iter().position(|b| b.name == Text::BankSends)?;
                    Shows::Sends(banks::place(&all, self.bank) - from)
                }
                _ => Shows::Eq(channel),
            });
        }
        if page == Page::Tune {
            return Some(Shows::Tuner);
        }
        if page == Page::Main && quiet && !self.sound {
            return None;
        }
        let locks = (self.locking.map(Locks::Scene)).or(held.map(Locks::Step));
        if let Some(cuts) = recording::of(self, focus.track, page) {
            return Some(Shows::Recording(cuts, locks));
        }
        let first = (self.sound && page == Page::Main).then_some(Page::Sound);
        let view = View::of(project, track, page);
        let view = view.or_else(|| View::of(project, track, first?));
        view.map(|view| Shows::Sound(view, locks))
    }
}

/// What the picture's points do, in a line, if it has some.
pub fn hint(ctx: &egui::Context, scene: &Scene) -> Option<Text> {
    let focus = Focus::of(scene.session)?;
    Some(match scene.shows(&focus)? {
        Shows::Recording(..) if scene.taps.is_some() => Text::HintTaps,
        Shows::Recording(cuts, _) => recording::hint(&cuts),
        Shows::Sound(view, _) => view.hint(),
        Shows::Eq(_) => Text::HintEq,
        Shows::Sends(_) => Text::HintSends,
        Shows::Tuner => tuner::hint(ctx, scene, &focus),
    })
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
    let ink = colour(light(focus.track, scene.tokens)[1]);
    let mut left = rect;
    if scene.area == Area::Mixer && !scene.sound {
        mixer(ui, left, scene, asks);
        return;
    }
    let playing = scene.playing();
    match scene.shows(&focus) {
        Some(Shows::Sound(view, held)) => {
            let track = &*scene.modes.sounding(focus.track);
            sound::show(ui, rect, scene, (&focus, track, view, held), ink, asks);
            return;
        }
        Some(Shows::Recording(cuts, held)) => {
            let of = (focus.track, &cuts, held);
            recording::show(ui, rect, scene, of, ink, asks);
            return;
        }
        Some(Shows::Eq(at)) => {
            mix::eq(ui, rect, scene, (at, focus.track, true), asks);
            return;
        }
        Some(Shows::Sends(first)) => {
            mix::sends(ui, rect, scene, (focus.track, first), asks);
            return;
        }
        Some(Shows::Tuner) => {
            tuner::show(ui, rect, scene, &focus, asks);
            return;
        }
        None => {}
    }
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
    // The picture shows how many steps are on; this tells who can't see it.
    let on = |&s: &usize| focus.lit(s, scene.modes).is_some();
    let on = (0..focus.length()).filter(on).count();
    let count = Text::StepsOn.with(format!("{on}/{}", focus.length()));
    node(ui, left, "steps", (Role::Label, &count));
    let facts = facts(&focus, scene);
    if !facts.is_empty() {
        let ink = colour(scene.tokens.colours.led);
        fact(ui, take(&mut left, LINE), "context", &facts, ink);
    }
    if playing {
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
pub(crate) fn fact(ui: &mut Ui, row: Rect, salt: &str, facts: &[String], ink: Color32) {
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

/// What the picture of the steps does not tell: the bar showing, of more
/// than one, and how many steps are picked.
fn facts(focus: &Focus, scene: &Scene) -> Vec<String> {
    let session = scene.session;
    let mut facts = Vec::new();
    let pages = focus.pages.count(focus.length());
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
    let on = focus.lit(at, scene.modes);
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
        // Its rule in words, or that it always plays.
        let rule = crate::seq::rule(project, track, step).1;
        facts.push(rule.unwrap_or_else(|| read(Lock::Condition)));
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
    let on = |&s: &usize| focus.lit(s, scene.modes).is_some();
    let on = (0..length).filter(on).count();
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
        if let Some(step) = focus.lit(at, scene.modes) {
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
    asks.look = Some((block, Show::Wave));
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
        let ink = colour(light(track, scene.tokens)[1]);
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

/// Rules `plot` between the bands, its frequencies named under it.
fn axis(painter: &Painter, plot: Rect, c: &Colours) {
    let line = Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RULE));
    for hz in &SPLIT[1..3] {
        painter.vline(across(plot, *hz), plot.y_range(), line);
    }
    for (hz, name) in NAMED {
        let at = pos2(across(plot, hz), plot.bottom() + 2.0);
        let font = mono(TYPE - 1.0);
        painter.text(at, Align2::CENTER_TOP, name, font, colour(c.grey_400));
    }
}

/// The mixer: the selected strip's spectrum, a channel's EQ over it, and
/// how loud the strip and the master are.
fn mixer(ui: &mut Ui, rect: Rect, scene: &Scene, asks: &mut Asks) {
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
    let sends = channel.map_or_else(Vec::new, |at| sends(project, at));
    let rows = if sends.is_empty() { 2.0 } else { 3.0 };
    let plot = rect.with_max_y(rect.bottom() - rows * LINE - LINE - GAP);
    let track = Focus::of(scene.session).map(|f| f.track);
    if let Some((at, track)) = channel.zip(track) {
        mix::eq(
            ui,
            plot.with_max_y(plot.bottom() + LINE),
            scene,
            (at, track, false),
            asks,
        );
    } else {
        let group = node(ui, plot, "spectrum", (Role::Image, Text::Spectrum.name()));
        axis(&group.painter().with_clip_rect(rect), plot, c);
        spectrum(&group, plot, scene, block, (bands(c), 1.0), asks);
    }
    let sight = block.and_then(|block| sight(scene, block));

    asks.loudness = true;
    let mut left = rect.with_min_y(plot.bottom() + LINE + GAP);
    let mut row = || {
        let row = left.with_max_y(left.top() + LINE);
        left.min.y = row.bottom();
        row
    };
    let fresh = scene.engine.is_some();
    let peak = |source| {
        if fresh {
            scene.meters.peak(source)
        } else {
            0.0
        }
    };
    // Figures of silence tell nothing: a line shows once it has a sound.
    let heard = |gain: f32| gain >= SILENT;
    let mut strip = Vec::new();
    let loudest = source.map(peak);
    if let Some(loudest) = loudest {
        strip.push(Text::PeakIs.with(db(loudest)));
    }
    // A channel's sound is tapped before its fader, its peak read after.
    let rms = if channel.is_some() {
        Text::InputRmsIs
    } else {
        Text::RmsIs
    };
    let steady = sight.map_or(0.0, |s| s.rms);
    strip.push(rms.with(db(steady)));
    let at = row();
    if heard(steady) || loudest.is_some_and(heard) {
        fact(ui, at, "strip levels", &strip, colour(c.milk_100));
    }
    let loud = scene.engine.and_then(|s| s.loudness);
    let measured = loud
        .map(|l| l.integrated)
        .filter(|&l| f64::from(l) > status::SILENCE_LUFS);
    let lufs = measured.map_or_else(|| "−∞".to_owned(), |l| minus(format!("{l:.1}")));
    let limiter = slot_of(project, topology.limiter).and_then(|s| u16::try_from(s).ok());
    let gain = (limiter.zip(scene.engine)).map_or(1.0, |(slot, s)| s.gains.of(slot));
    let master = [
        Text::MasterIs.with(db(peak(Source::Output))),
        Text::LufsIs.with(lufs),
        Text::LimitIs.with(minus(format!("{:.1}", 20.0 * gain.max(1e-5).log10() + 0.0))),
    ];
    let at = row();
    if measured.is_some() || heard(peak(Source::Output)) {
        fact(ui, at, "master levels", &master, led);
    }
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
            let early = Param::of(project, Slot::MIXER, &format!("{id}_pre"))
                .is_some_and(|p| p.value(project) >= 0.5);
            let point = early.then(|| format!(" {}", Text::SendPre.name()));
            Some(format!(
                "{} {reads}{}",
                chains::name(r.send, r.effects.first()),
                point.unwrap_or_default()
            ))
        })
        .collect()
}

/// A gain under this is silence.
const SILENT: f32 = 1e-5;

/// A gain in decibels, one place after the point.
fn db(gain: f32) -> String {
    if gain < SILENT {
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

/// The area from a curve down to `base`, or up to it, from the first ink
/// at the curve to the second there.
pub(crate) fn under(curve: &[Pos2], base: f32, inks: [Color32; 2]) -> Mesh {
    let mut mesh = Mesh::default();
    for (n, p) in (0u32..).zip(curve) {
        for (y, color) in [p.y, base].into_iter().zip(inks) {
            mesh.vertices.push(Vertex {
                pos: pos2(p.x, y),
                uv: WHITE_UV,
                color,
            });
        }
        if n > 0 {
            mesh.add_triangle(2 * n - 2, 2 * n - 1, 2 * n);
            mesh.add_triangle(2 * n - 1, 2 * n, 2 * n + 1);
        }
    }
    mesh
}

/// `rect` filled from the first ink at its left to the second at its
/// right.
fn ramp(rect: Rect, inks: [Color32; 2]) -> Mesh {
    let mut mesh = Mesh::default();
    for (x, color) in [rect.left(), rect.right()].into_iter().zip(inks) {
        for y in [rect.top(), rect.bottom()] {
            mesh.vertices.push(Vertex {
                pos: pos2(x, y),
                uv: WHITE_UV,
                color,
            });
        }
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    mesh
}

/// The colours of the low, middle and high bands.
fn bands(c: &Colours) -> [Color32; 3] {
    [c.band_low, c.band_mid, c.band_high].map(colour)
}

/// What the engine heard of `block`, a bar a band across `plot` in the
/// colour of its third, `solid` opaque.
fn spectrum(
    ui: &Ui,
    plot: Rect,
    scene: &Scene,
    block: Option<BlockId>,
    (inks, solid): ([Color32; 3], f32),
    asks: &mut Asks,
) {
    let Some(block) = block else {
        return;
    };
    asks.look = Some((block, Show::Bands));
    let Some(sight) = sight(scene, block) else {
        return;
    };
    let wide = plot.width() / sight.picture.db().count().max(1) as f32;
    for (n, db) in sight.picture.db().enumerate().filter(|(_, db)| *db > QUIET) {
        let up = (1.0 - db / QUIET).min(1.0) * plot.height();
        let left = plot.left() + (n as f32 + 0.05) * wide;
        let bar = Rect::from_min_max(
            pos2(left, plot.bottom() - up),
            pos2(left + 0.9 * wide, plot.bottom()),
        );
        let third = usize::from(left >= across(plot, SPLIT[1]))
            + usize::from(left >= across(plot, SPLIT[2]));
        let ends = [bar.left_top(), bar.right_top()];
        let ink = [solid, 0.6 * solid].map(|a| inks[third].gamma_multiply(a));
        ui.painter().add(under(&ends, bar.bottom(), ink));
    }
}
