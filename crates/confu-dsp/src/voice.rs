//! Voice allocation shared by the instruments (the synth now, the sampler
//! next): which voice a note gets, and a click-free steal.
//!
//! A note-on takes, in order:
//! 1. the voice already sounding that pitch (it retriggers from where its
//!    envelope is, so a repeated note never doubles up);
//! 2. a free voice;
//! 3. the quietest voice in its release (the least audible cut: a level
//!    beats age, which only guesses at it);
//! 4. the oldest held voice, sparing the lowest and the highest held
//!    notes, the bass and the melody of a chord, while three or more are
//!    held.
//!
//! Taking a sounding voice (3 or 4) *steals* it: the old note fades out over
//! [`STEAL_MS`] and the new one starts on the next sample after the fade, from
//! a reset voice, so a full chord never clicks or bends the old note's pitch.
//! Everything counts samples from integer state, so renders stay
//! bit-identical at any block size.
//!
//! Under overload the engine caps the voices ([`Voices::set_limit`]): release
//! tails past the cap fade out, quietest first, and a note past it steals.
//! Held notes are never cut to meet the cap.

/// How long a stolen voice fades out before its new note starts.
pub const STEAL_MS: f32 = 3.0;

/// One sample of a voice's steal fade, from [`Voices::fade`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fade {
    /// Scale the voice's output by this gain (1.0 when it isn't fading).
    Gain(f32),
    /// The fade has ended: start this note, `(pitch, velocity)`, from a
    /// reset voice on the next sample.
    Start(f32, f32),
    /// The fade has ended with no note to start (its key was let go, or the
    /// voice was shed): silence the voice.
    Stop,
}

/// What [`Voices::note_on`] decided for a voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// Start the note on this voice now, from a reset voice.
    Fresh(usize),
    /// The voice already plays this pitch: retrigger its envelopes now and
    /// keep its oscillators running.
    Retrigger(usize),
    /// The voice is fading out for a steal; [`Voices::fade`] starts the
    /// note when the fade ends.
    Stealing(usize),
}

/// Allocation state for `N` voices. The instrument owns the sound; this
/// owns who plays what, and the steal fades.
#[derive(Clone, Copy, Debug)]
pub struct Voices<const N: usize> {
    pitch: [f32; N],
    held: [bool; N],
    age: [u32; N],
    clock: u32,
    /// Samples left in a steal fade (0: none).
    fade: [u32; N],
    fade_len: u32,
    /// The note waiting for a stolen voice: `(pitch, velocity)`.
    pending: [Option<(f32, f32)>; N],
    /// Free voices are taken least recently used first, instead of lowest
    /// index first, so a voice's release tail rings as long as it can.
    round_robin: bool,
    /// Voices a note may sound on (`N` unless shedding).
    limit: usize,
}

