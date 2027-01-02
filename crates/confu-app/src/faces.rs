//! The controls of a face drawn from its board, under a finger: keys, switches that
//! stay down, keys that light one of a row and hot cue pads, which light;
//! faders, switches and levers, which slide; digital sliders, whose
//! segments light as the screen's do; knobs, which turn and light their
//! ring of dots. Each draws live over the
//! face as it stands, from the looks its board and control sheet give
//! it. Where they stand lives here, one set per product, kept while
//! another shows; what a next visit finds again is in `kept`.

use std::sync::Arc;

use egui::emath::Rot2;
use egui::epaint::Shape;
use egui::{Context, Id, Pos2, Rect, TextureHandle, Ui, Vec2, vec2};

use confu_widgets::board::{Board, Faces, Placed};
use confu_widgets::sort_few;
use confu_widgets::tokens::Tokens;

use crate::asks::Asks;
use crate::perform::names::Name;
use crate::seq::mix;
use crate::sliders;
pub(crate) use deck::{Light, Transport};
pub(crate) use kept::{Cues, Hand};
use plan::{dial, digital, lamp, rig};

mod auto;
mod blend;
mod deck;
mod effects;
mod input;
mod kept;
mod meter;
mod plan;
mod prints;
mod semantic;
mod source;
mod waves;
pub(crate) use semantic::{pedals_key, stepped};
pub(crate) use source::{Ear, Feed};
pub(crate) use waves::{Aim, Part, Shown};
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
    /// The printed numbers that follow the player's deck or the mixer's
    /// effects.
    prints: Option<Arc<prints::Prints>>,
    /// The keys that work the player's deck, by lamp.
    keys: Vec<(usize, deck::Key)>,
    /// The keys that work the mixer's beat effects, by lamp.
    effects: Vec<(usize, effects::Key)>,
    /// The selectors of the mixer's channels, by lamp, and their channels.
    sources: Vec<(usize, usize)>,
    /// The player's switches its deck reads, and its tempo fader.
    slip: Option<usize>,
    sync: Option<usize>,
    quantize: Option<usize>,
    master: Option<usize>,
    tempo: Option<usize>,
    direction: Option<usize>,
    /// What the mixer's controls set.
    wires: Vec<blend::Wire>,
    meters: Vec<meter::Meter>,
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
    /// The state it shows while its loop plays.
    looped: Option<u8>,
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
    /// Where it stands until it is moved.
    rest: f32,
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
    /// Where it is drawn, from 0 fully left to 1.
    start: f32,
    /// Where it stands until it is moved.
    rest: f32,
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
    let (prints, looks) = prints::Prints::of(board, faces, at);
    live.prints = Some(Arc::new(prints));
    live.turned.extend(looks);
    for kind in &board.kinds {
        use semantic::Binding;
        let name = &board.controls[usize::from(kind.control)];
        let (binding, rect) = if let Some(lamp) = lamp(board, &paint, kind, name) {
            let i = live.lamps.len();
            let rect = lamp.rect;
            match &**name {
                PLAY => live.play = Some(i),
                VINYL => live.vinyl = Some(i),
                "slip" => live.slip = Some(i),
                "sync" => live.sync = Some(i),
                "quantize" => live.quantize = Some(i),
                "tempo_master" => live.master = Some(i),
                _ => {}
            }
            live.keys.extend(deck::Key::of(name).map(|key| (i, key)));
            (live.effects).extend(effects::Key::of(name).map(|key| (i, key)));
            (live.sources).extend(source::channel(name).map(|strip| (i, strip)));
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
            // The tempo fader stands at the track's own speed.
            let tempo = &**name == "tempo";
            if tempo {
                live.tempo = Some(i);
            }
            if &**name == "direction" {
                live.direction = Some(i);
            }
            live.slides.push(Slide {
                rect: rig.rect,
                rest: if tempo { 0.5 } else { rig.travel.start },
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
                rest: travel.start,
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
            if &**name == WEIGHT {
                live.weight = Some(i);
            }
            live.knobs.push(Knob {
                rect: dial.rect,
                centre: dial.centre,
                bipolar: dial.bipolar || &**name == "phones_mixing",
                start: dial.start,
                rest: dial.start,
                pointer: paint(&|i, _| dial.pointer.contains(&i)),
                dots: ring(dial.dot),
                off: dial.off.map_or_else(Vec::new, ring),
            });
            live.turned.extend(dial.hidden);
            (Binding::Knob(i), dial.rect)
        } else {
            if let Some((meter, looks)) = meter::plan(board, kind, name, origin) {
                live.meters.push(meter);
                live.turned.extend(looks);
            }
            live.controls
                .extend(semantic::Control::readout(board, kind, name, origin));
            continue;
        };
        if let Some(wire) = blend::Wire::of(name, binding) {
            match binding {
                Binding::Slide(i) => live.slides[i].rest = wire.start(),
                Binding::Knob(i) => live.knobs[i].rest = wire.start(),
                Binding::Lamp(_) | Binding::Jog => {}
            }
            live.wires.push(wire);
        }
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
    desk: blend::Desk,
    /// The tempo of what plays where the beat effect is.
    pace: f32,
    /// The player whose tempo the others keep.
    pub(crate) leader: Option<usize>,
    /// How loud the mixer's channels and its two sides are.
    levels: meter::Levels,
    waves: waves::Waves,
    /// The device's input, and the list of a channel's selector.
    pub(crate) feed: Feed,
    open: Option<source::Open>,
}

impl State {
    /// A deck left the set: its slot starts at rest when next shown.
    pub fn forget(&mut self, slot: usize) {
        self.slots[slot] = Console::default();
        self.waves.forget(slot);
    }

    /// Starts a pass in which the view marks every face it draws.
    pub(crate) fn begin(&mut self) {
        self.drawn.fill(false);
        self.waves.begin();
    }

    /// Releases the zones of faces that left the view.
    pub(crate) fn end(&mut self) {
        for (face, drawn) in self.slots.iter_mut().zip(self.drawn) {
            if !drawn {
                face.hide();
            }
        }
        let drawn = self.drawn;
        self.open.take_if(|open| !drawn[open.at.0]);
        self.unseen();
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
    /// The player has a take.
    ready: bool,
    /// The cues its take came with.
    cues: Cues,
    /// Those whose sound is still to come.
    away: [bool; confu_sdk::track::CUES],
    /// How the player was left, until its face is drawn.
    hand: Hand,
    hands: deck::Hands,
    auto: auto::AutoCue,
    /// The mixer's beat effects.
    rack: effects::Rack,
    /// When what a finger or a key does now came, in milliseconds.
    now: f64,
    /// No other player could follow it.
    alone: bool,
    /// Taps on the screen over its tempo fader: which range that has.
    range: usize,
    /// Its ring light.
    light: deck::Light,
    /// The beats of the loop that plays.
    round: Option<f32>,
    /// Nothing flashes, by the person's wish.
    still: bool,
    /// The take's name, and how far through it the deck is, from 0 to 1.
    lap: Option<(Arc<str>, f32)>,
    /// The name of the wheel's weight, and how strongly it shows.
    weigh: (Name, f32),
    /// Seconds a beat of its deck's take lasts, if the take knows.
    beat: Option<f32>,
    /// Seconds a beat of the song lasts, which SYNC follows.
    song: f32,
    /// As [`State::levels`], for what a screen reader is told.
    levels: meter::Levels,
    /// The channel that hears the device's input, the one whose list is open,
    /// and the one whose selector was tapped since.
    hears: Option<usize>,
    lists: Option<usize>,
    picks: Option<usize>,
    /// Where the controls stand, for fingers sent in screen points.
    corner: Vec2,
    /// As [`Asks::turn`]; none for [`TURN`].
    turn: Option<f32>,
}

const SLOTS: usize = 2 * crate::set::DECKS as usize;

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
    let all = state;
    let state = &mut all.slots[slot];
    state.corner = corner;
    state.levels = all.levels;
    state.hears = all.feed.channel();
    let open = all.open.as_ref().filter(|open| open.at.0 == slot);
    state.lists = open.map(|open| open.at.1);
    state.turn = asks.turn;
    state.live = Arc::clone(&live);
    let fresh = state.values.len() != live.lamps.len();
    if fresh {
        state.values = live.lamps.iter().map(|l| l.start).collect();
    }
    if state.places.len() != live.slides.len() {
        state.places = live.slides.iter().map(|s| s.rest).collect();
    }
    if state.turns.len() != live.knobs.len() {
        state.turns = live.knobs.iter().map(|k| k.rest).collect();
    }
    if fresh {
        state.take_hand();
        // A take that came in before its player was drawn waits too.
        if state.ready {
            state.park();
            state.light_pads();
        }
    }
    all.show_desk(slot);
    all.show_effects(slot);
    let state = &mut all.slots[slot];
    state.tapped.clear();
    state.now = ui.input(|i| i.time) * 1000.0;
    semantic::show(ui, tokens, &live, (slot, state));
    for meter in &live.meters {
        meter.show(ui.painter(), &all.levels);
    }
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
            (_, Act::Pad { empty, .. }) if state.away(i) => (empty, held),
            _ => (
                lamp.looped.filter(|_| state.looped(i)).unwrap_or(values[i]),
                held,
            ),
        };
        if let Some((_, base, cap)) = lamp.looks.iter().find(|(s, ..)| *s == value) {
            painter.extend(base.iter().cloned());
            painter.extend(moved(cap, vec2(0.0, if down { PRESS } else { 0.0 })));
        }
    }
    if state.flashes() {
        ui.ctx().request_repaint();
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
    if let Some(k) = live.weight {
        let held = |h: &Held| matches!(h.grip, Grip::Knob { knob, .. } if knob == k);
        let touched = state.held.iter().any(held);
        state.weigh.1 = state.weigh.0.show(ui, touched);
    }
    if let Some(prints) = &live.prints {
        painter.extend(prints.show(ui.ctx(), state, [c.led_red, c.screen]));
    }
    if let Some(jog) = &live.jog {
        let weight = live.weight.map_or(0.5, |k| turns[k]);
        let dt = ui.input(|i| i.stable_dt);
        state.spin.step(dt, state.whirl(), weight);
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
