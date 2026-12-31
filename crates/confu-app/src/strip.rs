//! The track strip (D1, D2): a key a track along the chassis's lowest
//! band, in a rail that scrolls sideways.
//!
//! A tap selects the track and a double tap mutes it, at the next bar
//! while the song plays, at once with Shift. A finger that rests lifts its
//! key: the key follows it, the others stand aside, and where it lets go
//! the track goes, in one undo step; near either end the rail scrolls
//! under it. A finger that slides before it rests scrolls the rail
//! instead. Every finger is its own press (TOUCH).
//!
//! The master's key keeps the rail's last place and never scrolls: a tap
//! takes the whole mix in hand, and another opens the returns before it,
//! or folds them again. The tracks scroll clear of them. The mixer's
//! strips stand on the same rail, each above its key, and go with it.
//!
//! A group's key stands before its tracks and takes the group in hand; a
//! second tap folds the tracks away. Hold one track's key and tap others,
//! or tap with Ctrl or the command key, and they are picked: a key that
//! groups them stands before the master while they are.

mod draw;
mod pinned;
pub mod places;

pub(crate) use draw::{frame, id};
pub use draw::{lay, show};
pub(crate) use pinned::bezel;
pub use pinned::{Pin, pinned};
pub use places::{Place, group_of, members};

use core::ops::Range;

use confu_song::{BlockId, Chain, Project};
use egui::{Pos2, Rect, pos2, vec2};

use crate::trips::Lamp;

/// Keys the rail shows at once: the mixer's strips line up with them.
pub const VISIBLE: usize = 9;
pub use crate::chassis::SPACE;
/// The master's key held this long throws a party.
pub const PARTY_MS: f64 = 700.0;
/// A press resting this long lifts its key.
pub const HOLD_MS: f64 = 380.0;
/// Two taps on a key closer than this are a double tap.
pub const DOUBLE_MS: f64 = 320.0;
/// A lifted key this near either end of the rail scrolls it, by
/// `EDGE_RATE` points a millisecond for each point it is in, up to `FAST`:
/// a key held at the very end goes by about one a tenth of a second.
const EDGE: f32 = 40.0;
const EDGE_RATE: f32 = 0.02;
const FAST: f32 = 0.84;
/// The longest step the rail scrolls by alone: a late frame does not
/// throw it.
const LATE_MS: f64 = 50.0;

/// A key of the strip, as a finger lands on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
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

/// Where the strip's parts lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rail {
    /// The well, the whole band.
    pub well: Rect,
    /// What shows of the rail: the keys scroll under it.
    pub view: Rect,
    /// A key's width.
    pub width: f32,
    /// The places at the end that the master and the open returns keep:
    /// the tracks scroll clear of them.
    pub pinned: usize,
}

/// A key's width on a band `band` wide.
pub const fn width(band: f32) -> f32 {
    (band - (VISIBLE as f32 + 1.0) * SPACE) / VISIBLE as f32
}

impl Rail {
    /// The strip in the band `band`.
    pub fn of(band: Rect) -> Self {
        let view = band.shrink(SPACE);
        Self {
            well: band,
            view,
            width: width(band.width()),
            pinned: 0,
        }
    }

    /// From a key to the next.
    fn pitch(&self) -> f32 {
        self.width + SPACE
    }

    /// The `index`th key with the rail scrolled `scroll` points.
    pub fn key(&self, index: usize, scroll: f32) -> Rect {
        let x = self.view.left() + index as f32 * self.pitch() - scroll;
        Rect::from_min_size(
            pos2(x, self.view.top()),
            vec2(self.width, self.view.height()),
        )
    }

    /// What shows of the tracks' keys, before the pinned ones.
    pub fn tracks(&self) -> Rect {
        let end = self.view.right() - self.pinned as f32 * self.pitch();
        self.view.with_max_x(end)
    }

    /// How far the rail scrolls with `count` keys, the add key the last,
    /// for all to clear the pinned places.
    pub fn reach(&self, count: usize) -> f32 {
        let places = count + self.pinned;
        (places as f32 * self.pitch() - SPACE - self.view.width()).max(0.0)
    }

    /// The scroll from `scroll` that shows the `index`th key whole.
    pub fn reveal(&self, index: usize, scroll: f32) -> f32 {
        let key = self.key(index, scroll);
        let end = self.tracks().right();
        if key.left() < self.view.left() {
            scroll - (self.view.left() - key.left())
        } else if key.right() > end {
            scroll + (key.right() - end)
        } else {
            scroll
        }
    }

