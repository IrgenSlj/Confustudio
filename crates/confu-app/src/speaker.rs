//! What the dot display says (D4). A message scrolls across it once, 24
//! columns a second; while the music rests, the idle lines follow in
//! turn, a short rest after each. Coming home, the device greets from one
//! of two decks, stopped or playing, dealt at random. A press sliding
//! along it steps the edit history. Each kick the engine plays sends a
//! ring of light out across it and swells the grille for a moment. With
//! motion reduced, nothing moves: a line shows in still, centred pieces
//! that fit, held in turn, and no ring sets out. Pure state on the host's clock: the app feeds it, the
//! view paints it.

use confu_widgets::dots::Font;
use confu_widgets::strings::Text;
use confu_widgets::tokens::Motion;

/// Columns a second a line scrolls by.
pub const SPEED: f64 = 24.0;
/// The rest after a message before the idle lines take over, and after an
/// idle line before the next, in milliseconds.
const AFTER_MESSAGE_MS: f64 = 500.0;
const AFTER_IDLE_MS: f64 = 360.0;
/// How far a press slides for one step of the history, in the window's
/// pixels, whatever the zoom; and how much more sideways than up or down
/// it must go to count as a slide.
pub const SLIDE_STEP: f32 = 48.0;
const SIDEWAYS: f32 = 1.5;
/// How long a kick's ring of light lives, in milliseconds.
pub const PULSE_MS: f64 = 240.0;
/// How much a kick swells the grille at its height, a part of its size.
const SWELL: f32 = 0.014;
/// With motion reduced, how long each piece of a message holds still, in
/// milliseconds…
pub const MESSAGE_HOLD_MS: f64 = 3000.0;
/// …and each piece of an idle line.
pub const IDLE_HOLD_MS: f64 = 2400.0;

/// What the dot display says in turn while the music rests.
pub const IDLE: [Text; 8] = [
    Text::LetsMakeSomeMusic,
    Text::ToMakeMusic,
    Text::SlideLeftToUndo,
    Text::WritePlayErase,
    Text::SlideRightToRedo,
    Text::FollowTheGroove,
    Text::RockThisPlace,
    Text::ALittleNoise,
];

/// What the device says when it comes home with the music stopped.
pub const STOPPED: [Text; 8] = [
    Text::HelloFriend,
    Text::LetsCook,
    Text::ReadyWhenYouAre,
    Text::WhatShallWePlay,
    Text::GoodToSeeYou,
    Text::WarmUp,
    Text::FreshPage,
    Text::IDareYou,
];

/// What the device says when it comes home with the music playing.
pub const PLAYING: [Text; 8] = [
    Text::IFeelYou,
    Text::Harder,
    Text::ThatsTheGroove,
    Text::KeepItRolling,
    Text::NowWereCooking,
    Text::FeelThatBass,
    Text::DontStopNow,
    Text::RideTheBeat,
];

/// A line on the display since `at`.
struct Line {
    text: String,
    /// The dot columns it shows in turn: the whole line going by, or,
    /// held still, the pieces of it that fit.
    parts: Vec<Vec<u8>>,
    at: f64,
    /// An idle line, which no status reads out.
    idle: bool,
}

/// The dot display's state.
pub struct Speaker {
    font: Font,
    /// Holes across.
    width: usize,
    line: Option<Line>,
    /// When the next idle line starts, while the music rests.
    resume: Option<f64>,
    /// The next idle line's place in [`IDLE`].
    next: usize,
    /// When the last kick's ring set out.
    pulse: Option<f64>,
    /// The rings set out so far.
    pulses: u64,
    /// Motion is reduced: lines hold still and no ring sets out.
    still: bool,
}

impl Speaker {
    /// The letters it spells with.
    pub fn font(&self) -> &Font {
        &self.font
    }

    /// A display `width` holes across, spelling in `font`, silent until
    /// its first tick.
    pub fn new(font: Font, width: usize) -> Self {
        Self {
            font,
            width,
            line: None,
            resume: None,
            next: 0,
            pulse: None,
            pulses: 0,
            still: false,
        }
    }

