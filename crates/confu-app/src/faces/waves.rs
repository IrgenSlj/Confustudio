//! The fingers on the waves of a player's screen. One on a wave close up
//! takes the track along under the playhead or, while the deck plays, nudges
//! it as the wheel's side does. Two bring the screen's waves nearer or
//! further, by steps. A tap on a whole wave jumps there; a deck on air
//! jumps only under a finger that stays.

use confu_widgets::strings::Text;
use egui::{Id, Pos2, Rect};

use super::wheel::Touch;
use super::{SLOTS, State};
use crate::action::Action;
use crate::asks::{Asks, HOLD_S};
use crate::mode::Finger;

/// Points a second of a take close up, by steps, and the step it starts on.
const STEPS: [f32; 4] = [24.0, 48.0, 96.0, 192.0];
const USUAL: usize = 2;
/// How far two fingers go apart or together for a step, in doublings: past
/// the half, so that still ones never flicker between two.
const APART: f32 = 0.6;

/// How a wave shows its take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    /// Close up, on the playhead.
    Close,
    /// All its `frames`, its deck on `air` or not.
    Whole { frames: u32, air: bool },
}

/// A wave of the player `deck` where a screen shows it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown {
    pub deck: usize,
    pub part: Part,
    pub rect: Rect,
}

/// A wave that fingers can land on.
struct Zone {
    owner: u64,
    screen: usize,
    shown: Shown,
}

/// What a finger does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    /// It has not gone far.
    Waits,
    /// It has the track.
    Takes,
    /// It zooms with another on its wave, `apart` when they met, on `step`.
    Zooms { apart: f32, step: usize },
    /// No more, until it lifts.
    Rests,
}

struct Held {
    hold: u64,
    owner: u64,
    screen: usize,
    deck: usize,
    /// Where it landed, and where it is.
    aim: Aim,
    at: Pos2,
    does: Does,
}

/// The waves the screens show, and the fingers on them.
pub(super) struct Waves {
    zones: Vec<Zone>,
    held: Vec<Held>,
    /// How near each player's screen shows its waves.
    steps: [usize; SLOTS],
}

impl Default for Waves {
    fn default() -> Self {
        Self {
            zones: Vec::new(),
            held: Vec::new(),
            steps: [USUAL; SLOTS],
        }
    }
}

impl Waves {
    /// A pass begins, in which each screen says what it shows.
    pub fn begin(&mut self) {
        self.zones.clear();
    }

    pub fn forget(&mut self, screen: usize) {
        self.steps[screen] = USUAL;
    }

    pub fn owns(&self, owner: u64) -> bool {
        self.zones.iter().any(|z| z.owner == owner)
    }

    pub fn has(&self, hold: u64) -> bool {
        self.held.iter().any(|h| h.hold == hold)
    }

    pub fn idle(&self) -> bool {
        self.held.is_empty()
    }

    fn shown(&self, owner: u64) -> Option<Shown> {
        let zone = self.zones.iter().find(|z| z.owner == owner)?;
        Some(zone.shown)
    }
}

/// Where and when, in milliseconds, a finger landed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Aim {
    at: Pos2,
    since: f64,
}

