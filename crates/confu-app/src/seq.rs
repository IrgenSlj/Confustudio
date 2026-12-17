//! The sequencer's face (S1): the focused track's bar on the pads in the
//! middle's well, each lit in the track's colour as bright as its step
//! plays, and the function keys' column beside them. In Chromatic the
//! pads of a melodic track are keys instead (see [`crate::play`]).
//!
//! The pads take fingers through the kernel (see [`crate::pads`]); egui
//! gives them focus only. The focused pad is the step cursor: the arrows
//! move it, Enter or Space switches its step, and an assistive click does
//! the same. A focused key plays its note the same ways.

use confu_engine::status::{self, Status};
use confu_session::{Select, Session};
use confu_song::{
    BlockId, Command, PatternId, Project, Sequence, Step, StepEdit, Steps, Track, TrackKind,
    slot_of,
};
use confu_widgets::paint;
use confu_widgets::print::Dotted;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Colours, Layer, Rgba, Tokens};
use egui::accesskit;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Color32, ColorImage, Context, EventFilter, FontFamily, FontId, Id, Key, Modifiers, Rect,
    Response, Sense, Stroke, TextureHandle, TextureId, TextureOptions, Ui, Vec2, WidgetInfo, pos2,
    vec2,
};

use crate::app::Action;
use crate::banks::{BankId, Page};
use crate::keys;
use crate::locks::{self, Axis, Lock};
use crate::mode::{Cx, Finger, Mode};
use crate::pads::{Ask, COLUMNS, Grid, KEY_SPACE, PAGE, Pads};
use crate::play::{self, Modes};
use crate::view::Asks;
use crate::{bar, functions};

/// A pad's corners: round most at the lower right, as the device is.
pub(crate) const CORNERS: CornerRadius = CornerRadius {
    nw: 8,
    ne: 8,
    sw: 8,
    se: 20,
};
/// The middle's well and the function keys' tray.
const WELL_CORNER: u8 = 8;
const TRAY_CORNER: u8 = 7;

/// The pads' faces are drawn at this many points a texel and filtered.
const TEXEL: f32 = 2.0;
/// Faces kept before the cache starts over: a few tracks' worth.
const FACES: usize = 32;

/// The sheen: a soft highlight from the upper left, to transparent at
/// [`SHEEN_END`] of its reach.
const SHEEN_AT: [f32; 2] = [0.3, 0.14];
const SHEEN_REACH: [f32; 2] = [0.9, 0.7];
const SHEEN_END: f32 = 0.7;
/// The light behind a lit pad: from the LED's colour whitened by
/// [`GLOW_WHITE`] at [`GLOW_AT`] to the cap at [`GLOW_END`] of the way to
/// the farthest corner, rimmed inside by the LED's colour at
/// [`GLOW_RIM`] (full on an accent) blurred over [`GLOW_BLUR`].
const GLOW_AT: [f32; 2] = [0.5, 0.58];
const GLOW_WHITE: f32 = 0.15;
const GLOW_END: f32 = 0.78;
const GLOW_RIM: f32 = 0.7;
const GLOW_BLUR: f32 = 18.0;
/// A lit pad's light shows at `GLOW_LEAST + GLOW_VELOCITY · velocity`.
const GLOW_LEAST: f32 = 0.22;
const GLOW_VELOCITY: f32 = 0.78;
/// An accent's ring.
const ACCENT_RING: f32 = 3.0;

/// The cursor's and the pick's outlines, and their distance from the pad.
const OUTLINE: f32 = 3.0;
const OUTLINE_GAP: f32 = 2.0;
/// The playhead's rings around its pad, milk then the track's LED; a dark
/// pad under it glows this faintly.
const NOW_MILK: f32 = 3.0;
const NOW_LED: f32 = 2.0;
const NOW_GLOW: f32 = 0.18;
const PICKED: Rgba = Rgba::hex(0x12_12_14_ff);

/// A pad past the track's length, faded and grey.
const OUT_OPACITY: f32 = 0.38;
/// The step number's opacity, and the face text's insets from the pad's
/// top left and bottom right.
const NUMBER_OPACITY: f32 = 0.7;
const NUMBER_INSET: Vec2 = vec2(10.0, 8.0);
const BEAT_INSET: Vec2 = vec2(12.0, 8.0);
/// Steps a beat: every fourth pad starts one.
const BEAT: usize = 4;
/// A pressed pad sinks, a held one shrinks.
const SINK: f32 = 1.0;
const HELD: f32 = 0.97;

/// The pad's own shadows: its lower edge, its lift off the well, and the
/// cast shadow under it. A beat's pad adds a line along its top.
pub(crate) const PAD_SHADOW: [Layer; 3] = [
    layer(false, [0.0, 6.0], 10.0, -6.0, 0x00_00_00_66),
    layer(false, [0.0, 2.0], 0.0, 0.0, 0x00_00_00_26),
    layer(true, [0.0, -3.0], 0.0, 0.0, 0x00_00_00_1c),
];
const BEAT_LINE: f32 = 0.3;
const OUT_SHADOW: [Layer; 1] = [layer(true, [0.0, -2.0], 0.0, 0.0, 0x00_00_00_14)];
/// The function keys' tray: ribbed, sunk.
const TRAY_SHADOW: [Layer; 1] = [layer(true, [0.0, 1.0], 3.0, 0.0, 0x00_00_00_4d)];
const RIB: Rgba = Rgba::hex(0xff_ff_ff_08);
const RIB_EVERY: f32 = 3.0;

/// How brightly a key glows: on the track's scale, at the root off and on
/// it, and struck.
const KEY_SCALE: f32 = 0.3;
const KEY_ROOT: f32 = 0.55;
const KEY_ROOT_SCALE: f32 = 0.85;
const KEY_STRUCK: f32 = 1.0;
/// The root's dot and where it sits; the note's name, its size and inset
/// from the lower left.
const ROOT_DOT: f32 = 8.0;
const ROOT_INSET: Vec2 = vec2(10.0, 8.0);
const KEY_NAME: f32 = 15.0;
const NAME_INSET: Vec2 = vec2(10.0, 10.0);