    /// Where among `count` keys the one lifted from `from` lands, moved
    /// `dx` points along the rail: past every key whose middle it
    /// crossed.
    pub fn place(&self, from: usize, dx: f32, count: usize) -> usize {
        let to = from as f32 + (dx / self.pitch()).round();
        to.clamp(0.0, count.saturating_sub(1) as f32) as usize
    }

    /// How far the `index`th key stands aside while those lifted `from`
    /// would land from `to` on.
    pub fn aside(&self, index: usize, from: &Range<usize>, to: usize) -> f32 {
        let far = from.len() as f32 * self.pitch();
        if (from.end..to + from.len()).contains(&index) {
            -far
        } else if (to..from.start).contains(&index) {
            far
        } else {
            0.0
        }
    }
}

/// What a finger on the strip asks for when it lets go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// Select the track.
    Select(BlockId),
    /// Mute the track or let it play: at the next bar, or at once.
    Mute {
        /// The track.
        track: BlockId,
        /// At once.
        now: bool,
    },
    /// Move the key at `from` on the rail to `to`, a group's with its
    /// tracks.
    Move {
        /// Its place.
        from: usize,
        /// Its place after the move.
        to: usize,
    },
    /// Pick the track, or let it go; and with it the one whose key was
    /// held as it was tapped.
    Pick(BlockId, Option<BlockId>),
    /// A tap on a mix's key: the master's, a return's or a group's; or on
    /// the one that groups.
    Mix(Key),
}

/// What a press is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// It may still be a tap.
    Tap,
    /// It slid before it rested: it scrolls the rail.
    Scroll,
    /// It rested: its key follows it.
    Lifted,
    /// It rested as others were tapped: it picked them.
    Picking,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    hold: u64,
    /// The track or the group.
    key: BlockId,
    /// Its key's place when it landed.
    from: usize,
    /// Where it landed.
    origin: Pos2,
    /// How far along the rail it landed: its place plus the scroll then.
    along: f32,
    /// Where it is, across.
    x: f32,
    landed: f64,
    state: State,
}

/// The lifted key, as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Lifted {
    /// Its place when lifted, and those of the tracks that go with a
    /// group's.
    pub from: Range<usize>,
    /// Where it would land.
    pub to: usize,
    /// How far it has gone along the rail.
    pub dx: f32,
}

/// The strip's fingers and scroll: a performance, never saved.
#[derive(Debug, Default)]
pub struct Strip {
    presses: Vec<Press>,
    /// The fingers on the pinned keys, where each landed, across, and when.
    taps: Vec<(u64, Key, f32, f64)>,
    /// Whether the returns show before the master.
    pub open: bool,
    /// The groups that show only their key.
    pub folded: Vec<BlockId>,
    /// The tracks picked for a group.
    pub picked: Vec<BlockId>,
    /// The chains whose keys wear a light for broken sound.
    pub faults: Vec<(Chain, Lamp)>,
    /// What stands on the rail as last laid, and each group's part of it.
    places: Vec<Place>,
    groups: Vec<(BlockId, Range<usize>)>,
    play: bool,
    /// The last tap: its track and when it let go.
    tapped: Option<(BlockId, f64)>,
    /// How far the rail is scrolled, in points.
    scroll: f32,
    /// The current track, its place and the rail's pinned places when last
    /// shown whole.
    revealed: Option<(BlockId, usize, usize)>,
    /// The rail as last drawn, and how many keys it held.
    shown: Option<(Rail, usize)>,
    /// When a lifted key last scrolled the rail.
    edged: Option<f64>,
    /// It came home: the current track's new place moves nothing.
    homed: bool,
}

impl Strip {
    /// The light for broken sound on the key that stands for the chains
    /// `of` picks out.
    fn lamp(&self, of: impl Fn(Chain) -> bool) -> Option<Lamp> {
        let lit = self.faults.iter().rfind(|(chain, _)| of(*chain));
        lit.map(|&(_, lamp)| lamp)
    }

    /// Lets go of the picked tracks: whether there were any.
    pub fn unpick(&mut self) -> bool {
        !core::mem::take(&mut self.picked).is_empty()
    }

    /// Whether a track key plays its default note.
    pub fn playing(&self) -> bool {
        self.play
    }

