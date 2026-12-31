//! JSON commands shared by browser and native document hosts.

use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;

use self::form::*;
use crate::project::Reader;
use crate::registry;
use crate::write::object;
use crate::{
    Command, MAX_BLOCKS, MAX_PATTERNS, MAX_RETURNS, MAX_SONGS, ProjectError, RECORDINGS, SCENES,
    SOUNDS, STEPS, TopologyEdit,
};

mod form;

/// A command's keys and values, in written order.
type Fields = Vec<(&'static str, Value)>;

impl Command {
    /// Decode a JSON command: it must match its [`registry`] entry, and
    /// the decoder must read every key. What depends on the project (IDs that
    /// exist, a param's range) is checked on apply. The schema uses stable
    /// numeric block and track IDs throughout.
    pub fn from_value(value: &Value) -> Result<Self, ProjectError> {
        registry::check(value)?;
        Reader::strict(value, read)
    }

    /// Decodes a command this device wrote down itself, such as one in a
    /// journal: unlike a client's it may restore a whole project, as an
    /// undo does.
    pub fn from_log(value: &Value) -> Result<Self, ProjectError> {
        Reader::strict(value, read)
    }

    /// The command as JSON, in the form [`Command::from_value`] reads:
    /// decoding it gives this command back. History's internal song
    /// restore is written as `restoreProject`, which no client may send.
    pub fn to_value(&self) -> Value {
        let mut fields = vec![("type", Value::from(self.name()))];
        self.put(&mut fields);
        object(fields)
    }
}

/// The command `r` holds.
fn read(r: &Reader<'_>) -> Result<Command, ProjectError> {
    let kind = r.field("type")?;
    let name = kind.string()?;
    let command = Command::named(name, r);
    let command = command.or_else(|| Some(TopologyEdit::named(name, r)?.map(Command::Topology)));
    command.unwrap_or_else(|| Err(kind.error("unknown command type")))
}

/// The key a field stands under.
macro_rules! key {
    ($field:ident) => {
        stringify!($field)
    };
    ($field:ident $key:ident) => {
        stringify!($key)
    };
}

/// Reads and writes an enum's commands from one line each: its name, its
/// variant, and its fields in written order with their [`form`]s. A field
/// stands under its own name, or under the one after `as`. `else` names the
/// variant that holds the commands of another table.
macro_rules! commands {
    ($enum:ident {$(
        $name:literal $variant:ident
            $({ $($field:ident $(as $key:ident)?: $form:ty),+ $(,)? })?
            $(($only:ident: $of:ty))?;
    )+} $(else $other:ident)?) => {
        impl $enum {
            /// The command `name`, if it is one of these.
            fn named(name: &str, r: &Reader<'_>) -> Option<Result<Self, ProjectError>> {
                let read = || match name {
                    $($name => Ok(Some(Self::$variant
                        $({ $($field: <$form as Field>::get(r, key!($field $($key)?))?),+ })?
                        $((<$of as Field>::get(r, stringify!($only))?))?
                    )),)+
                    _ => Ok(None),
                };
                read().transpose()
            }

            /// The command's type name, as [`Command::to_value`] writes it.
            pub fn name(&self) -> &'static str {
                match self {
                    $(Self::$variant { .. } => $name,)+
                    $(Self::$other(command) => command.name(),)?
                }
            }

            /// Adds the command's fields.
            fn put(&self, fields: &mut Fields) {
                match self {
                    $(Self::$variant $({ $($field),+ })? $(($only))? => {
                        $($(<$form as Field>::put($field, key!($field $($key)?), fields);)+)?
                        $(<$of as Field>::put($only, stringify!($only), fields);)?
                    })+
                    $(Self::$other(command) => command.put(fields),)?
                }
            }
        }
    };
}