impl Aim {
    /// How far along the wave in `rect` it is, from 0 to 1.
    pub fn along(&self, rect: Rect) -> f32 {
        ((self.at.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
    }

    /// How near it is to its jump at `now_ms`, from 0 to 1, its deck on `air`
    /// or not.
    pub fn grown(&self, air: bool, now_ms: f64) -> f32 {
        if air {
            ((now_ms - self.since) / (1000.0 * HOLD_S)).clamp(0.0, 1.0) as f32
        } else {
            1.0
        }
    }
}

impl State {
    /// The waves of the screen of the player `screen` lie so.
    pub(crate) fn waves(&mut self, screen: usize, shown: &[Shown], asks: &mut Asks) {
        for shown in shown {
            let whole = shown.part != Part::Close;
            let owner = Id::unique(("deck wave", screen, shown.deck, whole)).value();
            asks.zones.push((owner, shown.rect));
            let shown = *shown;
            self.waves.zones.push(Zone {
                owner,
                screen,
                shown,
            });
        }
    }

    /// The step the player's screen shows its waves on, and how many there
    /// are.
    pub(crate) fn nearness(&mut self, screen: usize) -> (&mut usize, usize) {
        (&mut self.waves.steps[screen], STEPS.len())
    }

    /// Points a second of a take there.
    pub(crate) fn second(&self, screen: usize) -> f32 {
        STEPS[self.waves.steps[screen]]
    }

    /// The finger that is about to jump on the whole wave of the player `deck`
    /// on `screen`, if it is one.
    pub(crate) fn aims(&self, screen: usize, deck: usize) -> Option<Aim> {
        let held = &self.waves.held;
        let same = |h: &&Held| (h.screen, h.deck, h.does) == (screen, deck, Does::Waits);
        held.iter().find(same).map(|h| h.aim)
    }

    /// What `finger` does to the waves, a finger that goes `slop` points
    /// being no tap.
    pub(super) fn on_wave(
        &mut self,
        (finger, now_ms): (Finger, f64),
        slop: f32,
        out: &mut Vec<Action>,
    ) {
        match finger {
            Finger::Down { hold, owner, at } => self.lands(hold, owner, at, now_ms),
            Finger::Move { hold, at } => self.goes(hold, at, slop),
            Finger::Up { hold } => {
                if let Some(h) = self.lifts(hold)
                    && h.does == Does::Waits
                {
                    match self.waves.shown(h.owner).map(|s| s.part) {
                        Some(Part::Whole { air: true, .. }) => {
                            out.push(Action::Say(Text::HoldToJump.name().to_owned()));
                        }
                        _ => self.jumps(h.owner, h.aim),
                    }
                }
            }
            Finger::Cancel { hold } => drop(self.lifts(hold)),
        }
    }

    /// A finger that stays on the wave of a deck on air jumps.
    pub(super) fn stays(&mut self, now_ms: f64) {
        for i in 0..self.waves.held.len() {
            let h = &self.waves.held[i];
            let (owner, aim) = (h.owner, h.aim);
            if h.does == Does::Waits
                && let Some(Part::Whole { air: true, .. }) = self.waves.shown(owner).map(|s| s.part)
                && aim.grown(true, now_ms) >= 1.0
            {
                self.waves.held[i].does = Does::Rests;
                self.jumps(owner, aim);
            }
        }
    }

    /// Lets go of the waves that no screen shows any more.
    pub(super) fn unseen(&mut self) {
        let Waves { zones, held, .. } = &mut self.waves;
        for h in held {
            if !zones.iter().any(|z| z.owner == h.owner) {
                h.does = Does::Rests;
                self.slots[h.deck].lift_hand(h.hold);
            }
        }
    }

    fn lands(&mut self, hold: u64, owner: u64, at: Pos2, now_ms: f64) {
        let Some(zone) = self.waves.zones.iter().find(|z| z.owner == owner) else {
            return;
        };
        let (screen, shown) = (zone.screen, zone.shown);
        let step = self.waves.steps[screen];
        let mut others = self.waves.held.iter_mut().filter(|h| h.owner == owner);
        let does = match (others.next(), others.next()) {
            (None, _) => Does::Waits,
            // The second zooms with the first, which lets the track go.
            (Some(first), None) if shown.part == Part::Close => {
                let apart = first.at.distance(at).max(1.0);
                first.does = Does::Zooms { apart, step };
                self.slots[shown.deck].lift_hand(first.hold);
                first.does
            }
            _ => Does::Rests,
        };
        self.waves.held.push(Held {
            hold,
            owner,
            screen,
            deck: shown.deck,
            aim: Aim { at, since: now_ms },
            at,
            does,
        });
    }

    fn goes(&mut self, hold: u64, at: Pos2, slop: f32) {
        let held = &mut self.waves.held;
        let Some(i) = held.iter().position(|h| h.hold == hold) else {
            return;
        };
        let h = &mut held[i];
        let was = core::mem::replace(&mut h.at, at);
        let (owner, screen, deck) = (h.owner, h.screen, h.deck);
        let second = STEPS[self.waves.steps[screen]];
        match h.does {
            Does::Waits => {
                let close = (self.waves.zones.iter())
                    .any(|z| z.owner == owner && z.shown.part == Part::Close);
                // It takes the track from here, so that nothing jumps.
                if close && (at.x - h.aim.at.x).abs() >= slop {
                    h.does = Does::Takes;
                    self.slots[deck].grab(hold, Touch::Nudge, 0.0);
                } else if !close && at.distance(h.aim.at) >= slop {
                    h.does = Does::Rests;
                }
            }
            Does::Takes => self.slots[deck].pull(hold, (was.x - at.x) / second),
            Does::Zooms { apart, step } => {
                let other = held.iter().find(|h| {
                    h.hold != hold && h.owner == owner && matches!(h.does, Does::Zooms { .. })
                });
                if let Some(other) = other {
                    let to = step as f32 + (other.at.distance(at).max(1.0) / apart).log2();
                    let now = &mut self.waves.steps[screen];
                    if (to - *now as f32).abs() > APART {
                        *now = to.round().clamp(0.0, (STEPS.len() - 1) as f32) as usize;
                    }
                }
            }
            Does::Rests => {}
        }
    }

    /// The finger `hold` leaves its wave: what it was.
    fn lifts(&mut self, hold: u64) -> Option<Held> {
        let i = self.waves.held.iter().position(|h| h.hold == hold)?;
        let held = self.waves.held.remove(i);
        self.slots[held.deck].lift_hand(hold);
        Some(held)
    }

    /// The deck of the whole wave `owner` goes where `aim` is on it.
    fn jumps(&mut self, owner: u64, aim: Aim) {
        if let Some(Shown { deck, part, rect }) = self.waves.shown(owner)
            && let Part::Whole { frames, .. } = part
        {
            self.slots[deck].seek((aim.along(rect) * frames as f32).floor());
        }
    }
}
