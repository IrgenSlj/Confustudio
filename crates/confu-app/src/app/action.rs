//! What a view asks of the session.

use super::*;
use crate::cuts::Before;
use crate::perform::{Throw, To};
use crate::stage::Shows;
use confu_song::Chain;

/// What the device asks of the page around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Choose a prepared take for the incoming deck.
    Take,
    /// Choose a sound for this sampler ([`crate::App::load_sound`]).
    Sound(BlockId),
    /// Save the device's settings to a file.
    SaveSettings,
    /// Choose such a file, and take its settings.
    LoadSettings,
    /// Render the song as sound.
    ExportSound,
    /// Stop doing so.
    StopSound,
    /// Save the sound it rendered.
    SaveSound,
    /// Take this many bars of what plays, from the next bar line on.
    Share(u32),
    /// Record this kit of ours, by its place in the list, for this sampler.
    OurKit(BlockId, usize),
    /// Record the 16 drums of this track for a sampler track of their own.
    SampleKit(BlockId),
    /// Record the microphone for this sampler.
    Mic(BlockId),
    /// End that recording and keep it.
    EndMic,
    /// Take the last bars that played, this many.
    Catch(u32),
    /// End the take under way, and keep what it has.
    EndShare,
    /// Send the take there.
    SendTake(To),
    /// Open the song the page stores in this tab, from another tab or after
    /// one that is only for reading.
    Reopen,
    /// Save the song to a file ([`crate::App::song_file`]), or only this
    /// track.
    SaveSong(Option<BlockId>),
    /// Whether the song is stored, for the person to read.
    Kept,
    /// Choose the file of a song or a track, and open it.
    OpenSong,
    /// Fetch the trailer, the song the studio brings along, and open it
    /// ([`crate::App::open_trailer`]).
    Trailer,
}

