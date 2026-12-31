//! The forms a command's fields take in JSON: each reads and writes one
//! kind of value, so a command's line in the table says both.

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::marker::PhantomData;

use confu_json::Value;

use super::Fields;
use crate::project::{Reader, registered};
use crate::tuning::Tuning;
use crate::write::{self, object};
use crate::{
    Command, MAX_PATTERNS, MAX_RETURNS, MAX_SONGS, PatternId, Project, ProjectError, SONG_ROWS,
    SongId, Span, StepEdit, automation, modulators,
};

type Read<T> = Result<T, ProjectError>;

/// How a kind of value stands under a key.
pub(super) trait Form {
    type Of;
    fn read(r: &Reader<'_>) -> Read<Self::Of>;
    fn write(value: &Self::Of) -> Value;
}

/// How a field stands among a command's keys: a [`Form`] under its own.
pub(super) trait Field {
    type Of;
    fn get(r: &Reader<'_>, key: &'static str) -> Read<Self::Of>;
    fn put(value: &Self::Of, key: &'static str, fields: &mut Fields);
}

impl<F: Form> Field for F {
    type Of = F::Of;

    fn get(r: &Reader<'_>, key: &'static str) -> Read<F::Of> {
        F::read(&r.field(key)?)
    }

    fn put(value: &F::Of, key: &'static str, fields: &mut Fields) {
        fields.push((key, F::write(value)));
    }
}

/// Forms by how each reads and writes its value.
macro_rules! forms {
    ($(
        $(#[$doc:meta])*
        $form:ident $(<$(const $n:ident: $int:ty),+>)?: $of:ty = $read:expr, $write:expr;
    )+) => {$(
        $(#[$doc])*
        pub(super) struct $form $(<$(const $n: $int),+>)?;

        impl $(<$(const $n: $int),+>)? Form for $form $(<$($n),+>)? {
            type Of = $of;

            fn read(r: &Reader<'_>) -> Read<$of> {
                let read: fn(&Reader<'_>) -> Read<$of> = $read;
                read(r)
            }

            fn write(value: &$of) -> Value {
                let write: fn(&$of) -> Value = $write;
                write(value)
            }
        }
    )+};
}

forms! {
    Num: f64 = |r| r.number(), |v| Value::Number(*v);
    Flag: bool = |r| r.boolean(), |v| Value::Bool(*v);
    Text: String = |r| r.string().map(str::to_owned), |v| Value::from(v.as_str());
    /// A block, track or group.
    Id: crate::BlockId = |r| r.block_id(), |v| write::id(*v);
    Pattern: PatternId = |r| r.index(MAX_PATTERNS).map(PatternId), |v| write::int(v.0);
    Song: SongId = |r| r.index(MAX_SONGS).map(SongId), |v| write::int(v.0);
    /// A place below `N`.
    At<const N: usize>: usize = |r| Ok(r.index(N)? as usize), |v| write::int(*v as u32);
    /// A whole number from `MIN` to `MAX`.
    Whole<const MIN: u32, const MAX: u32>: u32 = |r| r.integer_in(MIN, MAX), |v| write::int(*v);
    Semitones: i32 = |r| r.semitones(), |v| write::int(*v);
    /// One place to the left or to the right.
    Way: i32 = |r| match r.number()? {
        -1.0 => Ok(-1),
        1.0 => Ok(1),
        _ => Err(r.error("expected -1 or 1")),
    }, |v| write::int(*v);
    MidiChannel: u8 = |r| r.midi_channel(), |v| write::int(*v);
    Recording: crate::SampleRef = |r| r.sample_ref(), |v| object(write::sample(v));
    Sound: crate::Sound = |r| r.sound(), |v| object(write::sound(v));
    Turned: crate::Turned = |r| r.turned(), |v| object(write::turned(v));
    SwingGrid: crate::SwingGrid = |r| r.swing_grid(), |v| write::int(v.note());
    Signature: confu_sdk::Signature = |r| r.signature(), |v| write::signature(*v);
    Scale: crate::scale::Scale = |r| r.scale(), |v| v.to_value();
    Input: crate::Input = |r| r.input(), |v| v.to_value();
    Stick: crate::stick::Stick = |r| r.stick(), |v| v.to_value();
    Step: crate::Step = |r| r.step(), |v| v.to_value();
    Steps: crate::Steps = |r| r.steps(None), |v| write::steps(v.iter().take(v.stored_len(1)));
    Bar: Box<[Option<crate::Step>]> = |r| r.bar(), |v| write::steps(v.iter());
    Dice: crate::dice::Dice = |r| r.dice(), |v| v.to_value();
    Curve: automation::Drawing = |r| automation::read_curve(r), |v| automation::curve_value(v);
    Wave: Vec<automation::Breakpoint> = |r| automation::read_points(*r),
        |v| automation::points_value(v);
    Rows: Vec<crate::Row> = |r| r.rows(None), |v| write::rows(v);
    Params: Box<crate::Scene> = |r| {
        let params = r.params(|_, _, _| Ok(()))?;
        Ok(Box::new(crate::Scene { params }))
    }, |v| write::params(&v.params);
    End: crate::End = |r| {
        let end = crate::End::NAMES.iter().position(|n| r.string() == Ok(n));
        end.map(|i| crate::End::ALL[i]).ok_or_else(|| r.error("expected a or b"))
    }, |v| Value::from(crate::End::NAMES[v.index()]);
    Block: crate::Block = |r| r.block(), |v| write::block(v, v.module);
    Key: crate::KeySource = |r| r.key_source(), |v| write::key(*v);
    Modulator: modulators::Modulator = |r| r.modulator(), |v| modulators::modulator_value(v);
    Instrument: &'static str = |r| {
        let module = registered(r.string()?).map(|d| d.id);
        module.ok_or_else(|| r.error("unknown module type"))
    }, |v| Value::from(*v);
    Machine: crate::TrackKind = |r| r.track_kind(), |v| object(write::machine(v));
    Track: Box<crate::Track> = |r| r.empty_track().map(Box::new),
        |v| object(write::track_head(v));
    Voice: crate::Voice = |r| r.voice(), |v| write::voice(v, Block::write);
    Saved: Box<Project> = |r| Project::from_value(&r.keep()).map(Box::new), |v| v.to_value();
    Any: Command = |r| super::read(r), |v| v.to_value();
    /// What a curve runs over.
    Over: Span = |r| Ok(match r.optional("row") {
        Some(row) => Span::Section {
            song: Song::get(r, "song")?,
            row: At::<SONG_ROWS>::read(&row)?,
        },
        None => Span::Pattern(Pattern::get(r, "pattern")?),
    }), |v| object(match v {
        Span::Pattern(p) => vec![("pattern", Pattern::write(p))],
        Span::Section { song, row } => vec![
            ("row", At::<SONG_ROWS>::write(row)),
            ("song", Song::write(song)),
        ],
    });
    Chain: crate::Chain = |r| match r.field("kind")?.string()? {
        "voice" => Id::get(r, "instrument").map(crate::Chain::Voice),
        "master" => Ok(crate::Chain::Master),
        "group" => Id::get(r, "group").map(crate::Chain::Group),
        "return" => At::<MAX_RETURNS>::get(r, "send").map(crate::Chain::Return),
        _ => Err(r.error("expected a voice, group, return or master chain")),
    }, |v| {
        let kind = |kind| ("kind", Value::from(kind));
        object(match v {
            crate::Chain::Voice(id) => vec![kind("voice"), ("instrument", Id::write(id))],
            crate::Chain::Master => vec![kind("master")],
            crate::Chain::Group(id) => vec![kind("group"), ("group", Id::write(id))],
            crate::Chain::Return(send) => {
                vec![kind("return"), ("send", At::<MAX_RETURNS>::write(send))]
            }
        })
    };
    Edit: StepEdit = |r| read_edit(r), |v| write_edit(v);
}

/// A value, or `null` for none.
pub(super) struct Null<F>(PhantomData<F>);

impl<F: Form> Form for Null<F> {
    type Of = Option<F::Of>;

    fn read(r: &Reader<'_>) -> Read<Self::Of> {
        r.non_null().map(|r| F::read(&r)).transpose()
    }

    fn write(value: &Self::Of) -> Value {
        value.as_ref().map_or(Value::Null, F::write)
    }
}

pub(super) struct List<F>(PhantomData<F>);

impl<F: Form> Form for List<F> {
    type Of = Vec<F::Of>;

    fn read(r: &Reader<'_>) -> Read<Self::Of> {
        r.items()?.iter().map(F::read).collect()
    }

    fn write(value: &Self::Of) -> Value {
        Value::Array(value.iter().map(F::write).collect())
    }
}

/// A field that is left out when there is none.
pub(super) struct Maybe<F>(PhantomData<F>);

impl<F: Form> Field for Maybe<F> {
    type Of = Option<F::Of>;

    fn get(r: &Reader<'_>, key: &'static str) -> Read<Self::Of> {
        r.optional(key).map(|r| F::read(&r)).transpose()
    }

    fn put(value: &Self::Of, key: &'static str, fields: &mut Fields) {
        fields.extend(value.as_ref().map(|value| (key, F::write(value))));
    }
}

/// A tuning, or `null`: the key must be there.
pub(super) struct Tuned;

impl Field for Tuned {
    type Of = Option<Arc<Tuning>>;

    fn get(r: &Reader<'_>, key: &'static str) -> Read<Self::Of> {
        r.field(key)?;
        r.tuning()
    }

    fn put(value: &Self::Of, key: &'static str, fields: &mut Fields) {
        fields.push((key, value.as_ref().map_or(Value::Null, |t| t.to_value())));
    }
}

/// A knob of MIDI gear: two keys of the command's own.
pub(super) struct Knob;

impl Field for Knob {
    type Of = crate::Knob;

    fn get(r: &Reader<'_>, _: &'static str) -> Read<Self::Of> {
        r.knob()
    }

    fn put(value: &Self::Of, _: &'static str, fields: &mut Fields) {
        fields.extend(write::knob(*value));
    }
}

/// A modulator's output, by name.
pub(super) struct Output;

impl Field for Output {
    type Of = &'static str;

    fn get(r: &Reader<'_>, _: &'static str) -> Read<Self::Of> {
        r.control_output()
    }

    fn put(value: &Self::Of, key: &'static str, fields: &mut Fields) {
        fields.push((key, Value::from(*value)));
    }
}

/// A step edit: the one key present names it. `null` is a value here (it
/// clears a length or a lock), not an absent key.
fn read_edit(r: &Reader<'_>) -> Read<StepEdit> {
    let Value::Object(fields) = r.value else {
        return Err(r.error("unknown step edit"));
    };
    for (key, value) in fields {
        let v = r.child(value);
        return Ok(match key.as_str() {
            "reset" if v.boolean()? => StepEdit::Reset,
            "reset" => return Err(v.error("expected true")),
            "velocity" => StepEdit::Velocity(Num::read(&v)?),
            "note" => StepEdit::Note(Semitones::read(&v)?),
            "played" => StepEdit::Played {
                note: Semitones::get(&v, "note")?,
                chord: List::<Semitones>::get(&v, "chord")?,
                velocity: Num::get(&v, "velocity")?,
            },
            "micro" => StepEdit::Micro(Num::read(&v)?),
            "chance" => StepEdit::Chance(Num::read(&v)?),
            "condition" => StepEdit::Condition(Whole::<0, 99>::read(&v)?),
            "ratchet" => StepEdit::Ratchet(Whole::<0, 99>::read(&v)?),
            "length" => StepEdit::Length(Null::<Num>::read(&v)?),
            "accent" => StepEdit::Accent(Flag::read(&v)?),
            "chord" => StepEdit::Chord(List::<Semitones>::read(&v)?),
            "pitch" => StepEdit::Pitch(Num::read(&v)?),
            "lock" => StepEdit::Lock(Text::read(&v)?, Null::<Num>::get(r, "value")?),
            _ => continue,
        });
    }
    Err(r.error("unknown step edit"))
}

fn write_edit(edit: &StepEdit) -> Value {
    let field = match edit {
        StepEdit::Reset => ("reset", Value::Bool(true)),
        StepEdit::Velocity(v) => ("velocity", Num::write(v)),
        StepEdit::Note(n) => ("note", Semitones::write(n)),
        StepEdit::Played {
            note,
            chord,
            velocity,
        } => (
            "played",
            object(vec![
                ("note", Semitones::write(note)),
                ("chord", List::<Semitones>::write(chord)),
                ("velocity", Num::write(velocity)),
            ]),
        ),
        StepEdit::Micro(v) => ("micro", Num::write(v)),
        StepEdit::Chance(v) => ("chance", Num::write(v)),
        StepEdit::Condition(code) => ("condition", write::int(*code)),
        StepEdit::Ratchet(hits) => ("ratchet", write::int(*hits)),
        StepEdit::Length(length) => ("length", Null::<Num>::write(length)),
        StepEdit::Accent(on) => ("accent", Flag::write(on)),
        StepEdit::Chord(chord) => ("chord", List::<Semitones>::write(chord)),
        StepEdit::Pitch(semitones) => ("pitch", Num::write(semitones)),
        StepEdit::Lock(param, value) => {
            let value = ("value", Null::<Num>::write(value));
            return object(vec![("lock", Text::write(param)), value]);
        }
    };
    object(vec![field])
}