commands! { Command {
    "setRecording" SetRecording {
        recording: Whole<0, { RECORDINGS as u32 - 1 }>, value: Null<Recording>,
    };
    "setSound" SetSound { sound: BankSlot, value: Null<Sound> };
    "playSound" PlaySound { block: Id, sound: Null<BankSlot> };
    "mapKnob" MapKnob { knob: Knob, to: Null<Turned> };
    "setTempo" SetTempo { song: Song, tempo: Num };
    "setSwing" SetSwing { song: Song, swing: Num };
    "setSwingGrid" SetSwingGrid { song: Song, grid: SwingGrid };
    "setSignature" SetSignature { song: Song, signature: Signature };
    "setScale" SetScale { song: Song, scale: Null<Scale> };
    "setGroupSwing" SetGroupSwing { group: Id, swing: Num };
    "setTuning" SetTuning { song: Song, tuning: Tuned };
    "setTrackTuning" SetTrackTuning { track: Id, tuning: Tuned };
    "setTrackFine" SetTrackFine { track: Id, cents: Num };
    "setTrackSwing" SetTrackSwing { track: Id, swing: Num };
    "setTrackName" SetTrackName { track: Id, name: Text };
    "setTrackColour" SetTrackColour { track: Id, colour: Null<Text> };
    "setTrackMidiChannel" SetTrackMidiChannel { track: Id, channel: Null<MidiChannel> };
    "setTrackInput" SetTrackInput { track: Id, input: Null<Input> };
    "setStick" SetStick { track: Id, stick: Null<Stick> };
    "setParam" SetParam { block: Id, id as param: Text, value: Null<Num> };
    "setStep" SetStep { track: Id, pattern: Pattern, step: At<STEPS>, value: Null<Step> };
    "moveNote" MoveNote {
        track: Id, pattern: Pattern, from: At<STEPS>, to: At<STEPS>, note: Semitones,
    };
    "editStep" EditStep { track: Id, pattern: Pattern, step: At<STEPS>, edit: Edit };
    "setSteps" SetSteps { track: Id, pattern: Pattern, steps: Steps };
    "setBar" SetBar { track: Id, pattern: Pattern, step: At<STEPS>, steps: Bar };
    "setDice" SetDice { track: Id, pattern: Pattern, dice: Dice };
    "setLength" SetLength { track: Id, pattern: Pattern, length: Whole<1, { STEPS as u32 }> };
    "setCurve" SetCurve { block: Id, param: Text, over: Over, points: Null<Curve> };
    "setShape" SetShape { block: Id, shape: Wave };
    "setRoute" SetRoute { from: Id, output: Output, to: Id, param: Text, amount: Null<Num> };
    "setRows" SetRows { song: Song, rows: Rows };
    "addPattern" AddPattern {
        pattern: Pattern, name: Text, copy: Maybe<Pattern>, at: At<MAX_PATTERNS>,
    };
    "removePattern" RemovePattern(pattern: Pattern);
    "renamePattern" RenamePattern { pattern: Pattern, name: Text };
    "movePattern" MovePattern { pattern: Pattern, at: At<MAX_PATTERNS> };
    "addSong" AddSong { song: Song, name: Text, copy: Maybe<Song>, at: At<MAX_SONGS> };
    "removeSong" RemoveSong(song: Song);
    "renameSong" RenameSong { song: Song, name: Text };
    "moveSong" MoveSong { song: Song, at: At<MAX_SONGS> };
    "setScene" SetScene { index: At<SCENES>, scene as params: Params };
    "lockScene" LockScene { index: At<SCENES>, block: Id, id as param: Text, value: Null<Num> };
    "assignScene" AssignScene { end: End, index: At<SCENES> };
    "batch" Batch(commands: List<Any>);
    // Only a log holds it: the registry, which every client's command
    // meets first, does not know it.
    "restoreProject" RestoreProject(project: Saved);
} else Topology }

commands! { TopologyEdit {
    "insertBlock" InsertBlock { chain: Chain, index: Slot, block: Block };
    "removeBlock" RemoveBlock(block: Id);
    "addModulator" AddModulator(modulator: Modulator);
    "addReturn" AddReturn { send: At<MAX_RETURNS>, block: Block };
    "removeReturn" RemoveReturn(send: At<MAX_RETURNS>);
    "setBypass" SetBypass { block: Id, bypass: Flag };
    "setTrails" SetTrails { block: Id, trails: Flag };
    "setKey" SetKey { block: Id, key: Null<Key> };
    "moveBlock" MoveBlock { block: Id, chain: Chain, index: Slot };
    "replaceInstrument" ReplaceInstrument { block: Id, module: Instrument };
    "replaceTrackMachine" ReplaceTrackMachine { track: Id, kind as machine: Machine };
    "insertTrack" InsertTrack { index: Slot, track: Track, voice: Maybe<Voice> };
    "moveTrack" MoveTrack { track: Id, index: Slot };
    "removeTrack" RemoveTrack(track: Id);
    "removeVoice" RemoveVoice(instrument: Id);
    "splitTrack" SplitTrack {
        track: Id, instrument: Id, channel: At<{ confu_modules::mixer::CHANNELS }>,
    };
    "groupTracks" GroupTracks { tracks: List<Id>, strip: Id, name: Text };
    "ungroup" Ungroup(group: Id);
    "setTrackGroup" SetTrackGroup { track: Id, group: Null<Id> };
    "moveGroup" MoveGroup { group: Id, step: Way };
    "resizeGroup" ResizeGroup { group: Id, grow: Flag };
    "renameGroup" RenameGroup { group: Id, name: Text };
} }

/// A sound's place in the bank.
type BankSlot = Whole<0, { SOUNDS as u32 - 1 }>;
/// A place in a chain or among the tracks, the one past the last too.
type Slot = At<{ MAX_BLOCKS + 1 }>;

#[cfg(test)]
pub(crate) mod tests;
