//! Commands: the only way to change a [`Project`].
//!
//! Every command is an assignment ("this place now holds this value"), so
//! applying one returns its exact inverse, the assignment of the old value,
//! taken from the project at apply time. No inverse is ever written by hand,
//! which is what makes undo exact by construction.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::few::sort_few;
use confu_sdk::Signature;

use crate::automation::{Breakpoint, Drawing, check_curve, fitted};
use crate::compile::{ACCENT_PARAM, accent_lock_index};
use crate::dice::Dice;
use crate::error::ProjectError;
use crate::modulators::{Route, check_shape};
use crate::pages::PAGE_STEPS;
use crate::project::{
    DEFAULT_TEMPO, End, MAX_BARS, MAX_LOCKS, MAX_PATTERNS, MAX_SONGS, PATTERN_NAME, Pattern,
    PatternId, Project, Row, SCENES, SONG_FILLS, SONG_NAME, SONG_ROWS, STEPS, Scene, Sequence,
    Song, SongId, Span, Step, Steps, TEMPO_RANGE, Track, check_name, check_range,
};
use crate::project::{Input, Knob, SampleRef, Sound, SwingGrid, Turned, check_midi_channel};
use crate::scale::Scale;
use crate::stick::Stick;
use crate::tuning::Tuning;
use crate::{BlockId, TopologyEdit};