pub(crate) const fn layer(
    inset: bool,
    offset: [f32; 2],
    blur: f32,
    spread: f32,
    rgba: u32,
) -> Layer {
    Layer {
        inset,
        offset,
        blur,
        spread,
        colour: Rgba::hex(rgba),
    }
}

/// The track and pattern the pads show, and the sequence there.
pub struct Focus<'a> {
    /// The focused track.
    pub track: &'a Track,
    /// The pattern in focus.
    pub pattern: PatternId,
    /// The track's sequence in it, if it has one yet.
    sequence: Option<&'a Sequence>,
}

impl<'a> Focus<'a> {
    /// What the pads show in `session`, if a track is focused.
    pub fn of(session: &'a Session) -> Option<Self> {
        let selection = session.selection();
        let id = selection.track()?;
        let project = session.project();
        let track = project.tracks().iter().find(|t| t.seq == id)?;
        let pattern = selection.pattern();
        Some(Self {
            track,
            pattern,
            sequence: project.sequence(id, pattern),
        })
    }

    /// Steps the track plays before it loops.
    pub fn length(&self) -> usize {
        self.sequence
            .map_or(Sequence::default().length, |s| s.length) as usize
    }

    /// The step of this pattern under the track's playhead, as the
    /// engine's `status` says: none while stopped, or while the track
    /// plays another pattern.
    pub fn playing(&self, project: &Project, status: &Status) -> Option<usize> {
        if status.flags & status::PLAYING == 0 {
            return None;
        }
        let slot = u16::try_from(slot_of(project, self.track.seq)?).ok()?;
        let head = status.playheads.of(slot)?;
        let step = usize::from(head.step);
        (u32::from(head.pattern) == self.pattern.0 && step < self.length()).then_some(step)
    }

    /// The step at `step`, if it is on.
    pub fn step(&self, step: usize) -> Option<&'a Step> {
        self.sequence?.steps.get(step)?.as_ref()
    }

    /// Switches `step` off if it is on, else on with the track's plain
    /// step as the velocity keys stamp it.
    pub fn toggle(&self, step: usize, modes: &Modes) -> Command {
        Command::SetStep {
            track: self.track.seq,
            pattern: self.pattern,
            step,
            value: match self.step(step) {
                Some(_) => None,
                None => Some(modes.stamp(self.track.default_step(), None)),
            },
        }
    }

    /// Gives `step` the track's plain step.
    pub fn reset(&self, step: usize) -> Command {
        Command::EditStep {
            track: self.track.seq,
            pattern: self.pattern,
            step,
            edit: StepEdit::Reset,
        }
    }

    /// The sequence's steps, for slides to paint on.
    pub fn steps(&self) -> Steps {
        self.sequence.map(|s| s.steps.clone()).unwrap_or_default()
    }

    /// Lights `step` in `steps` at `velocity`, unless the velocity keys
    /// stamp it otherwise, or clears it when `erase`; the command sets the
    /// sequence to them. One value of a slide, which replaces the sequence
    /// so the slide is one gesture however many pads it crosses.
    pub fn paint(
        &self,
        steps: &mut Steps,
        step: usize,
        erase: bool,
        velocity: f64,
        modes: &Modes,
    ) -> Command {
        if let Some(at) = steps.get_mut(step) {
            *at = (!erase).then(|| modes.stamp(self.track.default_step(), Some(velocity)));
        }
        Command::SetSteps {
            track: self.track.seq,
            pattern: self.pattern,
            steps: steps.clone(),
        }
    }
}

/// A track's light: the cap its lit pads glow through, and its LED.
pub fn light(track: &Track, c: &Colours) -> [Rgba; 2] {
    tone(track.colour.as_deref(), track, c)
}

/// The cap and light `colour` would give `track`; `None` its role's.
pub fn tone(colour: Option<&str>, track: &Track, c: &Colours) -> [Rgba; 2] {
    let hex = |s: &str| {
        let rgb = s.strip_prefix('#').filter(|h| h.len() == 6)?;
        Some(Rgba::hex(u32::from_str_radix(rgb, 16).ok()? << 8 | 0xff))
    };
    match colour {
        Some("green") => [c.green, c.green_led],
        Some("marine") => [c.marine, c.marine_led],
        Some("orange") => [c.orange, c.orange_led],
        Some("ember") => [c.orange_deep, c.led_red],
        Some("ice") => [c.grey_600, c.ice_led],
        Some("amber") => [c.grey_800, c.led],
        Some(other) if let Some(rgba) = hex(other) => [rgba; 2],
        _ => match track.kind {
            TrackKind::Drum { .. } => [c.track_drums, c.track_drums_led],
            // A track rooted more than an octave and a half down plays bass.
            TrackKind::Melodic { root, .. } if root < -1.5 => [c.track_bass, c.track_bass_led],
            TrackKind::Melodic { .. } => [c.track_lead, c.track_lead_led],
        },
    }
}

/// The most hits a sequencer can play between two statuses: a count that
/// jumps further is one rebuilt from nothing, not hits.
const MOST_HITS: u16 = 255;

/// The kick tracks' hit counts as the engine last reported them, to hear
/// each hit they play: after its step's condition, chance and mute, and
/// once a ratchet's repeat.
#[derive(Default)]
pub struct Kicks {
    /// Each kick track's sequencer and its count, and the next report's.
    heard: Vec<(BlockId, u16)>,
    next: Vec<(BlockId, u16)>,
}

impl Kicks {
    /// Whether a kick played since the last `status`. A track not heard
    /// before only starts its count.
    pub fn heard(&mut self, project: &Project, status: &Status) -> bool {
        let mut hit = false;
        self.next.clear();
        let kicks =
            (project.tracks().iter()).filter(|t| matches!(t.kind, TrackKind::Drum { note: 0 }));
        for track in kicks {
            let slot = slot_of(project, track.seq).and_then(|s| u16::try_from(s).ok());
            let Some(head) = slot.and_then(|s| status.playheads.of(s)) else {
                continue;
            };
            if let Some(&(_, before)) = self.heard.iter().find(|(id, _)| *id == track.seq) {
                hit |= (1..=MOST_HITS).contains(&head.hits.wrapping_sub(before));
            }
            self.next.push((track.seq, head.hits));
        }
        std::mem::swap(&mut self.heard, &mut self.next);
        hit
    }
}

