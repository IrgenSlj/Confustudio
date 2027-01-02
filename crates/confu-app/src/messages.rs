//! What the consoles' dot displays say. Each console has a [`Speaker`] of its
//! own, and a message goes to the console in hand, to one of them or to the
//! whole set; an agent sends its lines the same way. A message says what neither the screen nor the console shows
//! already: never a played note, the tempo or what was just taken in hand.
//! While the music rests, the console in hand passes the time with lines of
//! its kind.

use crate::set::{DECKS, Kind};
use crate::speaker::{Deck, Speaker};
use confu_widgets::dots::Font;
use confu_widgets::strings::Text;

/// The consoles a set can have, each by its [id](crate::set::Set::id_at).
pub(crate) const CONSOLES: usize = DECKS as usize + 1;
/// How long news waits for the line before it, in milliseconds: later it
/// would be none.
const WAITS_MS: f64 = 12_000.0;

/// The lines a kind of console knows: how to do things nothing on it tells,
/// and good company.
pub struct Lines {
    /// In turn, while the music rests.
    pub idle: &'static [Text],
    /// Dealt when it comes home with the music stopped.
    pub stopped: &'static [Text],
    /// Dealt when it comes home with the music playing.
    pub playing: &'static [Text],
}

/// GB-1's.
pub const GROOVER: Lines = Lines {
    idle: &[
        Text::LetsMakeSomeMusic,
        Text::HintStepLock,
        Text::ToMakeMusic,
        Text::SlideLeftToUndo,
        Text::WritePlayErase,
        Text::SlideRightToRedo,
        Text::FollowTheGroove,
        Text::HintSceneLock,
        Text::RockThisPlace,
        Text::HintLastBars,
        Text::ALittleNoise,
        Text::HintDefault,
    ],
    stopped: &[
        Text::HelloFriend,
        Text::LetsCook,
        Text::ReadyWhenYouAre,
        Text::WhatShallWePlay,
        Text::GoodToSeeYou,
        Text::WarmUp,
        Text::FreshPage,
        Text::IDareYou,
    ],
    playing: &[
        Text::IFeelYou,
        Text::Harder,
        Text::ThatsTheGroove,
        Text::KeepItRolling,
        Text::NowWereCooking,
        Text::FeelThatBass,
        Text::DontStopNow,
        Text::RideTheBeat,
    ],
};

/// PL-1's.
pub const PLAYER: Lines = Lines {
    idle: &[
        Text::OneHeartbeat,
        Text::HintFlick,
        Text::WhatComesNext,
        Text::HintLoopKeys,
        Text::LetItBreathe,
        Text::HintSearch,
        Text::FollowTheGroove,
        Text::HintLitKey,
    ],
    stopped: &[
        Text::HelloFriend,
        Text::WhichGoesFirst,
        Text::GoodToSeeYou,
        Text::SetTheMood,
        Text::ReadyWhenYouAre,
    ],
    playing: &[
        Text::KeepItRolling,
        Text::WhatComesNext,
        Text::DontStopNow,
        Text::HearTheWayIn,
        Text::RideTheBeat,
    ],
};

/// MX-1's.
pub const MIXER: Lines = Lines {
    idle: &[
        Text::OneBassAtATime,
        Text::HintInput,
        Text::LongOrQuick,
        Text::HintDefault,
        Text::RoomForTheKick,
        Text::LetItBreathe,
    ],
    stopped: &[
        Text::HelloFriend,
        Text::WhoComesInFirst,
        Text::GoodToSeeYou,
        Text::EarsOpen,
    ],
    playing: &[
        Text::SwapTheBass,
        Text::KeepItRolling,
        Text::SmoothAsYouLike,
        Text::DontStopNow,
    ],
};

impl Lines {
    /// Those of a console of `kind`.
    fn of(kind: Kind) -> &'static Self {
        match kind {
            Kind::Groover => &GROOVER,
            Kind::Player => &PLAYER,
            Kind::Mixer => &MIXER,
        }
    }
}

/// Whose displays news is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum To {
    /// Every console's.
    Set,
    /// The one console's, by its id.
    Console(u8),
}

/// News, and when it came.
struct News {
    text: String,
    at: f64,
}

/// One console's display, and the news for it.
struct Voice {
    speaker: Speaker,
    /// What goes by now, if it is news: an answer cuts in on it.
    now: Option<News>,
    /// What waits for the line before it, the oldest first.
    next: Vec<News>,
}

