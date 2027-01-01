//! The page's wire (D4): records of input in, records of a frame out.
//!
//! A record is `kind: u16, 0: u16, len: u32`, then `len` payload bytes,
//! padded to four. Numbers are little-endian; text is UTF-8. A host that
//! meets a kind it does not know skips it by its length.

use egui::epaint::{ImageData, Primitive};
use egui::{
    ColorImage, CursorIcon, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton,
    Pos2, RawInput, Rect, TextureFilter, TextureId, TextureWrapMode, TouchDeviceId, TouchId,
    TouchPhase, ViewportId, pos2, vec2,
};

use confu_assets::sha256::letters;
use confu_assets::study::Study;
use confu_assets::wave::Wave;
use confu_engine::status::Status;
use confu_session::Input;
use confu_song::SampleRef;
use confu_surface::{FINGER, Phase, Point, Touch};

use crate::action::Export;
use crate::action::Share;
use crate::app::Frame;
use crate::caps::Drawn;
use crate::link::Message;
use crate::mic::Mic;
use crate::midi::Port;
use crate::outputs::Outputs;
use crate::stats::Timing;
use confu_widgets::sort_few;

/// The slots of the status card's lines, in the order it shows them.
pub mod note {
    /// The transport and the engine's load.
    pub const STATE: u16 = 0;
    /// The last thing the page told, such as an engine that stopped.
    pub const TOLD: u16 = 1;
    /// How long a press takes to sound, which the app itself says.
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
    /// A press and its sound, for the stats: `pressed, frame, rate, context,
    /// performance, latency: f64` ([`Timing`]).
    pub const PRESS: u16 = 16;
    /// Whether the primary pointer is coarse: `coarse: u32`.
    pub const COARSE: u16 = 17;
    /// The MIDI ports there are, each time they change: for each
    /// `input, port: u32`, then its device's name as a length and text.
    pub const PORTS: u16 = 18;
    /// How far the page is with the song as sound: `state, percent: u32`,
    /// the state 0 for none, 1 while it renders and 2 once it can be saved.
    pub const EXPORT: u16 = 19;
    /// How far the page is with a take: `state, n: u32`, the state 0 for
    /// none, 1 while it waits, 2 while it takes bar `n`, and 3 once it is
    /// there, `n` then 1 where the browser can hand it to other apps.
    pub const SHARE: u16 = 20;
    /// Another tab has the song from here on.
    pub const ELSEWHERE: u16 = 21;
    /// A recording studied, for [`crate::App::studied`]: its 32-byte digest
    /// and the study's bytes, or none where the page has no such recording.
    pub const STUDIED: u16 = 22;
    /// How far the microphone's recording is, for [`crate::App::listening`]:
    /// `state, tenths, level: u32`, the state 0 for none, 1 while the page
    /// asks for it, 2 while it records, 3 while it waits for a bar line and
    /// 4 while it ends with the bar, then for how many tenths of a second
    /// and how loud, in thousandths of full scale.
    pub const MIC: u16 = 23;
    /// The audio's way out, for [`crate::App::outputs`]: `rate, delay: f32`
    /// in frames a second and milliseconds, `chooses: u32`, then each
    /// output's id and name, a length and text each.
    pub const OUTPUTS: u16 = 24;
    /// The device's input for the mixer, for [`crate::App::input`]:
    /// `open: u32, late: f32`, whether the page has it open, and how late it
    /// is heard in milliseconds.
    pub const INPUT: u16 = 28;
    /// A cap for the knobs, for [`crate::App::cap`]: `radius, x, y: f32`,
    /// its body's as shares of a frame, `cols, frames, turns, side: u32`,
    /// its id and name, a length and text each, then the pixels of its
    /// frames in rows of `cols`, each `side` square, as RGBA.
    pub const CAP: u16 = 25;
    /// The recordings the page keeps, for [`crate::App::library`], the newest
    /// first: each its digest in letters and its name, a length and text
    /// each, what a list draws of it, a length and bytes
    /// ([`confu_assets::wave::Wave`]), and its size in bytes: `u32`.
    pub const LIBRARY: u16 = 26;
    /// The page may close, for [`crate::App::closing`]: no body.
    pub const CLOSING: u16 = 27;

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
    /// Open the prepared take chooser.
    pub const CHOOSE_TAKE: u16 = 17;
    /// The look and the settings as JSON, for the page to save in a file.
    pub const SAVE_SETTINGS: u16 = 18;
    /// Open the chooser of such a file.
    pub const LOAD_SETTINGS: u16 = 19;
    /// The player's presets as JSON, for the page to save in a file.
    pub const SAVE_PRESETS: u16 = 43;
    /// Open the chooser of such a file, for `ui_import`.
    pub const LOAD_PRESETS: u16 = 44;
    /// Open the chooser of a scale file and its keyboard map, for `ui_import`.
    pub const LOAD_SCALE: u16 = 45;
    /// Render the song as sound (see [`crate::App::export_job`]).
    pub const EXPORT: u16 = 20;
    /// Stop rendering it.
    pub const STOP_EXPORT: u16 = 21;
    /// Save the sound rendered.
    pub const SAVE_EXPORT: u16 = 22;
    /// Take `bars: u32` of what plays, or with 0 end the take under way.
    pub const SHARE: u16 = 23;
    /// Send the take on: `to: u32` (see [`crate::action::To`]).
    pub const SEND_TAKE: u16 = 24;
    /// Start a segment of the song's journal with these bytes (see
    /// [`confu_session::Recovered`]).
    pub const SEGMENT: u16 = 25;
    /// Append these bytes to the newest segment.
    pub const JOURNAL: u16 = 26;
    /// Open the song in this tab, and take it from the one that has it.
    pub const REOPEN: u16 = 27;
    /// Save the song to a file: 1 as a `u32` for the song of a track alone,
    /// else 0, its name's length as a `u32`, its name, then the song's JSON.
    pub const SAVE_SONG: u16 = 28;
    /// Choose the file of a song or a track, for `ui_import`.
    pub const OPEN_SONG: u16 = 29;
    /// Say whether the song is stored.
    pub const KEPT: u16 = 30;
    /// Fetch the file of this name beside the page, a song the studio brings
    /// along, for `ui_import`.
    pub const OURS: u16 = 31;
    /// Choose a sound for the sampler, for `ui_take`.
    pub const CHOOSE_SOUND: u16 = 32;
    /// Study the recording of this 32-byte digest, for `STUDIED`.
    pub const STUDY: u16 = 33;
    /// Record the microphone for the sampler, for `ui_take`, or end that:
    /// `on: u32`.
    pub const MIC: u16 = 34;
    /// Open the device's input for a channel of the mixer, for
    /// [`super::input::INPUT`], or close it: `on: u32`.
    pub const INPUT: u16 = 46;
    /// Render this song of drum strikes, laid out as [`EXPORT`]'s, and give
    /// its recording to `ui_take`.
    pub const SAMPLE_KIT: u16 = 35;
    /// Tell the audio's outputs, for [`super::input::OUTPUTS`]: `ask: u32`,
    /// whether to ask the person to have them named.
    pub const OUTPUTS: u16 = 36;
    /// The knobs' caps: `what: u32`, 0 to hand over every one there is, for
    /// [`super::input::CAP`], 1 to choose a file of the person's own, 2 to
    /// hand on the one of number `own: u32`, 3 to forget it.
    pub const CAPS: u16 = 37;
    /// Tell what the library has, for [`super::input::LIBRARY`].
    pub const LIBRARY: u16 = 38;
    /// Load a recording of the library, for `ui_take`: its 32-byte digest and
    /// where to, as `ui_take` has it: `u32`.
    pub const PICK: u16 = 39;
    /// What the studio keeps between visits: JSON, for `ui_studio`.
    pub const STUDIO: u16 = 40;
    /// Take a recording from the library: its 32-byte digest and whether a
    /// deck or the song plays it: `u32`.
    pub const FORGET: u16 = 41;
    /// Set a texture to a picture of a face, once it is fetched: `id: u32`,
    /// then its name.
    pub const PRINT: u16 = 42;
}

