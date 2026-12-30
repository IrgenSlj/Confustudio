//! The sequencer's face (S1): the focused track's bar on the pads in the
//! middle's well, each lit in the track's colour as bright as its step
//! plays, and the function keys' column beside them. In Chromatic the
//! pads of a melodic track are keys instead (see [`crate::play`]), and
//! those of a group or kit in hand play its sounds (see [`crate::kit`]).
//!
//! The pads take fingers through the kernel (see [`crate::pads`]); egui
//! gives them focus only. The focused pad is the step cursor: the arrows
//! move it, Enter or Space switches its step, and an assistive click does
//! the same. A focused key plays its note the same ways.

use confu_engine::status::{self, Status};
use confu_session::{Select, Session};
use confu_song::{
    BlockId, Command, Dice, Pages, PatternId, Project, Scale, Sequence, Step, StepEdit, Steps,
    Track, TrackKind, slot_of,
};
use confu_widgets::paint;
use confu_widgets::print::Dotted;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Rgba, Tokens};
use egui::accesskit;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Color32, ColorImage, Context, EventFilter, FontFamily, FontId, Id, Key, Modifiers, Rect,
    Response, Sense, Stroke, TextureHandle, TextureId, TextureOptions, Ui, Vec2, WidgetInfo, pos2,
    vec2,
};

use crate::action::Action;
use crate::asks::Asks;
use crate::banks::{BankId, Page};
use crate::kit::{self, Kit};
use crate::locks::{self, Axis, Lock};
use crate::mode::{Cx, Finger, Mode};
use crate::pads::{Ask, COLUMNS, Grid, KEY_SPACE, PAGE, Pads};
use crate::play::{self, Modes};
use crate::{bar, functions, hues, keys, look};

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

/// The contrast below which milk no longer reads on a lit pad.
const MILK_READS: f32 = 2.5;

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
/// The velocity whose light a scene that holds a lock shows.
const SCENE_LIGHT: f64 = 0.6;
/// An accent's ring.
const ACCENT_RING: f32 = 3.0;

/// The cursor's and the pick's outlines, and their distance from the pad.
const OUTLINE: f32 = 2.0;
const OUTLINE_GAP: f32 = 1.0;
/// The playhead's rings around its pad, milk then the track's LED; a dark
/// pad under it glows this faintly.
const NOW_MILK: f32 = 2.0;
const NOW_LED: f32 = 1.5;
const NOW_GLOW: f32 = 0.18;
const PICKED: Rgba = Rgba::hex(0x12_12_14_ff);

/// A pad past the track's length, faded and grey.
const OUT_OPACITY: f32 = 0.38;
/// The step number's opacity, and the face text's insets from the pad's
/// top left and bottom right.
const NUMBER_OPACITY: f32 = 0.7;
const NUMBER_INSET: Vec2 = vec2(10.0, 8.0);
const BEAT_INSET: Vec2 = vec2(12.0, 8.0);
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