    /// Reduces motion, or lets it move again, from `now`: a line still
    /// showing starts over in the new way, and a ring going out stops.
    pub fn hold_still(&mut self, still: bool, now: f64) {
        if still == self.still {
            return;
        }
        let showing = self.shows(now).is_some();
        self.still = still;
        self.pulse = None;
        self.restart(showing, now);
    }

    /// Makes the display `width` holes across from `now`: a line still
    /// showing starts over at the new width.
    pub fn fit(&mut self, width: usize, now: f64) {
        if width == self.width {
            return;
        }
        let showing = self.shows(now).is_some();
        self.width = width;
        self.restart(showing, now);
    }

    /// Starts the line over from `now` if it was `showing`, else drops it.
    fn restart(&mut self, showing: bool, now: f64) {
        let line = self.line.take().filter(|_| showing);
        if let Some(line) = line {
            let line = self.line(&line.text, now, line.idle);
            let rest = if line.idle {
                AFTER_IDLE_MS
            } else {
                AFTER_MESSAGE_MS
            };
            self.resume = Some(now + self.across_ms(&line) + rest);
            self.line = Some(line);
        }
    }

    /// A kick at `now`: a ring of light sets out, over any still going;
    /// none while motion is reduced.
    pub fn pulse(&mut self, now: f64) {
        if self.still {
            return;
        }
        self.pulse = Some(now);
        self.pulses += 1;
    }

    /// How far through its life the ring is at `now`, from 0 to 1; none
    /// once it has faded.
    pub fn ring(&self, now: f64) -> Option<f32> {
        let age = (now - self.pulse?) / PULSE_MS;
        (0.0..1.0).contains(&age).then_some(age as f32)
    }

    /// The grille's size at `now`, a part of its rest size: a kick swells
    /// it by [`SWELL`] and back over `motion`'s pulse, quick out and slow
    /// home; 1 while none does. It ends within the ring, so the ring's
    /// wake paints it.
    pub fn swell(&self, now: f64, motion: &Motion) -> f32 {
        let Some(at) = self.pulse else {
            return 1.0;
        };
        let t = ((now - at) / (1000.0 * f64::from(motion.pulse))) as f32;
        if !(0.0..1.0).contains(&t) {
            return 1.0;
        }
        let out = motion.ease_decay.at(t);
        1.0 + SWELL * (1.0 - (2.0 * out - 1.0).abs())
    }

    /// The rings set out so far.
    pub fn pulses(&self) -> u64 {
        self.pulses
    }

    /// Says `text` from `now`: it scrolls across once, or its pieces hold
    /// in turn, and the idle lines wait for it to finish.
    pub fn say(&mut self, text: &str, now: f64) {
        let line = self.line(text, now, false);
        self.resume = Some(now + self.across_ms(&line) + AFTER_MESSAGE_MS);
        self.line = Some(line);
    }

    /// Brings it to `now`. While the music rests (`idle`), the next idle
    /// line starts once the last line has gone by and rested; while it
    /// plays, an idle line goes dark and none follows.
    pub fn tick(&mut self, now: f64, idle: bool) {
        if !idle {
            self.resume = None;
            if self.line.as_ref().is_some_and(|l| l.idle) {
                self.line = None;
            }
            return;
        }
        if now < *self.resume.get_or_insert(now) {
            return;
        }
        let text = IDLE[self.next % IDLE.len()].name();
        self.next += 1;
        let line = self.line(text, now, true);
        self.resume = Some(now + self.across_ms(&line) + AFTER_IDLE_MS);
        self.line = Some(line);
    }

    /// The line's dot columns at `now`, and the hole its first stands
    /// over: none once it has gone by.
    pub fn shows(&self, now: f64) -> Option<(&[u8], i64)> {
        let line = self.line.as_ref()?;
        if self.still {
            let part = line.parts.get(Self::held(line, now))?;
            return Some((part, (self.width.saturating_sub(part.len()) / 2) as i64));
        }
        let columns = line.parts.first()?;
        let start = self.width as i64 - Self::stepped(line, now) as i64;
        (start + columns.len() as i64 > 0).then_some((columns, start))
    }

