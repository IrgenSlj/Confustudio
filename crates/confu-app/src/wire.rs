//! The page's wire (D4): records of input in, records of a frame out.
//!
//! A record is `kind: u16, 0: u16, len: u32`, then `len` payload bytes,
//! padded to four. Numbers are little-endian; text is UTF-8. A host that
//! meets a kind it does not know skips it by its length.

use egui::epaint::{ImageData, Primitive};
use egui::{
    CursorIcon, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    RawInput, Rect, TextureFilter, TextureId, TextureWrapMode, TouchDeviceId, TouchId, TouchPhase,
    ViewportId, pos2, vec2,
};

use confu_engine::status::Status;
use confu_session::Input;
use confu_surface::{Phase, Point, Touch};

use crate::app::Frame;
use crate::link::Message;

/// The slots of the status card's lines, in the order it shows them.
pub mod note {
    /// The transport and the engine's load.
    pub const STATE: u16 = 0;
    /// The last thing the page told, such as an engine that stopped.
    pub const TOLD: u16 = 1;
    /// How long a press takes to sound.
    pub const PRESS: u16 = 2;
    /// The MIDI devices.
    pub const MIDI: u16 = 3;
    /// The engine's build and the audio's rate.
    pub const ENGINE: u16 = 4;
    /// What the browser lacks.
    pub const HOST: u16 = 5;
}

/// Input kinds, page to app.
pub mod input {
    /// `width, height: f32` in CSS pixels, `pixels_per_point: f32`.
    pub const RESIZE: u16 = 1;
    /// `phase, id, kind, button: u32, x, y, force: f32, modifiers: u32`.
    pub const POINTER: u16 = 2;
    /// `unit: u32, dx, dy: f32, modifiers: u32`.
    pub const WHEEL: u16 = 3;
    /// `down, repeat, modifiers: u32`, the key's place as a length and
    /// text (`KeyboardEvent.code`), then the rest is what it types
    /// (`KeyboardEvent.key`).
    pub const KEY: u16 = 4;
    /// Typed text.
    pub const TEXT: u16 = 5;
    /// `focused: u32`.
    pub const FOCUS: u16 = 6;
    /// The engine's clock: `frame: u64, rate: f64, playing: u32`.
    pub const CLOCK: u16 = 7;
    /// Pasted text.
    pub const PASTE: u16 = 8;
    /// A transport key from outside the interface (media keys):
    /// `input: u32`, one of [`PLAY_PAUSE`], [`STOP`], [`RESTART`].
    pub const TRANSPORT: u16 = 9;
    /// The engine's status as its host sent it: the bytes of a
    /// [`confu_engine::status::Status`], this version or a later one.
    pub const STATUS: u16 = 10;
    /// How long the page spent running and painting the last frame, in
    /// milliseconds: `ms: f32`.
    pub const WORK: u16 = 11;
    /// Whether the person asked their system for less motion:
    /// `reduced: u32`.
    pub const MOTION: u16 = 12;
    /// The page acts on a node of the web mirror: `id, action: u32,
    /// value: f64` (see [`crate::mirror::act`]).
    pub const ACT: u16 = 13;
    /// The page's hidden "Screen reader" button switched touch through
    /// the mirror: `on: u32`.
    pub const READER: u16 = 14;
    /// One line of what the page says about itself, for the status card:
    /// `slot: u32` (one of [`note`]), then UTF-8 text.
    pub const NOTE: u16 = 15;
    /// A press sounded this long after it, for the stats: `ms: f32`, then
    /// `whole: u32`, 0 where the browser hides its output latency.
    pub const PRESS: u16 = 16;

    /// Play, or pause where it plays.
    pub const PLAY_PAUSE: u32 = 0;
    /// Stop.
    pub const STOP: u32 = 1;
    /// Play from the start.
    pub const RESTART: u32 = 2;

    /// Pointer phases.
    pub const MOVE: u32 = 0;
    /// The contact landed or the button went down.
    pub const DOWN: u32 = 1;
    /// The contact lifted or the button came up.
    pub const UP: u32 = 2;
    /// The platform took the contact: no click, no release.
    pub const CANCEL: u32 = 3;
    /// A hovering pointer left the surface.
    pub const LEAVE: u32 = 4;

    /// Pointer kinds.
    pub const MOUSE: u32 = 0;
    /// A pen.
    pub const PEN: u32 = 1;
    /// A finger.
    pub const TOUCH: u32 = 2;

    /// Modifier bits.
    pub const ALT: u32 = 1;
    /// Control.
    pub const CTRL: u32 = 2;
    /// Shift.
    pub const SHIFT: u32 = 4;
    /// The platform's command key (meta on one platform, control elsewhere).
    pub const COMMAND: u32 = 8;
    /// The command key of a platform that has one apart from control.
    pub const MAC_CMD: u32 = 16;
}