impl<const N: usize> Default for Voices<N> {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl<const N: usize> Voices<N> {
    /// No notes, steal fades sized for `sample_rate`.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            pitch: [0.0; N],
            held: [false; N],
            age: [0; N],
            clock: 0,
            fade: [0; N],
            fade_len: Self::fade_len(sample_rate),
            pending: [None; N],
            round_robin: false,
            limit: N,
        }
    }

    /// Takes free voices least recently used first (see the field).
    pub fn set_round_robin(&mut self, on: bool) {
        self.round_robin = on;
    }

    fn fade_len(sample_rate: f32) -> u32 {
        ((sample_rate * STEAL_MS / 1000.0) as u32).max(1)
    }

    /// Resizes the steal fade for `sample_rate`.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.fade_len = Self::fade_len(sample_rate);
    }

    /// Forgets every note (the voices are reset by the caller).
    pub fn reset(&mut self) {
        let (rate, round_robin, limit) = (self.fade_len, self.round_robin, self.limit);
        *self = Self {
            fade_len: rate,
            round_robin,
            limit,
            ..Self::new(48_000.0)
        };
    }

    /// Caps the voices sounding at `limit` (1 to `N`; `N` lifts the cap).
    /// Release tails past it fade out now, quietest first; held notes stay,
    /// and a note-on past the cap steals. `active(i)` and `level(i)` are as
    /// for [`Voices::note_on`].
    pub fn set_limit(
        &mut self,
        limit: usize,
        active: impl Fn(usize) -> bool,
        level: impl Fn(usize) -> f32,
    ) {
        self.limit = limit.clamp(1, N);
        let mut sounding = self.sounding(&active);
        while sounding > self.limit {
            let Some(i) = (0..N)
                .filter(|&i| active(i) && !self.held[i] && self.fade[i] == 0)
                .min_by(|&a, &b| level(a).total_cmp(&level(b)))
            else {
                break;
            };
            self.fade[i] = self.fade_len;
            self.pending[i] = None;
            sounding -= 1;
        }
    }

    /// The cap set by [`Voices::set_limit`].
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// The pitch voice `i` plays (or will play, after a steal).
    pub fn pitch(&self, i: usize) -> f32 {
        self.pending[i].map_or(self.pitch[i], |(p, _)| p)
    }

    /// Whether voice `i`'s key is down.
    pub fn held(&self, i: usize) -> bool {
        self.held[i]
    }

    /// Picks a voice for a note. `active(i)` says whether voice `i` still
    /// sounds; `level(i)` is its envelope level (to find the quietest
    /// release).
    pub fn note_on(
        &mut self,
        pitch: f32,
        velocity: f32,
        active: impl Fn(usize) -> bool,
        level: impl Fn(usize) -> f32,
    ) -> Start {
        self.clock = self.clock.wrapping_add(1);
        let busy: [bool; N] = core::array::from_fn(|i| active(i) || self.fade[i] > 0);
        let busy = |i: usize| busy[i];
        let room = (0..N).filter(|&i| busy(i)).count() < self.limit;
        let start = if let Some(i) =
            (0..N).find(|&i| active(i) && self.fade[i] == 0 && self.pitch[i] == pitch)
        {
            Start::Retrigger(i)
        } else if let Some(i) = if !room {
            None
        } else if self.round_robin {
            let clock = self.clock;
            (0..N)
                .filter(|&i| !busy(i))
                .max_by_key(|&i| (clock.wrapping_sub(self.age[i]), core::cmp::Reverse(i)))
        } else {
            (0..N).find(|&i| !busy(i))
        } {
            Start::Fresh(i)
        } else {
            // Only sounding voices: under a cap, free ones stay free.
            let releasing = (0..N).filter(|&i| busy(i) && !self.held[i] && self.fade[i] == 0);
            let i = releasing
                .min_by(|&a, &b| level(a).total_cmp(&level(b)))
                .unwrap_or_else(|| self.oldest_unprotected(busy));
            if self.fade[i] == 0 {
                self.fade[i] = self.fade_len;
            }
            self.pending[i] = Some((pitch, velocity));
            Start::Stealing(i)
        };
        let i = match start {
            Start::Fresh(i) | Start::Retrigger(i) | Start::Stealing(i) => i,
        };
        if !matches!(start, Start::Stealing(_)) {
            self.pitch[i] = pitch;
            self.pending[i] = None;
        }
        self.held[i] = true;
        self.age[i] = self.clock;
        start
    }

    /// The oldest voice, sparing the lowest and highest held pitches while
    /// at least three voices are held.
    fn oldest_unprotected(&self, busy: impl Fn(usize) -> bool) -> usize {
        let held = || (0..N).filter(|&i| self.held[i]);
        let by_pitch = |&a: &usize, &b: &usize| self.pitch(a).total_cmp(&self.pitch(b));
        let (low, high) = if held().count() >= 3 {
            (held().min_by(by_pitch), held().max_by(by_pitch))
        } else {
            (None, None)
        };
        let clock = self.clock;
        (0..N)
            .filter(|&i| busy(i) && Some(i) != low && Some(i) != high)
            .max_by_key(|&i| clock.wrapping_sub(self.age[i]))
            .unwrap_or(0)
    }

    /// Voices sounding: `active(i)` says whether voice `i` still sounds; a
    /// voice fading for a steal counts.
    pub fn sounding(&self, active: impl Fn(usize) -> bool) -> usize {
        (0..N).filter(|&i| active(i) || self.fade[i] > 0).count()
    }

    /// Releases every voice holding `pitch`; calls `release(i)` for each
    /// sounding one. A note released while its steal still fades never
    /// starts.
    pub fn note_off(&mut self, pitch: f32, mut release: impl FnMut(usize)) {
        for i in 0..N {
            if !self.held[i] {
                continue;
            }
            if let Some((p, _)) = self.pending[i] {
                if p == pitch {
                    self.pending[i] = None;
                    self.held[i] = false;
                }
            } else if self.pitch[i] == pitch {
                self.held[i] = false;
                release(i);
            }
        }
    }

    /// Releases everything; calls `release(i)` for each voice.
    pub fn all_off(&mut self, mut release: impl FnMut(usize)) {
        for i in 0..N {
            self.held[i] = false;
            self.pending[i] = None;
            release(i);
        }
    }

    /// One sample of voice `i`'s steal fade (see [`Fade`]);
    /// `Fade::Gain(1.0)` when the voice isn't fading.
    pub fn fade(&mut self, i: usize) -> Fade {
        let left = self.fade[i];
        if left == 0 {
            return Fade::Gain(1.0);
        }
        self.fade[i] = left - 1;
        if left > 1 {
            return Fade::Gain((left - 1) as f32 / self.fade_len as f32);
        }
        match self.pending[i].take() {
            Some((pitch, velocity)) => {
                self.pitch[i] = pitch;
                Fade::Start(pitch, velocity)
            }
            None => Fade::Stop,
        }
    }

    /// Whether voice `i` is fading out for a steal.
    pub fn stealing(&self, i: usize) -> bool {
        self.fade[i] > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_pitch_retriggers_its_own_voice() {
        let mut v = Voices::<4>::new(48_000.0);
        assert_eq!(v.note_on(60.0, 1.0, |_| false, |_| 0.0), Start::Fresh(0));
        assert_eq!(
            v.note_on(60.0, 1.0, |i| i == 0, |_| 1.0),
            Start::Retrigger(0)
        );
        assert_eq!(v.note_on(62.0, 1.0, |i| i == 0, |_| 1.0), Start::Fresh(1));
    }

    #[test]
    fn a_full_chord_steals_the_quietest_release_then_the_oldest() {
        let mut v = Voices::<2>::new(48_000.0);
        v.note_on(60.0, 1.0, |_| false, |_| 0.0);
        v.note_on(62.0, 1.0, |i| i == 0, |_| 1.0);
        // Both held: the oldest (voice 0) goes.
        assert_eq!(v.note_on(64.0, 1.0, |_| true, |_| 1.0), Start::Stealing(0));
        // Voice 1 released: it is the quietest release.
        v.note_off(62.0, |_| {});
        let mut w = v;
        assert_eq!(w.note_on(65.0, 1.0, |_| true, |_| 0.5), Start::Stealing(1));
    }

    #[test]
    fn a_held_steal_spares_the_lowest_and_highest_notes() {
        let mut v = Voices::<4>::new(48_000.0);
        // Bass first, melody last, two inner notes between.
        for (k, pitch) in [36.0, 60.0, 64.0, 84.0].into_iter().enumerate() {
            v.note_on(pitch, 1.0, |i| i < k, |_| 1.0);
        }
        // The oldest is the bass: the oldest inner note goes instead.
        assert_eq!(v.note_on(67.0, 1.0, |_| true, |_| 1.0), Start::Stealing(1));
        // With two held, nothing is spared: the oldest goes.
        let mut w = Voices::<2>::new(48_000.0);
        w.note_on(36.0, 1.0, |_| false, |_| 0.0);
        w.note_on(84.0, 1.0, |i| i == 0, |_| 1.0);
        assert_eq!(w.note_on(60.0, 1.0, |_| true, |_| 1.0), Start::Stealing(0));
    }

    #[test]
    fn a_steal_fades_out_then_starts_the_new_note() {
        let mut v = Voices::<1>::new(48_000.0);
        v.note_on(60.0, 1.0, |_| false, |_| 0.0);
        assert_eq!(v.note_on(67.0, 0.5, |_| true, |_| 1.0), Start::Stealing(0));
        assert_eq!(v.pitch(0), 67.0);
        let len = (48_000.0 * STEAL_MS / 1000.0) as usize;
        let mut last = 1.0;
        for _ in 0..len - 1 {
            let Fade::Gain(g) = v.fade(0) else {
                panic!("ended early")
            };
            assert!(g < last, "falls every sample");
            last = g;
        }
        assert_eq!(v.fade(0), Fade::Start(67.0, 0.5));
        assert_eq!(v.fade(0), Fade::Gain(1.0));
        assert!(!v.stealing(0));
    }

    #[test]
    fn a_note_released_during_its_steal_never_starts() {
        let mut v = Voices::<1>::new(48_000.0);
        v.note_on(60.0, 1.0, |_| false, |_| 0.0);
        v.note_on(67.0, 1.0, |_| true, |_| 1.0);
        let mut released = false;
        v.note_off(67.0, |_| released = true);
        assert!(!released, "the old note is already fading");
        let ends: std::vec::Vec<_> = (0..1000)
            .map(|_| v.fade(0))
            .filter(|f| !matches!(f, Fade::Gain(_)))
            .collect();
        // The old note is silenced too, rather than coming back unheld.
        assert_eq!(ends, [Fade::Stop]);
    }

    #[test]
    fn a_cap_fades_the_quietest_tails_and_keeps_held_notes() {
        let mut v = Voices::<4>::new(48_000.0);
        for (k, pitch) in [60.0, 62.0, 64.0, 65.0].into_iter().enumerate() {
            v.note_on(pitch, 1.0, |i| i < k, |_| 1.0);
        }
        v.note_off(60.0, |_| {});
        v.note_off(62.0, |_| {});
        let level = |i: usize| [0.5, 0.2, 1.0, 1.0][i];
        v.set_limit(2, |_| true, level);
        assert_eq!(v.limit(), 2);
        assert!(v.stealing(0) && v.stealing(1), "both tails fade");
        assert!(!v.stealing(2) && !v.stealing(3), "held notes stay");
        // A cap of one cannot cut held notes: they play on.
        let mut w = Voices::<4>::new(48_000.0);
        w.note_on(60.0, 1.0, |_| false, |_| 0.0);
        w.note_on(62.0, 1.0, |i| i == 0, |_| 1.0);
        w.set_limit(1, |i| i < 2, |_| 1.0);
        assert!(!w.stealing(0) && !w.stealing(1));
        assert_eq!(w.sounding(|i| i < 2), 2);
    }

    #[test]
    fn a_note_past_the_cap_steals_instead_of_taking_a_free_voice() {
        let mut v = Voices::<4>::new(48_000.0);
        v.set_limit(2, |_| false, |_| 0.0);
        v.note_on(60.0, 1.0, |_| false, |_| 0.0);
        v.note_on(62.0, 1.0, |i| i == 0, |_| 1.0);
        assert_eq!(v.note_on(64.0, 1.0, |i| i < 2, |_| 1.0), Start::Stealing(0));
        // Lifted, the free voices are back.
        v.set_limit(4, |i| i < 2, |_| 1.0);
        assert_eq!(v.note_on(65.0, 1.0, |i| i < 2, |_| 1.0), Start::Fresh(2));
        // A reset keeps the cap.
        v.set_limit(1, |_| false, |_| 0.0);
        v.reset();
        assert_eq!(v.limit(), 1);
    }

    #[test]
    fn round_robin_takes_the_least_recently_used_free_voice() {
        let mut v = Voices::<3>::new(48_000.0);
        v.set_round_robin(true);
        v.reset();
        let idle = |_: usize| false;
        let quiet = |_: usize| 0.0;
        // Voices 0, 1, 2 in turn, then 0 again: never the lowest free one.
        let mut order = std::vec::Vec::new();
        for pitch in [0.0, 0.1, 0.2, 0.3, 0.4] {
            if let Start::Fresh(i) = v.note_on(pitch, 1.0, idle, quiet) {
                order.push(i);
            }
            v.note_off(pitch, |_| {});
        }
        assert_eq!(order, [0, 1, 2, 0, 1]);
        // Off (the default), the lowest free voice every time.
        let mut plain = Voices::<3>::new(48_000.0);
        let mut order = std::vec::Vec::new();
        for pitch in [0.0, 0.1, 0.2] {
            if let Start::Fresh(i) = plain.note_on(pitch, 1.0, idle, quiet) {
                order.push(i);
            }
            plain.note_off(pitch, |_| {});
        }
        assert_eq!(order, [0, 0, 0]);
    }
}