/// A change to a project.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Keeps a recording in the song, or takes one out that no sound uses.
    SetRecording {
        /// Its number, `< RECORDINGS`.
        recording: u32,
        /// Its file, or none.
        value: Option<SampleRef>,
    },
    /// Puts a sound in the bank, or takes one out that no sampler plays.
    SetSound {
        /// Its number, `< SOUNDS`.
        sound: u32,
        /// What it plays, or none.
        value: Option<Sound>,
    },
    /// Gives a sampler a sound of the bank to play.
    PlaySound {
        /// The sampler's block ID.
        block: BlockId,
        /// The sound's number, or none.
        sound: Option<u32>,
    },
    /// Ties a knob of MIDI gear to a control, or lets it go.
    MapKnob {
        /// The knob.
        knob: Knob,
        /// What it turns, or none.
        to: Option<Turned>,
    },
    /// A song's tempo in BPM, within [`TEMPO_RANGE`].
    SetTempo {
        /// The song.
        song: SongId,
        /// Beats per minute.
        tempo: f64,
    },
    /// A song's swing, `0..=1`.
    SetSwing {
        /// The song.
        song: SongId,
        /// Swing.
        swing: f64,
    },
    /// What a song's swing leans on.
    SetSwingGrid {
        /// The song.
        song: SongId,
        /// Every second eighth or step.
        grid: SwingGrid,
    },
    /// A song's time signature. Bar lines move; notes and lengths stay.
    SetSignature {
        /// The song.
        song: SongId,
        /// The signature.
        signature: Signature,
    },
    /// The swing a group's tracks add to the song's, `0..=1`.
    SetGroupSwing {
        /// Group strip ID.
        group: BlockId,
        /// Swing.
        swing: f64,
    },
    /// The swing a track adds to its group's and the song's, `0..=1`.
    SetTrackSwing {
        /// Stable track ID.
        track: BlockId,
        /// Swing.
        swing: f64,
    },
    /// Tune a melodic track's notes, on whatever instrument plays them.
    SetTrackFine {
        /// Stable track ID.
        track: BlockId,
        /// Cents, `-50..=50`.
        cents: f64,
    },
    /// Which pitch each key plays in a song; `None` is equal temperament.
    SetTuning {
        /// The song.
        song: SongId,
        /// The tuning.
        tuning: Option<Arc<Tuning>>,
    },
    /// Which pitch each key plays on a melodic track; `None` follows the song.
    SetTrackTuning {
        /// Stable track ID.
        track: BlockId,
        /// The tuning.
        tuning: Option<Arc<Tuning>>,
    },
    /// Change the display name of a track without replacing its audio graph.
    SetTrackName {
        /// Stable track ID.
        track: BlockId,
        /// Display name.
        name: String,
    },
    /// Change a track's colour; `None` returns it to its role's colour.
    SetTrackColour {
        /// Stable track ID.
        track: BlockId,
        /// A palette name or `#rrggbb`.
        colour: Option<String>,
    },
    /// Claim a MIDI channel for a track; `None` follows the selection.
    SetTrackMidiChannel {
        /// Stable track ID.
        track: BlockId,
        /// 1 to 16.
        channel: Option<u8>,
    },
    /// Set the audio input a track samples or hears its gear on; `None`
    /// takes none.
    SetTrackInput {
        /// Stable track ID.
        track: BlockId,
        /// Logical inputs.
        input: Option<Input>,
    },
    /// A song's key and scale; `None` is chromatic on C.
    SetScale {
        /// The song.
        song: SongId,
        /// The key and scale.
        scale: Option<Scale>,
    },
    /// What the stick moves on a track; `None` starts it as its kind does.
    SetStick {
        /// Stable track ID.
        track: BlockId,
        /// Its four ways.
        stick: Option<Stick>,
    },
    /// A param override for a block; `None` removes it (the
    /// descriptor default applies).
    SetParam {
        /// Stable document block ID.
        block: u32,
        /// Param id.
        id: String,
        /// New value, or none.
        value: Option<f64>,
    },
    /// One step; `None` clears it.
    SetStep {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Step index.
        step: usize,
        /// New step, or none.
        value: Option<Step>,
    },
    /// Move a melodic note to an empty step, or change its pitch in place.
    MoveNote {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Original step.
        from: usize,
        /// Destination step.
        to: usize,
        /// Destination note, in semitones above the track's root.
        note: i32,
    },
    /// Change one property of a step, as a gesture on its pad does. An empty
    /// step starts from the track's default step. The inverse restores the
    /// whole old step, so undo is exact.
    EditStep {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Step index.
        step: usize,
        /// The change.
        edit: StepEdit,
    },
    /// All the steps of one track's sequence in a pattern (paste, clear).
    SetSteps {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// The steps.
        steps: Steps,
    },
    /// A bar of one track's sequence, or as much of it as a page shows
    /// (bar paste). Only those steps change; the rest of the sequence is
    /// kept.
    SetBar {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// The first step replaced.
        step: usize,
        /// The bar's steps, 1 to [`PAGE_STEPS`].
        steps: Box<[Option<Step>]>,
    },
    /// What a track rolls in a pattern. Its steps stay as they are: a deal
    /// comes with the [`Command::SetSteps`] it wrote.
    SetDice {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// The rolls.
        dice: Dice,
    },
    /// How many steps a track's sequence in a pattern plays, `1..=STEPS`.
    /// Steps past the length are kept.
    SetLength {
        /// Stable track ID.
        track: BlockId,
        /// The pattern.
        pattern: PatternId,
        /// Steps.
        length: u32,
    },
    /// A control's curve in a pattern or a section, whole (it is small; drawing replaces
    /// it, and a drag is one gesture).
    SetCurve {
        /// The block with the control: an instrument, a pedal, an LFO, the
        /// mixer (also for [`FILL`](crate::FILL)), a group or the master.
        block: BlockId,
        /// Param id.
        param: String,
        /// What it is drawn over.
        over: Span,
        /// The curve; `None` takes it away.
        points: Option<Drawing>,
    },
    /// A modulator's shape, whole.
    SetShape {
        /// The modulator.
        block: BlockId,
        /// One cycle.
        shape: Vec<Breakpoint>,
    },
    /// How much a modulator's output moves a param; `None` removes the
    /// route.
    SetRoute {
        /// The modulator.
        from: BlockId,
        /// Its output.
        output: &'static str,
        /// The block it moves.
        to: BlockId,
        /// The param it moves.
        param: String,
        /// The amount, `-1..=1`.
        amount: Option<f64>,
    },
    /// A song's rows, whole (a short list; edits replace it).
    SetRows {
        /// The song.
        song: SongId,
        /// The rows.
        rows: Vec<Row>,
    },
    /// A new pattern in the bank: a copy of `copy`'s sequences (the two
    /// then change apart), or every track's default sequence.
    AddPattern {
        /// Its ID, unused so far.
        pattern: PatternId,
        /// Its name.
        name: String,
        /// The pattern to copy, if any.
        copy: Option<PatternId>,
        /// Its place in the bank's display order.
        at: usize,
    },
    /// Remove a pattern, and every song row that plays it; a track that
    /// played it alone plays its row's. The bank keeps at least one.
    RemovePattern(PatternId),
    /// Rename a pattern.
    RenamePattern {
        /// The pattern.
        pattern: PatternId,
        /// Its new name.
        name: String,
    },
    /// Move a pattern in the bank's display order.
    MovePattern {
        /// The pattern.
        pattern: PatternId,
        /// Its new place.
        at: usize,
    },
    /// A new song: a copy of `copy`'s tempo, swing, signature and rows, or an empty
    /// song at [`DEFAULT_TEMPO`].
    AddSong {
        /// Its ID, unused so far.
        song: SongId,
        /// Its name.
        name: String,
        /// The song to copy, if any.
        copy: Option<SongId>,
        /// Its place in display order.
        at: usize,
    },
    /// Remove a song. The project keeps at least one.
    RemoveSong(SongId),
    /// Rename a song.
    RenameSong {
        /// The song.
        song: SongId,
        /// Its new name.
        name: String,
    },
    /// Move a song in display order.
    MoveSong {
        /// The song.
        song: SongId,
        /// Its new place.
        at: usize,
    },
    /// One scene, whole (paste, clear).
    SetScene {
        /// Scene index, `< SCENES`.
        index: usize,
        /// The scene.
        scene: Box<Scene>,
    },
    /// One param's value in a scene.
    LockScene {
        /// Scene index, `< SCENES`.
        index: usize,
        /// The block.
        block: BlockId,
        /// The param.
        id: String,
        /// Its value there; none lets it play the song's.
        value: Option<f64>,
    },
    /// Which scene sits on A or B.
    AssignScene {
        /// Where.
        end: End,
        /// Scene index, `< SCENES`.
        index: usize,
    },
    /// An edit to the signal chains or the tracks.
    Topology(TopologyEdit),
    /// The exact inverse of a successful structural edit, used by history.
    #[doc(hidden)]
    RestoreProject(Box<Project>),
    /// Several commands applied as one: all or nothing, undone as one.
    Batch(Vec<Command>),
}