    /// Changes mode and sets aside any select or reorder in progress.
    pub fn toggle_play(&mut self) {
        self.play = !self.play;
        self.presses.clear();
        self.taps.clear();
        self.tapped = None;
    }

    /// The kernel's `hold` landed on the key of the track or group `key`,
    /// the `from`th, at `at`, at `now_ms`.
    pub fn down(&mut self, hold: u64, key: BlockId, from: usize, at: Pos2, now_ms: f64) {
        self.presses.push(Press {
            hold,
            key,
            from,
            origin: at,
            along: at.x + self.scroll,
            x: at.x,
            landed: now_ms,
            state: State::Tap,
        });
    }

    /// The kernel's `hold` landed on the pinned `key` at `at`, at `now_ms`.
    pub fn pin(&mut self, hold: u64, key: Key, at: Pos2, now_ms: f64) {
        self.taps.push((hold, key, at.x, now_ms));
    }

    /// Whether the master's key has been held [`PARTY_MS`] by `now_ms`:
    /// once a hold, which then is no tap.
    pub fn parties(&mut self, now_ms: f64) -> bool {
        let before = self.taps.len();
        (self.taps).retain(|t| t.1 != Key::Master || now_ms - t.3 < PARTY_MS);
        self.taps.len() != before
    }

    /// As the device comes home: every group open, the first keys in view
    /// and nothing picked.
    pub fn home(&mut self) {
        self.unpick();
        self.folded.clear();
        self.scroll = 0.0;
        self.homed = true;
    }

    /// `hold` moved to `at`; past `slop` points sideways it scrolls instead
    /// of resting. Returns whether the strip changed.
    pub fn moved(&mut self, hold: u64, at: Pos2, slop: f32) -> bool {
        // A pinned key does not scroll: a slide is no tap.
        (self.taps).retain(|&(h, _, from, _)| h != hold || (at.x - from).abs() <= slop);
        let reach = self.reach();
        let Some(p) = self.presses.iter_mut().find(|p| p.hold == hold) else {
            return false;
        };
        if p.state == State::Tap && (at.x - p.origin.x).abs() > slop {
            p.state = State::Scroll;
        }
        let from = core::mem::replace(&mut p.x, at.x);
        match p.state {
            State::Scroll => {
                let before = self.scroll;
                self.scroll = (self.scroll + from - at.x).clamp(0.0, reach);
                self.scroll != before
            }
            State::Lifted => from != at.x,
            State::Tap | State::Picking => false,
        }
    }

    /// Brings the strip to `now_ms`: a press that rested lifts its key,
    /// one key at a time and only with another to pass; a lifted key near
    /// either end scrolls the rail. Returns whether the strip changed.
    pub fn tick(&mut self, now_ms: f64) -> bool {
        let count = self.shown.map_or(0, |(_, count)| count);
        let mut changed = false;
        // The key that adds a track is no other.
        let up = |p: &Press| matches!(p.state, State::Lifted | State::Picking);
        if count > 2 && !self.presses.iter().any(up) {
            let rested = (self.presses.iter_mut())
                .find(|p| p.state == State::Tap && now_ms - p.landed >= HOLD_MS);
            if let Some(p) = rested {
                p.state = State::Lifted;
                changed = true;
            }
        }
        let lifted = self.presses.iter().find(|p| p.state == State::Lifted);
        let speed = lifted
            .zip(self.shown)
            .map_or(0.0, |(p, (rail, _))| edge_speed(rail, p.x));
        if speed == 0.0 {
            self.edged = None;
            return changed;
        }
        let since = self
            .edged
            .map_or(0.0, |then| (now_ms - then).clamp(0.0, LATE_MS));
        self.edged = Some(now_ms);
        let before = self.scroll;
        self.scroll = (self.scroll + speed * since as f32).clamp(0.0, self.reach());
        changed || self.scroll != before
    }

