//! The host → engine control protocol.
//!
//! A byte stream of records, each a little-endian header
//! `u16 type, u16 payload length` followed by the payload. Hosts batch the
//! records gathered since the last block; the engine applies them between
//! blocks. Unknown record types are skipped by length, so older engines
//! tolerate newer hosts.
//!
//! | type | record      | payload                                          |
//! | ---- | ----------- | ------------------------------------------------ |
//! | 1    | `SetParam`  | `u16 slot, u16 param, f32 value`                 |
//! | 2    | `Note`      | `u16 slot, u8 on, u8 0, f32 pitch, f32 velocity` |
//! | 3    | `Play`      | —                                                |
//! | 4    | `Stop`      | —                                                |
//! | 5    | `Seek`      | `f64 tick`                                       |
//! | 6    | `Tempo`     | `f64 bpm`                                        |
//! | 7    | `WriteData` | `u16 slot, u16 0, u32 offset, f32 values…`       |
//! | 8    | `SetParamAt`| `u16 slot, u16 param, f32 value, f64 tick`       |
//! | 9    | `Bypass`    | `u16 slot, u16 mode` (0 on, 1 cut, 2 trails)     |
//! | 10   | `Click`     | `u16 on, u16 0`                                  |
//! | 11   | `CountIn`   | `u16 beats, u16 0`                               |
//! | 12   | `Repeat`    | `u16 slot, u16 pattern, f32 interval ticks` (0 off) |
//! | 13   | `Midi`      | `u8 port, u8 status, u8 data1, u8 data2, u64 frame` |
//! | 14   | `Select`    | `u16 some, u16 0, u32 track`                     |
//! | 15   | `MidiInput` | `u8 port, u8 notes, u8 auto channel (0 omni, 1–16), u8 0` |
//! | 16   | `NoteExpr`  | `u16 slot, u8 expr, u8 0, f32 pitch, f32 value`  |
//! | 17   | `Silence`   | —                                                |
//! | 18   | `PreFader`  | `u16 on, u16 0`                                  |
//! | 19   | `Watch`     | `u16 some, u16 slot`                             |
//! | 20   | `Measure`   | `u16 on, u16 0`                                  |
//! | 21   | `Look`      | `u16 what, u16 slot` (0 none, 1 wave, 2 bands)   |
//! | 22   | `Meter`     | up to 64 runs of `u16 bars, u8 beats, u8 unit`   |
//! | 23   | `ClickAs`   | `f32 level dB, u8 sound, u8 accent, u8 clicks, 0`|
//!
//! [`Encoder`] is the encoder: every host and the page's Rust use it. The
//! browser host's JavaScript writes only the transport records it needs to
//! restore a rebuilt engine, pinned to the same fixture.

use crate::Engine;
use crate::metronome::{Click, Sound};
use confu_sdk::{Expr, MAX_RUNS, Meter, Signature};

