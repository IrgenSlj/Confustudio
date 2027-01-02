//! What a view asks of the session.

use std::sync::Arc;

use confu_session::{Input, Select};
use confu_song::stick::Way;
use confu_song::tuning::Tuning;
use confu_song::{BlockId, Chain, Command, Cue, Deal, PatternId, Scale, SongId};
use egui::Pos2;

use crate::banks::BankId;
use crate::caps::Place;
use crate::cuts::Before;
use crate::keys;
use crate::play::Function;
use crate::presets::Answer;
use crate::set::{Change, Product};
use crate::settings::Settings;
use crate::stage::Shows;
use confu_assets::parts::Auto;

/// Whose keys a scale tunes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tunes {
    /// Every track of the song without a scale of its own.
    Song(SongId),
    /// One track.
    Track(BlockId),
}

impl Tunes {
    /// The edit that gives it `tuning`.
    pub fn to(self, tuning: Option<Arc<Tuning>>) -> Command {
        match self {
            Self::Song(song) => Command::SetTuning { song, tuning },
            Self::Track(track) => Command::SetTrackTuning { track, tuning },
        }
    }
}

/// What the device asks of the page around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Choose a prepared take for the incoming deck.
    Take,
    /// Load the recording of this digest from the library on it.
    LoadTake([u8; 32]),
    /// Take the recording of this digest from the library.
    Forget([u8; 32]),
    /// Tell what the library has ([`crate::App::library`]).
    Library,
    /// Choose a sound for this sampler ([`crate::App::load_sound`]).
    Sound(BlockId),
    /// Load the recording of this digest from the library on it.
    LoadSound(BlockId, [u8; 32]),
    /// Save the device's settings to a file.
    SaveSettings,
    /// Choose such a file, and take its settings.
    LoadSettings,
    /// Save the player's presets to a file.
    SavePresets,
    /// Choose such a file, and take its presets.
    LoadPresets,
    /// Choose a scale file and its keyboard map ([`crate::App::import_scale`]).
    LoadScale(Tunes),
    /// Render the song as sound.
    ExportSound,
    /// Render its stems, each to a file.
    ExportStems,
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
    /// Open the device's input for a channel of the mixer, or close it.
    Input(bool),
    /// Tell the audio's outputs ([`crate::App::outputs`]); `true` asks the
    /// person first, where the browser names none.
    Outputs(bool),
    /// Hand over every knob cap there is ([`crate::App::cap`]).
    Caps,
    /// Choose the file of a cap of the person's own, for `Caps`.
    ImportCap,
    /// Hand on the file of the person's cap of this number.
    ShareCap(u32),
    /// Forget that cap.
    DeleteCap(u32),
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
    /// Fetch this song, and open it ([`crate::App::open_ours`]).
    Ours(Ours),
}

/// A song the studio brings along: a file beside the page, fetched when it
/// is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ours {
    /// What a first visit opens: all the studio can do.
    Trailer,
    /// A small track to play with.
    Start,
}

impl Ours {
    /// Its file on the site.
    pub(crate) const fn file(self) -> &'static str {
        match self {
            Self::Trailer => "trailer.json",
            Self::Start => "start.json",
        }
    }
}

impl Ask {
    /// Loads the recording `hash` on the deck that asks.
    pub(crate) fn take(hash: &str) -> Option<Self> {
        confu_assets::parse_key(hash).map(Self::LoadTake)
    }
}

/// What a view asks of the session.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Something only the page can do.
    Page(Ask),
    /// Choose a take for the player with this id.
    LoadTake(usize, Ask),
    /// Lay the hot cues of the player with this id so.
    AutoCue(usize, Auto),
    /// The device's input on this channel of the mixer, or on none.
    Feed(Option<crate::faces::Ear>),
    /// Take away this hot cue of the player with this id.
    DropCue(usize, usize),
    /// Bring a sound to this sampler: from the library, or from a file while
    /// there is none.
    FindSound(BlockId),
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
    /// What becomes of the preset the sheet asks about.
    Preset(Answer),
    /// Let the curves go on that wait for the hand.
    Back,
    /// A step of a view's stroke `key`: the steps of one stroke are one
    /// gesture (D2), and one undo step, until the view ends it.
    Stroke {
        /// The stroke, the same at every step; the view chooses it.
        key: u64,
        /// Its edit this step.
        command: Command,
    },
    /// The same for a finger that writes in a take: what `command` sets is
    /// where the control stands now, and a take keeps its moves.
    Write {
        /// The stroke.
        key: u64,
        /// Where the control stands.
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
    /// Move the playhead to this tick.
    Locate(f64),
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
    /// Move the zoomed-in device by this many of the window's pixels.
    Pan(egui::Vec2),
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
    MixKey(StripKey),
    /// Fold this group's tracks away on the strip, or show them.
    Fold(BlockId),
    /// Let go of the tracks picked for a group.
    Unpick,
    /// Take the master in hand: the effects rack and the mixer's keys work
    /// on it.
    Master,
    /// The mixer's Delete key, a press on its way.
    Delete(Delete),
    /// Delete what the sheet asked about.
    Remove {
        /// What goes.
        target: Target,
        /// Whether the recordings only it plays go too.
        recordings: bool,
    },
    /// Turn every channel of the mixer to its next page of controls.
    Shift,
    /// Open the instrument panel and press this action of its track.
    Press(Press),
    /// Move the step cursor by this many steps, round the track's ends,
    /// turning the bar with it; on no pad yet, only show it.
    Cursor(isize),
    /// Turn the screen's slider wheel to this bank: no undo step.
    Bank(BankId),
    /// The plain tone to tune by, on or off.
    Tone,
    /// The scale key is for this track alone, or for the song.
    Scale(Tunes),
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
    /// Play this track's default note while the kernel's finger holds it, or
    /// for a tap's length.
    TapTrack(BlockId, Option<u64>),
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
    /// End the engine's break in the light sound, and play on.
    GoOnInLight,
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

/// How far an export is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Export {
    /// None is under way.
    #[default]
    Idle,
    /// Rendering, this many percent done.
    Running(u32),
    /// Rendered, and waiting to be saved.
    Ready,
}