    /// The message going by at `now`, for a status to read out; never an
    /// idle line.
    pub fn status(&self, now: f64) -> Option<&str> {
        let line = self.line.as_ref().filter(|l| !l.idle)?;
        self.shows(now).map(|_| line.text.as_str())
    }

    /// Milliseconds from `now` until what it shows changes: at once while
    /// a ring spreads, the next step while a line goes by or the next
    /// piece while one holds, else the next idle line; none while nothing
    /// will change.
    pub fn wake(&self, now: f64) -> Option<f64> {
        if self.ring(now).is_some() {
            return Some(0.0);
        }
        let step = (self.line.as_ref())
            .filter(|_| self.shows(now).is_some())
            .map(|line| {
                let period = if self.still {
                    Self::hold(line)
                } else {
                    1000.0 / SPEED
                };
                let steps = (now - line.at).max(0.0) / period;
                (steps.floor() + 1.0 - steps) * period
            });
        let resume = self.resume.map(|at| (at - now).max(0.0));
        step.into_iter().chain(resume).min_by(f64::total_cmp)
    }

    fn line(&self, text: &str, at: f64, idle: bool) -> Line {
        let parts = if self.still {
            self.pieces(text)
        } else {
            vec![self.font.columns(text)]
        };
        Line {
            text: text.to_owned(),
            parts,
            at,
            idle,
        }
    }

    /// `text` in pieces the display holds whole: words together while
    /// they fit, and a word too long alone cut where it must be.
    fn pieces(&self, text: &str) -> Vec<Vec<u8>> {
        let fits = |piece: &str| self.font.columns(piece).len() <= self.width;
        let mut pieces = Vec::new();
        let mut piece = String::new();
        for word in text.split_whitespace() {
            let joined = if piece.is_empty() {
                word.to_owned()
            } else {
                format!("{piece} {word}")
            };
            if fits(&joined) {
                piece = joined;
                continue;
            }
            if !piece.is_empty() {
                pieces.push(std::mem::take(&mut piece));
            }
            for c in word.chars() {
                piece.push(c);
                if !fits(&piece) && piece.chars().nth(1).is_some() {
                    piece.pop();
                    pieces.push(std::mem::replace(&mut piece, c.to_string()));
                }
            }
        }
        if !piece.is_empty() || pieces.is_empty() {
            pieces.push(piece);
        }
        pieces.iter().map(|p| self.font.columns(p)).collect()
    }

    /// How long `line` takes to go by, or to hold each piece in turn, in
    /// milliseconds.
    fn across_ms(&self, line: &Line) -> f64 {
        if self.still {
            return line.parts.len() as f64 * Self::hold(line);
        }
        let columns = line.parts.first().map_or(0, Vec::len);
        (self.width + columns) as f64 * 1000.0 / SPEED
    }

    /// How long each piece of `line` holds still, in milliseconds.
    fn hold(line: &Line) -> f64 {
        if line.idle {
            IDLE_HOLD_MS
        } else {
            MESSAGE_HOLD_MS
        }
    }

    /// The piece of `line` holding still at `now`.
    fn held(line: &Line, now: f64) -> usize {
        ((now - line.at).max(0.0) / Self::hold(line)) as usize
    }

    /// Whole columns `line` has moved by `now`.
    fn stepped(line: &Line, now: f64) -> u64 {
        ((now - line.at).max(0.0) * SPEED / 1000.0) as u64
    }
}

/// Lines dealt in a shuffled order: each once a round, never the same
/// twice running. The host's clock stirs each shuffle, so every visit
/// hears its own order.
pub struct Deck {
    order: Vec<Text>,
    dealt: usize,
    last: Option<Text>,
    state: u64,
}

impl Deck {
    /// A deck of `lines`, shuffled when first dealt.
    pub fn new(lines: &[Text]) -> Self {
        Self {
            order: lines.to_vec(),
            dealt: lines.len(),
            last: None,
            state: 0,
        }
    }