/// A decoded record.
#[derive(Clone, Debug, PartialEq)]
pub enum Op<'a> {
    /// Set a param by index.
    SetParam {
        /// Slot.
        slot: u16,
        /// Param index.
        param: u16,
        /// New value (clamped by the engine).
        value: f32,
    },
    /// Start or release a note.
    Note {
        /// Slot.
        slot: u16,
        /// `true` for note on.
        on: bool,
        /// Octaves relative to C4.
        pitch: f32,
        /// `0..=1`.
        velocity: f32,
    },
    /// Start the transport.
    Play,
    /// Stop the transport.
    Stop,
    /// Cut every sound at once: voices, tails and anything scheduled
    /// ([`Engine::reset`]).
    Silence,
    /// Move the playhead.
    Seek {
        /// Ticks (960 per quarter note).
        tick: f64,
    },
    /// Change the signatures the song plays through.
    Meter {
        /// The runs as sent; [`meter`] reads them.
        runs: &'a [u8],
    },
    /// Change tempo.
    Tempo {
        /// Beats per minute.
        bpm: f64,
    },
    /// Set a param on the sample the playhead reaches `tick`
    /// ([`Engine::schedule`]).
    SetParamAt {
        /// Slot.
        slot: u16,
        /// Param index.
        param: u16,
        /// New value.
        value: f32,
        /// Musical position, in ticks.
        tick: f64,
    },
    /// Step on an insert's footswitch ([`Engine::set_bypass`]).
    Bypass {
        /// Slot.
        slot: u16,
        /// 0 on, 1 bypassed (cut), 2 bypassed with trails.
        mode: u16,
    },
    /// Click every beat while playing (runtime only).
    Click {
        /// `true` to click.
        on: bool,
    },
    /// Report every channel's level before its fader, not after it
    /// ([`Engine::set_prefader`]).
    PreFader {
        /// `true` for before.
        on: bool,
    },
    /// Report the spectrum of one module, or of none ([`Engine::watch`]).
    Watch {
        /// Its slot.
        slot: Option<u16>,
    },
    /// Report the picture of one module for the screen, or of none
    /// ([`Engine::look`]).
    Look {
        /// Its slot.
        slot: Option<u16>,
        /// `true` for its spectrum, `false` for its waveform.
        bands: bool,
    },
    /// Report the program's loudness, or not ([`Engine::measure`]).
    Measure {
        /// `true` to report it.
        on: bool,
    },
    /// How the metronome clicks ([`Click`]).
    ClickAs(Click),
    /// Click `beats` beats, then start the transport ([`Engine::count_in`]).
    CountIn {
        /// Beats before playback.
        beats: u16,
    },
    /// Note repeat on a slot's live notes ([`Engine::set_repeat`]).
    Repeat {
        /// Slot.
        slot: u16,
        /// Grid in ticks; 0 turns repeat off.
        interval: f32,
        /// [`crate::repeat::Pattern`] code: 0 repeats every held note.
        pattern: u16,
    },
    /// A MIDI 1.0 channel message from an input port
    /// ([`Engine::receive_midi`]).
    Midi {
        /// Input port, from 0.
        port: u8,
        /// Engine frame it is due on.
        frame: u64,
        /// Status and data bytes: two for program change and channel
        /// pressure, three otherwise.
        message: &'a [u8],
    },
    /// The selected track ([`Engine::select_track`]).
    Select {
        /// A MIDI route's track; `None` selects nothing.
        track: Option<u32>,
    },
    /// Shape one live note as it sounds ([`Engine::note_expr`]).
    NoteExpr {
        /// Slot.
        slot: u16,
        /// Which dimension: [`Expr`] in declaration order, from 0.
        expr: Expr,
        /// The note's start pitch, which names it.
        pitch: f32,
        /// Absolute value.
        value: f32,
    },
    /// A MIDI input port's settings ([`Engine::set_midi_input`]).
    MidiInput {
        /// Input port, from 0.
        port: u8,
        /// Whether it plays notes.
        notes: bool,
        /// Auto channel, 0–15; `None` is omni.
        auto: Option<u8>,
    },
    /// Write module data.
    WriteData {
        /// Slot.
        slot: u16,
        /// Module-defined offset.
        offset: u32,
        /// Little-endian `f32` values.
        values: &'a [u8],
    },
}

/// The [`Expr`] dimensions by their `NoteExpr` code.
const EXPRS: [Expr; 5] = [
    Expr::Pitch,
    Expr::Pressure,
    Expr::Timbre,
    Expr::Pan,
    Expr::Gain,
];

/// Records `1..=VERSION` are applied. Records are only ever added, never
/// changed, so an engine applies every record of a host with an equal or
/// lower version ([`crate::hello`]).
pub const VERSION: u16 = code::CLICK_AS;