/// Output kinds, app to page.
pub mod output {
    /// `id, x, y, width, height, whole, flags: u32`, then RGBA8 rows,
    /// premultiplied, in gamma space. `whole` replaces the texture at the
    /// new size; otherwise the rows patch it at `x, y`. Flag 1 filters it
    /// linearly, flag 2 repeats it past its edges.
    pub const TEXTURE_SET: u16 = 1;
    /// `id: u32`.
    pub const TEXTURE_FREE: u16 = 2;
    /// Every mesh's vertices: `x, y, u, v: f32, rgba: u32` (premultiplied
    /// sRGBA), positions in points.
    pub const VERTICES: u16 = 3;
    /// Every mesh's triangles as `u32` indices into [`VERTICES`].
    pub const INDICES: u16 = 4;
    /// Draws in order: `clear: u32, x0, y0, x1, y1: f32` (the clip, in
    /// points), `texture, first, count: u32` (a range of [`INDICES`]). A
    /// clear sets its clip to transparent black and names no triangles.
    pub const DRAWS: u16 = 5;
    /// The CSS cursor name.
    pub const CURSOR: u16 = 6;
    /// Text for the clipboard.
    pub const COPY: u16 = 7;
    /// Patch JSON for the engine (see [`crate::Message::Load`]).
    pub const ENGINE_LOAD: u16 = 8;
    /// Protocol records for the engine.
    pub const ENGINE_RECORDS: u16 = 9;
    /// `pixels_per_point: f32, wait: f32, keyed: u32`: the milliseconds
    /// until another frame is wanted, zero for the next display frame and
    /// infinity for none; a key ran a command, so the page's own
    /// shortcuts let it be.
    pub const FRAME: u16 = 10;
    /// The name of the look the device switched to, for the page to keep.
    pub const THEME: u16 = 11;
    /// The device's settings as JSON, for the page to keep and hand back
    /// at start (see [`crate::settings`]).
    pub const SETTINGS: u16 = 12;
    /// A node of the web mirror, new or changed (see [`crate::mirror`]).
    pub const MIRROR_NODE: u16 = 13;
    /// The web mirror's nodes that went: `id: u32` each.
    pub const MIRROR_GONE: u16 = 14;
    /// The mirror's node that has the keyboard: `id: u32`, zero for none
    /// it shows.
    pub const MIRROR_FOCUS: u16 = 15;
    /// The window switches to full screen, or back: no body.
    pub const FULL_SCREEN: u16 = 16;
}

/// The page's state between frames: its size and the pointer egui
/// follows.
#[derive(Debug)]
pub struct Page {
    size: Rect,
    pixels_per_point: f32,
    /// The contact or button egui's single pointer follows; every touch
    /// also arrives as a touch of its own.
    primary: Option<u32>,
    /// The mouse whose main button is down: a finger until it lifts.
    mouse: Option<u32>,
    /// The modifier keys held, as the last record told.
    held: Modifiers,
}

impl Page {
    /// The device's pixels a CSS pixel, as the last resize told.
    pub fn pixels(&self) -> f64 {
        f64::from(self.pixels_per_point)
    }
}

impl Default for Page {
    fn default() -> Self {
        Self {
            size: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            pixels_per_point: 1.0,
            primary: None,
            mouse: None,
            held: Modifiers::NONE,
        }
    }
}

/// A record for the app itself rather than its views.
#[derive(Clone, Debug, PartialEq)]
pub enum Host {
    /// The engine's transport, for [`crate::App::clock`].
    Clock {
        /// Frames the engine has rendered.
        frame: u64,
        /// Its sample rate.
        rate: f64,
        /// Whether its transport plays.
        playing: bool,
    },
    /// A transport key, for [`crate::App::transport`].
    Transport(Input),
    /// The engine's status, for [`crate::App::status`]: boxed, as its
    /// playheads make it the largest by far.
    Status(Box<Status>),
    /// The page's last frame's work, for [`crate::App::work`].
    Work(f32),
    /// Less motion asked for, or not, for [`crate::App::motion`].
    Motion(bool),
    /// A finger, a pen, or the mouse with its main button down, for
    /// [`crate::App::touch`].
    Touch(Touch),
    /// The page acted on a node of its mirror, for
    /// [`crate::mirror::Mirror::event`]: `id, action, value`.
    Act(u32, u32, f64),
    /// The screen reader switched on or off, for [`crate::App::reader`].
    Reader(bool),
    /// A line the page says in a slot, for [`crate::App::note`].
    Note(u32, String),
    /// A press sounded this long after it, whole or a floor, for
    /// [`crate::App::press`].
    Press(f32, bool),
}

impl Page {
    /// Reads `bytes` into one frame's input at `time` seconds, and the
    /// records for the app itself into `host`. A malformed record ends the read, and
    /// its byte offset comes back with the input the records before it
    /// made.
    pub fn read(
        &mut self,
        bytes: &[u8],
        time: f64,
        host: &mut Vec<Host>,
    ) -> (RawInput, Option<usize>) {
        let mut events = Vec::new();
        let mut at = 0;
        let mut malformed = None;
        while at < bytes.len() {
            let body = bytes.get(at..at + 8).and_then(|head| {
                let kind = u16::from_le_bytes([head[0], head[1]]);
                let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
                let body = bytes.get(at + 8..at + 8 + len)?;
                self.record(kind, &mut Fields(body), &mut events, host)?;
                Some(len)
            });
            let Some(len) = body else {
                malformed = Some(at);
                break;
            };
            at += 8 + len.next_multiple_of(4);
        }
        let mut input = RawInput {
            screen_rect: Some(self.size),
            time: Some(time),
            events,
            focused: true,
            ..RawInput::default()
        };
        if let Some(root) = input.viewports.get_mut(&ViewportId::ROOT) {
            root.native_pixels_per_point = Some(self.pixels_per_point);
        }
        (input, malformed)
    }