/// A cap's largest side, and most frames.
const MAX_CAP: u32 = 512;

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
    /// Primary pointer precision, for [`crate::App::coarse_pointer`].
    Coarse(bool),
    /// A finger, a pen, or the mouse with its main button down, for
    /// [`crate::App::touch`].
    Touch(Touch),
    /// The page acted on a node of its mirror, for
    /// [`crate::mirror::Mirror::event`]: `id, action, value`.
    Act(u32, u32, f64),
    /// The screen reader switched on or off, for [`crate::App::reader`].
    Reader(bool),
    /// The page may close, for [`crate::App::closing`].
    Closing,
    /// A line the page says in a slot, for [`crate::App::note`].
    Note(u32, String),
    /// The MIDI ports there are, for [`crate::App::ports`].
    Ports(Vec<Port>),
    /// The audio's way out, for [`crate::App::outputs`].
    Outputs(Outputs),
    /// A cap for the knobs, for [`crate::App::cap`].
    Cap(Drawn),
    /// The times of a press and its sound, for [`crate::App::press`].
    Press(Timing),
    /// How far an export is, for [`crate::App::exported`].
    Export(Export),
    /// How far a take is, for [`crate::App::shared`].
    Share(Share),
    /// How far the microphone's recording is.
    Mic(Mic),
    /// How late the device's input is heard, or that it is closed, for
    /// [`crate::App::input`].
    Input(Option<f32>),
    /// Another tab has the song.
    Elsewhere,
    /// A recording's digest and its study, for [`crate::App::studied`].
    Studied(String, Option<Box<Study>>),
    /// The recordings the page keeps, for [`crate::App::library`].
    Library(Vec<(SampleRef, Option<Wave>)>),
}