/// What a view asks of the session.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Something only the page can do.
    Page(Ask),
    /// Change the set, or the device of it on the bench.
    Set(Change),
    /// A song edit: one undo step. A param it sets is the hand's from then
    /// on, and its curve waits.
    Edit(Command),
    /// A song edit that is no hand on a control, whose curves go on: a sound
    /// loaded, the mix reset.
    Load(Command),
    /// The same, of a fit whose key gives back what was before.
    FitSound(Command, Before),
    /// Let the curves go on that wait for the hand.
    Back,
    /// The first song in this one's place: one undo step too.
    Afresh,
    /// A step of a view's stroke `key`: the steps of one stroke are one
    /// gesture (D2), and one undo step, until the view ends it.
    Stroke {
        /// The stroke, the same at every step; the view chooses it.
        key: u64,
        /// Its edit this step.
        command: Command,
    },
    /// The stroke `key` ended: what it changed is one undo step.
    StrokeEnd(u64),
    /// The stroke `key` was called off: what it changed comes back.
    StrokeCancel(u64),
    /// Say this on the dot display.
    Say(String),
    /// Play `notes`, in semitones from the focused track's root, on the
    /// roll's key of the first: while `finger` holds it, landed where it
    /// says, or for a tap's length.
    Key {
        /// The kernel's finger.
        finger: Option<(u64, Pos2)>,
        /// The notes.
        notes: Vec<i32>,
    },
    /// Play the recording in hand to cut it by tapping; while it plays, cut
    /// it where it is heard.
    TapCut,
    /// The tapping is over: cut it at every tap.
    TapsDone,
    /// The key held by this finger is let go.
    Lift(u64),
    /// Play the `key`th key, from the top left, while `finger` holds it.
    Strike {
        /// The kernel's finger.
        finger: u64,
        /// The key.
        key: usize,
        /// Where the finger came down.
        at: Pos2,
    },
    /// A step of the wheel on control `id`: the steps of one turn, none
    /// more than [`wheel::REST_MS`] apart, are one undo step.
    Turn {
        /// The control.
        id: u64,
        /// Its value this step.
        command: Command,
    },
    /// A transport key.
    Transport(Input),
    /// Undo the newest step.
    Undo,
    /// Redo the newest undone step.
    Redo,
    /// A tap on the tempo, now.
    TapTempo,
    /// Bring the device home: views back to where they start, a greeting
    /// on show. Never the sound.
    Home,
    /// Switch between the studio and stage looks.
    Look,
    /// Switch the window to full screen and back.
    Full,
    /// Close the status card: off in the settings, what the page told let
    /// go.
    Dismiss,
    /// Zoom the device by this much about the window's centre.
    Zoom(f32),
    /// Show the whole device.
    Fit,
    /// Switch between the chosen console alone and these.
    SwitchBench(Shows),
    /// Show this view in the middle.
    Area(Area),
    /// Open these side panels and shut the rest: no undo step.
    Panels(Panels),
    /// Open the instrument panel at the machine picker, to add a track.
    Pick,
    /// Open the effects rack on the return on this send: at the pedal list
    /// while it has no pedal, and as a new return while it is not open.
    Return(usize),
    /// A tap on the strip's key of the master, a return or a group: it
    /// takes that mix in hand, and the master's again shows or hides the
    /// returns, a group's its tracks. Or on the key that groups tracks.
    MixKey(strip::Key),
    /// Fold this group's tracks away on the strip, or show them.
    Fold(BlockId),
    /// Let go of the tracks picked for a group.
    Unpick,
    /// Take the master in hand: the effects rack and the mixer's keys work
    /// on it.
    Master,
    /// The mixer's Delete key, a press on its way.
    Delete(crate::clear::Step),
    /// Turn every channel of the mixer to its next page of controls.
    Shift,
    /// Open the instrument panel and press this action of its track.
    Press(Press),
    /// Move the step cursor by this many steps, round the track's ends,
    /// turning the bar with it; on no pad yet, only show it.
    Cursor(isize),
    /// Turn the screen's slider wheel to this bank: no undo step.
    Bank(BankId),
    /// Change what the person works on.
    Select(Select),
    /// Cue a song, a pattern and song mode: no undo step, never saved.
    Cue(Cue),
    /// Set the focused track's length, or every track's.
    Length {
        /// Steps.
        length: u32,
        /// Every track's, not only the focused one's.
        every: bool,
        /// The wheel's turn on this control, if it is one.
        turn: Option<u64>,
    },
    /// Copy the held scene, or else the picked steps, or else the shown bar of every track, into
    /// the device's own clipboard.
    Copy,
    /// Write the last phrase played while nothing recorded.
    Capture,
    /// Paste the device's last copy into the held scene, or else where the
    /// selection points.
    Paste,
    /// Empty the held scene, or else the picked steps, or else the pattern
    /// of every track.
    Clear,
    /// Put this scene on A or B, whichever is held.
    Assign(usize),
    /// Mute the scenes, or let them play.
    MuteScenes,
    /// A function key beside the pads.
    Function(Function),
    /// Play the `n`th key, from the top left, for a tap's length: a key
    /// pressed from the keyboard or an assistive tool.
    Tap(usize),
    /// Play the focused track for a tap's length, as a tap on the dot
    /// display does.
    Audition,
    /// Switch the track strip between selection and performance.
    TrackPadMode,
    /// Play this track's default note for a tap's length.
    TapTrack(BlockId),
    /// Open a sheet over the device, or close the one open.
    Sheet(Option<Sheet>),
    /// Throw this mix into that effect with the stick from now on, and
    /// close the sheet.
    Throw(Chain, Throw),
    /// Give a command one key, taken from whatever command had it.
    Bind(keys::Command, keys::Combo),
    /// Change the device's settings.
    Settings(Settings),
    /// Slide the rail of track keys, and the mixer's strips with it, this
    /// many points on.
    Slide(f32),
    /// Put the mixer's clip lights out.
    ClearClips,
    /// Show the screensaver now, with the keyboard.
    Preview,
    /// Wake the screen from the screensaver: on a track, if a tap landed
    /// on its member, with a ring going out from where it landed.
    Wake {
        /// The tapped member's track, by its sequencer.
        track: Option<BlockId>,
        /// Where the tap landed, in points.
        at: Option<Pos2>,
    },
    /// Mute the tracks, by their sequencers, or let them play: at the next
    /// bar while the music plays, unless `now`.
    Mute {
        /// The tracks.
        tracks: Vec<BlockId>,
        /// At once.
        now: bool,
    },
    /// Solo the tracks, or take them out of the solo, as [`Action::Mute`].
    Solo {
        /// The tracks.
        tracks: Vec<BlockId>,
        /// At once.
        now: bool,
    },
}