/// The pads' painted faces at their size: the sheen every pad wears, and
/// each light's glow.
#[derive(Default)]
pub struct Faces {
    size: Vec2,
    sheen: Option<(Rgba, TextureHandle)>,
    glows: Vec<(([Rgba; 2], bool), TextureHandle)>,
}

impl Faces {
    /// Starts over when the pads change size.
    fn fit(&mut self, size: Vec2) {
        if size != self.size {
            *self = Self {
                size,
                ..Self::default()
            };
        }
    }

    fn sheen(&mut self, ctx: &Context, sheen: Rgba) -> TextureId {
        if self.sheen.as_ref().is_none_or(|s| s.0 != sheen) {
            let image = sheen_image(self.size, sheen);
            self.sheen = Some((
                sheen,
                ctx.load_texture("pad sheen", image, TextureOptions::LINEAR),
            ));
        }
        self.sheen
            .as_ref()
            .map_or(TextureId::default(), |s| s.1.id())
    }

    fn glow(&mut self, ctx: &Context, light: [Rgba; 2], accent: bool) -> TextureId {
        let key = (light, accent);
        if let Some((_, handle)) = self.glows.iter().find(|g| g.0 == key) {
            return handle.id();
        }
        if self.glows.len() >= FACES {
            self.glows.clear();
        }
        let image = glow_image(self.size, light, accent);
        let handle = ctx.load_texture("pad glow", image, TextureOptions::LINEAR);
        let id = handle.id();
        self.glows.push((key, handle));
        id
    }
}

/// A face of `size` points, `texel` giving each texel's colour from its
/// centre in points.
fn face(size: Vec2, texel: impl Fn(Vec2) -> Color32) -> ColorImage {
    let w = (size.x / TEXEL).ceil().max(1.0) as usize;
    let h = (size.y / TEXEL).ceil().max(1.0) as usize;
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let at = vec2(
                (x as f32 + 0.5) * size.x / w as f32,
                (y as f32 + 0.5) * size.y / h as f32,
            );
            pixels.push(texel(at));
        }
    }
    ColorImage::new([w, h], pixels)
}

/// The sheen: `sheen` at its centre fading to nothing.
fn sheen_image(size: Vec2, sheen: Rgba) -> ColorImage {
    let centre = vec2(SHEEN_AT[0] * size.x, SHEEN_AT[1] * size.y);
    let reach = vec2(SHEEN_REACH[0] * size.x, SHEEN_REACH[1] * size.y);
    face(size, |at| {
        let d = (at - centre) / reach;
        let left = (1.0 - d.length() / SHEEN_END).max(0.0);
        let alpha = (f32::from(sheen.a) * left).round() as u8;
        Color32::from_rgba_unmultiplied(sheen.r, sheen.g, sheen.b, alpha)
    })
}

/// A lit pad's glow in `light`, its rim full on an accent. Opaque: the
/// pad's opacity says how hard it plays.
fn glow_image(size: Vec2, [cap, led]: [Rgba; 2], accent: bool) -> ColorImage {
    let centre = vec2(GLOW_AT[0] * size.x, GLOW_AT[1] * size.y);
    let far = vec2(
        centre.x.max(size.x - centre.x),
        centre.y.max(size.y - centre.y),
    )
    .length();
    let hot = mix(led, Rgba::hex(0xff_ff_ff_ff), GLOW_WHITE);
    let rim = if accent { 1.0 } else { GLOW_RIM };
    let pad = Rect::from_min_size(pos2(0.0, 0.0), size);
    face(size, |at| {
        let t = ((at - centre).length() / far / GLOW_END).min(1.0);
        let ground = mix(hot, cap, t);
        let edge = paint::inset_cover(paint::depth(pad, CORNERS, at.to_pos2()), GLOW_BLUR);
        let c = mix(ground, led, rim * edge);
        Color32::from_rgb(c.r, c.g, c.b)
    })
}

/// `a` mixed toward `b` by `t`, in the sheets' colour space.
pub(crate) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: channel(a.a, b.a),
    }
}

/// `c` without its hue, as a greyscale filter leaves it.
fn grey(c: Rgba) -> Rgba {
    let luma = 0.2126 * f32::from(c.r) + 0.7152 * f32::from(c.g) + 0.0722 * f32::from(c.b);
    let l = luma.round() as u8;
    Rgba {
        r: l,
        g: l,
        b: l,
        a: c.a,
    }
}

/// The sequencer's own state: kept while another view shows, never
/// saved. The selection it shows stays in the session.
#[derive(Default)]
pub struct State {
    /// The fingers on the pads, and the pads the last frame drew: each
    /// one's owner, where it lies in points, and its step, or its place
    /// when the pads are keys.
    pads: Pads,
    pub(crate) zones: Vec<(u64, Rect, usize)>,
    /// Whether the pads the last frame drew were keys.
    pub(crate) keys: bool,
    /// The pads' faces.
    faces: Faces,
    /// The fingers painting the pads: their slides are one stroke, so one
    /// undo step.
    paint: Vec<u64>,
    /// The held pads dragging their steps' locks, and the step the lock
    /// boxes show while steps are picked: the lit pad held or dragged
    /// last, or else the first lit pick, so a dark one never stills them.
    drags: Vec<Drag>,
    pub(crate) held: Option<usize>,
    /// The player picked the bar the pads show while the track plays it:
    /// the pads stop following the playhead until it leaves the pattern.
    pub(crate) pinned: bool,
}