    /// The next line, dealt at `now`.
    ///
    /// # Panics
    ///
    /// If the deck is empty.
    pub fn deal(&mut self, now: f64) -> Text {
        if self.dealt >= self.order.len() {
            self.state ^= now.to_bits();
            // Fisher and Yates: every order as likely as the next.
            for i in (1..self.order.len()).rev() {
                let j = (mix(&mut self.state) % (i as u64 + 1)) as usize;
                self.order.swap(i, j);
            }
            let end = self.order.len() - 1;
            if end > 0 && self.last == Some(self.order[0]) {
                self.order.swap(0, end);
            }
            self.dealt = 0;
        }
        let line = self.order[self.dealt];
        self.dealt += 1;
        self.last = Some(line);
        line
    }
}

/// The next of a stream of well-mixed numbers (Steele, Lea and Flood's
/// split mix).
fn mix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A press sliding along the display: each [`SLIDE_STEP`] left is one
/// undo, each right one redo, taken as it moves. Up and down, or too
/// short, it is no slide.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slide {
    steps: i32,
    sliding: bool,
}

impl Slide {
    /// The steps to take now the press has moved `dx`, `dy` window pixels
    /// from where it landed: below zero undoes, above redoes.
    pub fn to(&mut self, dx: f32, dy: f32) -> i32 {
        if !self.sliding {
            if dx.abs() < SLIDE_STEP || dx.abs() < SIDEWAYS * dy.abs() {
                return 0;
            }
            self.sliding = true;
        }
        let steps = (dx / SLIDE_STEP).trunc() as i32;
        let by = steps - self.steps;
        self.steps = steps;
        by
    }