/// A focused edit to a step.
#[derive(Clone, Debug, PartialEq)]
pub enum StepEdit {
    /// Back to the track's default step (root note, normal velocity).
    Reset,
    /// `0..=1`.
    Velocity(f64),
    /// Melodic note, in semitones above the track's root.
    Note(i32),
    /// Replace the notes and velocity from one performance gesture.
    Played {
        /// Root of the played notes relative to the track root.
        note: i32,
        /// Remaining notes as canonical intervals from `note`.
        chord: Vec<i32>,
        /// The gesture's velocity.
        velocity: f64,
    },
    /// Timing offset, `-0.5..=0.5` of a step.
    Micro(f64),
    /// Chance the step plays, `0..=1`.
    Chance(f64),
    /// Trig condition code.
    Condition(u32),
    /// Hits in the step.
    Ratchet(u32),
    /// The note's own gate in steps; `None` plays the track's gate.
    Length(Option<f64>),
    /// Accent.
    Accent(bool),
    /// Pitch in semitones from the voice's current tuning, as a lock on the
    /// track's [`crate::Track::pitch_param`]; 0 removes the lock.
    Pitch(f64),
    /// Lock a param of the track's instrument; `None` unlocks it.
    Lock(String, Option<f64>),
    /// The step's chord: extra notes in semitones from its note (canonical
    /// form, see [`Step::chord`]); empty plays the note alone.
    Chord(Vec<i32>),
}

