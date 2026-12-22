//! The player's colours: groups of the device's colour roles, each
//! recoloured from the 64 palette colours and kept in the device settings,
//! one set over both themes. The picks become one more sheet after the
//! built-in ones, so a role that reads the group's token follows it, and
//! text on a recoloured pad or track wears the palette colour that stands
//! out most on it.

use std::collections::BTreeMap;

use confu_widgets::strings::Text;
use confu_widgets::tokens::{BUILT_IN, Colours, Error, PALETTE, Rgba, STAGE, Tokens};

/// A group: the roles one pick recolours, and the inks on them.
pub struct Group {
    /// Its key in the settings.
    pub id: &'static str,
    /// Its name in the settings.
    pub text: Text,
    /// The roles the pick sets.
    pub roles: &'static [&'static str],
    /// The roles set to the ink that stands out on the pick.
    pub inks: &'static [&'static str],
    /// Its colour as the tokens stand.
    pub of: fn(&Colours) -> Rgba,
}

/// The groups, in the order the settings show them.
pub const GROUPS: [Group; 9] = [
    Group {
        id: "background",
        text: Text::ColourBackground,
        roles: &["surface"],
        inks: &[],
        of: |c| c.surface,
    },
    Group {
        id: "console",
        text: Text::ColourConsole,
        roles: &["body"],
        inks: &[],
        of: |c| c.body,
    },
    Group {
        id: "panels",
        text: Text::ColourPanels,
        roles: &["well"],
        inks: &[],
        of: |c| c.well,
    },
    Group {
        id: "pads",
        text: Text::ColourPads,
        roles: &["pad"],
        inks: &["pad-ink"],
        of: |c| c.pad,
    },
    Group {
        id: "screen",
        text: Text::ColourScreen,
        roles: &["screen"],
        inks: &[],
        of: |c| c.screen,
    },
    Group {
        id: "leds",
        text: Text::ColourLeds,
        roles: &["led"],
        inks: &[],
        of: |c| c.led,
    },
    Group {
        id: "drums",
        text: Text::ColourDrums,
        roles: &["track-drums"],
        inks: &[],
        of: |c| c.track_drums,
    },
    Group {
        id: "bass",
        text: Text::ColourBass,
        roles: &["track-bass"],
        inks: &[],
        of: |c| c.track_bass,
    },
    Group {
        id: "lead",
        text: Text::ColourLead,
        roles: &["track-lead"],
        inks: &["track-lead-ink"],
        of: |c| c.track_lead,
    },
];

/// The two inks a pick may wear, light and dark.
const INKS: [&str; 2] = ["pal-milk", "pal-ink-800"];

/// The ink that stands out most on `colour`: its place in [`PALETTE`].
pub fn ink(palette: &[Rgba; 64], colour: Rgba) -> usize {
    let [light, dark] = INKS.map(|name| PALETTE.iter().position(|&p| p == name).unwrap_or(0));
    if colour.contrast(palette[light]) >= colour.contrast(palette[dark]) {
        light
    } else {
        dark
    }
}

/// The sheet the `picks` (group to palette name) make; empty with none.
pub fn skin(picks: &BTreeMap<String, String>, palette: &[Rgba; 64]) -> String {
    let mut lines = String::new();
    for group in &GROUPS {
        let Some(name) = picks.get(group.id) else {
            continue;
        };
        let Some(at) = PALETTE.iter().position(|p| p == name) else {
            continue;
        };
        for role in group.roles {
            lines.push_str(&format!("  --{role}: var(--{name});\n"));
        }
        for role in group.inks {
            let ink = PALETTE[ink(palette, palette[at])];
            lines.push_str(&format!("  --{role}: var(--{ink});\n"));
        }
    }
    if lines.is_empty() {
        lines
    } else {
        format!(":root {{\n{lines}}}\n")
    }
}

/// `theme` with the `picks` over it.
pub fn tokens(theme: &str, picks: &BTreeMap<String, String>) -> Result<Tokens, Error> {
    let plain = Tokens::built_in(theme)?;
    let skin = skin(picks, &plain.palette);
    if skin.is_empty() {
        return Ok(plain);
    }
    let [tokens, pedal] = BUILT_IN;
    Tokens::read(&[tokens, pedal, &skin], theme).map(|(tokens, _)| tokens)
}

/// The bodies a second, a third and a fourth console of a kind wear, one in
/// the bright look and one in the dark, so that nobody takes one for another.
const SKINS: [[&str; 2]; 3] = [
    ["pal-cream", "pal-umber"],
    ["pal-stage-pad", "pal-green-deep"],
    ["pal-milk", "pal-ink-700"],
];

/// The body of a console in `skin`: the first is the look's own, which the
/// player can recolour.
pub fn body(skin: u8, tokens: &Tokens) -> Rgba {
    let Some(names) = usize::from(skin).checked_sub(1).and_then(|n| SKINS.get(n)) else {
        return tokens.colours.body;
    };
    let name = names[usize::from(tokens.theme == STAGE)];
    let at = PALETTE.iter().position(|&p| p == name);
    at.map_or(tokens.colours.body, |at| tokens.palette[at])
}

/// How much the device moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// As the system asks.
    #[default]
    System,
    /// Held still: the speaker's text, the Band, the glows.
    Less,
    /// Every motion, whatever the system asks.
    Full,
}

impl Motion {
    /// Every choice, in the order the key cycles them.
    pub const ALL: [Motion; 3] = [Motion::System, Motion::Less, Motion::Full];

    /// Whether the device holds still, the system asking for `less`.
    pub fn still(self, less: bool) -> bool {
        match self {
            Motion::System => less,
            Motion::Less => true,
            Motion::Full => false,
        }
    }

    /// Its key in the settings.
    pub fn id(self) -> &'static str {
        match self {
            Motion::System => "system",
            Motion::Less => "less",
            Motion::Full => "full",
        }
    }

    /// Its name on the key.
    pub fn text(self) -> Text {
        match self {
            Motion::System => Text::MotionSystem,
            Motion::Less => Text::MotionLess,
            Motion::Full => Text::MotionFull,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::DECKS;
    use confu_widgets::tokens::STUDIO;

    /// Four of a kind each have a body of their own in either look, and the
    /// legends printed on it still read.
    #[test]
    fn every_console_of_a_kind_has_a_body_of_its_own() {
        for theme in [STUDIO, STAGE] {
            let tokens = Tokens::built_in(theme).expect("a built-in theme");
            let bodies: Vec<_> = (0..DECKS).map(|skin| body(skin, &tokens)).collect();
            for (at, one) in bodies.iter().enumerate() {
                assert!(!bodies[..at].contains(one), "{theme}: {one:?} twice");
                let c = &tokens.colours;
                for ink in [c.ink, c.ink_muted, c.on_text, c.accent_text] {
                    let reads = ink.contrast(*one);
                    assert!(reads >= 4.5, "{theme}: {ink:?} {reads} on skin {at}");
                }
            }
        }
    }
}