impl Voice {
    /// Says `text` at once. News it cuts off comes again after it.
    fn answer(&mut self, text: &str, now: f64) {
        if let Some(cut) = self.now.take()
            && self.speaker.status(now).is_some()
        {
            self.next.insert(0, cut);
        }
        self.speaker.say(text, now);
    }

    /// Says the next news once nothing goes by; what waited too long is
    /// dropped.
    fn go_on(&mut self, now: f64) {
        self.next.retain(|news| now - news.at < WAITS_MS);
        if self.next.is_empty() || self.speaker.status(now).is_some() {
            return;
        }
        let news = self.next.remove(0);
        self.speaker.say(&news.text, now);
        self.now = Some(news);
    }
}

/// The dot displays of the set.
pub(crate) struct Messages {
    voices: [Voice; CONSOLES],
    /// What each kind of console greets with, stopped and playing.
    greetings: [[Deck; 2]; 3],
    /// The console that answers the hand, by its id, and the kind of the one
    /// in hand.
    front: (u8, Kind),
    /// The consoles whose display is on view.
    shown: [bool; CONSOLES],
}

impl Messages {
    /// Displays `cols` holes across, spelling in `font`.
    pub fn new(font: &Font, cols: usize) -> Self {
        let voice = |_| Voice {
            speaker: Speaker::new(font.clone(), cols),
            now: None,
            next: Vec::new(),
        };
        let decks = |kind| {
            let lines = Lines::of(kind);
            [Deck::new(lines.stopped), Deck::new(lines.playing)]
        };
        Self {
            voices: core::array::from_fn(voice),
            greetings: [Kind::Groover, Kind::Player, Kind::Mixer].map(decks),
            front: (0, Kind::Groover),
            shown: [false; CONSOLES],
        }
    }

    /// Takes the console `id` in hand, with the displays of those `shown` on
    /// view. A narrow mixer has none: the first that is on view answers for
    /// it.
    pub fn face(&mut self, id: u8, kind: Kind, shown: [bool; CONSOLES]) {
        let answers = match shown[usize::from(id)] {
            true => id,
            false => (0..)
                .zip(shown)
                .find(|(_, on)| *on)
                .map_or(id, |(id, _)| id),
        };
        (self.front, self.shown) = ((answers, kind), shown);
    }

    /// Whether the display of the console `id` is on view.
    pub fn shows(&self, id: u8) -> bool {
        self.shown[usize::from(id)]
    }

    fn voice(&mut self) -> &mut Voice {
        &mut self.voices[usize::from(self.front.0)]
    }

    /// Answers the hand with `text`, at once, on the console it is at.
    pub fn say(&mut self, text: &str, now: f64) {
        self.voice().answer(text, now);
    }

    /// Tells `text`, which the hand did not ask for: it waits for the lines
    /// before it.
    pub fn tell(&mut self, to: To, text: &str, now: f64) {
        for (id, voice) in self.voices.iter_mut().enumerate() {
            let known = |news: &News| news.text == text;
            if to == To::Set || to == To::Console(id as u8) {
                if !voice.next.iter().any(known) {
                    let (text, at) = (text.to_owned(), now);
                    voice.next.push(News { text, at });
                }
                voice.go_on(now);
            }
        }
    }

    /// The letters of `text` no display can show.
    pub fn lacks(&self, text: &str) -> String {
        let font = self.in_hand().font();
        text.to_uppercase()
            .chars()
            .filter(|&c| !font.has(c))
            .collect()
    }

    /// Greets from the console in hand, the music `playing` or not.
    pub fn greet(&mut self, playing: bool, now: f64) {
        let deck = &mut self.greetings[self.front.1 as usize][usize::from(playing)];
        let text = deck.deal(now);
        self.say(text.name(), now);
    }

    /// Brings the displays to `now`. While the music rests, the console in
    /// hand passes the time.
    pub fn tick(&mut self, now: f64, rests: bool) {
        let (front, kind) = self.front;
        for (id, voice) in self.voices.iter_mut().enumerate() {
            voice.go_on(now);
            let idles = rests && id == usize::from(front);
            voice.speaker.tick(now, idles.then(|| Lines::of(kind).idle));
        }
    }

    /// Milliseconds from `now` until what one of them shows changes.
    pub fn wake(&self, now: f64) -> Option<f64> {
        let wakes = self.voices.iter().filter_map(|v| v.speaker.wake(now));
        wakes.min_by(f64::total_cmp)
    }

    /// What a status reads out at `now`: the message on the console in hand,
    /// or else on another.
    pub fn status(&self, now: f64) -> Option<&str> {
        let others = self.voices.iter().map(|v| &v.speaker);
        (core::iter::once(self.in_hand()).chain(others)).find_map(|s| s.status(now))
    }