    /// `hold` let go at `now_ms`, Shift held or not: what it asks for.
    pub fn up(&mut self, hold: u64, now_ms: f64, shift: bool) -> Option<Ask> {
        if let Some(at) = self.taps.iter().position(|t| t.0 == hold) {
            return Some(Ask::Mix(self.taps.remove(at).1));
        }
        let at = self.presses.iter().position(|p| p.hold == hold)?;
        let lifted = self.lifted_by(&self.presses[at]);
        let p = self.presses.remove(at);
        match p.state {
            State::Scroll | State::Picking => None,
            State::Lifted => lifted.filter(|l| l.to != l.from.start).map(|l| Ask::Move {
                from: l.from.start,
                to: l.to,
            }),
            State::Tap if self.is_group(p.key) => Some(Ask::Mix(Key::Group(p.key, p.from))),
            State::Tap => {
                if let Some(ask) = self.pick(p.key) {
                    return Some(ask);
                }
                match self.tapped.take() {
                    Some((track, then)) if track == p.key && now_ms - then < DOUBLE_MS => {
                        Some(Ask::Mute { track, now: shift })
                    }
                    _ => {
                        self.tapped = Some((p.key, now_ms));
                        Some(Ask::Select(p.key))
                    }
                }
            }
        }
    }

    /// A tap on `track`'s key picks it while another track's is held where
    /// it lifted, and that one with it.
    fn pick(&mut self, track: BlockId) -> Option<Ask> {
        if self.presses.iter().any(|p| p.state == State::Picking) {
            return Some(Ask::Pick(track, None));
        }
        let still = self.lifted().filter(|l| l.to == l.from.start)?;
        let held = (self.presses.iter_mut())
            .find(|p| p.state == State::Lifted && p.from == still.from.start)?;
        let key = held.key;
        if self.groups.iter().any(|(strip, _)| *strip == key) {
            return None;
        }
        held.state = State::Picking;
        Some(Ask::Pick(track, Some(key)))
    }

    fn is_group(&self, key: BlockId) -> bool {
        self.groups.iter().any(|(strip, _)| *strip == key)
    }

    /// `hold` was called off: a lifted key goes back where it was.
    /// Returns whether it was a press here.
    pub fn cancel(&mut self, hold: u64) -> bool {
        let was = self.has(hold);
        self.presses.retain(|p| p.hold != hold);
        self.taps.retain(|t| t.0 != hold);
        was
    }

    /// Whether `hold` is a press here.
    pub fn has(&self, hold: u64) -> bool {
        self.presses.iter().any(|p| p.hold == hold) || self.taps.iter().any(|t| t.0 == hold)
    }

    /// Whether no finger is on the strip.
    pub fn idle(&self) -> bool {
        self.presses.is_empty() && self.taps.is_empty()
    }

    /// The lifted key, if one is.
    pub fn lifted(&self) -> Option<Lifted> {
        (self.presses.iter())
            .find(|p| p.state == State::Lifted)
            .and_then(|p| self.lifted_by(p))
    }

    /// Where `p`'s key would land on the rail as last drawn.
    fn lifted_by(&self, p: &Press) -> Option<Lifted> {
        let (rail, count) = self.shown?;
        let dx = p.x + self.scroll - p.along;
        let group = self.groups.iter().find(|(strip, _)| *strip == p.key);
        let (from, to) = match group {
            Some((_, span)) => (span.clone(), self.past(span, dx / rail.pitch())),
            // The key that adds a track stays the last.
            None => (p.from..p.from + 1, rail.place(p.from, dx, count - 1)),
        };
        Some(Lifted { from, to, dx })
    }

    /// Where the group on `span` lands, moved `by` keys: past every loose
    /// key and whole group whose middle its edge crossed.
    fn past(&self, span: &Range<usize>, by: f32) -> usize {
        let whole = |at: usize| {
            let group = self.groups.iter().find(|(_, s)| s.contains(&at));
            group.map_or(at..at + 1, |(_, s)| s.clone())
        };
        let middle = |unit: &Range<usize>| (unit.start + unit.end) as f32 / 2.0;
        let (mut start, mut end) = (span.start, span.end);
        while start > 0 && span.start as f32 + by < middle(&whole(start - 1)) {
            start = whole(start - 1).start;
        }
        while end < self.places.len() && span.end as f32 + by > middle(&whole(end)) {
            end = whole(end).end;
        }
        start + (end - span.end)
    }

    /// Slides the rail `by` points, within its reach as last laid; returns
    /// the scroll to draw with.
    pub fn slide(&mut self, by: f32) -> f32 {
        self.scroll = (self.scroll + by).clamp(0.0, self.reach());
        self.scroll
    }

    /// How far the rail is scrolled, as last laid.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// The first track whose key shows by half or more, as last laid.
    pub fn first(&self) -> usize {
        let first = (self.shown).map_or(0.0, |(rail, _)| (self.scroll / rail.pitch()).round());
        (self.places.get(first as usize)).map_or(0, |place| place.index())
    }

