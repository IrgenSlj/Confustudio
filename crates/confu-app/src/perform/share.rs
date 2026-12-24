//! SHARE: takes the next bars of what plays as a sound file, or the last
//! ones. A drag sets how many, a tap starts, another ends it early, and once
//! the take is there a tap asks where it goes.

use confu_widgets::strings::Text;
use egui::{Pos2, vec2};

use super::STEP;
use crate::app::{Action, Ask};
use crate::sheet::Sheet;

/// Most bars of a take.
pub const MOST: u32 = 64;
/// Most bars of a take of what has played (`MOST` in confu-web's recall).
const LAST: u32 = 8;
/// The bars a press takes at first.
const FIRST: u32 = 4;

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

impl To {
    /// Those there are, in the order the sheet lists them.
    pub fn all(apps: bool) -> impl Iterator<Item = Self> {
        [
            Self::Track,
            Self::Player,
            Self::File,
            Self::Apps,
            Self::Nowhere,
        ]
        .into_iter()
        .filter(move |&to| apps || to != Self::Apps)
    }

    /// What its key says.
    pub fn text(self) -> Text {
        match self {
            Self::File => Text::TakeToFile,
            Self::Player => Text::TakeToPlayer,
            Self::Apps => Text::TakeToApps,
            Self::Nowhere => Text::TakeAway,
            Self::Track => Text::TakeToTrack,
        }
    }
}

impl Share {
    /// Whether it waits or takes.
    pub fn under_way(self) -> bool {
        matches!(self, Self::Waiting | Self::Bar(_))
    }
}

/// A finger on the key.
#[derive(Debug)]
struct Press {
    hold: u64,
    from: Pos2,
    dragged: bool,
    /// The steps up and to the right so far.
    steps: [i32; 2],
}

/// The key's own state.
#[derive(Debug)]
pub struct Bars {
    bars: u32,
    /// Whether they are the last that played, not the next.
    last: bool,
    /// The bars of the take under way.
    asked: u32,
    press: Option<Press>,
}

impl Default for Bars {
    fn default() -> Self {
        Self {
            bars: FIRST,
            last: false,
            asked: FIRST,
            press: None,
        }
    }
}

impl Bars {
    /// What a tap does while a take is `share` far.
    pub fn tap(&mut self, share: Share) -> Action {
        match share {
            Share::Idle => {
                self.asked = self.bars;
                Action::Page(if self.last {
                    Ask::Catch(self.bars)
                } else {
                    Ask::Share(self.bars)
                })
            }
            Share::Waiting | Share::Bar(_) => Action::Page(Ask::EndShare),
            Share::Ready { sheet } => Action::Sheet(Some(Sheet::Take { apps: sheet })),
        }
    }

    /// Up by `up` bars, and `across` times twice as many: what to say. Below
    /// one bar to come stand those that played, the last one first.
    pub fn step(&mut self, [up, across]: [i32; 2]) -> Action {
        for _ in 0..up.unsigned_abs() {
            self.one(up > 0, |bars| bars + 1, |bars| bars - 1);
        }
        for _ in 0..across.unsigned_abs() {
            // From 6 bars it goes to 8 and to 4.
            self.one(
                across > 0,
                |bars| (bars + 1).next_power_of_two(),
                |bars| bars.next_power_of_two() / 2,
            );
        }
        Action::Say(self.length().to_uppercase())
    }

    /// One step towards more bars to come, or away from them.
    fn one(&mut self, on: bool, more: fn(u32) -> u32, fewer: fn(u32) -> u32) {
        if on != self.last {
            self.bars = more(self.bars).min(if self.last { LAST } else { MOST });
        } else if self.bars > 1 {
            self.bars = fewer(self.bars);
        } else {
            self.last = !self.last;
        }
    }

    /// The length, in words.
    fn length(&self) -> String {
        match self.bars {
            bars if self.last => Text::LastBars.with(bars),
            1 => Text::OneBar.name().to_owned(),
            bars => Text::BarCount.with(bars),
        }
    }

    /// What stands under the key.
    pub fn legend(&self, share: Share) -> String {
        match share {
            Share::Idle => self.length(),
            Share::Waiting => Text::TakeWaits.name().to_owned(),
            Share::Bar(bar) => format!("{bar}/{}", self.asked),
            Share::Ready { .. } => Text::TakeReady.name().to_owned(),
        }
    }