    /// The steps that take back what it did.
    pub fn back(&mut self) -> i32 {
        -core::mem::take(&mut self.steps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_widgets::tokens::{STUDIO, Tokens};

    fn speaker() -> Speaker {
        Speaker::new(Font::built_in().expect("the dot font"), 78)
    }

    #[test]
    fn every_line_the_display_says_is_in_its_font() {
        let font = Font::built_in().expect("the dot font");
        let lines = (IDLE.iter().chain(&STOPPED).chain(&PLAYING))
            .map(|t| t.name().to_owned())
            .chain([Text::PlayAt.with(240), Text::StopAt.with(40)]);
        for line in lines {
            let missing: String = (line.to_uppercase().chars())
                .filter(|&c| !font.has(c))
                .collect();
            assert!(missing.is_empty(), "{line:?} spells {missing:?} as '?'");
        }
    }

    #[test]
    fn a_message_goes_by_once_a_column_at_a_time() {
        let mut s = speaker();
        s.say("Hi", 1000.0);
        let (dots, start) = s.shows(1000.0).expect("it shows");
        assert_eq!((dots.len(), start), (11, 78), "off the right edge");
        assert_eq!(
            s.shows(2000.0).map(|d| d.1),
            Some(54),
            "24 columns a second"
        );
        assert_eq!(s.status(1000.0), Some("Hi"));
        assert!((s.wake(1000.0).expect("it moves") - 1000.0 / 24.0).abs() < 1e-9);
        assert!((s.wake(1010.0).expect("it moves") - (1000.0 / 24.0 - 10.0)).abs() < 1e-9);
        // Gone once its last column passes the left edge.
        let gone = 1000.0 + (78.0 + 11.0) * 1000.0 / 24.0;
        assert!(s.shows(gone - 1.0).is_some());
        assert_eq!(s.shows(gone), None);
        assert_eq!(s.status(gone), None, "nothing left to read out");
    }

    #[test]
    fn a_kick_rings_out_for_a_quarter_second_and_a_new_one_starts_over() {
        let mut s = speaker();
        assert_eq!((s.ring(0.0), s.wake(0.0), s.pulses()), (None, None, 0));
        s.pulse(1000.0);
        assert_eq!(s.ring(1000.0), Some(0.0));
        assert_eq!(s.ring(1120.0), Some(0.5));
        assert_eq!(s.wake(1120.0), Some(0.0), "every frame while it spreads");
        s.pulse(1200.0);
        assert_eq!(s.ring(1300.0), Some(100.0 / 240.0), "the new one");
        assert_eq!(s.ring(1200.0 + PULSE_MS), None, "faded");
        assert_eq!(s.wake(1200.0 + PULSE_MS), None);
        assert_eq!(s.pulses(), 2);
    }

    #[test]
    fn a_kick_swells_the_grille_and_lets_it_back_within_the_ring() {
        let motion = Tokens::built_in(STUDIO).expect("tokens").motion;
        let life = 1000.0 * f64::from(motion.pulse);
        assert!(life < PULSE_MS, "the ring's wake paints the whole swell");
        let mut s = speaker();
        assert_eq!(s.swell(0.0, &motion), 1.0);
        s.pulse(1000.0);
        let swell = |at: f64| s.swell(1000.0 + at, &motion);
        let peak = (0..=100)
            .map(|i| swell(life * f64::from(i) / 100.0))
            .fold(1.0, f32::max);
        assert!((peak - (1.0 + SWELL)).abs() < 1e-3, "{peak}");
        assert!(
            swell(life / 4.0) > swell(life * 3.0 / 4.0),
            "quick out, slow home"
        );
        assert_eq!(swell(life), 1.0);
        s.hold_still(true, 2000.0);
        s.pulse(2000.0);
        assert_eq!(s.swell(2050.0, &motion), 1.0, "still");
    }

    #[test]
    fn with_motion_reduced_a_line_holds_still_in_centred_pieces_that_fit() {
        let font = Font::built_in().expect("the dot font");
        let mut s = speaker();
        s.hold_still(true, 0.0);
        s.say("Play 122", 1000.0);
        let play = font.columns("Play 122");
        assert_eq!(s.shows(1000.0), Some((&play[..], (78 - 47) / 2)), "centred");
        assert_eq!(s.shows(3999.0), s.shows(1000.0), "and still");
        assert_eq!(s.status(3999.0), Some("Play 122"));
        assert_eq!(
            s.wake(1000.0),
            Some(MESSAGE_HOLD_MS),
            "nothing until it ends"
        );
        assert_eq!((s.shows(4000.0), s.status(4000.0)), (None, None));
        assert_eq!(s.wake(4000.0), Some(500.0), "then the rest");
        // Words go together while they fit, a word too long is cut.
        let pieces = |s: &Speaker, at: f64, n: usize| -> Vec<Vec<u8>> {
            (0..n)
                .map(|k| {
                    s.shows(at + k as f64 * MESSAGE_HOLD_MS)
                        .map(|d| d.0.to_vec())
                })
                .collect::<Option<_>>()
                .expect("each piece shows")
        };
        s.say("Let's make some music", 5000.0);
        let fit = ["Let's make", "some music"].map(|t| font.columns(t));
        assert_eq!(pieces(&s, 5000.0, 2), fit);
        assert_eq!(s.shows(5000.0 + 2.0 * MESSAGE_HOLD_MS), None);
        s.say("ABCDEFGHIJKLMNOPQ", 20_000.0);
        let cut = ["ABCDEFGHIJKLM", "NOPQ"].map(|t| font.columns(t));
        assert_eq!(pieces(&s, 20_000.0, 2), cut);
        assert_eq!(
            s.shows(20_000.0).map(|d| d.1),
            Some(0),
            "13 letters fill it"
        );
        // An idle line holds each piece for less.
        let mut s = speaker();
        s.hold_still(true, 0.0);
        s.tick(0.0, true);
        assert_eq!(s.shows(IDLE_HOLD_MS).map(|d| d.0), Some(&fit[1][..]));
        assert_eq!(s.shows(2.0 * IDLE_HOLD_MS), None);
        // No ring sets out.
        s.pulse(100.0);
        assert_eq!((s.ring(100.0), s.pulses()), (None, 0));
        assert_eq!(s.wake(100.0), Some(IDLE_HOLD_MS - 100.0));
    }

    #[test]
    fn reducing_motion_starts_a_showing_line_over_and_stops_a_ring() {
        let font = Font::built_in().expect("the dot font");
        let mut s = speaker();
        s.say("Hi", 0.0);
        s.pulse(10.0);
        s.hold_still(true, 100.0);
        assert_eq!(
            s.shows(100.0),
            Some((&font.columns("Hi")[..], (78 - 11) / 2))
        );
        assert_eq!(s.ring(100.0), None);
        assert_eq!(s.shows(100.0 + MESSAGE_HOLD_MS), None, "held from then");
        s.hold_still(false, 200.0);
        assert_eq!(
            s.shows(200.0).map(|d| d.1),
            Some(78),
            "back off the right edge"
        );
        // A line gone by stays gone.
        let gone = 200.0 + (78.0 + 11.0) * 1000.0 / 24.0;
        s.hold_still(true, gone);
        assert_eq!(s.shows(gone), None);
    }

    #[test]
    fn idle_lines_follow_while_the_music_rests() {
        let mut s = speaker();
        s.tick(0.0, true);
        let first = s.shows(0.0).expect("an idle line at once");
        assert_eq!(first.0, Font::built_in().unwrap().columns(IDLE[0].name()));
        assert_eq!(s.status(0.0), None, "an idle line is not read out");
        s.say("Stop 120", 100.0);
        let gone = 100.0 + (78.0 + 47.0) * 1000.0 / 24.0;
        assert!((s.wake(gone).expect("it waits") - 500.0).abs() < 1e-9);
        s.tick(gone + 499.0, true);
        assert_eq!(s.shows(gone + 499.0), None, "resting");
        s.tick(gone + 500.0, true);
        assert_eq!(s.status(gone + 500.0), None);
        let second = s.shows(gone + 500.0).expect("the next idle line");
        assert_eq!(second.0, Font::built_in().unwrap().columns(IDLE[1].name()));
    }

    #[test]
    fn playing_darkens_the_idle_lines_but_not_a_message() {
        let mut s = speaker();
        s.tick(0.0, true);
        s.tick(10.0, false);
        assert_eq!(s.shows(10.0), None);
        assert_eq!(s.wake(10.0), None, "nothing to wake for");
        s.say("Play 120", 20.0);
        s.tick(30.0, false);
        assert_eq!(s.status(30.0), Some("Play 120"));
        let gone = 20.0 + (78.0 + 47.0) * 1000.0 / 24.0;
        s.tick(gone, false);
        assert_eq!((s.shows(gone), s.wake(gone)), (None, None), "then rests");
    }

    #[test]
    fn a_deck_deals_each_line_once_a_round_never_twice_running() {
        let mut deck = Deck::new(&STOPPED);
        let mut last = None;
        let mut rounds = Vec::new();
        for round in 0..6 {
            let mut dealt: Vec<Text> = (0..STOPPED.len())
                .map(|k| deck.deal((round * 100 + k) as f64 * 16.7))
                .collect();
            for &line in &dealt {
                assert_ne!(Some(line), last, "twice running");
                last = Some(line);
            }
            rounds.push(dealt.clone());
            dealt.sort_by_key(|t| STOPPED.iter().position(|s| s == t));
            assert_eq!(dealt, STOPPED, "each once in round {round}");
        }
        assert!(rounds.windows(2).any(|w| w[0] != w[1]), "shuffled anew");
        // The same clock deals the same; another clock, another order.
        let first = |at: f64| Deck::new(&STOPPED).deal(at);
        assert_eq!(first(1234.5), first(1234.5));
        let firsts: Vec<Text> = (0..8).map(|k| first(f64::from(k) * 977.0)).collect();
        assert!(
            firsts.windows(2).any(|w| w[0] != w[1]),
            "the clock stirs it"
        );
    }

    #[test]
    fn a_slide_steps_the_history_once_it_goes_sideways() {
        let mut slide = Slide::default();
        assert_eq!(slide.to(-40.0, 0.0), 0, "too short");
        assert_eq!(slide.to(-50.0, 40.0), 0, "too steep");
        assert_eq!(slide.to(-50.0, 30.0), -1, "one undo");
        assert_eq!(slide.to(-60.0, 80.0), 0, "a slide stays one");
        assert_eq!(slide.to(-100.0, 0.0), -1, "and another");
        assert_eq!(slide.to(10.0, 0.0), 2, "back is redo");
        assert_eq!(slide.to(50.0, 0.0), 1);
    }
}