/// How much of the LED a white key takes on the scale, and at its key
/// note: a pad that plays notes, or the roll's piano.
pub(crate) const SCALE_LIGHT: [f32; 2] = [0.32, 0.56];
/// The note's name, its size and inset from the lower left.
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
    /// The bars its steps show in, by the selected song's signature.
    pub pages: Pages,
    /// The selected song's key and scale.
    pub scale: Scale,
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
            pages: selection.pages(project),
            scale: project.scale(selection.song()),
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

    /// What the track rolls here.
    pub fn dice(&self) -> Dice {
        self.sequence.map_or(Dice::default(), |s| s.dice)
    }

    /// The step at `step`, if it is on.
    pub fn step(&self, step: usize) -> Option<&'a Step> {
        self.sequence?.steps.get(step)?.as_ref()
    }

    /// The step at `step`, if it is on for the pads: on a kit, if it plays
    /// the pad in hand.
    pub fn lit(&self, step: usize, modes: &Modes) -> Option<&'a Step> {
        let hand = modes.in_hand(self.track);
        self.step(step)
            .filter(|step| hand.is_none_or(|pad| step.pads().contains(&pad)))
    }

    /// Switches `step` off if it is on, else on with the track's plain
    /// step as the velocity keys stamp it; on a kit for the pad in hand
    /// alone.
    pub fn toggle(&self, step: usize, modes: &Modes) -> Command {
        Command::SetStep {
            track: self.track.seq,
            pattern: self.pattern,
            step,
            value: self.set(
                self.step(step),
                self.lit(step, modes).is_none(),
                None,
                modes,
            ),
        }
    }

    /// `old` switched `on` or off, new steps at `velocity` if a gesture gave
    /// one; on a kit, for the pad in hand alone. A step with no room for the
    /// pad stays as it is.
    fn set(
        &self,
        old: Option<&Step>,
        on: bool,
        velocity: Option<f64>,
        modes: &Modes,
    ) -> Option<Step> {
        let fresh = || modes.stamp(self.track.default_step(), velocity);
        let Some(pad) = modes.in_hand(self.track) else {
            return on.then(fresh);
        };
        match (old, on) {
            (Some(old), true) => Some(old.clone().with_pad(pad).unwrap_or_else(|_| old.clone())),
            (Some(old), false) => old.clone().without_pad(pad),
            (None, true) => Some(Step {
                note: Some(pad),
                ..fresh()
            }),
            (None, false) => None,
        }
    }

    /// Gives `step` the track's plain step; on a kit, puts the pad in hand
    /// on it and leaves the others.
    pub fn reset(&self, step: usize, modes: &Modes) -> Command {
        if modes.in_hand(self.track).is_some() {
            return Command::SetStep {
                track: self.track.seq,
                pattern: self.pattern,
                step,
                value: self.set(self.step(step), true, None, modes),
            };
        }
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
            *at = self.set(at.as_ref(), !erase, Some(velocity), modes);
        }
        Command::SetSteps {
            track: self.track.seq,
            pattern: self.pattern,
            steps: steps.clone(),
        }
    }
}

/// A track's light: the cap its lit pads glow through, and its LED.
pub fn light(track: &Track, tokens: &Tokens) -> [Rgba; 2] {
    tone(track.colour.as_deref(), track, None, tokens)
}

/// The light of the pad that plays `note` on `track`: a kit's drums each
/// have their own.
pub fn pad_light(track: &Track, note: i32, tokens: &Tokens) -> [Rgba; 2] {
    tone(track.colour.as_deref(), track, Some(note), tokens)
}

/// The cap and light `colour` would give `track`; `None` its role's.
pub fn tone(colour: Option<&str>, track: &Track, note: Option<i32>, tokens: &Tokens) -> [Rgba; 2] {
    let c = &tokens.colours;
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
        Some(other) if let Some(rgba) = hex(other) => [rgba, hues::light(rgba, tokens)],
        _ => match track.kind {
            TrackKind::Drum { .. } | TrackKind::Kit => hues::drum(track, note, tokens),
            // A track rooted more than an octave and a half down plays bass.
            TrackKind::Melodic { root, .. } if root < -1.5 => [c.track_bass, c.track_bass_led],
            TrackKind::Melodic { .. } => [c.track_lead, c.track_lead_led],
        },
    }
}

/// The ink on a pad lit through `cap`: milk, dark on a cap too pale for it.
pub fn lit_ink(cap: Rgba, tokens: &Tokens) -> Rgba {
    let milk = tokens.colours.milk_50;
    if cap.contrast(milk) >= MILK_READS {
        milk
    } else {
        tokens.palette[look::ink(&tokens.palette, cap)]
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
        let lit = |step| {
            focus
                .as_ref()
                .is_some_and(|f| f.lit(step, cx.modes).is_some())
        };
        let mut asks = Vec::new();
        match finger {
            Finger::Down { hold, owner, at } => {
                let Some(&(.., step)) = self.zones.iter().find(|z| z.0 == owner) else {
                    return;
                };
                if cx.scene.is_some() {
                    out.push(Action::Assign(step));
                    return;
                }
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
                let over = self.pads.crossed(hold, at, &self.zones);
                let over = over.into_iter().map(|step| (step, lit(step)));
                self.pads
                    .moved(hold, over, (at, cx.slop), now_ms, &mut asks);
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
                Ask::Reset(step) => Some(f.reset(step, modes)),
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
                    if focus.is_some_and(|f| f.lit(step, modes).is_some()) {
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
        let set = locks::dragged(
            session.project(),
            (focus.track, focus.scale),
            &drag.start,
            axis,
            by,
        );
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

mod draw;
pub(crate) use draw::id;
use draw::show;

#[cfg(test)]
mod tests;