/// A held pad's drag: its finger, its step and where the step stood as
/// the drag began, and the lock it set last.
#[derive(Debug)]
struct Drag {
    hold: u64,
    step: usize,
    start: Step,
    last: Option<(Lock, i32)>,
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        show(ui, rect, cx, self, asks);
    }

    fn owns(&self, owner: u64) -> bool {
        self.zones.iter().any(|z| z.0 == owner)
    }

    fn has(&self, hold: u64) -> bool {
        self.pads.has(hold)
    }

    /// While the pads are keys, a key plays under the finger; else the
    /// pads say what it asks (see [`State::ask`]).
    fn finger(&mut self, cx: &Cx, (finger, now_ms): (Finger, f64), out: &mut Vec<Action>) {
        let session = cx.session;
        let focus = Focus::of(session);
        let lit = |step| focus.as_ref().is_some_and(|f| f.step(step).is_some());
        let mut asks = Vec::new();
        match finger {
            Finger::Down { hold, owner, at } => {
                let Some(&(.., step)) = self.zones.iter().find(|z| z.0 == owner) else {
                    return;
                };
                if self.keys {
                    out.push(Action::Strike {
                        finger: hold,
                        key: step,
                        at,
                    });
                    return;
                }
                asks.extend(self.pads.down(hold, step, lit(step), at, now_ms));
            }
            Finger::Move { hold, at } => {
                let over = self.zones.iter().find(|z| z.1.contains(at));
                let over = over.map(|&(.., step)| (step, lit(step)));
                self.pads.moved(hold, over, at, now_ms, &mut asks);
            }
            Finger::Up { hold } => {
                let picking = !session.selection().picks().is_empty();
                asks.extend(self.pads.up(hold, now_ms, picking));
            }
            Finger::Cancel { hold } => asks.extend(self.pads.cancel(hold)),
        }
        self.ask(session, cx.modes, asks, out);
    }

    /// A press that rests long enough holds its pad.
    fn tick(&mut self, cx: &Cx, now_ms: f64, out: &mut Vec<Action>) {
        let mut asks = Vec::new();
        self.pads.tick(now_ms, &mut asks);
        self.ask(cx.session, cx.modes, asks, out);
    }

    fn idle(&self) -> bool {
        self.pads.idle()
    }
}

impl State {
    /// What the pads ask, as actions: an edit to the focused track's steps,
    /// a change to the pick, or a stroke of a slide or a drag. The actions
    /// apply after the batch, which reads the song as it stood before it:
    /// the steps the batch's slides paint build on each other here.
    fn ask(
        &mut self,
        session: &Session,
        modes: &Modes,
        asks: impl IntoIterator<Item = Ask>,
        out: &mut Vec<Action>,
    ) {
        let mut painting = None;
        for ask in asks {
            let focus = Focus::of(session);
            let command = focus.as_ref().and_then(|f| match ask {
                Ask::Toggle(step) => Some(f.toggle(step, modes)),
                Ask::Reset(step) => Some(f.reset(step)),
                Ask::Paint {
                    step,
                    erase,
                    velocity,
                    ..
                } => {
                    let steps = painting.get_or_insert_with(|| f.steps());
                    Some(f.paint(steps, step, erase, velocity, modes))
                }
                _ => None,
            });
            match (ask, command) {
                (Ask::Paint { hold, .. }, Some(command)) => {
                    if !self.paint.contains(&hold) {
                        self.paint.push(hold);
                    }
                    out.push(Action::Stroke {
                        key: paint_key(),
                        command,
                    });
                }
                (_, Some(command)) => out.push(Action::Edit(command)),
                (Ask::Hold(step), _) => {
                    // Its locks show in the boxes and its own values on
                    // the slider wheel, if it plays.
                    if focus.is_some_and(|f| f.step(step).is_some()) {
                        self.held = Some(step);
                        out.push(Action::Bank(BankId {
                            page: Page::Step,
                            index: 0,
                        }));
                    }
                    out.push(Action::Select(Select::Pick(step, true)));
                }
                (Ask::Pick(step), _) => out.push(Action::Select(Select::Pick(step, true))),
                (Ask::Flip(step), _) => {
                    let on = !session.selection().picks().contains(step);
                    out.push(Action::Select(Select::Pick(step, on)));
                }
                (Ask::Unpick, _) => out.push(Action::Select(Select::Unpick)),
                (
                    Ask::Drag {
                        hold,
                        step,
                        axis,
                        by,
                    },
                    _,
                ) => self.drag(session, (hold, step), (axis, by), out),
                (Ask::Done(hold), _) => {
                    if let Some(at) = self.drags.iter().position(|d| d.hold == hold) {
                        self.drags.remove(at);
                        out.push(Action::StrokeEnd(drag_key(hold)));
                    }
                    if let Some(at) = self.paint.iter().position(|&h| h == hold) {
                        self.paint.remove(at);
                        if self.paint.is_empty() {
                            out.push(Action::StrokeEnd(paint_key()));
                        }
                    }
                }
                // Calling one slide off calls off what the slides painted.
                (Ask::Undone(hold), _) => {
                    if let Some(at) = self.drags.iter().position(|d| d.hold == hold) {
                        self.drags.remove(at);
                        out.push(Action::StrokeCancel(drag_key(hold)));
                    }
                    if self.paint.contains(&hold) {
                        self.paint.clear();
                        out.push(Action::StrokeCancel(paint_key()));
                    }
                }
                (Ask::Toggle(_) | Ask::Reset(_) | Ask::Paint { .. }, None) => {}
            }
        }
    }

    /// A held pad's drag of `by` points along `axis`: its step takes the
    /// lock the drag sets from where it stood as the drag began, in one
    /// stroke, and the dot display says it.
    fn drag(
        &mut self,
        session: &Session,
        (hold, step): (u64, usize),
        (axis, by): (Axis, f32),
        out: &mut Vec<Action>,
    ) {
        let Some(focus) = Focus::of(session) else {
            return;
        };
        if !self.drags.iter().any(|d| d.hold == hold) {
            let Some(start) = focus.step(step).cloned() else {
                return;
            };
            let last = None;
            self.drags.push(Drag {
                hold,
                step,
                start,
                last,
            });
            self.held = Some(step);
        }
        let Some(drag) = self.drags.iter_mut().find(|d| d.hold == hold) else {
            return;
        };
        let set = locks::dragged(session.project(), focus.track, &drag.start, axis, by);
        if drag.last.replace(set) == Some(set) {
            return;
        }
        let (lock, value) = set;
        let command = locks::edit(focus.track.seq, focus.pattern, drag.step, lock.edit(value));
        out.push(Action::Say(lock.said(focus.track, value)));
        let key = drag_key(hold);
        out.push(Action::Stroke { key, command });
    }
}

