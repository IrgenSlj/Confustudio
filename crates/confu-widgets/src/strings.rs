//! Every word the interface shows, in one table (D7): a control's name,
//! the tip that explains it, the names of the key commands and their
//! groups. A tip may link into the manual the way the manual links to
//! itself, a bracketed word and a `#` heading anchor; `xtask check` holds
//! each link to a section the Short reading shows. A `{}` in a name takes
//! the one value [`Text::with`] gives it.

macro_rules! strings {
    ($($id:ident: $name:literal $(, $tip:literal)?;)*) => {
        /// A string in the table.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Text {
            $(#[doc = $name] $id,)*
        }

        impl Text {
            /// Every string, in table order.
            pub const ALL: &[Text] = &[$(Text::$id,)*];

            /// What the interface calls it.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Text::$id => $name,)*
                }
            }

            /// What it does, in a sentence or two, for a tip.
            pub const fn tip(self) -> Option<&'static str> {
                match self {
                    $(Text::$id => strings!(@tip $($tip)?),)*
                }
            }
        }
    };
    (@tip) => { None };
    (@tip $tip:literal) => { Some($tip) };
}

strings! {
    // The transport.
    Play: "Play", "Play from where the playhead stands.";
    Pause: "Pause", "Pause where it is. Play carries on from there.";
    Stop: "Stop", "Stop and go back to the start. Stop again to silence every tail.";
    SoundOff: "All sound off";
    Record: "Record", "Arm recording: Play then counts in one bar and records from the downbeat.";
    InstrumentKey: "Instrument controls", "The instrument panel: the sound the track plays.";
    Fx: "FX", "The effects rack: the pedals the sound goes through.";
    Click: "Click", "A click on every beat while playing. The screen's tempo switches it; hold that for its sound.";
    Count: "Count";
    Rec: "Rec";
    Armed: "Armed";
    Position: "Transport position";
    Bpm: "BPM";
    // The screen's picture.
    StepsOn: "{} steps";
    BarOf: "Bar {}";
    PickedSteps: "{} picked";
    PlaysSong: "Song mode";
    PlaysPattern: "Pattern mode";
    SongRows: "{} sections";
    SongBars: "{} bars";
    StepOf: "Step {}";
    StepOff: "Off";
    VelIs: "Vel {}";
    LengthIs: "Length {}";
    MicroIs: "Timing {}";
    LocksOn: "{} locks";
    PatternMap: "Pattern map, {} steps on";
    Waveform: "Waveform";
    TrackHits: "Track hits";
    Spectrum: "Spectrum";
    SpectrumEq: "Spectrum and EQ";
    RmsIs: "RMS {}";
    InputRmsIs: "Input RMS {}";
    MasterIs: "Master {}";
    LufsIs: "{} LUFS";
    LimitIs: "Limit {}";
    FilterPreview: "Filter";
    EnvelopePreview: "Envelope {}";
    VoicePreview: "Voice {}";
    WavePreview: "Wave {}";
    SendsPreview: "Pan and sends";
    PointOf: "{} point";
    SecondOsc: "OSC 2 {}";
    PreviousWave: "Previous wave";
    NextWave: "Next wave";
    HintFilter: "Drag the point: sideways CUT, up RES · bar end ENV";
    HintEnvelope: "Drag a point to shape the note · double tap resets it";
    HintVoice: "Drag the point: sideways DECAY, up the tone";
    HintSource: "Tap ‹ › for the wave · drag its edges: PW, DETUNE";
    HintEq: "Drag a band: Hz sideways, gain up · bracket end Q";
    HintSends: "Drag the dot to pan · drag a lane's end to send";
    Playback: "Playback";
    PlayingIs: "Playing {}";
    QueuedIs: "Queued {}";
    BarNow: "bar {}";
    StoppedAt: "Stopped · {}";
    // The performance strip: the stick, by what it moves, the knobs and the keys.
    Performance: "Performance";
    StickTrack: "Expression", "Push it and the track's sound follows; it springs back. Tap its middle to choose what each way moves.";
    StickUp: "Up";
    StickDown: "Down";
    StickLeft: "Left";
    StickRight: "Right";
    StickAmount: "Amount";
    More: "More";
    Less: "Less";
    PercentIs: "{}%";
    StickReset: "Start over", "Pitch and vibrato again, or a drum's tune and decay.";
    StickMix: "Mix expression", "Push it to throw the selected mix into an effect; it springs back. Tap its middle to choose which. [More](#the-perform-strip)";
    ThrowFilter: "Filter", "Down closes it from the top, up from the bottom. Sideways makes it ring.";
    ThrowEcho: "Echo throw", "Further out sends more into a dotted echo. Right repeats for longer. It rings out when you let go.";
    ThrowWash: "Reverb wash", "Further out drowns the mix in a long reverb. Right lasts longer. It rings out when you let go.";
    ThrowCrush: "Crush", "Up or down crushes the mix to fewer bits. Left darkens it, right thins it.";
    ThrowGate: "Gate", "Further out cuts the mix in time. Left cuts in eighths, the middle in sixteenths, right faster.";
    Tempo: "Tempo", "Beats per minute. Drag it up or down, or tap it four times or more in time.";
    TempoTapped: "TEMPO {}. GOT IT";
    Swing: "Swing", "How late every second step plays, in the whole song. Drag it up or down.";
    GroupSwing: "Group Swing", "Swing for this group's tracks, on top of the song's. Drag it up or down.";
    TrackSwing: "Track Swing", "Swing for this track, on top of its group's and the song's. Drag it up or down.";
    RepeatAt: "Repeat {}", "On a track, tap it to repeat the notes you hold. On a mix, hold it to repeat that mix. Drag it for the rate.";
    ArpAt: "Arp {}", "As Repeat, one note at a time. Drag it up or down for the rate, sideways for the style.";
    NeedsPunch: "ADD PUNCH FX TO THIS MIX";
    KeepTake: "Keep", "Records the next bars. It comes with recording.";
    SceneA: "Scene A", "Hold it and turn knobs to lock them in this scene, or tap a pad for another scene. [More](#scenes-and-the-fader)";
    SceneB: "Scene B", "Hold it and turn knobs to lock them in this scene, or tap a pad for another scene. [More](#scenes-and-the-fader)";
    SceneIs: "Scene {}";
    ScenesMuted: "Scenes muted";
    ScenesPlay: "Scenes play";
    SceneLocked: "Locked in this scene";
    LoadTake: "Load take", "Open a prepared mono or stereo WAV on the player.";
    Undo: "Undo", "Take back the last edit. A whole gesture is one step. [More](#you-cannot-break-it)";
    Redo: "Redo", "Put back what Undo took.";

    // The engine's load, small on the screen.
    Cpu: "CPU", "How much of each audio block's time the engine needs. Past 90% it plays fewer voices to keep the sound whole. [More](#settings)";
    CpuIs: "CPU {}";

    // The screen's slider wheel: its banks, and each slider's short label.
    ScreenSliders: "Screen sliders: {}";
    SliderBanks: "Slider banks";
    BankOf: "{} bank";
    PreviousBank: "Previous bank";
    NextBank: "Next bank";
    // A slider while a step is held: the lock it sets, its short label
    // marked, and what a screen reader adds to its name.
    SlLocked: "{}·L";
    StepLockOf: "{}, step lock";
    StepLocked: "Locked on this step";
    RemoveStepLock: "Remove a step lock";
    RemoveStepLockOf: "Remove {} lock";
    BankPerform: "Perform";
    BankVoice: "Voice";
    BankSource: "Source";
    BankFilter: "Filter";
    BankEnvelope: "Envelope";
    BankEqGain: "EQ gain";
    BankEqShape: "EQ shape";
    BankSends: "Sends";
    BankStep: "Step";
    BankNote: "Note & condition";
    SlTune: "Tune";
    SlDecay: "Decay";
    SlPunch: "Punch";
    SlSnap: "Snap";
    SlTone: "Tone";
    SlDrive: "Drive";
    SlKitDrive: "Kit Drv";
    SlVolume: "Volume";
    SlKitVolume: "Kit Vol";
    SlWave: "Wave";
    SlDetune: "Detune";
    SlPw: "PW";
    SlCut: "Cut";
    SlRes: "Res";
    SlEnv: "Env";
    SlAttack: "Attack";
    SlSustain: "Sust";
    SlRelease: "Release";
    SlPlayback: "Playback";
    SlFelt: "Felt";
    SlBody: "Body";
    SlWidth: "Width";
    SlPedal: "Pedal";
    SlSlide: "Slide";
    SlAccent: "Accent";
    SlSaw: "Saw";
    SlPulse: "Pulse";
    SlSub: "Sub";
    SlNoise: "Noise";
    SlRange: "Range";
    SlChorus: "Chorus";
    SlLfo: "LFO";
    SlKeys: "Keys";
    SlHpf: "HPF";
    SlArp: "Arp";
    SlVoices: "Voices";
    SlWave1: "Wave 1";
    SlWave2: "Wave 2";
    SlTune2: "Tune 2";
    SlOsc2: "Osc 2";
    SlOsc3: "Osc 3";
    SlLoop: "Loop";
    SlEmphasis: "Emph";
    SlContour: "Contour";
    SlDecayRelease: "D-Rel";
    SlLow: "Low";
    SlMid: "Mid";
    SlHigh: "High";
    SlLevel: "Level";
    SlLowHz: "Lo Hz";
    SlMidHz: "Mid Hz";
    SlHighHz: "Hi Hz";
    SlQ: "Q";
    SlPan: "Pan";
    SlReturn: "Return {}";
    KitVolume: "Drum Kit Volume";
    TrackVolume: "{} Volume";

    // The side panels.
    InstrumentPanel: "Instrument";
    AuditionTrack: "Audition track {}";
    EffectsRack: "Effects rack";
    InstrumentDrawer: "Instrument drawer";
    EffectsDrawer: "Effects drawer";
    Effect: "Effect";
    ClosePanel: "Close panel";
    CloseEffects: "Close effects";
    NoEffects: "No effects yet";
    NewerPedal: "Made with a newer version ({}): the sound passes through, and its settings stay saved with the song";
    AddEffect: "Add effect";
    CloseEffectList: "Close effect list";
    RackTarget: "Pedalboard target";
    TargetTrack: "Track";
    TargetGroup: "Group";
    SwapPedal: "Swap pedal";
    ChoosePedal: "Choose pedal";
    CloseReturn: "Close return";
    OnePedal: "One pedal, fully wet";
    NoPedal: "No pedal yet: choose one, and each channel's send to {} feeds it";
    ReturnNow: "Return {} is now";
    ReturnOpened: "Return {} opened with";
    ReturnClosed: "Return {} closed";
    AvailablePedals: "Available pedals";
    RemoveSaid: "Remove {}";
    Trails: "Trails";
    TrailsOf: "{} trails";
    ModeOf: "{} mode";
    HeadsOf: "{} heads";
    Heads: "Heads";
    Head: "Head {}";
    CurveOf: "{} curve";
    DepthAndHoldOf: "{} depth and hold";
    ShapeOf: "{} curve shape";
    ReleaseOf: "{} release";
    LevelOf: "{} level";
    BandSwitches: "EQ band switches";
    BandOn: "Band {} enabled";
    LowCutOf: "{} low cut";
    LowShelfOf: "{} low shelf";
    BellOf: "{} bell";
    HighShelfOf: "{} high shelf";
    HighCutOf: "{} high cut";
    Trigger: "Trigger";
    TriggerOf: "{} trigger";
    NotesOf: "{} notes";
    SoundOf: "{} sound";

    // The machine picker: what a new track plays.
    Sampler: "Sampler";
    Piano: "Piano";
    KickClap: "Kick – Clap";
    DrumVoices: "Drum voices";
    Midi: "MIDI";
    ReturnTrack: "Return track";
    AlwaysOn: "Always on";
    GainReduction: "Gain reduction";
    GainReductionOf: "{} gain reduction";
    LimiterLast: "The last stage, always on";
    LoudnessMomentary: "Momentary";
    LoudnessShortTerm: "Short-term";
    LoudnessIntegrated: "Integrated";
    LoudnessOf: "{} loudness";
    NoSound: "No sound";
    Import: "Import";
    ImportTrack: "Import instrument or track";
    InstrumentOrTrack: "Instrument / track";
    Proposed: "Proposed";
    Back: "Back";
    Kick: "Kick";
    Snare: "Snare";
    Hat: "Hat";
    Open: "Open";
    Clap: "Clap";

    // What each instrument is, under its name.
    ModelledGrand: "Modelled grand";
    PolySynth: "Polyphonic synth";
    MonoSynth: "Mono synth";
    BassSynth: "Bass synth";

    // What each pedal does, under its name.
    Compressor: "Compressor";
    Ducker: "Ducker";
    EightBandEq: "Eight-band EQ";
    Saturator: "Saturator";
    Overdrive: "Overdrive";
    Distortion: "Distortion";
    Fuzz: "Fuzz";
    EnsembleChorus: "Ensemble chorus";
    TapeEcho: "Tape echo";
    Limiter: "Limiter";
    HouseDelay: "House delay";
    HouseReverb: "House reverb";
    PerformanceFx: "Performance FX";

    // The settings sheet.
    General: "General", "What the device shows, and how it plays.";
    DecksHelp: "Tap a console to take it in hand, drag it to move it";
    DecksFull: "Four decks at most";
    MixerStays: "The mixer has a channel for each deck, and stays";
    LastDeckStays: "The last deck stays";
    MoveLeft: "Move left", "Move the console in hand one place to the left.";
    MoveRight: "Move right", "Move the console in hand one place to the right.";
    StatusOnScreen: "Status on screen", "Show the engine's load on the screen. A tap on the screen's foot opens the rest. [More](#settings)";
    CloseStatus: "Close the status";
    StatusLines: "Status lines";
    AllStatus: "All the status", "What plays, and with a tap everything the engine and the browser say.";
    ScreenReader: "Screen reader", "Let a screen reader's touch reach the controls. [More](#settings)";
    PreFader: "Meters before the fader", "The mixer's lights show each channel's level before its fader. [More](#settings)";
    LivePlaying: "Live playing", "Switch off the pedals that add a delay, so a press sounds at once. [More](#settings)";
    On: "On";
    Off: "Off";
    Close: "Close";
    Keyboard: "Keyboard", "Which key runs which command, and changing them.";
    KeysBasic: "Basic", "Every key back to where it started. Your own changes go.";
    KeysLive: "Live", "The keys of a clip launcher: O the metronome, 0 mute, A automation. Your own changes go.";
    KeysLogic: "Logic", "The keys of a studio workstation: R record, K the metronome, P the roll, Return to the start. Your own changes go.";
    KeysLoop: "Loop", "The keys of a pattern workstation: R record, F6 the sequencer, F7 the roll, F9 the mixer. Your own changes go.";
    Change: "Change";
    PressAKey: "Press a key";
    NoKey: "no key";
    KeyTaken: "taken from {}";
    KeyKept: "{} is kept for playing";
    ClickLevel: "Level";
    Louder: "Louder";
    Softer: "Softer";
    ClickSound: "Sound", "What the click sounds like.";
    Beep: "Beep";
    Tick: "Tick";
    Wood: "Wood";
    LowClick: "Low";
    ClickAccent: "Accent the downbeat", "Click higher on the first beat of each bar.";
    ClicksABeat: "Clicks a beat", "More than one splits each beat, softer between the beats.";
    CountIn: "Count-in", "How many bars click before a recording starts.";
    BarsIs: "{} bars";
    DbIs: "{} dB";
    TapeOnStop: "Tape stop on Stop", "Stop slows the music down like a tape, over this long. A second Stop cuts it. [More](#settings)";
    OneBeat: "1 beat";
    BeatsIs: "{} beats";
    PreviewScreensaver: "Preview screensaver", "Show the screensaver now. Any touch or key wakes the screen.";
    SaveSettings: "Save settings to a file", "Everything set on this device in one file: keys, colours, sounds, order and MIDI. No songs.";
    LoadSettings: "Load settings from a file", "Take every setting from a file saved here or on another device, over the ones here.";
    Theme: "Theme", "Studio, light, or Stage, dark. The wordmark's Studio switches them too.";
    ThemeStudio: "Studio";
    ThemeStage: "Stage";
    Motion: "Motion", "Less motion holds the speaker's text and the Band still. As system follows the system's setting.";
    MotionSystem: "As system";
    MotionLess: "Less";
    MotionFull: "Full";
    CurvesFull: "This pattern has its four curves";
    Colours: "Colours", "Recolour all the consoles or one from the 64 palette colours, over both themes.";
    AllConsoles: "All", "A colour picked now goes on every console, over what each had of its own.";
    ResetColours: "Reset to theme", "Every group back to the theme's own colour, on all the consoles or the chosen one.";
    ColourBackground: "Background";
    ColourConsole: "Console";
    ColourPanels: "Panels";
    ColourPads: "Pads";
    ColourScreen: "Screen";
    ColourLeds: "LEDs";
    ColourDrums: "Drum tracks";
    ColourBass: "Bass tracks";
    ColourLead: "Lead tracks";
    ThemeColour: "theme";

    // The screensaver.
    WakeScreen: "Wake screen";
    Tip: "Tip";
    Resting: "Resting";
    UpFront: "{} up front";
    TipPad: "Tap a pad to start a beat";
    TipShape: "Hold a pad to shape its hit";
    TipTempo: "Tap BPM to set the tempo";
    TipScene: "Hold A or B to store a scene";
    TipShare: "Share records the next bars to WAV; drag it for more";
    TipFill: "Hold Fill to play fill trigs";
    TipCrossfader: "Try the crossfader after storing scenes A and B";
    TipMute: "Double-tap a track key to mute it";

    // The stats sheet.
    Stats: "Stats";
    Engine: "Engine";
    LoadIs: "Load {}";
    PeakIs: "Peak {}";
    WorstIs: "Worst {}";
    Interface: "Interface";
    FpsIs: "{} fps";
    MsIs: "{} ms";
    NotRunning: "Not running";
    PressToSound: "Press to sound";
    LateEvents: "Late events";
    DroppedEvents: "Dropped events";
    MidiDropped: "MIDI dropped";
    MidiLost: "MIDI lost";
    Underruns: "Underruns";
    SilentFrames: "Silent frames";
    TimerErrors: "Timer errors";
    GuardTrips: "Guard trips";
    EasesOff: "Eases off";
    No: "No";
    FewerVoices: "Fewer voices";
    DraftSound: "Draft sound";
    Memory: "Memory";

    // The wordmark: its two words are two keys.
    Confu: "CONFU", "Bring the device home. The music plays on.";
    Studio: "studio", "Switch between the studio and stage looks.";

    // The dot display, and what it says when the transport turns.
    DotDisplay: "Dot display", "What the device says. Tap it to hear the selected track; slide left along it to undo, right to redo. [More](#you-cannot-break-it)";
    PlayAt: "Play {}";
    StopAt: "Stop {}";

    // What the device says when it comes home: stopped, then playing.
    HelloFriend: "Hello friend";
    LetsCook: "Let's cook!";
    ReadyWhenYouAre: "Ready when you are";
    WhatShallWePlay: "What shall we play?";
    GoodToSeeYou: "Good to see you";
    WarmUp: "Warm up those fingers";
    FreshPage: "Fresh page, big ideas";
    IDareYou: "Press Play, I dare you";
    IFeelYou: "I feel you";
    Harder: "Harder, harder";
    ThatsTheGroove: "That's the groove";
    KeepItRolling: "Keep it rolling";
    NowWereCooking: "Now we're cooking";
    FeelThatBass: "Feel that bass?";
    DontStopNow: "Don't stop now";
    RideTheBeat: "Ride the beat";

    // What the dot display says in turn while the music rests.
    LetsMakeSomeMusic: "Let's make some music";
    ToMakeMusic: "To make music is to dare";
    SlideLeftToUndo: "<< Slide left to undo";
    WritePlayErase: "Write play erase rewrite";
    SlideRightToRedo: "Slide right to redo >>";
    FollowTheGroove: "Follow the groove";
    RockThisPlace: "Let's rock this place";
    ALittleNoise: "Make a little noise";

    // A track's strip.
    Level: "{} level", "How loud this channel plays.";
    Mute: "Mute", "Silence this channel.";
    MuteOf: "{} mute";
    Solo: "Solo", "Hear only this channel and the others soloed.";
    SoloOf: "{} solo";
    Pan: "Pan", "Where this channel sits, left to right.";
    PanOf: "{} pan";
    Kit: "Kit";
    ReturnShort: "RTN {}";
    ReturnOf: "{} return";
    OpenReturn: "Return {}: open its pedal";
    ShortDelay: "Delay";
    ShortReverb: "Reverb";
    ShortEcho: "Echo";
    ShortSaturator: "Sat";
    ShortFuzz: "Fuzz";
    ShortEnsemble: "Chorus";
    ShortOverdrive: "Drive";
    ShortDistortion: "Dist";
    ShortCompressor: "Comp";
    ShortDucker: "Duck";
    ShortEq: "EQ";
    ShortPunch: "Punch";
    ShortFeedback: "Fdbk";
    ShortIntensity: "Inten";
    ShortDamping: "Damp";
    ShortSuppress: "Press";
    ClearClips: "Master output: clear the clip lights", "Clip lights stay on until you tap here or press play.";
    Master: "Master";
    MasterShort: "LR";
    MasterChip: "MST";
    MainChip: "MAIN";
    MasterKey: "Master key", "Tap to take the whole mix in hand. Tap again to show or hide the returns.";
    ReturnsShown: "Returns open";
    ReturnsHidden: "Returns hidden";
    Mix: "Mix";
    DeleteKey: "Delete";
    DeleteNamed: "Delete {}", "Delete what is selected. It asks first, and Undo brings it back.";
    ResetKey: "Reset";
    ResetMix: "Reset the mix", "Take faders, EQ, sends and pedal settings back to neutral. It asks first, and Undo brings them back.";
    ConfirmKey: "Confirm";
    ConfirmDeleting: "Confirm: delete {}";
    ConfirmReset: "Confirm: reset the mix";
    LastTrack: "A song keeps at least one track";
    AddReturn: "+ RTN";
    AddReturnOn: "Open return {} with a pedal of your choice", "A new return channel. Pick any pedal, then send tracks to it: press Shift until Send shows.";
    ReturnsFull: "All eight returns are open";
    ShiftKey: "Shift";
    ShiftFaders: "Shift: faders", "Turns every channel's fader into its High, Mid, Low and Filter knobs, then its send knobs, then the fader again.";
    ShiftTone: "Shift: tone knobs";
    ShiftSends: "Shift: send knobs";
    ToneKey: "EQ";
    SendKey: "Send";
    DeleteAsked: "Delete {}?";
    ResetAsked: "Reset the mix?";
    ResetWarning: "Faders, EQ, sends and pedal settings go back to neutral; the music keeps playing";
    ReturnWarning: "Return {} and its pedal go; every send to it stops";
    TrackWarning: "{}, its patterns and its pedals go";
    GroupWarning: "The group, its pedals and its {} with their patterns go";
    OneTrack: "1 track";
    ManyTracks: "{} tracks";
    UndoLater: "Changed your mind later? Slide the speaker grille left to undo";
    MixReset: "Fresh mix";
    MixFresh: "The mix is already fresh";
    DeletedSaid: "{} deleted";

    // The track strip.
    TrackKey: "Track key", "Tap to select the track, double tap to mute it, hold it to drag it to another place. Slide the row for more tracks. [More](#tracks)";
    PlayTrackPads: "Track pad play mode";
    Muted: "Muted";

    // The sequencer's pads.
    Pad: "Step {}", "Tap to switch a step on or off, double tap to reset it. Slide across pads to paint, hold one to pick steps. [More](#pads-and-steps)";
    PadVelocity: "Velocity {} %";
    PadBeat: "Beat {}";
    PastLength: "Past the track's length";

    // The bar over the pads.
    Length: "Length";
    LengthShorter: "Shorter length preset", "The next of 4, 16, 32 and 64 steps down. Hold it, or hold Shift, for every track. [More](#pads-and-steps)";
    LengthLonger: "Longer length preset", "The next of 4, 16, 32 and 64 steps up. Hold it, or hold Shift, for every track.";
    StepShorter: "One step shorter", "Hold Shift for every track.";
    StepLonger: "One step longer", "Hold Shift for every track.";
    Steps: "Steps", "How many steps the track plays before it loops. Drag up or down to change it.";
    Bars: "Bars", "The track's bars. Tap or slide to show one on the pads.";
    Bar: "Bar {}";
    Copy: "Copy", "Copy the picked steps, or else this bar of every track.";
    Paste: "Paste", "Paste from the first picked step, or else onto this bar.";
    Clear: "Clear", "Empty the picked steps, or else the whole pattern of every track.";
    LengthSaid: "Length {}";
    AllLengths: "All lengths {}";
    BarCopied: "Bar {} copied";
    StepCopied: "Step copied";
    StepsCopied: "{} steps copied";
    SceneCopied: "Scene {} copied";
    HeldByFinger: "Another finger is changing this";
    HeldByClient: "Someone connected is changing this";

    // The function keys beside the pads, and the keys the pads become.
    PadFunctions: "Pad functions";
    PreviousBar: "Previous bar", "Show the bar before. In Chromatic, play an octave higher. [More](#pads-and-steps)";
    NextBar: "Next bar", "Show the next bar. In Chromatic, play an octave lower.";
    HoldNotes: "Hold notes", "Played notes keep sounding until Hold goes off. Another track turns it off.";
    ChromaticPads: "Chromatic pads", "The pads of a melodic track play notes a semitone apart. Keys on the song's scale glow, its key note the brightest.";
    Chords: "Chords", "Each key plays a chord. Push and drag up or down to pick it, from the scale or not. [More](#chords)";
    Accent: "Accent", "New steps accented at full velocity, played notes at full velocity.";
    FixedVelocity: "Fixed velocity 90%", "New steps and played notes at 90% velocity.";
    PlayNote: "Play {}";
    PlayChord: "Play {} chord";
    OffScale: "Off the scale";
    OctaveSaid: "Oct {}";
    NoteSaid: "Note {}";
    ChordSaid: "Chord {}";
    KeysSaid: "Pads chromatic";
    StepsSaid: "Pads steps";
    ChordsOn: "Chords on";
    ChordsOff: "Chords off";
    ScaleTriad: "Scale triad";
    ScaleSeventh: "Scale seventh";

    // The boxes on the bar while steps are picked.
    StepNote: "Step note", "The picked steps' note. Several picked move by the same interval. Drag up or down, scroll or use the arrow keys.";
    StepPitch: "Step pitch", "The picked steps' pitch in semitones. Drag up or down, scroll or use the arrow keys.";
    StepVelocity: "Step velocity", "How hard the picked steps play. Drag up or down, scroll or use the arrow keys.";
    StepTiming: "Step timing", "How early or late the picked steps play, in hundredths of a step. Drag up or down, scroll or use the arrow keys.";
    StepCondition: "Step condition", "On which loops the picked steps play. Drag up or down, scroll or use the arrow keys. [More](#chance-and-conditions)";
    NoteBox: "Note";
    PitchBox: "Pitch";
    VelocityBox: "Velo";
    MicroBox: "Micro";
    ConditionBox: "Cond";
    HeldVelocity: "Held step velocity";
    HeldTiming: "Held step timing";
    HeldChance: "Held step chance";
    HeldRatchet: "Held step ratchet";
    HeldNote: "Held step note";
    HeldPitch: "Held step pitch";
    HeldLength: "Held note length";
    HeldCondition: "Held step condition";
    HeldChord: "Held step chord";
    ChanceBox: "Prob";
    RatchetBox: "Ratch";
    LengthBox: "Len";
    ChordBox: "Chord";
    NoChord: "None";
    Hits: "{}X";
    HitsSaid: "{} hits";
    StepsLong: "{} steps";
    TrackGate: "Trk {}";
    TrackGateSaid: "Track gate, {} steps";
    ChanceSaid: "Prob {}%";
    RatchetSaid: "Ratch {}";
    NoteLengthSaid: "Len {}";
    TrackColour: "Track colour";
    TrackName: "Track name";
    DeleteTrack: "Delete track";
    ConfirmDelete: "Confirm delete";
    ReplaceInstrument: "Replace instrument";
    ReplaceMachine: "Replace machine";
    MachinePicker: "Machine picker";
    ConfirmReplace: "Confirm replace";
    Cancel: "Cancel";
    DeleteDeck: "Delete";
    Replaced: "{} replaced";
    SharedKit: "This lane shares its drum kit: it can pick another drum voice";
    SoundSource: "Sound source";
    FilterSection: "Filter";
    AmpEnvelope: "Amp envelope";
    Oscillator: "Oscillator";
    DrumVoice: "Drum voice";
    Sample: "Sample";
    MoveSection: "Move the {} section";
    SoundPresets: "{} sound presets";
    SoundPreset: "{} sound preset";
    CustomSound: "Custom sound";
    PreviousPreset: "Previous {} sound preset";
    NextPreset: "Next {} sound preset";
    SavePreset: "Save the {} sound as a preset";
    PresetName: "Name for the {} sound preset";
    KeepPreset: "Save";
    Untitled: "Untitled";
    TrackColourOf: "Track colour: {}";
    Colour: "Colour";
    Palette: "Palette";
    Auto: "Auto";
    Green: "Green";
    Marine: "Marine";
    Orange: "Orange";
    Ember: "Ember";
    Ice: "Ice";
    Amber: "Amber";
    HexColour: "Hex colour";
    SetColour: "Set";
    Semitones: "{} semitones";
    Percent: "{}%";
    OfAStep: "{}% of a step";
    Always: "Always";
    AlwaysShort: "Alw";
    First: "First";
    FirstShort: "1st";
    NotFirst: "Not first";
    NotFirstShort: "!1st";
    Fill: "Fill", "Hold it to play the steps set to Fill.";
    FillShort: "Fill";
    NotFill: "Not fill";
    NotFillShort: "!Fill";
    OfLoops: "Loop {}";
    PitchSaid: "Pitch {}";
    VelocitySaid: "Velo {}%";
    MicroSaid: "Micro {}%";
    PlaysSaid: "Plays {}";

    // Key command groups.
    Transport: "Transport";
    Views: "Views";
    Tracks: "Tracks";
    Edit: "Edit";
    Sequencer: "Sequencer";
    Keys: "Keys";

    // The project.
    PatternBank: "Pattern bank";
    PatternTile: "Pattern {}";
    NewPatternIn: "New pattern in {}";
    PatternNameOf: "Name of pattern {}";
    CopyPlaying: "Copy what plays", "Copy the playing pattern into the first empty tile and cue it.";
    EditPattern: "Edit {}";
    CopyPattern: "Copy";
    RenamePattern: "Rename";
    MoveEarlier: "Earlier";
    MoveLater: "Later";
    DeletePattern: "Delete";
    Done: "Done";
    SongStrip: "Song";
    SongMode: "Song", "Play the song's rows in place of the pattern. The change waits for the loop's end.";
    SongModeOf: "Song mode";
    PreviousSong: "Previous song";
    NextSong: "Next song";
    SongPicked: "Song picked";
    SongName: "Song name";
    NewSong: "New song";
    RenameSong: "Rename song";
    DeleteSong: "Delete song";
    SwingOnEighths: "1/8 swing", "Swing moves every second eighth, not every second sixteenth.";
    TimeSignature: "Time signature", "How many beats a bar has, and which note a beat is.";
    SignatureOf: "Time signature {}";
    SongSignature: "As the song";
    SongRow: "Row {}";
    AddRow: "Add {} to the song";
    FewerBars: "Fewer bars";
    MoreBars: "More bars";
    RemoveRow: "Remove row";
    OneBar: "1 bar";
    BarCount: "{} bars";
    BarsInAll: "{} bars in all";
    SongEmpty: "A song is a chain of patterns, each for a number of bars";
    ImportSong: "Import", "Open a song file. Not built yet.";
    ExportSong: "Export", "Save the song to a file. Not built yet.";
    ExportSound: "Export WAV", "Save the song as sound. Not built yet.";
    UndoEdit: "Undo edit", "Take back the last edit. [More](#you-cannot-break-it)";
    RedoEdit: "Redo edit", "Put back what Undo took.";
    SwitchLook: "Look", "Switch between the day and the stage look.";
    KeyCommands: "Keys", "Which key runs which command, and changing them.";
    AllSettings: "Settings";

    // Key commands.
    PlayOrPause: "Play or pause";
    Restart: "Stop, or play from the start";
    Arm: "Arm recording";
    Capture: "Capture", "Write what you just played into the pattern, though nothing was recording.";
    Metronome: "Metronome", "How the click sounds, and the count-in. [More](#settings)";
    // The piano roll.
    RollNotes: "Notes";
    RollNeedsNotes: "Pick a melodic track";

    // Automation.
    AutomationHint: "Draw how a sound moves over the loop";
    AutomationHintMore: "Add a lane for one control, or an LFO for a wave that repeats";
    AutomationNeedsTrack: "Pick a track";
    AutomationCurve: "Curve";
    AutomationPoint: "Point {}";
    AddLane: "Add a lane", "Draws how one control of the track moves over its loop, up to four a track. [More](#automation-and-lfos)";
    AddLfo: "Add an LFO", "A wave that repeats and moves one control, up to two a track. [More](#automation-and-lfos)";
    LaneOf: "Lane: {}";
    LfoOf: "LFO: {}";
    CurveTarget: "Control the curve moves", "Push and drag to pick another.";
    TargetBox: "Moves";
    PointValue: "Point's value";
    ValueBox: "Value";
    PointPlace: "Point's place", "Where the picked point stands, in steps of the loop or in parts of the wave.";
    PlaceBox: "Place";
    PointBend: "Bend after the point", "How the line to the next point bends.";
    BendBox: "Bend";
    RemovePoint: "Remove point";
    RemoveLane: "Remove lane";
    RemoveLfo: "Remove LFO";
    WaveSine: "Sine";
    WaveTriangle: "Triangle";
    WaveSaw: "Saw";
    WaveSquare: "Square";
    WaveSteps: "Steps";
    LfoSync: "LFO's clock", "In steps of the song, or in Hz.";
    SyncBox: "Clock";
    LfoRate: "LFO's rate", "How long one wave lasts.";
    RateBox: "Rate";
    LfoDepth: "LFO's depth", "How far it moves the control; below zero upside down.";
    DepthBox: "Depth";
    LfoPhase: "LFO's phase", "Where in the wave it starts.";
    PhaseBox: "Phase";
    LfoRestart: "LFO's restart", "Free from the song's start, on every bar, or on every note.";
    RestartBox: "Restart";
    LfoFade: "LFO's fade in", "Steps it takes to come in after a note.";
    FadeBox: "Fade";
    LfoSlew: "LFO's slew", "Rounds the wave's edges.";
    SlewBox: "Slew";
    NoteOnStep: "{}, step {step}";
    PianoKey: "Piano {}";
    SongKey: "Key", "The song's key note, for every melodic track. Push and drag to change it. [More](#the-piano-roll)";
    KeyBox: "Key";
    SongScale: "Scale", "The song's scale, for every melodic track: its notes light up here and on the pads. Push and drag to change it.";
    ScaleBox: "Scale";
    FoldRows: "Fold to the scale", "Shows only the scale's notes, and any other note the pattern plays. Hold to turn the scale's lights off.";
    FoldKey: "Fold";
    ScaleOnSaid: "Scale on";
    ScaleOffSaid: "Scale off";
    ScaleFoldedSaid: "Scale folded";
    VelocityLane: "Velocity lane", "Makes the lane twice as tall, and small again.";
    RollOctave: "Octave of the piano";
    RollUp: "Rows up an octave", "Shows the notes an octave higher.";
    RollDown: "Rows down an octave", "Shows the notes an octave lower.";
    ShowMixer: "Mixer";
    ShowRoll: "Piano roll";
    ShowAutomation: "Automation";
    ShowEffects: "Effects";
    ShowProject: "Project";
    ShowSettings: "Settings";
    FaceLoading: "Loading face";
    FaceUnavailable: "Face unavailable";
    RemoveDeck: "Remove {}";
    AddDeck: "Add a deck";
    AddBeside: "Add a deck beside {}";

    // PL-1 and MX-1 faces.
    DeckPage: "Deck page", "The track that plays, close up and whole. Tap it again for both decks.";
    BrowsePage: "Browse page", "The tracks to load onto this deck.";
    CuesPage: "Cues page", "The track's eight hot cues, and the keys that edit them.";
    DeckScreen: "Deck screen";
    ExampleTrack: "An example track: the deck does not play yet";
    DeckPlay: "Play or pause deck";
    DeckCue: "Deck cue";
    DeckSync: "Tempo sync";
    TempoMaster: "Tempo master";
    TempoFader: "Tempo fader";
    TempoRange: "Tempo range";
    DeckDirection: "Playback direction";
    Slip: "Slip";
    Quantize: "Quantize";
    Vinyl: "Vinyl mode";
    KeyLock: "Key lock";
    Jog: "Jog wheel";
    JogWeight: "Jog weight";
    JogDegrees: "{} degrees";
    FxJoystick: "Effects joystick";
    LoopIn: "Loop in";
    LoopOut: "Loop out";
    LoopExit: "Exit or reloop";
    BeatLoopFour: "Loop four beats";
    BeatLoopEight: "Loop eight beats";
    BeatJumpBack: "Beat jump backward";
    BeatJumpForward: "Beat jump forward";
    SearchBack: "Search backward";
    SearchForward: "Search forward";
    DeckShare: "Share track";
    HotCue: "Hot cue {}";
    ChannelInput: "Channel {} input";
    ChannelTrim: "Channel {} trim";
    ChannelHigh: "Channel {} high EQ";
    ChannelMid: "Channel {} mid EQ";
    ChannelLow: "Channel {} low EQ";
    ChannelFilter: "Channel {} filter";
    ChannelMeter: "Channel {} level meter";
    ChannelCue: "Channel {} cue";
    ChannelFader: "Channel {} fader";
    ChannelMute: "Channel {} mute";
    ChannelAssign: "Channel {} crossfader assignment";
    MixerCrossfader: "Crossfader";
    CrossfaderCurve: "Crossfader curve";
    ChannelCurve: "Channel fader curve";
    MasterFader: "Master fader";
    MasterCue: "Master cue";
    MasterFilter: "Master filter";
    MasterAttenuation: "Master attenuation";
    MasterMeterLeft: "Left master level meter";
    MasterMeterRight: "Right master level meter";
    BoothLevel: "Booth level";
    MicLevel: "Microphone level";
    MicHigh: "Microphone high EQ";
    MicLow: "Microphone low EQ";
    MicMode: "Microphone mode";
    PhonesMode: "Headphone mode";
    PhonesMix: "Headphone mix";
    PhonesCuePercent: "{}% cue";
    PhonesMasterPercent: "{}% master";
    PhonesLevel: "Headphone level";
    PhonesLarge: "6.3 mm headphone jack";
    PhonesSmall: "3.5 mm headphone jack";
    SendReturnLevel: "Send and return level";
    SendReturn: "Send and return";
    SoundColour: "Sound colour parameter";
    ColourDubEcho: "Sound colour dub echo";
    ColourSweep: "Sound colour sweep";
    ColourNoise: "Sound colour noise";
    ColourFilter: "Sound colour filter";
    BeatFxDisplay: "Beat effects display";
    BeatFxLevel: "Beat effects level";
    BeatFxLow: "Beat effects low band";
    BeatFxMid: "Beat effects mid band";
    BeatFxHigh: "Beat effects high band";
    BeatFxDelay: "Beat effects delay";
    BeatFxEcho: "Beat effects echo";
    BeatFxReverb: "Beat effects reverb";
    BeatFxTrans: "Beat effects trans";
    BeatFxFlanger: "Beat effects flanger";
    BeatFxPhaser: "Beat effects phaser";
    BeatFxShorter: "Shorten beat effect";
    BeatFxLonger: "Lengthen beat effect";
    BeatFxAuto: "Automatic beat effects tempo";
    BeatFxTap: "Tap beat effects tempo";
    BeatFxUtility: "Beat effects utility";
    BeatFxChannel: "Beat effects on channel {}";
    BeatFxMaster: "Beat effects on master";
    BeatFxOn: "Beat effects on";
    Unavailable: "Unavailable";
    NoSignal: "No signal";
    SlipReverse: "Slip reverse";
    Forward: "Forward";
    Reverse: "Reverse";
    CrossfaderSideA: "Side A";
    CrossfaderThru: "Through";
    CrossfaderSideB: "Side B";
    MicOff: "Off";
    MicOn: "On";
    TalkOver: "Talk over";
    MonoSplit: "Mono split";
    Stereo: "Stereo";

    ShowInstrument: "Instrument";
    ShowSequencer: "Sequencer";
    Hints: "Show the key hints";
    ConsoleView: "Console", "Go to the console in hand alone.";
    MidiIs: "MIDI: {}";
    NoMidi: "Plug in a MIDI device and it plays";
    PlaysNotes: "Plays notes";
    NoNotes: "Notes off";
    MidiChannel: "Channel";
    EveryChannel: "All";
    ChannelBefore: "Ch down";
    ChannelAfter: "Ch up";
    MidiOutIs: "MIDI out {}";
    MidiClock: "Clock", "Sending and following a clock comes later.";
    ClockIn: "In";
    ClockOut: "Out";
    DecksView: "Decks", "All the decks and the mixer, side by side.";
    ShowConsole: "Show {}";
    SwitchTo: "Switch to {}";
    ShowPair: "Show both consoles", "Two of a kind side by side.";
    Minimize: "Minimize", "Back to one console.";
    MoveTape: "Move {}", "Drag it left or right.";
    ZoomIn: "Zoom in", "Move in on the device. Drag a plain area to look around.";
    ZoomOut: "Zoom out";
    Fit: "Fit", "Show the whole device.";
    SelectMaster: "Select the master";
    SelectTrack: "Select track {}";
    PreviousTrack: "Previous track";
    NextTrack: "Next track";
    MuteTrack: "Mute the track";
    SoloTrack: "Solo the track";
    MoveTrackLeft: "Move the track left";
    MoveTrackRight: "Move the track right";
    MuteSaid: "{} mute";
    SoloSaid: "{} solo";
    OnSaid: "{} on";
    AddTrack: "Add a track";
    RenameTrack: "Rename the track";
    Delete: "Delete the selection";
    Save: "Save now";
    Export: "Export the song file";
    PreviousStep: "Previous step";
    NextStep: "Next step";
    ToggleStep: "Switch the step on or off";
    PreviousPattern: "Previous pattern";
    NextPattern: "Next pattern";
    OctaveDown: "Octave down";
    OctaveUp: "Octave up";
}

impl Text {
    /// The name with `value` in its `{}`.
    pub fn with(self, value: impl core::fmt::Display) -> String {
        self.name().replacen("{}", &value.to_string(), 1)
    }

    /// The tip as plain text and the manual section it links to, if any.
    pub fn tip_parts(self) -> Option<(String, Option<&'static str>)> {
        let tip = self.tip()?;
        let mut text = String::new();
        let mut section = None;
        let mut rest = tip;
        while let Some(open) = rest.find('[') {
            let Some((word, after)) = rest[open + 1..].split_once("](#") else {
                break;
            };
            let Some((slug, tail)) = after.split_once(')') else {
                break;
            };
            text.push_str(&rest[..open]);
            text.push_str(word);
            section = Some(slug);
            rest = tail;
        }
        text.push_str(rest);
        Some((text, section))
    }
}