/// What the middle shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    /// The focused track's steps on the pads.
    #[default]
    Sequencer,
    /// The focused track's notes on a piano roll.
    Roll,
    /// A strip a track.
    Mixer,
    /// The patterns, the song and its file.
    Project,
    /// The focused track's lanes and LFOs.
    Automation,
}

/// A sheet over the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// The device's own settings, open at a page.
    Settings(Page),
    /// The caps to put on the knobs, and where; `true` asks whether to
    /// delete the one worn there.
    Knobs(Place, bool),
    /// How the engine and the interface keep up.
    Stats,
    /// The engine stopped under too much load, and waits to go on.
    Break,
    /// What the stick's ways move on `track`, and from there what one
    /// `way` moves.
    Stick { track: BlockId, way: Option<Way> },
    /// The library, for this sampler.
    Sounds(BlockId),
    /// The effects the stick can throw `mix` into, `now` the one picked.
    Throw { mix: Chain, now: Throw },
    /// What a track rolls in a pattern.
    Dice(Roll),
    /// Where the take goes, to other `apps` too where the browser can.
    Take { apps: bool },
    /// Whether the recordings only this plays go with it.
    Delete(Target),
    /// What becomes of a preset from a file whose name another sound has.
    Presets,
    /// The song is open in another tab, and can go on here.
    Elsewhere,
    /// The song is a newer build's, for reading only.
    Newer,
}

/// A rhythm on its way to a track's steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roll {
    pub track: BlockId,
    pub pattern: PatternId,
    /// The one pad of a kit that gets it.
    pub pad: Option<i32>,
    /// What its notes are picked from.
    pub scale: Scale,
    pub deal: Deal,
}

/// A page of the settings, each behind its tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// What the device shows and how it plays.
    General,
    /// How the metronome clicks.
    Metronome,
    /// The player's colours, with the group the palette recolours.
    Colours { group: usize, of: Option<u8> },
    /// Which key runs which command; while `listening`, the next key
    /// pressed goes to that command.
    Keyboard { listening: Option<keys::Command> },
    /// The consoles and their order; `asks` whether to delete the one in
    /// hand.
    Decks { asks: bool },
    /// Where the audio goes, and the MIDI devices.
    Audio,
}

/// How far a take is, as the page says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Share {
    /// None is under way.
    #[default]
    Idle,
    /// It waits for a bar line, and for Play before that.
    Waiting,
    /// It takes this bar, from 1.
    Bar(u32),
    /// It is there, and waits to be sent on.
    Ready {
        /// Whether the browser can hand it to other apps.
        sheet: bool,
    },
}

/// Where a take goes, by its number on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// A file the browser saves.
    File = 0,
    /// PL-1.
    Player = 1,
    /// Another app, through the device's share sheet.
    Apps = 2,
    /// Nowhere: it is let go.
    Nowhere = 3,
    /// A sampler track of this song.
    Track = 4,
}

/// An effect the stick plays on a mix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Throw {
    /// Down closes a low-pass, up a high-pass; sideways it rings.
    #[default]
    Filter,
    /// Further out more goes into the echo; right it repeats for longer.
    Echo,
    /// Further out more goes into the reverb; right it lasts longer.
    Wash,
    /// Up or down crushes; sideways it goes dark or thin.
    Crush,
    /// Further out it cuts deeper; right it cuts faster.
    Gate,
}

/// An action of the track that a key command presses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Type its name over.
    Rename,
    /// Delete track: asks, and pressed again deletes it.
    Delete,
}

/// Which side panels are open: both may be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panels {
    /// The instrument, at the device's left.
    pub instrument: bool,
    /// The effects rack, at its right.
    pub effects: bool,
    /// The mixer's pedals, over it.
    pub pedals: bool,
}

impl Panels {
    /// Those of them that stand beside `product`, where GB-1's go on its pads
    /// or not, and lie over the whole window as a `drawer` or not. The track
    /// in hand is the same whichever console is, so its instrument stays
    /// beside another one too, where it covers nothing.
    pub(crate) fn beside(self, product: Product, on_pads: bool, drawer: bool) -> Self {
        let own = product == Product::Gb1;
        Self {
            instrument: self.instrument && if own { !on_pads } else { !drawer },
            effects: self.effects && own && !on_pads,
            pedals: self.pedals && matches!(product, Product::Mx1(_)),
        }
    }

    /// Whether either is open.
    pub fn any(self) -> bool {
        self.instrument || self.effects || self.pedals
    }
}

/// A key of the track strip, as a finger lands on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripKey {
    /// A track's, by its sequencer, and its place on the rail.
    Track(BlockId, usize),
    /// A group's, by its strip, and its place on the rail.
    Group(BlockId, usize),
    /// The one that groups the picked tracks.
    Gather,
    /// A return's, by its send.
    Return(usize),
    /// The master's.
    Master,
}

/// A press on the way of the mixer's Delete key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delete {
    /// Ask whether what is selected should go.
    Ask,
    /// Take the question back.
    Cancel,
    /// Do what was asked.
    Confirm,
}

/// What the mixer's Delete key acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The whole mix, back to neutral.
    Mix,
    /// A track, by its sequencer.
    Track(BlockId),
    /// A group and its tracks, by its strip.
    Group(BlockId),
    /// The return on a send.
    Return(usize),
}