/// The pads' slides' one stroke.
fn paint_key() -> u64 {
    Id::unique("seq paint").value()
}

/// The drag by the finger `hold`.
fn drag_key(hold: u64) -> u64 {
    Id::unique(("seq drag", hold)).value()
}

/// Draws the sequencer in `middle`.
fn show(ui: &mut Ui, middle: Rect, cx: &Cx, state: &mut State, asks: &mut Asks) {
    let (session, tokens, modes) = (cx.session, cx.tokens, cx.modes);
    let playing = cx.playing();
    let c = &tokens.colours;
    let grid = Grid::of(middle);
    let painter = ui.painter();
    paint::rounded_box(
        painter,
        middle,
        CornerRadius::same(WELL_CORNER),
        c.recess,
        &tokens.shadows.well,
    );
    tray(ui, &grid, c.fn_column);
    let focus = Focus::of(session);
    let lit = focus.as_ref().map(|f| (f, light(f.track, c)[1]));
    let playing_bar = playing.map(|step| step / PAGE);
    bar::show(
        ui,
        &grid,
        session,
        (lit, state.held, playing_bar),
        tokens,
        asks,
    );
    let Some(focus) = focus else {
        return;
    };
    let bar = session.selection().bar();
    let picks = session.selection().picks();
    state.faces.fit(grid.pads[0].size());
    let light = light(focus.track, c);
    functions::show(ui, &grid, (&focus, bar), modes, (tokens, light[1]), asks);
    asks.keys = modes.keys(focus.track);
    if asks.keys {
        for (i, &rect) in grid.pads.iter().enumerate() {
            let semis = modes.semitone(i);
            let key = Note {
                index: i,
                name: play::name(focus.track, semis).unwrap_or_default(),
                chord: modes.chords,
                scale: play::on_scale(focus.track, semis),
                root: play::is_root(semis),
                struck: cx.sounding.struck(i),
            };
            play_control(ui, rect, &key, asks);
            draw_key(ui, rect, &key, light, tokens, &mut state.faces);
            asks.pads.push((id(i).value(), rect, i));
        }
        return;
    }
    for (i, &rect) in grid.pads.iter().enumerate() {
        let step = bar * PAGE + i;
        let pad = Pad {
            index: i,
            step,
            within: step < focus.length(),
            on: focus.step(step),
            picked: picks.contains(step),
            pressed: state.pads.pressed(step),
            now: playing == Some(step),
        };
        control(ui, rect, &pad, (&focus, modes), asks);
        draw(ui, rect, &pad, light, tokens, &mut state.faces);
        if pad.within {
            asks.pads.push((id(i).value(), rect, step));
        }
    }
}

/// The function keys' tray: a ribbed recess in the column's colour with a
/// rim around it.
fn tray(ui: &Ui, grid: &Grid, fill: Rgba) {
    let (painter, rect) = (ui.painter(), grid.functions);
    let rim = CornerRadius::same(TRAY_CORNER + KEY_SPACE as u8);
    painter.rect_filled(grid.tray, rim, colour(fill));
    let corners = CornerRadius::same(TRAY_CORNER);
    paint::rounded_box(painter, rect, corners, fill, &TRAY_SHADOW);
    let ribs = painter.with_clip_rect(rect.shrink(f32::from(TRAY_CORNER) / 2.0));
    let mut y = rect.bottom();
    while y > rect.top() {
        let line = Rect::from_min_max(pos2(rect.left(), y - 1.0), pos2(rect.right(), y));
        ribs.rect_filled(line, 0.0, colour(RIB));
        y -= RIB_EVERY;
    }
}

/// One pad as it stands this frame.
struct Pad<'a> {
    /// Its place on the page, from the top left.
    index: usize,
    /// Its step in the sequence.
    step: usize,
    /// Within the track's length: it plays and takes fingers.
    within: bool,
    on: Option<&'a Step>,
    picked: bool,
    /// A finger is on it, and whether it holds it.
    pressed: Option<bool>,
    /// The playhead is on it.
    now: bool,
}

/// The `index`th pad's id: by place, so the cursor stays put as the page
/// turns.
pub(crate) fn id(index: usize) -> Id {
    Id::unique(("pad", index))
}

/// Paints a pad: its cap with the sheen, the glow of its step, the cursor
/// or the pick around it, and its number.
fn draw(ui: &Ui, rect: Rect, pad: &Pad<'_>, light: [Rgba; 2], tokens: &Tokens, faces: &mut Faces) {
    let c = &tokens.colours;
    let mut painter = ui.painter().clone();
    let stands: &[Layer] = if pad.within { &PAD_SHADOW } else { &OUT_SHADOW };
    let mut rect = paint::face_in(rect, stands, stands);
    match pad.pressed {
        Some(true) => rect = Rect::from_center_size(rect.center(), rect.size() * HELD),
        Some(false) => rect = rect.translate(vec2(0.0, SINK)),
        None => {}
    }
    let sheen = faces.sheen(ui.ctx(), c.sheen);
    if !pad.within {
        painter.multiply_opacity(OUT_OPACITY);
        paint::faced_box(
            &painter,
            rect,
            CORNERS,
            (grey(c.pad), Some(sheen)),
            &OUT_SHADOW,
        );
    } else {
        let beat = pad.index.is_multiple_of(BEAT);
        let mut shadow = PAD_SHADOW.to_vec();
        if beat {
            let line = mix(c.pad_ink, Rgba { a: 0, ..c.pad_ink }, 1.0 - BEAT_LINE);
            shadow.push(Layer {
                inset: true,
                offset: [0.0, 3.0],
                blur: 0.0,
                spread: 0.0,
                colour: line,
            });
        }
        paint::faced_box(&painter, rect, CORNERS, (c.pad, Some(sheen)), &shadow);
    }
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if let Some(step) = pad.on.filter(|_| pad.within) {
        let glow = faces.glow(ui.ctx(), light, step.accent);
        let shown = GLOW_LEAST + GLOW_VELOCITY * step.velocity as f32;
        let tint = Color32::WHITE.gamma_multiply(shown);
        painter.add(egui::epaint::RectShape::filled(rect, CORNERS, tint).with_texture(glow, uv));
        if step.accent {
            let ring = Stroke::new(ACCENT_RING, colour(light[1]).gamma_multiply(shown));
            painter.rect_stroke(rect, CORNERS, ring, StrokeKind::Inside);
        }
    }
    if pad.now && pad.within {
        if pad.on.is_none() {
            let glow = faces.glow(ui.ctx(), light, false);
            let tint = Color32::WHITE.gamma_multiply(NOW_GLOW);
            painter
                .add(egui::epaint::RectShape::filled(rect, CORNERS, tint).with_texture(glow, uv));
        }
        ring(&painter, rect, 0.0, NOW_MILK, c.milk_50);
        ring(&painter, rect, NOW_MILK, NOW_LED, light[1]);
    }
    // The printed dots, white over a lit pad.
    let lit = pad.on.is_some() && pad.within;
    let print = Dotted {
        pitch: tokens.sizes.pad_dot_pitch,
        size: tokens.sizes.pad_dot_size,
    };
    print.paint(
        &painter,
        (rect, CORNERS),
        if lit { c.pad_dot_lit } else { c.pad_dot },
        rect.min,
    );
    let ring = if ui.memory(|m| m.has_focus(id(pad.index))) {
        Some(c.focus)
    } else {
        pad.picked.then_some(PICKED)
    };
    if let Some(ink) = ring {
        outline(&painter, rect, ink);
    }
    let ink = colour(if lit { c.milk_50 } else { c.pad_ink });
    let font = FontId::new(tokens.styles.value_11.size, FontFamily::Monospace);
    painter.text(
        rect.min + NUMBER_INSET,
        egui::Align2::LEFT_TOP,
        format!("{:02}", pad.step + 1),
        font.clone(),
        ink.gamma_multiply(NUMBER_OPACITY),
    );
    if let Some(beat) = beat(pad) {
        painter.text(
            rect.max - BEAT_INSET,
            egui::Align2::RIGHT_BOTTOM,
            beat,
            font,
            ink,
        );
    }
}