/// Record type codes.
pub mod code {
    /// `SetParam`.
    pub const SET_PARAM: u16 = 1;
    /// `Note`.
    pub const NOTE: u16 = 2;
    /// `Play`.
    pub const PLAY: u16 = 3;
    /// `Stop`.
    pub const STOP: u16 = 4;
    /// `Seek`.
    pub const SEEK: u16 = 5;
    /// `Tempo`.
    pub const TEMPO: u16 = 6;
    /// `WriteData`.
    pub const WRITE_DATA: u16 = 7;
    /// `SetParamAt`.
    pub const SET_PARAM_AT: u16 = 8;
    /// `Bypass`.
    pub const BYPASS: u16 = 9;
    /// `Click`.
    pub const CLICK: u16 = 10;
    /// `CountIn`.
    pub const COUNT_IN: u16 = 11;
    /// `Repeat`.
    pub const REPEAT: u16 = 12;
    /// `Midi`.
    pub const MIDI: u16 = 13;
    /// `Select`.
    pub const SELECT: u16 = 14;
    /// `MidiInput`.
    pub const MIDI_INPUT: u16 = 15;
    /// `NoteExpr`.
    pub const NOTE_EXPR: u16 = 16;
    /// `Silence`.
    pub const SILENCE: u16 = 17;
    /// `PreFader`.
    pub const PRE_FADER: u16 = 18;
    /// `Watch`.
    pub const WATCH: u16 = 19;
    /// `Measure`.
    pub const MEASURE: u16 = 20;
    /// `Look`.
    pub const LOOK: u16 = 21;
    /// `Meter`.
    pub const METER: u16 = 22;
    /// `ClickAs`.
    pub const CLICK_AS: u16 = 23;
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(b, at))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    let mut a = [0; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

fn f64_at(b: &[u8], at: usize) -> f64 {
    f64::from_bits(u64_at(b, at))
}

/// Iterates the records in `bytes`. Stops at the first truncated or
/// malformed record, which is reported as `Err` with its byte position.
pub fn decode(bytes: &[u8]) -> impl Iterator<Item = Result<Op<'_>, usize>> {
    let mut pos = 0;
    let mut failed = false;
    core::iter::from_fn(move || {
        loop {
            if failed || pos == bytes.len() {
                return None;
            }
            let start = pos;
            if bytes.len() - pos < 4 {
                failed = true;
                return Some(Err(start));
            }
            let kind = u16_at(bytes, pos);
            let len = usize::from(u16_at(bytes, pos + 2));
            let Some(p) = bytes.get(pos + 4..pos + 4 + len) else {
                failed = true;
                return Some(Err(start));
            };
            pos += 4 + len;
            let op = match (kind, len) {
                (code::SET_PARAM, 8) => Op::SetParam {
                    slot: u16_at(p, 0),
                    param: u16_at(p, 2),
                    value: f32_at(p, 4),
                },
                (code::NOTE, 12) => Op::Note {
                    slot: u16_at(p, 0),
                    on: p[2] != 0,
                    pitch: f32_at(p, 4),
                    velocity: f32_at(p, 8),
                },
                (code::PLAY, 0) => Op::Play,
                (code::STOP, 0) => Op::Stop,
                (code::SILENCE, 0) => Op::Silence,
                (code::SEEK, 8) => Op::Seek { tick: f64_at(p, 0) },
                (code::METER, l) if l % 4 == 0 && (1..=MAX_RUNS).contains(&(l / 4)) => {
                    Op::Meter { runs: p }
                }
                (code::TEMPO, 8) => Op::Tempo { bpm: f64_at(p, 0) },
                (code::WRITE_DATA, l)
                    if l >= 8 && (l - 8) % 4 == 0 && (l - 8) / 4 <= MAX_WRITE_VALUES =>
                {
                    Op::WriteData {
                        slot: u16_at(p, 0),
                        offset: u32_at(p, 4),
                        values: &p[8..],
                    }
                }
                (code::SET_PARAM_AT, 16) => Op::SetParamAt {
                    slot: u16_at(p, 0),
                    param: u16_at(p, 2),
                    value: f32_at(p, 4),
                    tick: f64_at(p, 8),
                },
                (code::BYPASS, 4) => Op::Bypass {
                    slot: u16_at(p, 0),
                    mode: u16_at(p, 2),
                },
                (code::CLICK, 4) => Op::Click {
                    on: u16_at(p, 0) != 0,
                },
                (code::CLICK_AS, 8) => Op::ClickAs(Click {
                    level: f32_at(p, 0),
                    sound: Sound::from_code(p[4]).unwrap_or_default(),
                    accent: p[5] != 0,
                    clicks: p[6],
                }),
                (code::PRE_FADER, 4) => Op::PreFader {
                    on: u16_at(p, 0) != 0,
                },
                (code::WATCH, 4) => Op::Watch {
                    slot: (u16_at(p, 0) != 0).then(|| u16_at(p, 2)),
                },
                (code::LOOK, 4) => Op::Look {
                    slot: (u16_at(p, 0) != 0).then(|| u16_at(p, 2)),
                    bands: u16_at(p, 0) == 2,
                },
                (code::MEASURE, 4) => Op::Measure {
                    on: u16_at(p, 0) != 0,
                },
                (code::COUNT_IN, 4) => Op::CountIn {
                    beats: u16_at(p, 0),
                },
                (code::REPEAT, 8) => Op::Repeat {
                    slot: u16_at(p, 0),
                    pattern: u16_at(p, 2),
                    interval: f32_at(p, 4),
                },
                (code::MIDI, 12) => Op::Midi {
                    port: p[0],
                    frame: u64_at(p, 4),
                    message: &p[1..if matches!(p[1] & 0xF0, 0xC0 | 0xD0) {
                        3
                    } else {
                        4
                    }],
                },
                (code::SELECT, 8) => Op::Select {
                    track: (u16_at(p, 0) != 0).then(|| u32_at(p, 4)),
                },
                (code::MIDI_INPUT, 4) => Op::MidiInput {
                    port: p[0],
                    notes: p[1] != 0,
                    auto: p[2].checked_sub(1),
                },
                (code::NOTE_EXPR, 12) => match EXPRS.get(usize::from(p[2])) {
                    Some(&expr) => Op::NoteExpr {
                        slot: u16_at(p, 0),
                        expr,
                        pitch: f32_at(p, 4),
                        value: f32_at(p, 8),
                    },
                    None => continue, // a newer host's dimension: skip
                },
                (code::SET_PARAM..=VERSION, _) => {
                    failed = true;
                    return Some(Err(start));
                }
                _ => continue, // unknown type: skip
            };
            return Some(Ok(op));
        }
    })
}

