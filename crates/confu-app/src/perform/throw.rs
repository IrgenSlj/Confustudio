//! What the stick throws a mix into: one of five effects of its Punch FX,
//! each played on two axes. The choice is the player's, one for each mix.

use confu_widgets::strings::Text;
use egui::{Vec2, vec2};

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

/// The most the stick crushes a mix, and closes the filter with it.
const CRUSH: f32 = 0.85;
const TONE: f32 = 0.6;
/// The gate's rates from left to right, by their number in the module:
/// 1/8, 1/16 and 1/32.
const RATES: [f32; 3] = [2.0, 1.0, 0.0];

impl Throw {
    /// Each, in the order the sheet lists them.
    pub const ALL: [Self; 5] = [
        Self::Filter,
        Self::Echo,
        Self::Wash,
        Self::Crush,
        Self::Gate,
    ];

    /// What it is called.
    pub fn text(self) -> Text {
        match self {
            Self::Filter => Text::ThrowFilter,
            Self::Echo => Text::ThrowEcho,
            Self::Wash => Text::ThrowWash,
            Self::Crush => Text::ThrowCrush,
            Self::Gate => Text::ThrowGate,
        }
    }

    /// What its two axes are called: up and down, then sideways.
    pub fn axes(self) -> [&'static str; 2] {
        match self {
            Self::Filter => ["Filter", "Ring"],
            Self::Echo => ["Echo", "Repeats"],
            Self::Wash => ["Wash", "Length"],
            Self::Crush => ["Crush", "Tone"],
            Self::Gate => ["Gate", "Rate"],
        }
    }

    /// How far `push` goes on each: what grows with the way out grows
    /// whichever way that is.
    pub fn reads(self, push: Vec2) -> Vec2 {
        match self {
            Self::Echo | Self::Wash | Self::Gate => vec2(push.x, push.length().min(1.0)),
            Self::Filter => vec2(push.x.abs(), push.y),
            Self::Crush => vec2(push.x, push.y.abs()),
        }
    }

    /// The params `push` sets on the mix's Punch FX.
    pub fn params(self, push: Vec2) -> [(&'static str, f32); 2] {
        let at = self.reads(push);
        let across = (at.x + 1.0) / 2.0;
        match self {
            Self::Filter => [("filter", at.y), ("resonance", at.x)],
            Self::Echo => [("echo", at.y), ("echo_feedback", across)],
            Self::Wash => [("wash", at.y), ("wash_decay", across)],
            Self::Crush => [("crush", at.y * CRUSH), ("filter", at.x * TONE)],
            Self::Gate => {
                let rate = (across * RATES.len() as f32) as usize;
                let rate = RATES[rate.min(RATES.len() - 1)];
                [("gate", at.y), ("gate_div", rate)]
            }
        }
    }
}