/// Where a beat starts on `pad`, as its bar and beat from 1: `1.2`.
fn beat(pad: &Pad<'_>) -> Option<String> {
    (pad.index.is_multiple_of(BEAT))
        .then(|| format!("{}.{}", pad.step / PAGE + 1, pad.index / BEAT + 1))
}

/// The pad as a control for keys and assistive tools: focusable within
/// the length and read as a toggle. Focused, it is the step cursor: the
/// arrows move the focus among the pads, left and right on past the page
/// shown, and Enter or Space switches it.
fn control(
    ui: &Ui,
    rect: Rect,
    pad: &Pad<'_>,
    (focus, modes): (&Focus<'_>, &Modes),
    asks: &mut Asks,
) {
    let sense = if pad.within {
        Sense::focusable_noninteractive()
    } else {
        Sense::hover()
    };
    let r = ui.interact(rect, id(pad.index), sense);
    let label = Text::Pad.with(pad.step + 1);
    let on = pad.on.is_some();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, pad.within, on, &label));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if !pad.within {
            node.set_description(Text::PastLength.name());
            return;
        }
        let beat = beat(pad).map(|beat| Text::PadBeat.with(beat));
        let velocity = (pad.on).map(|step| Text::PadVelocity.with((step.velocity * 100.0).round()));
        let said: Vec<String> = beat.into_iter().chain(velocity).collect();
        if !said.is_empty() {
            node.set_description(said.join(", "));
        }
        // Read when asked, never announced at every step.
        if pad.now {
            node.set_aria_current(accesskit::AriaCurrent::Step);
        }
        node.add_action(accesskit::Action::Click);
    });
    if !pad.within {
        return;
    }
    // Among the pads of this page within the length.
    let shown = focus
        .length()
        .saturating_sub(pad.step - pad.index)
        .min(PAGE);
    let (toggles, past) = presses(ui, &r, pad.index, shown);
    if past != 0 {
        asks.actions.push(Action::Cursor(past));
    }
    // Each press switches it again: an even count leaves it.
    if toggles % 2 == 1 {
        asks.actions
            .push(Action::Edit(focus.toggle(pad.step, modes)));
    }
}

/// The presses on the `index`th pad `r` this frame: assistive clicks, and
/// focused, Enter or Space. Focused, the arrows move the focus among the
/// first `shown` pads; with them, how far left or right they went past
/// those, and 0 if they did not.
fn presses(ui: &Ui, r: &Response, index: usize, shown: usize) -> (usize, isize) {
    let clicks = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    if !r.has_focus() {
        return (clicks, 0);
    }
    let filter = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    // Taken, so the pad the focus moves to this frame does not move it
    // again.
    let (across, rows, presses) = ui.input_mut(|i| {
        let mut n = |key| keys::take(i, Modifiers::NONE, key);
        let (right, left, down, up) = (
            n(Key::ArrowRight),
            n(Key::ArrowLeft),
            n(Key::ArrowDown),
            n(Key::ArrowUp),
        );
        let presses = keys::presses(i);
        let signed = |a: usize, b: usize| a as isize - b as isize;
        (signed(right, left), signed(down, up), presses)
    });
    let presses = clicks + presses;
    let moved = across + COLUMNS as isize * rows;
    match index.checked_add_signed(moved).filter(|&to| to < shown) {
        Some(to) if moved != 0 => ui.memory_mut(|m| m.request_focus(id(to))),
        None if rows == 0 => return (presses, across),
        _ => {}
    }
    (presses, 0)
}

/// A key as it stands this frame.
struct Note {
    /// Its place on the page, from the top left.
    index: usize,
    /// The note it plays, named.
    name: String,
    /// It plays a chord on that note.
    chord: bool,
    /// On the track's scale; the root at some octave.
    scale: bool,
    root: bool,
    /// A finger or a key holds it.
    struck: bool,
}

/// A key as a control for keys and assistive tools: a button named for
/// what it plays. A press plays it for a tap's length.
fn play_control(ui: &Ui, rect: Rect, key: &Note, asks: &mut Asks) {
    let r = ui.interact(rect, id(key.index), Sense::focusable_noninteractive());
    let label = if key.chord {
        Text::PlayChord.with(&key.name)
    } else {
        Text::PlayNote.with(&key.name)
    };
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if !key.scale {
            node.set_description(Text::OffScale.name());
        }
        node.add_action(accesskit::Action::Click);
    });
    if presses(ui, &r, key.index, PAGE).0 > 0 {
        asks.actions.push(Action::Tap(key.index));
    }
}