    /// How far the rail scrolls as last drawn.
    fn reach(&self) -> f32 {
        self.shown.map_or(0.0, |(rail, count)| rail.reach(count))
    }

    /// Stands the keys of `project` on the rail. The track `current` opens
    /// its group when it is newly so; tracks and groups that are gone leave
    /// no trace. Returns `current`'s place and its key's id.
    fn stand(&mut self, project: &Project, current: Option<BlockId>) -> Option<(BlockId, usize)> {
        let tracks = project.tracks();
        self.picked
            .retain(|seq| tracks.iter().any(|t| t.seq == *seq));
        let track = tracks.iter().find(|t| Some(t.seq) == current);
        let new = self.revealed.is_none_or(|(id, ..)| Some(id) != current);
        let shut = track
            .and_then(|t| places::group_of(project, t))
            .filter(|_| new);
        let groups = project.topology();
        (self.folded).retain(|&strip| Some(strip) != shut && groups.group(strip).is_some());
        self.places = places::places(project, &self.folded);
        self.groups = places::spans(project, &self.places);
        let at = self.places.iter().position(|p| Some(p.id()) == current)?;
        Some((self.places[at].id(), at))
    }

    /// Lays the strip on `rail` with `count` keys, the one that adds a
    /// track the last, `current` the current track and its place: a track newly current, moved, or met by newly
    /// pinned places scrolls into view, unless a key is lifted. Returns the
    /// scroll to draw with.
    pub fn fit(&mut self, rail: Rail, count: usize, current: Option<(BlockId, usize)>) -> f32 {
        self.shown = Some((rail, count));
        let current = current.map(|(track, index)| (track, index, rail.pinned));
        if let Some((_, index, _)) = current
            && current != self.revealed
            && self.lifted().is_none()
        {
            if !self.homed {
                self.scroll = rail.reveal(index, self.scroll);
            }
            self.revealed = current;
        }
        self.homed = false;
        self.scroll = self.scroll.clamp(0.0, rail.reach(count));
        self.scroll
    }
}

