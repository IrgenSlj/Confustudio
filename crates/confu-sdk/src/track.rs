//! Where a player of a recording is, for a screen.

/// The cue and the hot cues A to H.
pub const CUES: usize = 9;

/// A place in a recording and the loop that starts there, 0 for none, in
/// its frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    /// The frame it stands on.
    pub at: u32,
    /// How long its loop is.
    pub length: u32,
}

/// Where a deck is in its recording (see [`crate::Module::track`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Track {
    /// The frame it plays.
    pub head: u32,
    /// The last loop, and whether it plays.
    pub round: Option<Point>,
    /// The loop plays.
    pub looping: bool,
    /// The cue, then the hot cues.
    pub cues: [Option<Point>; CUES],
    /// The cues whose sound is not there yet.
    pub away: [bool; CUES],
    /// Nor is the sound of where it is, or is to go.
    pub waits: bool,
}