    fn record(
        &mut self,
        kind: u16,
        f: &mut Fields<'_>,
        events: &mut Vec<Event>,
        host: &mut Vec<Host>,
    ) -> Option<()> {
        match kind {
            input::RESIZE => {
                let (w, h, ppp) = (f.f32()?, f.f32()?, f.f32()?);
                self.size = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
                self.pixels_per_point = ppp;
            }
            input::POINTER => self.pointer(f, events, host)?,
            input::WHEEL => {
                let unit = match f.u32()? {
                    0 => MouseWheelUnit::Point,
                    1 => MouseWheelUnit::Line,
                    _ => MouseWheelUnit::Page,
                };
                // The page reports where the view goes; egui, where the
                // content goes.
                let delta = -vec2(f.f32()?, f.f32()?);
                let modifiers = modifiers(f.u32()?);
                self.hold(modifiers, events);
                events.push(Event::MouseWheel {
                    unit,
                    delta,
                    phase: TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers,
                });
            }
            input::KEY => {
                let (down, repeat, mods) = (f.u32()? != 0, f.u32()? != 0, f.u32()?);
                let modifiers = modifiers(mods);
                let code = f.str()?;
                let name = f.text()?;
                self.hold(modifiers, events);
                // A keyboard may give no place (some virtual ones, a
                // driver's) or a name that names no key (a driver's
                // arrows): each stands in for the other.
                let place = Key::from_name(code);
                if let Some(key) = Key::from_name(name).or(place) {
                    events.push(Event::Key {
                        key,
                        physical_key: place.or(Some(key)),
                        pressed: down,
                        repeat,
                        modifiers,
                    });
                }
                if down && modifiers.command && !modifiers.shift {
                    match name {
                        "c" => events.push(Event::Copy),
                        "x" => events.push(Event::Cut),
                        _ => {}
                    }
                }
            }
            input::TEXT => events.push(Event::Text(f.text()?.to_owned())),
            input::PASTE => events.push(Event::Paste(f.text()?.to_owned())),
            input::FOCUS => {
                let focused = f.u32()? != 0;
                // Keys let go elsewhere never come back up: egui lets go
                // of them all.
                if !focused {
                    self.held = Modifiers::NONE;
                }
                events.push(Event::WindowFocused(focused));
            }
            input::CLOCK => host.push(Host::Clock {
                frame: f.u64()?,
                rate: f.f64()?,
                playing: f.u32()? != 0,
            }),
            input::TRANSPORT => host.push(Host::Transport(match f.u32()? {
                input::PLAY_PAUSE => Input::PlayPause,
                input::STOP => Input::Stop,
                input::RESTART => Input::Restart,
                _ => return None,
            })),
            input::STATUS => host.push(Host::Status(Box::new(Status::decode(f.rest())?))),
            input::WORK => host.push(Host::Work(f.f32()?)),
            input::MOTION => host.push(Host::Motion(f.u32()? != 0)),
            input::ACT => host.push(Host::Act(f.u32()?, f.u32()?, f.f64()?)),
            input::READER => host.push(Host::Reader(f.u32()? != 0)),
            input::NOTE => host.push(Host::Note(f.u32()?, f.text()?.to_owned())),
            input::PRESS => host.push(Host::Press(f.f32()?, f.u32()? != 0)),
            _ => {}
        }
        Some(())
    }

    fn pointer(
        &mut self,
        f: &mut Fields<'_>,
        events: &mut Vec<Event>,
        host: &mut Vec<Host>,
    ) -> Option<()> {
        let (phase, id, kind, button) = (f.u32()?, f.u32()?, f.u32()?, f.u32()?);
        let pos = pos2(f.f32()?, f.f32()?);
        let (force, modifiers) = (f.f32()?, modifiers(f.u32()?));
        self.hold(modifiers, events);
        if let Some(phase) = self.contact(phase, id, kind, button) {
            host.push(Host::Touch(Touch {
                contact: u64::from(id),
                phase,
                at: Point::new(pos.x, pos.y),
            }));
        }
        if kind != input::MOUSE {
            let phase = match phase {
                input::DOWN => Some(TouchPhase::Start),
                input::MOVE => Some(TouchPhase::Move),
                input::UP => Some(TouchPhase::End),
                input::CANCEL => Some(TouchPhase::Cancel),
                _ => None,
            };
            if let Some(phase) = phase {
                events.push(Event::Touch {
                    device_id: TouchDeviceId(u64::from(kind)),
                    id: TouchId(u64::from(id)),
                    phase,
                    pos,
                    force: (kind == input::PEN).then_some(force),
                });
            }
        }
        if phase == input::DOWN && self.primary.is_none() {
            self.primary = Some(id);
        }
        // A mouse hovers with no button down; any other pointer drives
        // egui's pointer only while it is the primary contact.
        if self.primary != Some(id) && !(kind == input::MOUSE && phase == input::MOVE) {
            return Some(());
        }
        let button = match button {
            1 => PointerButton::Secondary,
            2 => PointerButton::Middle,
            _ => PointerButton::Primary,
        };
        match phase {
            input::MOVE => events.push(Event::PointerMoved(pos)),
            input::DOWN | input::UP => {
                events.push(Event::PointerMoved(pos));
                events.push(Event::PointerButton {
                    pos,
                    button,
                    pressed: phase == input::DOWN,
                    modifiers,
                });
            }
            input::CANCEL | input::LEAVE => events.push(Event::PointerGone),
            _ => {}
        }
        if matches!(phase, input::UP | input::CANCEL) {
            self.primary = None;
            if kind != input::MOUSE {
                events.push(Event::PointerGone);
            }
        }
        Some(())
    }
}