impl Page {
    /// Reads `bytes` into one frame's input at `time` seconds, and the
    /// records for the app itself into `host`. A malformed record ends the read, and
    /// its byte offset comes back with the input the records before it
    /// made. A finger that lands where `rests` says a key is held while
    /// others play leaves egui's pointer to the next one.
    pub fn read(
        &mut self,
        bytes: &[u8],
        time: f64,
        rests: &dyn Fn(Point) -> bool,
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
                self.record(kind, &mut Fields(body), &mut events, (rests, host))?;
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
        (rests, host): (&dyn Fn(Point) -> bool, &mut Vec<Host>),
    ) -> Option<()> {
        match kind {
            input::RESIZE => {
                let (w, h, ppp) = (f.f32()?, f.f32()?, f.f32()?);
                self.size = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
                self.pixels_per_point = ppp;
            }
            input::POINTER => self.pointer(f, events, (rests, host))?,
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
            input::COARSE => host.push(Host::Coarse(f.u32()? != 0)),
            input::ACT => host.push(Host::Act(f.u32()?, f.u32()?, f.f64()?)),
            input::READER => host.push(Host::Reader(f.u32()? != 0)),
            input::CLOSING => host.push(Host::Closing),
            input::NOTE => host.push(Host::Note(f.u32()?, f.text()?.to_owned())),
            input::EXPORT => host.push(Host::Export(match (f.u32()?, f.u32()?) {
                (0, _) => Export::Idle,
                (1, percent) => Export::Running(percent.min(100)),
                (2, _) => Export::Ready,
                _ => return None,
            })),
            input::ELSEWHERE => host.push(Host::Elsewhere),
            input::STUDIED => {
                let (key, study) = f.rest().split_at_checked(32)?;
                let study = match study {
                    [] => None,
                    bytes => Some(Box::new(Study::parse(bytes)?)),
                };
                host.push(Host::Studied(letters(key), study));
            }
            input::SHARE => host.push(Host::Share(match (f.u32()?, f.u32()?) {
                (0, _) => Share::Idle,
                (1, _) => Share::Waiting,
                (2, bar) => Share::Bar(bar),
                (3, n) => Share::Ready { sheet: n != 0 },
                _ => return None,
            })),
            input::MIC => host.push(Host::Mic(match (f.u32()?, f.u32()?, f.u32()?) {
                (0, ..) => Mic::Off,
                (1, ..) => Mic::Asked,
                (2, tenths, level) => Mic::On {
                    seconds: tenths as f32 / 10.0,
                    level: level as f32 / 1000.0,
                },
                (3, _, level) => Mic::Waits(level as f32 / 1000.0),
                (4, _, level) => Mic::Ends(level as f32 / 1000.0),
                _ => return None,
            })),
            input::INPUT => {
                let (open, late) = (f.u32()? != 0, f.f32()?);
                host.push(Host::Input(open.then_some(late)));
            }
            input::PRESS => host.push(Host::Press(Timing {
                pressed: f.f64()?,
                frame: f.f64()?,
                rate: f.f64()?,
                context: f.f64()?,
                performance: f.f64()?,
                latency: f.f64()?,
            })),
            input::PORTS => {
                let mut ports = Vec::new();
                while !f.0.is_empty() {
                    ports.push(Port {
                        input: f.u32()? != 0,
                        port: u8::try_from(f.u32()?).ok()?,
                        name: f.str()?.to_owned(),
                    });
                }
                host.push(Host::Ports(ports));
            }
            input::OUTPUTS => {
                let mut outputs = Outputs {
                    rate: f.f32()?,
                    delay: f.f32()?,
                    chooses: f.u32()? != 0,
                    list: Vec::new(),
                };
                while !f.0.is_empty() {
                    let (id, name) = (f.str()?, f.str()?);
                    outputs.list.push((id.to_owned(), name.to_owned()));
                }
                host.push(Host::Outputs(outputs));
            }
            input::CAP => host.push(Host::Cap(f.cap()?)),
            input::LIBRARY => {
                let mut kept = Vec::new();
                while !f.0.is_empty() {
                    let (hash, name) = (f.str()?.to_owned(), f.str()?.to_owned());
                    let wave = Wave::parse(f.bytes()?);
                    let bytes = f.u32()? as usize;
                    kept.push((SampleRef { hash, bytes, name }, wave));
                }
                host.push(Host::Library(kept));
            }
            _ => {}
        }
        Some(())
    }