/// Paints a key: a pad's cap, glowing faintly on the scale, brighter at
/// the root and fully while struck, the root's dot and the note's name.
fn draw_key(ui: &Ui, rect: Rect, key: &Note, light: [Rgba; 2], tokens: &Tokens, faces: &mut Faces) {
    let c = &tokens.colours;
    let painter = ui.painter();
    let rect = paint::face_in(rect, &PAD_SHADOW, &PAD_SHADOW);
    let rect = if key.struck {
        rect.translate(vec2(0.0, SINK))
    } else {
        rect
    };
    let sheen = faces.sheen(ui.ctx(), c.sheen);
    paint::faced_box(painter, rect, CORNERS, (c.pad, Some(sheen)), &PAD_SHADOW);
    let shown = match (key.struck, key.root, key.scale) {
        (true, ..) => KEY_STRUCK,
        (false, true, true) => KEY_ROOT_SCALE,
        (false, true, false) => KEY_ROOT,
        (false, false, true) => KEY_SCALE,
        (false, false, false) => 0.0,
    };
    if shown > 0.0 {
        let glow = faces.glow(ui.ctx(), light, false);
        let tint = Color32::WHITE.gamma_multiply(shown);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.add(egui::epaint::RectShape::filled(rect, CORNERS, tint).with_texture(glow, uv));
    }
    // Milk reads only on a deep glow; a faint one keeps the dark ink.
    let ink = colour(if shown >= KEY_ROOT {
        c.milk_50
    } else {
        c.pad_ink
    });
    if key.root {
        let dot = Rect::from_min_size(rect.min + ROOT_INSET, Vec2::splat(ROOT_DOT));
        let glow = Layer {
            inset: false,
            offset: [0.0, 0.0],
            blur: ROOT_DOT,
            spread: 0.0,
            colour: light[1],
        };
        let round = CornerRadius::same((ROOT_DOT / 2.0) as u8);
        paint::rounded_box(painter, dot, round, c.milk_50, &[glow]);
    }
    let font = FontId::new(KEY_NAME, FontFamily::Monospace);
    let at = pos2(rect.left() + NAME_INSET.x, rect.bottom() - NAME_INSET.y);
    painter.text(at, egui::Align2::LEFT_BOTTOM, &key.name, font, ink);
    if ui.memory(|m| m.has_focus(id(key.index))) {
        outline(painter, rect, c.focus);
    }
}

/// A ring just outside a pad: the cursor, or the pick.
fn outline(painter: &egui::Painter, rect: Rect, ink: Rgba) {
    ring(painter, rect, OUTLINE_GAP, OUTLINE, ink);
}