impl Page {
    /// Tells egui the modifier keys `now` held when they changed: its
    /// input reads them from that alone, and a click with Shift held
    /// means more than one without.
    fn hold(&mut self, now: Modifiers, events: &mut Vec<Event>) {
        if now != self.held {
            self.held = now;
            events.push(Event::ModifiersChanged(now));
        }
    }

    /// What a pointer record is to the gesture kernel: every finger and pen
    /// contact, and the mouse only while its main button is down. A pointer
    /// that leaves the page keeps its contact: the page captures it.
    fn contact(&mut self, phase: u32, id: u32, kind: u32, button: u32) -> Option<Phase> {
        if kind != input::MOUSE {
            return match phase {
                input::DOWN => Some(Phase::Down),
                input::MOVE => Some(Phase::Move),
                input::UP => Some(Phase::Up),
                input::CANCEL => Some(Phase::Cancel),
                _ => None,
            };
        }
        match phase {
            input::DOWN if button == 0 && self.mouse.is_none() => {
                self.mouse = Some(id);
                Some(Phase::Down)
            }
            input::MOVE if self.mouse == Some(id) => Some(Phase::Move),
            input::UP if button == 0 && self.mouse == Some(id) => {
                self.mouse = None;
                Some(Phase::Up)
            }
            input::CANCEL if self.mouse == Some(id) => {
                self.mouse = None;
                Some(Phase::Cancel)
            }
            _ => None,
        }
    }
}

fn modifiers(bits: u32) -> Modifiers {
    Modifiers {
        alt: bits & input::ALT != 0,
        ctrl: bits & input::CTRL != 0,
        shift: bits & input::SHIFT != 0,
        mac_cmd: bits & input::MAC_CMD != 0,
        command: bits & input::COMMAND != 0,
    }
}

/// A record body, read front to back.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn f32(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes)
    }
    fn f64(&mut self) -> Option<f64> {
        self.take().map(f64::from_le_bytes)
    }
    /// Text of the length that comes before it.
    fn str(&mut self) -> Option<&'a str> {
        let len = usize::try_from(self.u32()?).ok()?;
        let (text, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        core::str::from_utf8(text).ok()
    }
    /// The rest of the body as text.
    fn text(&mut self) -> Option<&'a str> {
        core::str::from_utf8(self.rest()).ok()
    }
    /// The rest of the body.
    fn rest(&mut self) -> &'a [u8] {
        core::mem::take(&mut self.0)
    }
}

/// Writes a frame, the engine's messages and the mirror's records as
/// records into `out`. The frame's texture changes go with it: the page
/// applies them.
pub fn write(mut frame: Frame, messages: &[Message], mirror: &[u8], out: &mut Vec<u8>) {
    out.clear();
    // In id order, so a frame's bytes depend on nothing but the frame.
    let mut set: Vec<_> = frame.textures.set.iter().collect();
    set.sort_by_key(|(id, _)| texture(**id));
    for (id, delta) in set
        .into_iter()
        .flat_map(|(id, d)| d.iter().map(move |d| (id, d)))
    {
        let ImageData::Color(image) = &delta.image;
        let [w, h] = image.resolution();
        let [x, y] = delta.pos.unwrap_or([0, 0]);
        record(out, output::TEXTURE_SET, |b| {
            for n in [
                texture(*id),
                x as u32,
                y as u32,
                w as u32,
                h as u32,
                u32::from(delta.pos.is_none()),
                u32::from(delta.options.magnification == TextureFilter::Linear)
                    | u32::from(delta.options.wrap_mode == TextureWrapMode::Repeat) << 1,
            ] {
                b.extend_from_slice(&n.to_le_bytes());
            }
            for p in image.pixels() {
                b.extend_from_slice(&p.to_array());
            }
        });
    }
    let (mut vertices, mut indices, mut draws) = (Vec::new(), Vec::new(), Vec::new());
    for clipped in &frame.primitives {
        let mut draw = |clear: bool, c: Rect, texture: u32, first: u32, count: u32| {
            draws.extend_from_slice(&u32::from(clear).to_le_bytes());
            for v in [c.min.x, c.min.y, c.max.x, c.max.y] {
                draws.extend_from_slice(&v.to_le_bytes());
            }
            for n in [texture, first, count] {
                draws.extend_from_slice(&n.to_le_bytes());
            }
        };
        match &clipped.primitive {
            Primitive::Mesh(mesh) if !mesh.indices.is_empty() => {
                let base = (vertices.len() / 20) as u32;
                let first = (indices.len() / 4) as u32;
                for v in &mesh.vertices {
                    for x in [v.pos.x, v.pos.y, v.uv.x, v.uv.y] {
                        vertices.extend_from_slice(&x.to_le_bytes());
                    }
                    vertices.extend_from_slice(&v.color.to_array());
                }
                for i in &mesh.indices {
                    indices.extend_from_slice(&(base + i).to_le_bytes());
                }
                let count = mesh.indices.len() as u32;
                draw(
                    false,
                    clipped.clip_rect,
                    texture(mesh.texture_id),
                    first,
                    count,
                );
            }
            Primitive::Clear(rect) => draw(true, clipped.clip_rect.intersect(*rect), 0, 0, 0),
            _ => {}
        }
    }
    record(out, output::VERTICES, |b| b.extend_from_slice(&vertices));
    record(out, output::INDICES, |b| b.extend_from_slice(&indices));
    record(out, output::DRAWS, |b| b.extend_from_slice(&draws));
    // The page frees these once it has painted the frame: its draws may
    // still use them.
    let mut free: Vec<_> = frame.textures.free.iter().map(|id| texture(*id)).collect();
    free.sort_unstable();
    for id in free {
        record(out, output::TEXTURE_FREE, |b| {
            b.extend_from_slice(&id.to_le_bytes())
        });
    }
    frame.textures.clear();
    let cursor = cursor(frame.platform.cursor_icon);
    record(out, output::CURSOR, |b| {
        b.extend_from_slice(cursor.as_bytes())
    });
    for command in &frame.platform.commands {
        if let egui::OutputCommand::CopyText(text) = command {
            record(out, output::COPY, |b| b.extend_from_slice(text.as_bytes()));
        }
    }
    for message in messages {
        match message {
            Message::Load(text) => {
                record(out, output::ENGINE_LOAD, |b| {
                    b.extend_from_slice(text.as_bytes())
                });
            }
            Message::Records(bytes) => {
                record(out, output::ENGINE_RECORDS, |b| b.extend_from_slice(bytes));
            }
        }
    }
    if let Some(theme) = frame.theme {
        record(out, output::THEME, |b| {
            b.extend_from_slice(theme.as_bytes())
        });
    }
    if let Some(settings) = &frame.settings {
        record(out, output::SETTINGS, |b| {
            b.extend_from_slice(settings.as_bytes())
        });
    }
    if frame.full {
        record(out, output::FULL_SCREEN, |_| {});
    }
    out.extend_from_slice(mirror);
    record(out, output::FRAME, |b| {
        b.extend_from_slice(&frame.pixels_per_point.to_le_bytes());
        let wait = frame.again.map_or(f32::INFINITY, |ms| ms as f32);
        b.extend_from_slice(&wait.to_le_bytes());
        b.extend_from_slice(&u32::from(frame.keyed).to_le_bytes());
    });
}