    /// The key's name for assistive tools.
    pub fn name(&self, share: Share) -> String {
        let said = match share {
            Share::Bar(bar) => Text::TakeBar.with(format!("{bar}/{}", self.asked)),
            _ => self.legend(share),
        };
        format!("{} {said}", Text::ShareTake.name())
    }

    /// A finger came down on it.
    pub fn down(&mut self, hold: u64, at: Pos2) {
        self.press = Some(Press {
            hold,
            from: at,
            dragged: false,
            steps: [0, 0],
        });
    }

    /// The finger moved: past `slop` it sets the length, but not that of a
    /// take under way.
    pub fn moved(&mut self, hold: u64, at: Pos2, slop: f32, share: Share) -> Option<Action> {
        let press = self.press.as_mut().filter(|p| p.hold == hold)?;
        let gone = vec2(at.x - press.from.x, press.from.y - at.y);
        press.dragged |= gone.abs().max_elem() >= slop;
        if !press.dragged || share.under_way() {
            return None;
        }
        let wide = gone.x.abs() > gone.y.abs();
        let step = |travel: f32| (travel / (STEP * slop)).round() as i32;
        let steps = if wide {
            [press.steps[0], step(gone.x)]
        } else {
            [step(gone.y), press.steps[1]]
        };
        let [up, across] = press.steps;
        press.steps = steps;
        let by = [steps[0] - up, steps[1] - across];
        (by != [0, 0]).then(|| self.step(by))
    }

    /// The finger lifted, or was called off; a tap acts.
    pub fn lift(&mut self, hold: u64, called_off: bool, share: Share) -> Option<Action> {
        let press = self.press.take_if(|p| p.hold == hold)?;
        (!press.dragged && !called_off).then(|| self.tap(share))
    }

    /// Whether a finger is on it, `hold` or any.
    pub fn has(&self, hold: Option<u64>) -> bool {
        (self.press.as_ref()).is_some_and(|p| hold.is_none_or(|hold| p.hold == hold))
    }

    /// Forgets the finger on it.
    pub fn release(&mut self) {
        self.press = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn capture_share_bars_step_by_one_and_by_twice_as_many() {
        let mut bars = Bars::default();
        let mut go = |by, wants: &str| assert_eq!(bars.step(by), Action::Say(wants.into()));
        go([1, 0], "5 BARS");
        go([0, 1], "8 BARS");
        go([-2, 0], "6 BARS");
        go([0, -1], "4 BARS");
        go([0, -2], "1 BAR");
        go([0, 9], "64 BARS");
        go([5, 0], "64 BARS");
    }

    #[test]
    fn capture_last_bars_stand_below_one_bar() {
        let mut bars = Bars::default();
        let mut go = |by, wants: &str| assert_eq!(bars.step(by), Action::Say(wants.into()));
        go([-3, 0], "1 BAR");
        go([-1, 0], "LAST 1");
        go([-2, 0], "LAST 3");
        go([0, -1], "LAST 4");
        go([0, -1], "LAST 8");
        go([-1, 0], "LAST 8");
        go([0, 1], "LAST 4");
        go([0, 3], "1 BAR");
        go([-4, 0], "LAST 4");
        assert_eq!(bars.tap(Share::Idle), Action::Page(Ask::Catch(4)));
        assert_eq!(bars.legend(Share::Bar(3)), "3/4");
        assert_eq!(bars.legend(Share::Idle), "last 4");
    }

    #[test]
    fn capture_share_bars_a_drag_never_starts_and_leaves_a_running_take_alone() {
        let mut bars = Bars::default();
        let at = pos2(100.0, 100.0);
        bars.down(1, at);
        let wide = at + vec2(STEP * 10.0, 0.0);
        assert!(bars.moved(1, wide, 10.0, Share::Idle).is_some());
        assert_eq!(bars.lift(1, false, Share::Idle), None);
        assert_eq!(bars.tap(Share::Idle), Action::Page(Ask::Share(8)));

        bars.down(2, at);
        assert_eq!(bars.moved(2, wide, 10.0, Share::Bar(3)), None);
        assert_eq!(bars.lift(2, false, Share::Bar(3)), None);
        assert_eq!(bars.legend(Share::Bar(3)), "3/8");
        // A press called off does nothing either.
        bars.down(3, at);
        assert_eq!(bars.lift(3, true, Share::Bar(3)), None);
        bars.down(4, at);
        let ended = bars.lift(4, false, Share::Bar(3));
        assert_eq!(ended, Some(Action::Page(Ask::EndShare)));
    }
}