/// A ring `width` wide around a pad, `gap` from it, rounded with it.
fn ring(painter: &egui::Painter, rect: Rect, gap: f32, width: f32, ink: Rgba) {
    let wider = |r: u8| r + gap as u8;
    let around = CornerRadius {
        nw: wider(CORNERS.nw),
        ne: wider(CORNERS.ne),
        sw: wider(CORNERS.sw),
        se: wider(CORNERS.se),
    };
    let stroke = Stroke::new(width, colour(ink));
    painter.rect_stroke(rect.expand(gap), around, stroke, StrokeKind::Outside);
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::Project;
    use confu_widgets::tokens::STUDIO;

    fn session() -> Session {
        Session::new(Project::legacy_factory())
    }

    #[test]
    fn a_track_lights_in_its_colour_or_by_what_it_plays() {
        let tokens = Tokens::built_in(STUDIO).expect("tokens");
        let c = &tokens.colours;
        let mut track = session().project().tracks()[0].clone();
        track.colour = Some("marine".into());
        assert_eq!(light(&track, c), [c.marine, c.marine_led]);
        track.colour = Some("#102030".into());
        assert_eq!(light(&track, c), [Rgba::hex(0x10_20_30_ff); 2]);
        track.colour = Some("#10203".into());
        track.kind = TrackKind::Drum { note: 0 };
        assert_eq!(
            light(&track, c),
            [c.track_drums, c.track_drums_led],
            "a bad colour"
        );
        track.colour = None;
        let melodic = |root| TrackKind::Melodic {
            root,
            rows: Vec::new(),
            gate: 1.0,
        };
        track.kind = melodic(-2.0);
        assert_eq!(light(&track, c), [c.track_bass, c.track_bass_led]);
        track.kind = melodic(0.0);
        assert_eq!(light(&track, c), [c.track_lead, c.track_lead_led]);
    }

    #[test]
    fn a_kick_is_heard_when_its_count_moves_on_but_not_when_rebuilt() {
        let project = Project::legacy_factory();
        let slot_of_track = |note| {
            let track = (project.tracks().iter())
                .find(|t| t.kind == TrackKind::Drum { note })
                .expect("the track");
            u16::try_from(slot_of(&project, track.seq).expect("a slot")).expect("small")
        };
        let [kick, snare] = [0, 1].map(slot_of_track);
        let status = |kicks: u16, snares: u16| {
            let mut status = Status::default();
            for (slot, hits) in [(kick, kicks), (snare, snares)] {
                let head = status::Playhead {
                    slot,
                    hits,
                    ..Default::default()
                };
                assert!(status.playheads.push(head));
            }
            status
        };
        let mut kicks = Kicks::default();
        let mut hear = |k, s| kicks.heard(&project, &status(k, s));
        assert!(!hear(5, 0), "the first report only starts the count");
        assert!(!hear(5, 3), "a snare");
        assert!(hear(6, 3));
        assert!(hear(9, 3), "several in one report ring once");
        assert!(!hear(9, 3));
        assert!(!hear(0, 3), "a sequencer built anew");
        assert!(!hear(u16::MAX, 3), "a jump back");
        assert!(hear(1, 3), "the count wraps");
        assert!(!kicks.heard(&project, &Status::default()), "no playheads");
        assert!(
            !kicks.heard(&project, &status(2, 3)),
            "forgotten while gone"
        );
    }

    /// D4: what the pads ask comes back as actions. Two fingers' slides
    /// are one stroke, ended once both lift; a batch's steps build on each
    /// other; a drag is its own stroke, and calling it off cancels it.
    #[test]
    fn the_pads_return_strokes_one_per_slide_set_and_one_per_drag() {
        let session = session();
        let focus = Focus::of(&session).expect("a focused track");
        let dark: Vec<usize> = (0..PAGE).filter(|&n| focus.step(n).is_none()).collect();
        let lit = (0..PAGE).find(|&n| focus.step(n).is_some()).expect("lit");
        let paint = |hold, step| Ask::Paint {
            hold,
            step,
            erase: false,
            velocity: 0.9,
        };
        let (mut seq, modes) = (State::default(), Modes::default());
        let mut ask = |asks: Vec<Ask>| {
            let mut out = Vec::new();
            seq.ask(&session, &modes, asks, &mut out);
            out
        };
        let strokes = ask(vec![paint(1, dark[0]), paint(1, dark[1])]);
        let [
            Action::Stroke { key, .. },
            Action::Stroke { key: same, command },
        ] = &strokes[..]
        else {
            panic!("{strokes:?}");
        };
        assert_eq!(key, same, "one stroke");
        let Command::SetSteps { steps, .. } = command else {
            panic!("{command:?}");
        };
        assert!(steps[dark[0]].is_some() && steps[dark[1]].is_some());
        let joined = ask(vec![paint(2, dark[2])]);
        assert!(matches!(&joined[..], [Action::Stroke { key: k, .. }] if k == key));
        assert!(ask(vec![Ask::Done(1)]).is_empty(), "another still paints");
        assert_eq!(ask(vec![Ask::Done(2)]), [Action::StrokeEnd(*key)]);

        let drag = |by| Ask::Drag {
            hold: 3,
            step: lit,
            axis: Axis::Up,
            by,
        };
        let dragged = ask(vec![drag(40.0)]);
        let [Action::Say(_), Action::Stroke { key: dragging, .. }] = &dragged[..] else {
            panic!("{dragged:?}");
        };
        assert_ne!(dragging, key);
        assert!(ask(vec![drag(40.0)]).is_empty(), "the same lock again");
        assert_eq!(ask(vec![Ask::Undone(3)]), [Action::StrokeCancel(*dragging)]);
    }

    #[test]
    fn the_pads_switch_reset_and_paint_the_focused_steps() {
        let session = session();
        let focus = Focus::of(&session).expect("a focused track");
        let lit = (0..PAGE)
            .find(|&n| focus.step(n).is_some())
            .expect("a lit step");
        let dark = (0..PAGE)
            .find(|&n| focus.step(n).is_none())
            .expect("a dark step");
        let value = |command| match command {
            Command::SetStep { value, .. } => value,
            other => panic!("{other:?}"),
        };
        let modes = Modes::default();
        assert_eq!(value(focus.toggle(lit, &modes)), None);
        assert_eq!(
            value(focus.toggle(dark, &modes)),
            Some(focus.track.default_step())
        );
        assert!(matches!(
            focus.reset(lit),
            Command::EditStep {
                edit: StepEdit::Reset,
                ..
            }
        ));
        let Command::SetSteps { steps, .. } =
            focus.paint(&mut focus.steps(), dark, false, 0.9, &modes)
        else {
            panic!("a whole sequence");
        };
        assert_eq!(steps[dark].as_ref().map(|s| s.velocity), Some(0.9));
        assert_eq!(
            steps[lit],
            *focus.step(lit).map(|_| &steps[lit]).expect("kept")
        );
        let Command::SetSteps { steps, .. } =
            focus.paint(&mut focus.steps(), lit, true, 0.9, &modes)
        else {
            panic!("a whole sequence");
        };
        assert!(steps[lit].is_none(), "erased");
    }

    #[test]
    fn colours_mix_and_grey_as_the_sheets_do() {
        let (black, white) = (Rgba::hex(0x00_00_00_ff), Rgba::hex(0xff_ff_ff_00));
        assert_eq!(mix(black, white, 0.0), black);
        assert_eq!(mix(black, white, 1.0), white);
        assert_eq!(mix(black, white, 0.5), Rgba::hex(0x80_80_80_80));
        let g = grey(Rgba::hex(0x00_ff_00_40));
        assert_eq!((g.r, g.g, g.b, g.a), (182, 182, 182, 0x40));
    }

    #[test]
    fn a_glow_is_hot_at_its_centre_and_leans_to_the_led_at_its_rim() {
        let size = vec2(80.0, 60.0);
        let (cap, led) = (Rgba::hex(0x20_40_20_ff), Rgba::hex(0x40_ff_40_ff));
        let image = glow_image(size, [cap, led], false);
        assert_eq!(image.resolution(), [40, 30], "a texel each two points");
        let at =
            |image: &ColorImage, x: usize, y: usize| image.pixels()[y * image.resolution()[0] + x];
        let centre = at(&image, 20, 17);
        let hot = mix(led, Rgba::hex(0xff_ff_ff_ff), GLOW_WHITE);
        assert!(centre.g().abs_diff(hot.g) <= 8, "{centre:?}");
        assert!(image.pixels().iter().all(|p| p.a() == 255), "opaque");
        // An accent's rim burns fuller.
        let accent = glow_image(size, [cap, led], true);
        let edge = (at(&image, 0, 15), at(&accent, 0, 15));
        assert!(edge.0.g() > cap.g && edge.1.g() > edge.0.g(), "{edge:?}");
    }

    #[test]
    fn the_sheen_fades_to_nothing() {
        let image = sheen_image(vec2(80.0, 60.0), Rgba::hex(0xff_ff_ff_60));
        let alpha = |x: usize, y: usize| image.pixels()[y * image.resolution()[0] + x].a();
        let centre = ((SHEEN_AT[0] * 40.0) as usize, (SHEEN_AT[1] * 30.0) as usize);
        assert!(alpha(centre.0, centre.1) > 0x50);
        assert_eq!(alpha(39, 29), 0, "the far corner");
    }
}