/// The target of a batch that only edits steps of one sequence.
fn steps_target(commands: &[Command]) -> Option<Target> {
    let mut at = None;
    let mut steps = Vec::with_capacity(commands.len());
    for command in commands {
        let Some(Target::Step(track, pattern, step)) = command.target() else {
            return None;
        };
        if *at.get_or_insert((track, pattern)) != (track, pattern) {
            return None;
        }
        steps.push(step);
    }
    let (track, pattern) = at?;
    sort_few(&mut steps);
    steps.dedup();
    Some(Target::Steps(track, pattern, steps))
}

/// The target of a batch that only sets params of one block.
fn params_target(commands: &[Command]) -> Option<Target> {
    let mut at = None;
    let mut ids = Vec::with_capacity(commands.len());
    for command in commands {
        let Some(Target::Param(block, id)) = command.target() else {
            return None;
        };
        if *at.get_or_insert(block) != block {
            return None;
        }
        ids.push(id);
    }
    sort_few(&mut ids);
    ids.dedup();
    Some(Target::Params(at?, ids))
}

/// The target of a batch that only draws one control's curve, over several
/// sections.
fn curves_target(commands: &[Command]) -> Option<Target> {
    let mut of = None;
    let mut spans = Vec::with_capacity(commands.len());
    for command in commands {
        let Some(Target::Curve(block, param, over)) = command.target() else {
            return None;
        };
        let control = (block, param);
        if *of.get_or_insert_with(|| control.clone()) != control {
            return None;
        }
        spans.push(over);
    }
    let (block, param) = of?;
    Some(Target::Curves(block, param, spans))
}

/// The target of a batch that only edits one scene.
fn scene_target(commands: &[Command]) -> Option<Target> {
    let first = commands.first()?.target()?;
    let same = |c: &Command| c.target().as_ref() == Some(&first);
    (matches!(first, Target::Scene(_)) && commands.iter().all(same)).then_some(first)
}

/// What a command assigns to. Two commands with the same target overwrite
/// each other, which is what lets a gesture hold it and keep its values
/// as one undo step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A song's tempo.
    Tempo(SongId),
    /// A song's swing.
    Swing(SongId),
    /// What a song's swing leans on.
    SwingGrid(SongId),
    /// A song's time signature.
    Signature(SongId),
    /// A song's key and scale.
    Scale(SongId),
    /// A group's swing.
    GroupSwing(BlockId),
    /// A track's swing.
    TrackSwing(BlockId),
    /// A track's fine tuning.
    TrackFine(BlockId),
    /// A song's tuning.
    Tuning(SongId),
    /// A track's own tuning.
    TrackTuning(BlockId),
    /// The display name of a track.
    TrackName(BlockId),
    /// The colour of a track.
    TrackColour(BlockId),
    /// The MIDI channel a track claims.
    TrackMidiChannel(BlockId),
    /// A track's audio input.
    TrackInput(BlockId),
    /// What the stick moves on a track.
    Stick(BlockId),
    /// What a track rolls in a pattern.
    Dice(BlockId, PatternId),
    /// One param override.
    Param(u32, String),
    /// Several param overrides of one block, set together (sorted).
    Params(BlockId, Vec<String>),
    /// One step.
    Step(BlockId, PatternId, usize),
    /// Several steps of one sequence, edited together (sorted).
    Steps(BlockId, PatternId, Vec<usize>),
    /// All the steps of one sequence.
    Sequence(BlockId, PatternId),
    /// A sequence's length.
    Length(BlockId, PatternId),
    /// A control's curve in a pattern or a section.
    Curve(BlockId, String, Span),
    /// A control's curves in several sections, drawn together.
    Curves(BlockId, String, Vec<Span>),
    /// A modulator's shape.
    Shape(BlockId),
    /// A route: a modulator's output, and the param of a block it moves.
    Route(BlockId, &'static str, BlockId, String),
    /// A song's rows.
    Rows(SongId),
    /// A pattern's name.
    PatternName(PatternId),
    /// A song's name.
    SongName(SongId),
    /// One scene.
    Scene(usize),
    /// Which scene sits on A or B.
    SceneEnd(End),
    /// One sound of the bank.
    Sound(u32),
    /// What a knob of MIDI gear turns.
    Knob(Knob),
}