    /// The message on the console `id` at `now`.
    pub fn status_on(&self, id: u8, now: f64) -> Option<&str> {
        self.voices[usize::from(id)].speaker.status(now)
    }

    /// The display of the console `id`.
    pub fn on(&self, id: u8) -> &Speaker {
        &self.voices[usize::from(id)].speaker
    }

    /// The display of the console in hand.
    pub fn in_hand(&self) -> &Speaker {
        self.on(self.front.0)
    }

    /// The id of the console that answers the hand.
    pub fn front(&self) -> u8 {
        self.front.0
    }

    /// Makes the display of the console `id` `cols` holes across.
    pub fn fit(&mut self, id: u8, cols: usize, now: f64) {
        self.voices[usize::from(id)].speaker.fit(cols, now);
    }

    /// A kick at `now`: its ring shows on the console in hand.
    pub fn pulse(&mut self, now: f64) {
        self.voice().speaker.pulse(now);
    }

    /// The rings set out so far.
    pub fn pulses(&self) -> u64 {
        self.voices.iter().map(|v| v.speaker.pulses()).sum()
    }

    /// Reduces motion, or lets it move again.
    pub fn hold_still(&mut self, still: bool, now: f64) {
        for voice in &mut self.voices {
            voice.speaker.hold_still(still, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages() -> Messages {
        Messages::new(&Font::built_in().expect("the dot font"), 78)
    }

    #[test]
    fn every_line_of_every_console_is_in_the_font() {
        let font = Font::built_in().expect("the dot font");
        for lines in [GROOVER, PLAYER, MIXER] {
            for text in (lines.idle.iter().chain(lines.stopped)).chain(lines.playing) {
                let line = text.name().to_uppercase();
                let missing: String = line.chars().filter(|&c| !font.has(c)).collect();
                assert!(missing.is_empty(), "{line:?} spells {missing:?} as '?'");
            }
        }
    }

    /// Each display shows its own news and the set's, an answer first.
    #[test]
    fn studio_messages_each_console_says_its_own_and_the_sets_in_order() {
        let mut m = messages();
        m.face(0, Kind::Groover, [true; CONSOLES]);
        m.tell(To::Console(1), "One", 0.0);
        m.tell(To::Set, "All", 0.0);
        m.tell(To::Set, "All", 0.0);
        m.say("Answer", 0.0);
        let on = |m: &Messages, now: f64| {
            [0, 1, 4].map(|id| m.status_on(id, now).unwrap_or("").to_owned())
        };
        assert_eq!(on(&m, 0.0), ["Answer", "One", "All"]);
        // Six letters take longer to go by than three.
        let mut seen: [Vec<String>; 3] = Default::default();
        for at in 0..400 {
            let now = f64::from(at) * 50.0;
            m.tick(now, false);
            for (seen, said) in seen.iter_mut().zip(on(&m, now)) {
                if !said.is_empty() && seen.last() != Some(&said) {
                    seen.push(said);
                }
            }
        }
        // The set's news was cut off at the console in hand: it came again.
        assert_eq!(
            seen,
            [vec!["Answer", "All"], vec!["One", "All"], vec!["All"]]
        );
    }

    #[test]
    fn news_that_waited_too_long_is_none() {
        let mut m = messages();
        m.say("Answer", 0.0);
        m.tell(To::Set, "News", 0.0);
        m.say("Another", WAITS_MS - 1.0);
        m.tick(WAITS_MS + 10_000.0, false);
        assert_eq!(m.status_on(0, WAITS_MS + 10_000.0), None);
    }

    /// The console in hand alone passes the time, each kind in its words.
    #[test]
    fn studio_messages_the_console_in_hand_passes_the_time() {
        let mut m = messages();
        for (id, kind) in [(0, Kind::Groover), (1, Kind::Player), (4, Kind::Mixer)] {
            m.face(id, kind, [true; CONSOLES]);
            m.tick(0.0, true);
            let words = Font::built_in().expect("the dot font");
            let first = words.columns(Lines::of(kind).idle[0].name());
            let shows = |id| m.on(id).shows(1000.0).map(|(dots, _)| dots.to_vec());
            assert_eq!(shows(id), Some(first));
            for other in (0..CONSOLES as u8).filter(|&other| other != id) {
                assert_eq!(shows(other), None, "{other} rests beside {id}");
            }
            m.tick(1.0, false);
        }
    }
}