/// How fast a lifted key at `x` scrolls the rail, in points a
/// millisecond: back near the start, on near the end.
fn edge_speed(rail: Rail, x: f32) -> f32 {
    let view = rail.tracks();
    let (start, end) = (view.left() + EDGE, view.right() - EDGE);
    let into = if x < start {
        x - start
    } else if x > end {
        x - end
    } else {
        0.0
    };
    (into * EDGE_RATE).clamp(-FAST, FAST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_surface::SLOP;

    /// The chassis's strip band: 840 by 92.
    fn rail() -> Rail {
        Rail::of(Rect::from_min_size(pos2(26.0, 900.0), vec2(840.0, 92.0)))
    }

    fn at(x: f32) -> Pos2 {
        pos2(x, 950.0)
    }

    /// A strip shown with `count` keys.
    fn strip(count: usize) -> Strip {
        let mut strip = Strip::default();
        strip.fit(rail(), count, None);
        strip
    }

    #[test]
    fn the_wheel_slides_the_rail_within_its_reach() {
        let mut strip = strip(20);
        let reach = rail().reach(20);
        assert!(reach > 50.0, "{reach}");
        assert_eq!(strip.slide(50.0), 50.0);
        assert_eq!(strip.slide(reach), reach, "no further than its end");
        assert_eq!(strip.slide(-2.0 * reach), 0.0, "nor back past its start");
    }

    #[test]
    fn nine_keys_fill_the_rail_inset_by_their_gap() {
        let rail = rail();
        assert_eq!(rail.view, rail.well.shrink(SPACE));
        let first = rail.key(0, 0.0);
        let last = rail.key(VISIBLE - 1, 0.0);
        assert_eq!(first.left(), rail.view.left());
        assert!((last.right() - rail.view.right()).abs() < 1e-3);
        assert!((rail.key(1, 0.0).left() - first.right() - SPACE).abs() < 1e-4);
        assert_eq!(first.height(), 92.0 - 2.0 * SPACE);
        // Nine keys never scroll; sixteen scroll seven keys' worth.
        assert_eq!(rail.reach(VISIBLE), 0.0);
        assert!((rail.reach(16) - 7.0 * rail.pitch()).abs() < 1e-3);
    }

    #[test]
    fn a_key_is_revealed_whole_from_either_side() {
        let rail = rail();
        let pitch = rail.pitch();
        assert_eq!(rail.reveal(3, 0.0), 0.0, "shown already");
        let later = rail.reveal(12, 0.0);
        assert!((rail.key(12, later).right() - rail.view.right()).abs() < 1e-3);
        let back = rail.reveal(1, 4.0 * pitch);
        assert!((rail.key(1, back).left() - rail.view.left()).abs() < 1e-3);
    }

    #[test]
    fn a_track_scrolls_clear_of_the_pinned_places() {
        let rail = Rail {
            pinned: 3,
            ..rail()
        };
        // Twelve tracks and the add key, which ends where the first
        // pinned place's gap begins.
        let reach = rail.reach(13);
        let first = rail.key(VISIBLE - 3, 0.0).left();
        assert!((rail.key(12, reach).right() - (first - SPACE)).abs() < 1e-3);
        assert!((rail.reveal(12, 0.0) - reach).abs() < 1e-3);
        assert_eq!(rail.reveal(5, 0.0), 0.0, "shown already");
        // Five tracks and the add key fill the rest: nothing to scroll to.
        assert_eq!(rail.reach(6), 0.0);
        // Pinning places brings the current track out from under them.
        let mut strip = strip(13);
        assert_eq!(strip.fit(self::rail(), 13, Some((5, 8))), 0.0);
        assert!(strip.fit(rail, 13, Some((5, 8))) > 0.0);
    }

    #[test]
    fn a_lifted_key_lands_past_the_middles_it_crossed() {
        let rail = rail();
        let pitch = rail.pitch();
        assert_eq!(rail.place(2, 0.49 * pitch, 8), 2);
        assert_eq!(rail.place(2, 0.51 * pitch, 8), 3);
        assert_eq!(rail.place(2, -1.6 * pitch, 8), 0);
        assert_eq!(rail.place(2, -9.0 * pitch, 8), 0, "not before the first");
        assert_eq!(rail.place(2, 9.0 * pitch, 8), 7, "nor past the last");
        // Lifted from 2 over 4: 3 and 4 step back; held over 0, 0 and 1
        // step on.
        let aside: Vec<f32> = (0..6).map(|i| rail.aside(i, &(2..3), 4)).collect();
        assert_eq!(aside, [0.0, 0.0, 0.0, -pitch, -pitch, 0.0]);
        let aside: Vec<f32> = (0..4).map(|i| rail.aside(i, &(2..3), 0)).collect();
        assert_eq!(aside, [pitch, pitch, 0.0, 0.0]);
    }

    #[test]
    fn a_tap_selects_and_a_second_soon_after_mutes() {
        let mut s = strip(4);
        let (a, b) = (10, 11);
        s.down(1, a, 0, at(60.0), 0.0);
        assert_eq!(s.up(1, 90.0, false), Some(Ask::Select(a)));
        s.down(2, a, 0, at(60.0), 200.0);
        assert_eq!(
            s.up(2, 90.0 + DOUBLE_MS - 1.0, true),
            Some(Ask::Mute {
                track: a,
                now: true
            })
        );
        // A third tap starts over; a tap too late, or on another key, is
        // a tap.
        s.down(3, a, 0, at(60.0), 500.0);
        assert_eq!(s.up(3, 550.0, false), Some(Ask::Select(a)));
        s.down(4, a, 0, at(60.0), 900.0);
        assert_eq!(s.up(4, 550.0 + DOUBLE_MS, false), Some(Ask::Select(a)));
        s.down(5, b, 1, at(150.0), 950.0);
        assert_eq!(s.up(5, 1000.0, false), Some(Ask::Select(b)));
        assert!(s.idle());
    }

    #[test]
    fn a_resting_press_lifts_its_key_and_moves_the_track() {
        let mut s = strip(8);
        let pitch = rail().pitch();
        let a = 10;
        s.down(1, a, 2, at(300.0), 0.0);
        assert!(!s.tick(HOLD_MS - 1.0), "not yet");
        assert_eq!(s.lifted(), None);
        assert!(s.tick(HOLD_MS));
        assert_eq!(s.lifted().map(|l| l.to), Some(2));
        // A second resting finger waits: one key lifts at a time.
        s.down(2, 11, 5, at(600.0), 0.0);
        assert!(!s.tick(HOLD_MS + 10.0));
        assert!(s.moved(1, at(300.0 + 2.2 * pitch), SLOP));
        let lifted = s.lifted().expect("lifted");
        assert_eq!((lifted.from, lifted.to), (2..3, 4));
        assert!((lifted.dx - 2.2 * pitch).abs() < 1e-3);
        assert_eq!(s.up(1, 900.0, false), Some(Ask::Move { from: 2, to: 4 }));
        // Back where it was, it asks nothing.
        s.cancel(2);
        s.down(3, a, 4, at(300.0), 1000.0);
        s.tick(1000.0 + HOLD_MS);
        s.moved(3, at(300.0 + 0.3 * pitch), SLOP);
        assert_eq!(s.up(3, 1500.0, false), None);
    }

    #[test]
    fn a_lone_key_never_lifts() {
        let mut s = strip(2);
        s.down(1, 10, 0, at(60.0), 0.0);
        assert!(!s.tick(HOLD_MS * 2.0));
        assert_eq!(s.up(1, HOLD_MS * 2.0, false), Some(Ask::Select(10)));
    }

    #[test]
    fn a_slide_before_the_rest_scrolls_instead() {
        let mut s = strip(16);
        let reach = rail().reach(16);
        s.down(1, 10, 3, at(400.0), 0.0);
        assert!(!s.moved(1, at(400.0 - SLOP), SLOP), "within the slop");
        // The slop is spent: the rail follows from where the slide began,
        // without a jump.
        assert!(s.moved(1, at(400.0 - SLOP - 1.0), SLOP));
        assert!((s.scroll - 1.0).abs() < 1e-4, "{}", s.scroll);
        assert!(!s.tick(HOLD_MS), "a scroll never lifts");
        s.moved(1, at(-2000.0), SLOP);
        assert_eq!(s.scroll, reach, "no further than the last key");
        s.moved(1, at(2000.0), SLOP);
        assert_eq!(s.scroll, 0.0, "nor back past the first");
        assert_eq!(s.up(1, 900.0, false), None);
        // Up and down is no slide.
        s.down(2, 10, 3, at(400.0), 1000.0);
        s.moved(2, pos2(400.0, 990.0), SLOP);
        assert_eq!(s.up(2, 1100.0, false), Some(Ask::Select(10)));
    }

    #[test]
    fn a_lifted_key_near_an_end_scrolls_the_rail_under_it() {
        let mut s = strip(16);
        let rail = rail();
        s.down(1, 10, 8, at(700.0), 0.0);
        s.tick(HOLD_MS);
        // At the very end, held a tenth of a second in steps.
        let end = rail.view.right();
        s.moved(1, at(end), SLOP);
        let mut now = HOLD_MS;
        for _ in 0..10 {
            now += 10.0;
            s.tick(now);
        }
        let speed = EDGE * EDGE_RATE;
        assert!((s.scroll - speed * 90.0).abs() < 1e-2, "{}", s.scroll);
        // The key went with the rail: it lands further on.
        let lifted = s.lifted().expect("lifted");
        assert!(lifted.dx > end - 700.0 + 70.0);
        // A late frame moves it no more than one step's worth.
        let before = s.scroll;
        s.tick(now + 1000.0);
        assert!((s.scroll - before - speed * LATE_MS as f32).abs() < 1e-2);
        // Away from the ends it rests.
        s.moved(1, at(rail.view.center().x), SLOP);
        let before = s.scroll;
        s.tick(now + 1100.0);
        s.tick(now + 1200.0);
        assert_eq!(s.scroll, before);
        // Scrolled to the start and held there, it stops at the first key.
        s.moved(1, at(rail.view.left()), SLOP);
        for i in 0..100 {
            s.tick(now + 1300.0 + 40.0 * f64::from(i));
        }
        assert_eq!(s.scroll, 0.0);
    }

    #[test]
    fn a_new_current_track_scrolls_into_view_but_not_under_a_lifted_key() {
        let rail = rail();
        let mut s = strip(16);
        let (a, b) = (10, 11);
        let scroll = s.fit(rail, 16, Some((a, 14)));
        assert!((rail.key(14, scroll).right() - rail.view.right()).abs() < 1e-3);
        // Scrolled away by hand, it stays: the same track, the same place.
        s.scroll = 0.0;
        assert_eq!(s.fit(rail, 16, Some((a, 14))), 0.0);
        // Moved, it shows again.
        let scroll = s.fit(rail, 16, Some((a, 13)));
        assert!((rail.key(13, scroll).right() - rail.view.right()).abs() < 1e-3);
        s.down(1, b, 2, at(300.0), 0.0);
        s.tick(HOLD_MS);
        let before = s.scroll;
        assert_eq!(s.fit(rail, 16, Some((b, 0))), before);
        // Fewer tracks pull the scroll back.
        assert_eq!(s.fit(rail, 4, None), 0.0);
    }

    #[test]
    fn a_pinned_key_asks_on_a_tap_and_not_after_a_slide() {
        let mut s = strip(4);
        s.pin(1, Key::Master, at(800.0), 0.0);
        assert!(s.has(1) && !s.idle());
        s.moved(1, at(800.0 + SLOP), SLOP);
        assert_eq!(s.up(1, 0.0, false), Some(Ask::Mix(Key::Master)));
        s.pin(2, Key::Return(0), at(700.0), 0.0);
        s.moved(2, at(701.0 + SLOP), SLOP);
        assert_eq!(s.up(2, 0.0, false), None);
        s.pin(3, Key::Master, at(800.0), 0.0);
        assert!(s.cancel(3) && s.idle());
    }

    #[test]
    fn a_called_off_press_asks_nothing() {
        let mut s = strip(4);
        s.down(1, 10, 1, at(200.0), 0.0);
        s.tick(HOLD_MS);
        assert!(s.lifted().is_some());
        assert!(s.cancel(1));
        assert!(!s.cancel(1));
        assert_eq!(s.lifted(), None);
        assert!(s.idle());
        assert_eq!(s.up(1, 900.0, false), None);
    }

    /// One track's key held where it lifted and others tapped: all are
    /// picked, and letting the first go asks nothing. Two quick taps at
    /// once stay taps.
    #[test]
    fn mixer_group_edits_a_held_key_and_taps_on_others_pick_tracks() {
        let mut s = strip(8);
        s.down(1, 10, 0, at(60.0), 0.0);
        s.down(2, 11, 1, at(150.0), 10.0);
        assert_eq!(s.up(2, 60.0, false), Some(Ask::Select(11)));
        assert!(s.tick(HOLD_MS));
        for (key, with) in [(12, Some(10)), (13, None), (12, None)] {
            s.down(3, key, 2, at(250.0), HOLD_MS + 20.0);
            assert_eq!(s.up(3, HOLD_MS + 60.0, false), Some(Ask::Pick(key, with)));
        }
        assert!(!s.moved(1, at(300.0), SLOP), "it does not drag now");
        assert_eq!(s.up(1, 900.0, false), None);
        // One that was dragged first is no pick.
        s.down(4, 10, 0, at(60.0), 1000.0);
        s.tick(1000.0 + HOLD_MS);
        s.moved(4, at(60.0 + 2.0 * rail().pitch()), SLOP);
        s.down(5, 12, 2, at(250.0), 1500.0);
        assert_eq!(s.up(5, 1550.0, false), Some(Ask::Select(12)));
    }

    /// A group's key drags its tracks along, past loose keys one by one
    /// and past another group whole; a tap on it asks for its mix.
    #[test]
    fn mixer_group_edits_a_group_drags_past_whole_groups() {
        let mut s = strip(9);
        s.places = vec![Place::Track(1, 0); 8];
        // Loose, a group of three keys, one of two, loose, loose.
        s.groups = vec![(20, 1..4), (21, 4..6)];
        let pitch = rail().pitch();
        s.down(1, 20, 1, at(200.0), 0.0);
        assert_eq!(s.up(1, 50.0, false), Some(Ask::Mix(Key::Group(20, 1))));
        s.down(1, 20, 1, at(200.0), 1000.0);
        s.tick(1000.0 + HOLD_MS);
        for (by, to) in [(-0.6, 0), (0.9, 1), (1.1, 3), (2.4, 3), (2.6, 4), (9.0, 5)] {
            s.moved(1, at(200.0 + by * pitch), SLOP);
            let lifted = s.lifted().expect("lifted");
            assert_eq!((lifted.from, lifted.to), (1..4, to), "{by}");
        }
        let aside: Vec<f32> = (0..8).map(|i| rail().aside(i, &(1..4), 3)).collect();
        let back = -3.0 * pitch;
        assert_eq!(aside, [0.0, 0.0, 0.0, 0.0, back, back, 0.0, 0.0]);
        assert_eq!(s.up(1, 2000.0, false), Some(Ask::Move { from: 1, to: 5 }));
    }
}