impl Target {
    /// The pattern it is in, if in one.
    pub fn pattern(&self) -> Option<PatternId> {
        match self {
            Self::Dice(_, of)
            | Self::Step(_, of, _)
            | Self::Steps(_, of, _)
            | Self::Sequence(_, of)
            | Self::Length(_, of)
            | Self::Curve(_, _, Span::Pattern(of))
            | Self::PatternName(of) => Some(*of),
            _ => None,
        }
    }

    /// Whether an edit to `self` can change what an edit to `other` reads
    /// or writes. Two commands whose targets do not overlap commute, so
    /// their undo steps may interleave. Step edits restore the whole step,
    /// and a sequence's length reaches every step, so the parts of
    /// one sequence overlap by step.
    pub fn overlaps(&self, other: &Target) -> bool {
        use Target::{Curve, Curves, Length, Param, Params, Sequence, Step, Steps};
        fn params(t: &Target) -> Option<(BlockId, &[String])> {
            match t {
                Param(block, id) => Some((*block, core::slice::from_ref(id))),
                Params(block, ids) => Some((*block, ids)),
                _ => None,
            }
        }
        fn steps(t: &Target) -> Option<(BlockId, PatternId, Option<&[usize]>)> {
            match t {
                Step(track, pattern, step) => {
                    Some((*track, *pattern, Some(core::slice::from_ref(step))))
                }
                Steps(track, pattern, steps) => Some((*track, *pattern, Some(steps))),
                Sequence(track, pattern) | Length(track, pattern) => Some((*track, *pattern, None)),
                _ => None,
            }
        }
        if let (Some((block, a)), Some((of, b))) = (params(self), params(other)) {
            return block == of && a.iter().any(|id| b.contains(id));
        }
        fn curves(t: &Target) -> Option<(BlockId, &str, &[Span])> {
            match t {
                Curve(block, param, over) => Some((*block, param, core::slice::from_ref(over))),
                Curves(block, param, spans) => Some((*block, param, spans)),
                _ => None,
            }
        }
        if let (Some((block, param, a)), Some((of, other, b))) = (curves(self), curves(other)) {
            return (block, param) == (of, other) && a.iter().any(|over| b.contains(over));
        }
        match (steps(self), steps(other)) {
            (Some((t, p, a)), Some((u, q, b))) => {
                (t, p) == (u, q)
                    && match (a, b) {
                        (Some(a), Some(b)) => a.iter().any(|s| b.contains(s)),
                        _ => true,
                    }
            }
            _ => self == other,
        }
    }
}

impl Command {
    /// Whether it changes something of the pattern `of`: its name, or what
    /// a track or a curve plays in it.
    pub fn edits(&self, of: PatternId) -> bool {
        match self {
            Self::Batch(commands) => commands.iter().any(|c| c.edits(of)),
            Self::MoveNote { pattern, .. } | Self::EditStep { pattern, .. } => *pattern == of,
            _ => self.target().is_some_and(|t| t.pattern() == Some(of)),
        }
    }

    /// Every place this command assigns to, a batch's included; `None`
    /// when it changes the song's structure, which no target names.
    pub fn places(&self) -> Option<Vec<Target>> {
        match self {
            Self::Batch(commands) => {
                let mut places = Vec::with_capacity(commands.len());
                for command in commands {
                    places.extend(command.places()?);
                }
                Some(places)
            }
            Self::EditStep {
                track,
                pattern,
                step,
                edit: StepEdit::Played { .. },
            } => Some(vec![Target::Step(*track, *pattern, *step)]),
            _ => Some(vec![self.target()?]),
        }
    }