pub(crate) fn record(out: &mut Vec<u8>, kind: u16, body: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    body(out);
    let len = u32::try_from(out.len() - start - 8).expect("a record under 4 GiB");
    out[start + 4..start + 8].copy_from_slice(&len.to_le_bytes());
    out.resize(out.len().next_multiple_of(4), 0);
}

/// A texture's id on the wire: egui's own below 2^31, the host's above.
/// Ids count up from zero, one per texture made.
fn texture(id: TextureId) -> u32 {
    const USER: u32 = 1 << 31;
    match id {
        TextureId::Managed(n) => n as u32 & !USER,
        TextureId::User(n) => n as u32 | USER,
    }
}

/// The CSS name of an egui cursor.
fn cursor(icon: CursorIcon) -> &'static str {
    match icon {
        CursorIcon::Default => "default",
        CursorIcon::None => "none",
        CursorIcon::ContextMenu => "context-menu",
        CursorIcon::Help => "help",
        CursorIcon::PointingHand => "pointer",
        CursorIcon::Progress => "progress",
        CursorIcon::Wait => "wait",
        CursorIcon::Cell => "cell",
        CursorIcon::Crosshair => "crosshair",
        CursorIcon::Text => "text",
        CursorIcon::VerticalText => "vertical-text",
        CursorIcon::Alias => "alias",
        CursorIcon::Copy => "copy",
        CursorIcon::Move => "move",
        CursorIcon::NoDrop => "no-drop",
        CursorIcon::NotAllowed => "not-allowed",
        CursorIcon::Grab => "grab",
        CursorIcon::Grabbing => "grabbing",
        CursorIcon::AllScroll => "all-scroll",
        CursorIcon::ResizeHorizontal => "ew-resize",
        CursorIcon::ResizeNeSw => "nesw-resize",
        CursorIcon::ResizeNwSe => "nwse-resize",
        CursorIcon::ResizeVertical => "ns-resize",
        CursorIcon::ResizeEast => "e-resize",
        CursorIcon::ResizeSouthEast => "se-resize",
        CursorIcon::ResizeSouth => "s-resize",
        CursorIcon::ResizeSouthWest => "sw-resize",
        CursorIcon::ResizeWest => "w-resize",
        CursorIcon::ResizeNorthWest => "nw-resize",
        CursorIcon::ResizeNorth => "n-resize",
        CursorIcon::ResizeNorthEast => "ne-resize",
        CursorIcon::ResizeColumn => "col-resize",
        CursorIcon::ResizeRow => "row-resize",
        CursorIcon::ZoomIn => "zoom-in",
        CursorIcon::ZoomOut => "zoom-out",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{Mesh, Vertex};
    use egui::{ClippedPrimitive, Color32, PlatformOutput, TexturesDelta};

    /// Input records, as the page writes them.
    #[derive(Default)]
    struct Records(Vec<u8>);

    impl Records {
        fn push(&mut self, kind: u16, body: &[u8]) -> &mut Self {
            self.0.extend_from_slice(&kind.to_le_bytes());
            self.0.extend_from_slice(&0_u16.to_le_bytes());
            self.0.extend_from_slice(&(body.len() as u32).to_le_bytes());
            self.0.extend_from_slice(body);
            self.0.resize(self.0.len().next_multiple_of(4), 0);
            self
        }

        fn pointer(&mut self, phase: u32, id: u32, kind: u32, x: f32, y: f32) -> &mut Self {
            self.button(phase, id, kind, 0, x, y)
        }

        fn button(
            &mut self,
            phase: u32,
            id: u32,
            kind: u32,
            button: u32,
            x: f32,
            y: f32,
        ) -> &mut Self {
            let mut b = Vec::new();
            for n in [phase, id, kind, button] {
                b.extend_from_slice(&n.to_le_bytes());
            }
            for f in [x, y, 0.5] {
                b.extend_from_slice(&f.to_le_bytes());
            }
            b.extend_from_slice(&0_u32.to_le_bytes());
            self.push(input::POINTER, &b)
        }
    }

    fn read(page: &mut Page, records: &Records) -> (RawInput, Vec<Host>, Option<usize>) {
        let mut host = Vec::new();
        let (input, malformed) = page.read(&records.0, 1.5, &mut host);
        (input, host, malformed)
    }

    fn presses(input: &RawInput) -> Vec<bool> {
        input
            .events
            .iter()
            .filter_map(|e| match e {
                Event::PointerButton { pressed, .. } => Some(*pressed),
                _ => None,
            })
            .collect()
    }

    /// The contacts the gesture kernel gets.
    fn contacts(host: &[Host]) -> Vec<(u64, Phase)> {
        host.iter()
            .filter_map(|h| match h {
                Host::Touch(t) => Some((t.contact, t.phase)),
                _ => None,
            })
            .collect()
    }

    fn touches(input: &RawInput) -> Vec<(u64, TouchPhase)> {
        input
            .events
            .iter()
            .filter_map(|e| match e {
                Event::Touch { id, phase, .. } => Some((id.0, *phase)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_finger_is_a_touch_and_the_first_drives_the_pointer() {
        let mut page = Page::default();
        let mut r = Records::default();
        r.pointer(input::DOWN, 7, input::TOUCH, 10.0, 20.0)
            .pointer(input::DOWN, 8, input::TOUCH, 50.0, 20.0)
            .pointer(input::MOVE, 8, input::TOUCH, 60.0, 20.0);
        let (first, host, malformed) = read(&mut page, &r);
        assert_eq!(malformed, None);
        assert_eq!(
            contacts(&host),
            [(7, Phase::Down), (8, Phase::Down), (8, Phase::Move)],
            "the kernel gets every finger"
        );
        assert_eq!(
            touches(&first),
            [
                (7, TouchPhase::Start),
                (8, TouchPhase::Start),
                (8, TouchPhase::Move)
            ]
        );
        assert_eq!(presses(&first), [true], "the second finger presses nothing");
        assert!(
            !first
                .events
                .contains(&Event::PointerMoved(pos2(60.0, 20.0)))
        );

        let mut r = Records::default();
        r.pointer(input::UP, 7, input::TOUCH, 12.0, 20.0)
            .pointer(input::UP, 8, input::TOUCH, 60.0, 20.0)
            .pointer(input::DOWN, 8, input::TOUCH, 70.0, 20.0);
        let (second, _, _) = read(&mut page, &r);
        assert_eq!(
            presses(&second),
            [false, true],
            "the next finger down leads"
        );
        let gone = second.events.iter().position(|e| *e == Event::PointerGone);
        let pressed = second
            .events
            .iter()
            .rposition(|e| matches!(e, Event::PointerButton { pressed: true, .. }));
        assert!(
            gone < pressed,
            "a lifted finger leaves before the next lands"
        );
    }

    #[test]
    fn a_mouse_hovers_and_a_cancel_lets_go() {
        let mut page = Page::default();
        let mut r = Records::default();
        r.pointer(input::MOVE, 1, input::MOUSE, 5.0, 5.0)
            .pointer(input::DOWN, 1, input::MOUSE, 5.0, 5.0)
            .pointer(input::MOVE, 1, input::MOUSE, 6.0, 5.0)
            .pointer(input::CANCEL, 1, input::MOUSE, 5.0, 5.0);
        let (input, host, _) = read(&mut page, &r);
        assert!(touches(&input).is_empty());
        assert_eq!(
            contacts(&host),
            [(1, Phase::Down), (1, Phase::Move), (1, Phase::Cancel)],
            "a hover is no finger"
        );
        assert_eq!(
            input.events.first(),
            Some(&Event::PointerMoved(pos2(5.0, 5.0)))
        );
        assert_eq!(input.events.last(), Some(&Event::PointerGone));
        assert_eq!(page.primary, None);

        let mut r = Records::default();
        r.button(input::DOWN, 1, input::MOUSE, 1, 5.0, 5.0)
            .button(input::MOVE, 1, input::MOUSE, 1, 9.0, 5.0)
            .button(input::UP, 1, input::MOUSE, 1, 9.0, 5.0);
        let (input, host, _) = read(&mut page, &r);
        assert!(contacts(&host).is_empty(), "nor is another button");
        assert_eq!(presses(&input), [true, false], "egui still gets it");
    }

    #[test]
    fn size_clock_status_and_transport_records_reach_their_owners() {
        let mut page = Page::default();
        let mut r = Records::default();
        let mut resize = Vec::new();
        for f in [400.0_f32, 300.0, 2.0] {
            resize.extend_from_slice(&f.to_le_bytes());
        }
        let mut clock = 96_000_u64.to_le_bytes().to_vec();
        clock.extend_from_slice(&48_000.0_f64.to_le_bytes());
        clock.extend_from_slice(&1_u32.to_le_bytes());
        let status = Status {
            load: 0.25,
            xruns: 3,
            ..Status::default()
        };
        r.push(input::RESIZE, &resize)
            .push(input::CLOCK, &clock)
            .push(input::STATUS, &status.encode())
            .push(input::TRANSPORT, &input::STOP.to_le_bytes())
            .push(input::WORK, &1.5f32.to_le_bytes())
            .push(input::MOTION, &1_u32.to_le_bytes())
            .push(input::READER, &1_u32.to_le_bytes())
            .push(
                input::NOTE,
                &[&2_u32.to_le_bytes()[..], "MIDI: Keys.".as_bytes()].concat(),
            )
            .push(
                input::PRESS,
                &[38.5_f32.to_le_bytes(), 0_u32.to_le_bytes()].concat(),
            );
        let (input, host, malformed) = read(&mut page, &r);
        assert_eq!(malformed, None);
        assert_eq!(
            input.screen_rect,
            Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)))
        );
        assert_eq!(input.viewport().native_pixels_per_point, Some(2.0));
        assert_eq!(input.time, Some(1.5));
        assert_eq!(
            host,
            [
                Host::Clock {
                    frame: 96_000,
                    rate: 48_000.0,
                    playing: true
                },
                Host::Status(Box::new(status)),
                Host::Transport(Input::Stop),
                Host::Work(1.5),
                Host::Motion(true),
                Host::Reader(true),
                Host::Note(2, "MIDI: Keys.".to_owned()),
                Host::Press(38.5, false),
            ]
        );
    }

    /// A wheel turned to scroll down moves the content up.
    #[test]
    fn the_wheel_moves_the_content_the_other_way() {
        let mut page = Page::default();
        let mut r = Records::default();
        let mut wheel = 0_u32.to_le_bytes().to_vec();
        for f in [3.0_f32, 40.0] {
            wheel.extend_from_slice(&f.to_le_bytes());
        }
        wheel.extend_from_slice(&0_u32.to_le_bytes());
        r.push(input::WHEEL, &wheel);
        let (input, _, malformed) = read(&mut page, &r);
        assert_eq!(malformed, None);
        assert!(matches!(
            input.events[..],
            [Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. }] if delta == vec2(-3.0, -40.0)
        ));
    }

    /// egui reads the modifiers held from their changes alone: a key that
    /// brings Shift tells it once, and leaving the page lets go of it.
    #[test]
    fn the_modifiers_held_reach_egui_when_they_change() {
        let shift = |down: u32, mods: u32| {
            let mut b = Vec::new();
            for n in [down, 0, mods, 0] {
                b.extend_from_slice(&n.to_le_bytes());
            }
            b.extend_from_slice(b"Shift");
            b
        };
        let mut page = Page::default();
        let mut r = Records::default();
        r.push(input::KEY, &shift(1, input::SHIFT))
            .push(input::KEY, &shift(1, input::SHIFT))
            .push(input::FOCUS, &0_u32.to_le_bytes())
            .push(input::KEY, &shift(0, 0));
        let (input, _, malformed) = read(&mut page, &r);
        assert_eq!(malformed, None);
        let held: Vec<_> = (input.events.iter())
            .filter_map(|e| match e {
                Event::ModifiersChanged(m) => Some(m.shift),
                _ => None,
            })
            .collect();
        assert_eq!(held, [true], "once, and egui itself lets go on leaving");
    }

    #[test]
    fn a_key_brings_its_place_on_the_keyboard() {
        let key = |code: &str, name: &str| {
            let mut b = Vec::new();
            for n in [1, 0, input::SHIFT, code.len() as u32] {
                b.extend_from_slice(&n.to_le_bytes());
            }
            b.extend_from_slice(code.as_bytes());
            b.extend_from_slice(name.as_bytes());
            b
        };
        let mut r = Records::default();
        // A layout that puts Z where Y is, keys with no place, and an
        // arrow whose name names no key.
        r.push(input::KEY, &key("KeyY", "Z"))
            .push(input::KEY, &key("", "Enter"))
            .push(input::KEY, &key("Unidentified", " "))
            .push(input::KEY, &key("ArrowRight", "\u{1d}"));
        let (input, _, malformed) = read(&mut Page::default(), &r);
        assert_eq!(malformed, None);
        let keys: Vec<_> = (input.events.iter())
            .filter_map(|e| match e {
                Event::Key {
                    key,
                    physical_key,
                    modifiers,
                    ..
                } => Some((*key, *physical_key, modifiers.shift)),
                _ => None,
            })
            .collect();
        assert_eq!(
            keys,
            [
                (Key::Z, Some(Key::Y), true),
                (Key::Enter, Some(Key::Enter), true),
                (Key::Space, Some(Key::Space), true),
                (Key::ArrowRight, Some(Key::ArrowRight), true)
            ]
        );
        let mut r = Records::default();
        r.push(input::KEY, &key("KeyY", "Z")[..18]);
        assert_eq!(
            read(&mut Page::default(), &r).2,
            Some(0),
            "a code past the end"
        );
    }

    #[test]
    fn a_malformed_record_ends_the_read_and_keeps_what_came_before() {
        let mut page = Page::default();
        let mut r = Records::default();
        r.push(input::TEXT, b"ab").push(input::FOCUS, &[1]);
        let at = r.0.len() - 8 - 4;
        let (input, _, malformed) = read(&mut page, &r);
        assert_eq!(malformed, Some(at), "a focus record two bytes short");
        assert_eq!(input.events, [Event::Text("ab".into())]);

        let mut r = Records::default();
        r.push(input::TRANSPORT, &9_u32.to_le_bytes());
        assert_eq!(read(&mut page, &r).2, Some(0), "no such transport key");
        let mut r = Records::default();
        r.push(input::TEXT, b"x");
        r.0[4] = 200;
        assert_eq!(read(&mut page, &r).2, Some(0), "a length past the end");
        let mut r = Records::default();
        r.push(99, b"skipped").push(input::TEXT, b"y");
        let (input, _, malformed) = read(&mut page, &r);
        assert_eq!(
            (input.events, malformed),
            (vec![Event::Text("y".into())], None),
            "an unknown kind is skipped"
        );
    }

    /// The output records, as `(kind, body)`.
    fn records(out: &[u8]) -> Vec<(u16, &[u8])> {
        let mut list = Vec::new();
        let mut at = 0;
        while at < out.len() {
            let kind = u16::from_le_bytes([out[at], out[at + 1]]);
            let len = u32::from_le_bytes(out[at + 4..at + 8].try_into().unwrap()) as usize;
            list.push((kind, &out[at + 8..at + 8 + len]));
            at += 8 + len.next_multiple_of(4);
        }
        list
    }

    fn u32s(bytes: &[u8]) -> Vec<u32> {
        bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect()
    }

    fn mesh(texture: TextureId, triangles: u32) -> Mesh {
        let mut mesh = Mesh::with_texture(texture);
        for i in 0..triangles * 3 {
            mesh.vertices.push(Vertex {
                pos: pos2(i as f32, 0.0),
                uv: pos2(0.0, 0.0),
                color: Color32::RED,
            });
            mesh.indices.push(i);
        }
        mesh
    }

    #[test]
    fn meshes_share_one_buffer_and_draw_in_order() {
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));
        let frame = Frame {
            primitives: vec![
                ClippedPrimitive {
                    clip_rect: clip,
                    primitive: Primitive::Mesh(mesh(TextureId::Managed(0), 1)),
                },
                ClippedPrimitive {
                    clip_rect: clip,
                    primitive: Primitive::Mesh(mesh(TextureId::User(3), 2)),
                },
            ],
            textures: TexturesDelta::default(),
            platform: PlatformOutput::default(),
            pixels_per_point: 2.0,
            again: Some(41.5),
            theme: Some("stage"),
            settings: Some("{}".to_owned()),
            keyed: true,
            full: true,
        };
        let mut out = Vec::new();
        write(frame, &[Message::Records(vec![1, 2, 3, 4])], &[], &mut out);
        let list = records(&out);
        let kinds: Vec<u16> = list.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            kinds,
            [
                output::VERTICES,
                output::INDICES,
                output::DRAWS,
                output::CURSOR,
                output::ENGINE_RECORDS,
                output::THEME,
                output::SETTINGS,
                output::FULL_SCREEN,
                output::FRAME
            ]
        );
        assert_eq!(list[0].1.len(), 9 * 20);
        assert_eq!(
            u32s(list[1].1),
            (0..9).collect::<Vec<_>>(),
            "the second mesh's indices follow the first's vertices"
        );
        let draws = u32s(list[2].1);
        assert_eq!(draws.len(), 16);
        assert_eq!(&draws[5..8], [0, 0, 3], "texture, first index, count");
        assert_eq!(&draws[13..16], [texture(TextureId::User(3)), 3, 6]);
        assert_ne!(draws[5], draws[13]);
        assert_eq!(list[3].1, b"default");
        assert_eq!(list[4].1, [1, 2, 3, 4]);
        assert_eq!(list[5].1, b"stage");
        assert_eq!(list[6].1, b"{}");
        assert!(list[7].1.is_empty());
        assert_eq!(
            list[8].1,
            [
                2.0_f32.to_le_bytes(),
                41.5_f32.to_le_bytes(),
                1_u32.to_le_bytes()
            ]
            .concat()
        );
    }

    /// `NAME: N` for each `pub const NAME: u16 = N;` in `pub mod module`
    /// of `source`.
    fn kinds_here(source: &str, module: &str) -> Vec<(String, u16)> {
        let at = source
            .find(&format!("pub mod {module} {{"))
            .expect("the module");
        let body = &source[at..];
        let body = &body[..body.find("\n}").expect("its end")];
        let mut kinds: Vec<_> = (body.lines())
            .filter_map(|line| {
                let rest = line.trim().strip_prefix("pub const ")?;
                let (name, value) = rest.split_once(": u16 = ")?;
                Some((name.to_owned(), value.trim_end_matches(';').parse().ok()?))
            })
            .collect();
        kinds.sort();
        kinds
    }

    /// `NAME: N` for each entry of `export const table = { .. }` in the
    /// page's `source`.
    fn kinds_there(source: &str, table: &str) -> Vec<(String, u16)> {
        let at = source
            .find(&format!("export const {table} = {{"))
            .expect("the table");
        let body = &source[at..];
        let body = &body[body.find('{').expect("open") + 1..body.find('}').expect("close")];
        let mut kinds: Vec<_> = (body.split(','))
            .filter_map(|entry| {
                let (name, value) = entry.split_once(':')?;
                Some((name.trim().to_owned(), value.trim().parse().ok()?))
            })
            .collect();
        kinds.sort();
        kinds
    }

    #[test]
    fn the_page_reads_the_record_kinds_written_here() {
        let here = include_str!("wire.rs");
        let page = include_str!("../../confu-web/js/ui.js");
        for (module, table, least) in [
            ("input", "IN", 8),
            ("output", "OUT", 8),
            ("note", "NOTE", 5),
        ] {
            let kinds = kinds_here(here, module);
            assert!(kinds.len() > least, "{module}: {kinds:?}");
            assert_eq!(kinds, kinds_there(page, table), "{table}");
        }
    }
}