/// The meter in a [`Op::Meter`]'s runs. One with an unknown signature is
/// passed over.
pub fn meter(runs: &[u8]) -> Meter {
    Meter::new(runs.chunks_exact(4).filter_map(|run| {
        let signature = Signature::new(run[2], run[3])?;
        Some((u16_at(run, 0).into(), signature))
    }))
}

/// Most values one `WriteData` record may carry (a full 64-step pattern is
/// 320). Hosts split longer data, such as samples, into several records.
pub const MAX_WRITE_VALUES: usize = 512;

/// Applies every record to the engine. Returns the number applied, or the
/// byte position of the first malformed record (records before it are
/// applied). Never allocates.
pub fn apply(engine: &mut Engine, bytes: &[u8]) -> Result<usize, usize> {
    let _scope = crate::heap_guard::Scope::enter("protocol::apply");
    let mut applied = 0;
    for op in decode(bytes) {
        match op? {
            Op::SetParam { slot, param, value } => {
                engine.set_param(slot.into(), param.into(), value);
            }
            Op::Note {
                slot,
                on,
                pitch,
                velocity,
            } => {
                engine.note(slot.into(), on, pitch, velocity);
            }
            Op::SetParamAt {
                slot,
                param,
                value,
                tick,
            } => {
                engine.schedule(slot.into(), param.into(), value, tick);
            }
            Op::Bypass { slot, mode } => {
                // An unknown mode from a newer host is ignored, like an
                // unknown record.
                if let Some(mode) = crate::BypassMode::from_code(mode) {
                    engine.set_bypass(slot.into(), mode);
                }
            }
            Op::Click { on } => engine.set_click(on),
            Op::ClickAs(click) => engine.set_click_as(click),
            Op::PreFader { on } => engine.set_prefader(on),
            Op::Watch { slot } => engine.watch(slot.map(usize::from)),
            Op::Look { slot, bands } => engine.look(slot.map(usize::from), bands),
            Op::Measure { on } => engine.measure(on),
            Op::CountIn { beats } => engine.count_in(beats.into()),
            Op::Repeat {
                slot,
                interval,
                pattern,
            } => {
                engine.set_repeat(
                    slot.into(),
                    interval,
                    crate::repeat::Pattern::from_code(pattern),
                );
            }
            Op::Midi {
                port,
                frame,
                message,
            } => engine.receive_midi(port, frame, message),
            Op::Select { track } => engine.select_track(track),
            Op::NoteExpr {
                slot,
                expr,
                pitch,
                value,
            } => {
                engine.note_expr(slot.into(), pitch, expr, value);
            }
            Op::MidiInput { port, notes, auto } => {
                // Out of range (a newer host's port): ignored.
                engine.set_midi_input(port, notes, auto);
            }
            Op::Play => engine.play(),
            Op::Stop => engine.stop(),
            Op::Silence => engine.reset(),
            Op::Seek { tick } => engine.seek(tick),
            Op::Meter { runs } => engine.set_meter(meter(runs)),
            Op::Tempo { bpm } => engine.set_tempo(bpm),
            Op::WriteData {
                slot,
                offset,
                values,
            } => {
                let mut buf = [0.0_f32; MAX_WRITE_VALUES];
                let n = values.len() / 4;
                for (k, v) in buf[..n].iter_mut().enumerate() {
                    *v = f32_at(values, 4 * k);
                }
                engine.write_data(slot.into(), offset as usize, &buf[..n]);
            }
        }
        applied += 1;
    }
    Ok(applied)
}