    fn pointer(
        &mut self,
        f: &mut Fields<'_>,
        events: &mut Vec<Event>,
        (rests, host): (&dyn Fn(Point) -> bool, &mut Vec<Host>),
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
                reach: match kind {
                    input::MOUSE | input::PEN => 0.0,
                    _ => FINGER,
                },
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
        let rests = kind != input::MOUSE && rests(Point::new(pos.x, pos.y));
        if phase == input::DOWN && self.primary.is_none() && !rests {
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
    /// A cap, if its picture is as large as it says.
    fn cap(&mut self) -> Option<Drawn> {
        let [radius, x, y] = [self.f32()?, self.f32()?, self.f32()?];
        let [cols, frames, turns, side] = [self.u32()?, self.u32()?, self.u32()?, self.u32()?];
        let [own, fresh] = [self.u32()?, self.u32()?];
        let (id, name) = (self.str()?.to_owned(), self.str()?.to_owned());
        let count = |n: u32| (1..=MAX_CAP).contains(&n).then_some(n as usize);
        let (across, down) = (count(cols)?, count(frames)?.div_ceil(cols as usize));
        let size = [across * count(side)?, down * side as usize];
        let pixels = self.rest();
        if pixels.len() != 4 * size[0] * size[1] || radius <= 0.0 {
            return None;
        }
        Some(Drawn {
            id,
            name,
            cols,
            frames,
            turns: turns != 0,
            own,
            fresh: fresh != 0,
            radius,
            centre: [x, y],
            image: ColorImage::from_rgba_unmultiplied(size, pixels),
        })
    }
    /// Bytes of the length that comes before them.
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let len = usize::try_from(self.u32()?).ok()?;
        let (bytes, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(bytes)
    }
    /// Text of the length that comes before it.
    fn str(&mut self) -> Option<&'a str> {
        core::str::from_utf8(self.bytes()?).ok()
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
pub fn write(mut frame: Frame, messages: &[Message], page: &[u8], out: &mut Vec<u8>) {
    out.clear();
    // In id order, so a frame's bytes depend on nothing but the frame.
    let mut set: Vec<_> = frame.textures.set.iter().collect();
    confu_widgets::sort_few_by(&mut set, |a, b| texture(*a.0) > texture(*b.0));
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
    for (id, name) in &frame.prints {
        record(out, output::PRINT, |b| {
            b.extend_from_slice(&texture(*id).to_le_bytes());
            b.extend_from_slice(name.as_bytes());
        });
    }
    record(out, output::VERTICES, |b| b.extend_from_slice(&vertices));
    record(out, output::INDICES, |b| b.extend_from_slice(&indices));
    record(out, output::DRAWS, |b| b.extend_from_slice(&draws));
    // The page frees these once it has painted the frame: its draws may
    // still use them.
    let mut free: Vec<_> = frame.textures.free.iter().map(|id| texture(*id)).collect();
    sort_few(&mut free);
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
    let texts = [
        (output::THEME, frame.theme),
        (output::SETTINGS, frame.settings.as_deref()),
        (output::STUDIO, frame.studio.as_deref()),
    ];
    for (kind, text) in texts {
        if let Some(text) = text {
            record(out, kind, |b| b.extend_from_slice(text.as_bytes()));
        }
    }
    if frame.full {
        record(out, output::FULL_SCREEN, |_| {});
    }
    out.extend_from_slice(page);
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
mod tests;