    /// What this command assigns to; `None` for a batch.
    pub fn target(&self) -> Option<Target> {
        Some(match self {
            Self::SetTempo { song, .. } => Target::Tempo(*song),
            Self::SetSwing { song, .. } => Target::Swing(*song),
            Self::SetSwingGrid { song, .. } => Target::SwingGrid(*song),
            Self::SetSignature { song, .. } => Target::Signature(*song),
            Self::SetScale { song, .. } => Target::Scale(*song),
            Self::SetGroupSwing { group, .. } => Target::GroupSwing(*group),
            Self::SetTrackSwing { track, .. } => Target::TrackSwing(*track),
            Self::SetTrackFine { track, .. } => Target::TrackFine(*track),
            Self::SetTuning { song, .. } => Target::Tuning(*song),
            Self::SetTrackTuning { track, .. } => Target::TrackTuning(*track),
            Self::SetTrackName { track, .. } => Target::TrackName(*track),
            Self::SetTrackColour { track, .. } => Target::TrackColour(*track),
            Self::SetTrackMidiChannel { track, .. } => Target::TrackMidiChannel(*track),
            Self::SetTrackInput { track, .. } => Target::TrackInput(*track),
            Self::SetStick { track, .. } => Target::Stick(*track),
            Self::SetParam { block, id, .. } => Target::Param(*block, id.clone()),
            Self::SetStep {
                track,
                pattern,
                step,
                ..
            } => Target::Step(*track, *pattern, *step),
            Self::EditStep {
                edit: StepEdit::Played { .. },
                ..
            } => return None,
            Self::EditStep {
                track,
                pattern,
                step,
                ..
            } => Target::Step(*track, *pattern, *step),
            Self::SetSteps { track, pattern, .. } => Target::Sequence(*track, *pattern),
            Self::SetDice { track, pattern, .. } => Target::Dice(*track, *pattern),
            Self::SetLength { track, pattern, .. } => Target::Length(*track, *pattern),
            Self::SetCurve {
                block, param, over, ..
            } => Target::Curve(*block, param.clone(), *over),
            Self::SetShape { block, .. } => Target::Shape(*block),
            Self::SetRoute {
                from,
                output,
                to,
                param,
                ..
            } => Target::Route(*from, output, *to, param.clone()),
            Self::SetRows { song, .. } => Target::Rows(*song),
            Self::RenamePattern { pattern, .. } => Target::PatternName(*pattern),
            Self::RenameSong { song, .. } => Target::SongName(*song),
            Self::SetScene { index, .. } | Self::LockScene { index, .. } => Target::Scene(*index),
            Self::AssignScene { end, .. } => Target::SceneEnd(*end),
            // A lock dragged across picked steps, a handle that moves two
            // params, in the song or a scene, or a line over several
            // sections: one batch per move, all one gesture while they touch
            // the same places.
            Self::Batch(commands) => {
                return steps_target(commands)
                    .or_else(|| params_target(commands))
                    .or_else(|| scene_target(commands))
                    .or_else(|| curves_target(commands));
            }
            Self::SetSound { sound, .. } => Target::Sound(*sound),
            Self::MapKnob { knob, .. } => Target::Knob(*knob),
            Self::SetRecording { .. }
            | Self::PlaySound { .. }
            | Self::SetBar { .. }
            | Self::MoveNote { .. }
            | Self::AddPattern { .. }
            | Self::RemovePattern(_)
            | Self::MovePattern { .. }
            | Self::AddSong { .. }
            | Self::RemoveSong(_)
            | Self::MoveSong { .. }
            | Self::Topology(_)
            | Self::RestoreProject(_) => {
                return None;
            }
        })
    }
}

mod apply;

#[cfg(test)]
mod tests;