/// Encodes records (for tests, the CLI, and as the reference for other
/// hosts' encoders).
#[derive(Clone, Debug, Default)]
pub struct Encoder {
    /// The encoded bytes.
    pub bytes: Vec<u8>,
}

impl Encoder {
    fn header(&mut self, kind: u16, len: usize) {
        self.bytes.extend_from_slice(&kind.to_le_bytes());
        self.bytes
            .extend_from_slice(&u16::try_from(len).expect("record too long").to_le_bytes());
    }

    /// Appends a `SetParam`.
    pub fn set_param(&mut self, slot: u16, param: u16, value: f32) -> &mut Self {
        self.header(code::SET_PARAM, 8);
        self.bytes.extend_from_slice(&slot.to_le_bytes());
        self.bytes.extend_from_slice(&param.to_le_bytes());
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// Appends a `Note`.
    pub fn note(&mut self, slot: u16, on: bool, pitch: f32, velocity: f32) -> &mut Self {
        self.header(code::NOTE, 12);
        self.bytes.extend_from_slice(&slot.to_le_bytes());
        self.bytes.extend_from_slice(&[u8::from(on), 0]);
        self.bytes.extend_from_slice(&pitch.to_le_bytes());
        self.bytes.extend_from_slice(&velocity.to_le_bytes());
        self
    }

    /// Appends a `SetParamAt`.
    pub fn set_param_at(&mut self, slot: u16, param: u16, value: f32, tick: f64) -> &mut Self {
        self.header(code::SET_PARAM_AT, 16);
        self.bytes.extend_from_slice(&slot.to_le_bytes());
        self.bytes.extend_from_slice(&param.to_le_bytes());
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self.bytes.extend_from_slice(&tick.to_le_bytes());
        self
    }

    /// Appends a `Bypass`.
    pub fn bypass(&mut self, slot: u16, mode: u16) -> &mut Self {
        self.header(code::BYPASS, 4);
        self.bytes.extend_from_slice(&slot.to_le_bytes());
        self.bytes.extend_from_slice(&mode.to_le_bytes());
        self
    }

    /// Appends a `Click`.
    pub fn click(&mut self, on: bool) -> &mut Self {
        self.header(code::CLICK, 4);
        self.bytes.extend_from_slice(&u16::from(on).to_le_bytes());
        self.bytes.extend_from_slice(&[0, 0]);
        self
    }

    /// Appends a `ClickAs`.
    pub fn click_as(&mut self, click: Click) -> &mut Self {
        self.header(code::CLICK_AS, 8);
        self.bytes.extend_from_slice(&click.level.to_le_bytes());
        let accent = u8::from(click.accent);
        (self.bytes).extend_from_slice(&[click.sound.code(), accent, click.clicks, 0]);
        self
    }

    /// Appends a `PreFader`.
    pub fn prefader(&mut self, on: bool) -> &mut Self {
        self.header(code::PRE_FADER, 4);
        self.bytes.extend_from_slice(&u16::from(on).to_le_bytes());
        self.bytes.extend_from_slice(&[0, 0]);
        self
    }

    /// Appends a `Look`.
    pub fn look(&mut self, slot: Option<u16>, bands: bool) -> &mut Self {
        self.header(code::LOOK, 4);
        let what = slot.map_or(0, |_| 1 + u16::from(bands));
        self.bytes.extend_from_slice(&what.to_le_bytes());
        self.bytes
            .extend_from_slice(&slot.unwrap_or_default().to_le_bytes());
        self
    }

    /// Appends a `Watch`.
    pub fn watch(&mut self, slot: Option<u16>) -> &mut Self {
        self.header(code::WATCH, 4);
        self.bytes
            .extend_from_slice(&u16::from(slot.is_some()).to_le_bytes());
        self.bytes
            .extend_from_slice(&slot.unwrap_or_default().to_le_bytes());
        self
    }

    /// Appends a `Measure`.
    pub fn measure(&mut self, on: bool) -> &mut Self {
        self.header(code::MEASURE, 4);
        self.bytes.extend_from_slice(&u16::from(on).to_le_bytes());
        self.bytes.extend_from_slice(&[0, 0]);
        self
    }

    /// Appends a `CountIn`.
    pub fn count_in(&mut self, beats: u16) -> &mut Self {
        self.header(code::COUNT_IN, 4);
        self.bytes.extend_from_slice(&beats.to_le_bytes());
        self.bytes.extend_from_slice(&[0, 0]);
        self
    }

    /// Appends a `Midi` record: `message` is one MIDI 1.0 channel message,
    /// two or three bytes.
    pub fn midi(&mut self, port: u8, frame: u64, message: &[u8]) -> &mut Self {
        assert!((2..=3).contains(&message.len()), "a channel message");
        self.header(code::MIDI, 12);
        let mut bytes = [port, 0, 0, 0];
        bytes[1..=message.len()].copy_from_slice(message);
        self.bytes.extend_from_slice(&bytes);
        self.bytes.extend_from_slice(&frame.to_le_bytes());
        self
    }

    /// Appends a `Select`.
    pub fn select(&mut self, track: Option<u32>) -> &mut Self {
        self.header(code::SELECT, 8);
        self.bytes
            .extend_from_slice(&u16::from(track.is_some()).to_le_bytes());
        self.bytes.extend_from_slice(&[0, 0]);
        self.bytes
            .extend_from_slice(&track.unwrap_or(0).to_le_bytes());
        self
    }

    /// Appends a `MidiInput` (`auto` 0–15, `None` omni).
    pub fn midi_input(&mut self, port: u8, notes: bool, auto: Option<u8>) -> &mut Self {
        self.header(code::MIDI_INPUT, 4);
        let auto = auto.map_or(0, |c| c.saturating_add(1));
        self.bytes
            .extend_from_slice(&[port, u8::from(notes), auto, 0]);
        self
    }

    /// Appends a `NoteExpr`.
    pub fn note_expr(&mut self, slot: u16, pitch: f32, expr: Expr, value: f32) -> &mut Self {
        self.header(code::NOTE_EXPR, 12);
        self.bytes.extend_from_slice(&slot.to_le_bytes());
        let code = EXPRS.iter().position(|&e| e == expr).unwrap_or(0) as u8;
        self.bytes.extend_from_slice(&[code, 0]);
        self.bytes.extend_from_slice(&pitch.to_le_bytes());
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    /// Appends a `Repeat` (pattern code 0 repeats every held note).
    pub fn repeat(&mut self, slot: u16, interval: f32, pattern: u16) -> &mut Self {
        self.header(code::REPEAT, 8);
        self.bytes.extend_from_slice(&slot.to_le_bytes());
        self.bytes.extend_from_slice(&pattern.to_le_bytes());
        self.bytes.extend_from_slice(&interval.to_le_bytes());
        self
    }

    /// Appends a `Play`.
    pub fn play(&mut self) -> &mut Self {
        self.header(code::PLAY, 0);
        self
    }

    /// Appends a `Stop`.
    pub fn stop(&mut self) -> &mut Self {
        self.header(code::STOP, 0);
        self
    }

    /// Appends a `Silence`.
    pub fn silence(&mut self) -> &mut Self {
        self.header(code::SILENCE, 0);
        self
    }

    /// Appends a `Seek`.
    pub fn seek(&mut self, tick: f64) -> &mut Self {
        self.header(code::SEEK, 8);
        self.bytes.extend_from_slice(&tick.to_le_bytes());
        self
    }

    /// Appends a `Meter`. Runs past 65,535 bars are cut there.
    pub fn meter(&mut self, meter: &Meter) -> &mut Self {
        self.header(code::METER, 4 * meter.runs().len());
        for &(bars, signature) in meter.runs() {
            let bars = u16::try_from(bars).unwrap_or(u16::MAX);
            self.bytes.extend_from_slice(&bars.to_le_bytes());
            self.bytes
                .extend_from_slice(&[signature.beats(), signature.unit()]);
        }
        self
    }

    /// Appends a `Tempo`.
    pub fn tempo(&mut self, bpm: f64) -> &mut Self {
        self.header(code::TEMPO, 8);
        self.bytes.extend_from_slice(&bpm.to_le_bytes());
        self
    }

    /// Appends a `WriteData`.
    pub fn write_data(&mut self, slot: u16, offset: u32, values: &[f32]) -> &mut Self {
        self.header(code::WRITE_DATA, 8 + 4 * values.len());
        self.bytes.extend_from_slice(&slot.to_le_bytes());
        self.bytes.extend_from_slice(&[0, 0]);
        self.bytes.extend_from_slice(&offset.to_le_bytes());
        for v in values {
            self.bytes.extend_from_slice(&v.to_le_bytes());
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip() {
        let of = |beats, unit| Signature::new(beats, unit).expect("a signature");
        let meter = Meter::new([(2, of(3, 4)), (64, of(7, 8))]);
        let click = Click {
            level: -9.0,
            sound: Sound::Wood,
            accent: false,
            clicks: 3,
        };
        let mut e = Encoder::default();
        e.set_param(3, 1, 0.25)
            .note(2, true, 0.75, 0.5)
            .play()
            .stop()
            .seek(1920.0)
            .tempo(133.0)
            .write_data(0, 4, &[1.0, 2.0])
            .set_param_at(5, 8, 1.0, 3840.0)
            .bypass(6, 2)
            .click(true)
            .count_in(4)
            .repeat(7, 240.0, 0)
            .midi(1, 48_000, &[0x90, 60, 100])
            .midi(2, 1 << 40, &[0xC3, 5])
            .select(Some(7))
            .select(None)
            .midi_input(2, true, Some(9))
            .midi_input(0, false, None)
            .note_expr(4, 0.25, Expr::Gain, 1.5)
            .silence()
            .prefader(true)
            .watch(Some(300))
            .watch(None)
            .measure(true)
            .look(Some(300), true)
            .look(Some(3), false)
            .look(None, true)
            .meter(&meter)
            .click_as(click);
        let ops: Vec<Op<'_>> = decode(&e.bytes).map(Result::unwrap).collect();
        assert_eq!(ops.len(), 29);
        assert_eq!(ops[28], Op::ClickAs(click));
        let Op::Meter { runs } = ops[27] else {
            panic!("{:?}", ops[27]);
        };
        assert_eq!(super::meter(runs), meter);
        assert_eq!(ops[19], Op::Silence);
        assert_eq!(ops[20], Op::PreFader { on: true });
        assert_eq!(ops[21], Op::Watch { slot: Some(300) });
        assert_eq!(ops[22], Op::Watch { slot: None });
        assert_eq!(ops[23], Op::Measure { on: true });
        let look = |slot, bands| Op::Look { slot, bands };
        assert_eq!(
            ops[24..27],
            [
                look(Some(300), true),
                look(Some(3), false),
                look(None, false)
            ]
        );
        assert_eq!(
            ops[18],
            Op::NoteExpr {
                slot: 4,
                expr: Expr::Gain,
                pitch: 0.25,
                value: 1.5
            }
        );
        assert_eq!(
            ops[12..18],
            [
                Op::Midi {
                    port: 1,
                    frame: 48_000,
                    message: &[0x90, 60, 100]
                },
                Op::Midi {
                    port: 2,
                    frame: 1 << 40,
                    message: &[0xC3, 5]
                },
                Op::Select { track: Some(7) },
                Op::Select { track: None },
                Op::MidiInput {
                    port: 2,
                    notes: true,
                    auto: Some(9)
                },
                Op::MidiInput {
                    port: 0,
                    notes: false,
                    auto: None
                },
            ]
        );
        assert_eq!(
            ops[11],
            Op::Repeat {
                slot: 7,
                interval: 240.0,
                pattern: 0
            }
        );
        assert_eq!(ops[8], Op::Bypass { slot: 6, mode: 2 });
        assert_eq!(ops[9], Op::Click { on: true });
        assert_eq!(ops[10], Op::CountIn { beats: 4 });
        assert_eq!(
            ops[7],
            Op::SetParamAt {
                slot: 5,
                param: 8,
                value: 1.0,
                tick: 3840.0
            }
        );
        assert_eq!(
            ops[0],
            Op::SetParam {
                slot: 3,
                param: 1,
                value: 0.25
            }
        );
        assert_eq!(
            ops[1],
            Op::Note {
                slot: 2,
                on: true,
                pitch: 0.75,
                velocity: 0.5
            }
        );
        assert_eq!(ops[4], Op::Seek { tick: 1920.0 });
        assert_eq!(ops[5], Op::Tempo { bpm: 133.0 });
        match &ops[6] {
            Op::WriteData {
                slot,
                offset,
                values,
            } => {
                assert_eq!((*slot, *offset, values.len()), (0, 4, 8));
            }
            other => panic!("{other:?}"),
        }
    }

    /// The byte fixture shared with the browser host's records test
    /// (`crates/confu-web/js/test`): both must produce exactly these bytes.
    pub(crate) fn fixture() -> Encoder {
        let mut e = Encoder::default();
        e.set_param(3, 1, 0.25)
            .note(2, true, 0.75, 0.5)
            .play()
            .stop()
            .seek(1920.0)
            .tempo(133.0)
            .write_data(0, 4, &[1.0, 2.0])
            .set_param_at(5, 8, 1.0, 3840.0)
            .bypass(6, 2)
            .click(true)
            .count_in(4)
            .repeat(7, 240.0, 0)
            .midi(1, 48_000, &[0x90, 60, 100])
            .select(Some(7))
            .midi_input(2, true, Some(9));
        e
    }

    #[test]
    fn encoder_matches_the_shared_fixture() {
        let hex: String = fixture().bytes.iter().map(|b| format!("{b:02x}")).collect();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/protocol/fixture.hex"
        );
        let stored = std::fs::read_to_string(path).expect("tests/protocol/fixture.hex");
        assert_eq!(hex, stored.trim());
    }

    #[test]
    fn pattern_f5_every_record_past_the_version_is_skipped() {
        // A new record without a new VERSION fails here: an engine would
        // claim records it does not apply, or apply ones it does not claim.
        for kind in VERSION + 1..VERSION + 8 {
            for len in 0..=32 {
                let mut e = Encoder::default();
                e.header(kind, len);
                e.bytes.resize(e.bytes.len() + len, 0);
                e.play();
                assert_eq!(decode(&e.bytes).collect::<Vec<_>>(), [Ok(Op::Play)]);
            }
        }
        // And each record up to it is known: a wrong length is an error.
        for kind in 1..=VERSION {
            let mut e = Encoder::default();
            e.header(kind, 2);
            e.bytes.extend_from_slice(&[0, 0]);
            assert_eq!(decode(&e.bytes).collect::<Vec<_>>(), [Err(0)], "{kind}");
        }
    }

    #[test]
    fn unknown_records_are_skipped_and_truncation_is_reported() {
        let mut e = Encoder::default();
        e.bytes.extend_from_slice(&[99, 0, 2, 0, 0xaa, 0xbb]); // unknown type 99
        e.play();
        let ops: Vec<_> = decode(&e.bytes).collect();
        assert_eq!(ops, [Ok(Op::Play)]);

        let mut t = Encoder::default();
        t.play().tempo(120.0);
        t.bytes.pop();
        let ops: Vec<_> = decode(&t.bytes).collect();
        assert_eq!(ops, [Ok(Op::Play), Err(4)]);

        let mut wrong = Encoder::default();
        wrong.header(code::NOTE, 4);
        wrong.bytes.extend_from_slice(&[0; 4]);
        assert_eq!(decode(&wrong.bytes).collect::<Vec<_>>(), [Err(0)]);
    }
}
