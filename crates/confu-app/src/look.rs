//! The player's colours: groups of the device's colour roles, each
//! recoloured from the 128 palette colours and kept in the device settings,
//! one set over both themes, for all the consoles or for one. The picks
//! become more sheets after the built-in ones, so a role that reads the
//! group's token follows it, and text on a recoloured pad or track wears
//! the palette colour that stands out most on it. A console wears the
//! theme, its skin, the picks for all and its own, each over the last.

use std::cell::RefCell;
use std::rc::Rc;

use crate::parts::List;
use crate::product::Set;

use confu_widgets::board::Board;
use confu_widgets::strings::Text;
use confu_widgets::tokens::{BUILT_IN, Colours, Error, PALETTE, Rgba, Tokens};
use egui::{Context, TextureHandle};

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
pub fn ink(palette: &[Rgba], colour: Rgba) -> usize {
    let [light, dark] = INKS.map(|name| PALETTE.iter().position(|&p| p == name).unwrap_or(0));
    if colour.contrast(palette[light]) >= colour.contrast(palette[dark]) {
        light
    } else {
        dark
    }
}

/// One of the player's own colours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    /// The console it is for, by its [`Set::key_at`]; none is all of them.
    pub of: Option<String>,
    /// The [`Group`] it colours, by its key.
    pub group: &'static str,
    /// The palette colour, one of [`PALETTE`].
    pub name: &'static str,
}

/// The sheet the `picks` for `of` make; empty with none.
fn sheet(picks: &[Pick], of: Option<&str>, palette: &[Rgba]) -> String {
    let mut lines = String::new();
    for group in &GROUPS {
        let mut own = picks.iter().filter(|p| p.of.as_deref() == of);
        let Some(Pick { name, .. }) = own.find(|p| p.group == group.id) else {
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

/// The skins a second, a third and a fourth console of a kind wear, in the
/// bright look and in the dark, so that nobody takes one for another.
static SKINS: [&str; 3] = [
    confu_widgets::sheet!("../../../assets/skins/second.css"),
    confu_widgets::sheet!("../../../assets/skins/third.css"),
    confu_widgets::sheet!("../../../assets/skins/fourth.css"),
];

/// What a console wears.
pub struct Look {
    /// Its colours and sizes.
    pub tokens: Tokens,
    /// Another for every other look.
    pub id: u64,
    /// The ramps of the paint lists drawn in it.
    ramps: RefCell<Vec<(List, TextureHandle)>>,
}

impl Look {
    fn new(tokens: Tokens, id: u64) -> Self {
        let ramps = RefCell::default();
        Self { tokens, id, ramps }
    }

    /// The texture of the ramps of `list` in this look: a row for each,
    /// and the same rows in every look [told apart](Tokens::told_apart).
    pub fn ramps(&self, ctx: &Context, list: List) -> TextureHandle {
        let mut kept = self.ramps.borrow_mut();
        if let Some((_, ramps)) = kept.iter().find(|(of, _)| *of == list) {
            return ramps.clone();
        }
        let board = Board::parse(list.text(), &self.tokens).expect("the built-in parts read");
        let ramps = board.atlas(ctx);
        kept.push((list, ramps.clone()));
        ramps
    }

    /// `theme` in `skin`, with the `picks` for all over it, and over those
    /// the ones for the console kept as `key`.
    fn of(theme: &str, skin: u8, (picks, key): (&[Pick], Option<&str>)) -> Result<Self, Error> {
        let plain = Tokens::built_in(theme)?;
        let skin = usize::from(skin).checked_sub(1).and_then(|n| SKINS.get(n));
        let mut own: Vec<String> = skin.map(|s| (*s).to_owned()).into_iter().collect();
        own.push(sheet(picks, None, &plain.palette));
        own.extend(key.map(|_| sheet(picks, key, &plain.palette)));
        own.retain(|sheet| !sheet.is_empty());
        let id = egui::Id::unique((theme, &own)).value();
        if own.is_empty() {
            return Ok(Self::new(plain, id));
        }
        let [tokens, pedal] = BUILT_IN;
        let mut sheets = vec![tokens, pedal];
        sheets.extend(own.iter().map(String::as_str));
        let (tokens, _) = Tokens::read(&sheets, theme)?;
        Ok(Self::new(tokens, id))
    }
}

/// What each console wears, read when it first shows.
pub struct Looks {
    /// What the bench and everything the consoles share wear.
    pub all: Rc<Look>,
    picks: Vec<Pick>,
    /// Those read, by their consoles' keys, plain and told apart.
    read: RefCell<Vec<(String, bool, Rc<Look>)>>,
}

impl Looks {
    /// The looks in `theme` with the player's `picks`.
    pub fn new(theme: &str, picks: &[Pick]) -> Result<Self, Error> {
        Ok(Self {
            all: Rc::new(Look::of(theme, 0, (picks, None))?),
            picks: picks.to_vec(),
            read: RefCell::default(),
        })
    }

    /// What the console in `tab` of `set` wears.
    pub fn of(&self, set: &Set, tab: u8) -> Rc<Look> {
        let (skin, key) = (set.skin_at(tab), set.key_at(tab));
        if skin == 0 && !self.picks.iter().any(|p| p.of.as_ref() == Some(&key)) {
            return self.all.clone();
        }
        self.kept(key, false, |key| {
            let look = Look::of(&self.all.tokens.theme, skin, (&self.picks, Some(key)));
            look.map_or_else(|_| self.all.clone(), Rc::new)
        })
    }

    /// The same, each role's colour [told apart](Tokens::told_apart), to
    /// draw one console again as another.
    pub fn apart(&self, set: &Set, tab: u8) -> Rc<Look> {
        self.kept(set.key_at(tab), true, |_| {
            let look = self.of(set, tab);
            let id = egui::Id::unique(("apart", look.id)).value();
            Rc::new(Look::new(look.tokens.told_apart(), id))
        })
    }

    /// The look kept for `key`, plain or told `apart`, or what `read` says.
    fn kept(&self, key: String, apart: bool, read: impl FnOnce(&str) -> Rc<Look>) -> Rc<Look> {
        let was = self
            .read
            .borrow()
            .iter()
            .find(|k| k.0 == key && k.1 == apart)
            .map(|k| k.2.clone());
        was.unwrap_or_else(|| {
            let look = read(&key);
            self.read.borrow_mut().push((key, apart, look.clone()));
            look
        })
    }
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

/// How much of the device the engine may use (B10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Power {
    /// The whole sound, easing early where nobody hears it.
    #[default]
    Auto,
    /// The whole sound, easing only when there is little left.
    Full,
    /// Always saving work; every note plays.
    Light,
}

impl Power {
    /// Every choice, in the order the key cycles them.
    pub const ALL: [Power; 3] = [Power::Auto, Power::Full, Power::Light];

    /// Its key in the settings, which the page reads too (`ui.js`).
    pub fn id(self) -> &'static str {
        match self {
            Power::Auto => "auto",
            Power::Full => "full",
            Power::Light => "light",
        }
    }

    /// Its name on the key.
    pub fn text(self) -> Text {
        match self {
            Power::Auto => Text::Auto,
            Power::Full => Text::PowerFull,
            Power::Light => Text::PowerLight,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Change;
    use crate::product::Product;
    use confu_widgets::tokens::{STAGE, STUDIO};

    /// A skin takes its colours from the palette, by name or with an alpha,
    /// and leaves alone what is the same on every console.
    #[test]
    fn a_skin_wears_the_palette_and_leaves_the_studios_own_alone() {
        const OWN: [&str; 14] = [
            "on",
            "on-led",
            "accent",
            "accent-led",
            "led",
            "key-bar",
            "dark-key",
            "fn-column",
            "strip-dark",
            "chip-dark",
            "screen",
            "speaker-led",
            "settings-gear",
            "track-drums",
        ];
        let palette = Tokens::built_in(STUDIO).unwrap().palette;
        let hexes: Vec<String> = (palette.iter())
            .map(|c| format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b))
            .collect();
        for line in SKINS.iter().flat_map(|sheet| sheet.lines()) {
            let Some((role, value)) = line
                .trim()
                .strip_prefix("--")
                .and_then(|l| l.split_once(':'))
            else {
                continue;
            };
            assert!(!OWN.contains(&role), "{role} is the same on every console");
            for var in value.split("var(--").skip(1) {
                assert!(var.starts_with("pal-"), "{role}: {var}");
            }
            for hex in value.split('#').skip(1) {
                let known = hexes.iter().any(|h| hex.starts_with(h.as_str()));
                assert!(known, "{role}: #{hex} is no palette colour");
            }
        }
    }

    /// A set of four groovers and the mixer.
    fn four() -> Set {
        let mut set = Set::default();
        for _ in 0..2 {
            set.change(Change::Add(Product::Gb1));
        }
        set.change(Change::Remove(1));
        set.change(Change::Add(Product::Gb1));
        set
    }

    /// Four of a kind each have a body of their own in either look, and
    /// what is printed on it, on its panels and on its pads still reads.
    #[test]
    fn every_console_of_a_kind_has_a_skin_that_reads() {
        let set = four();
        for theme in [STUDIO, STAGE] {
            let looks = Looks::new(theme, &[]).expect("a theme");
            let looks: Vec<_> = (0..4).map(|tab| looks.of(&set, tab)).collect();
            for (at, look) in looks.iter().enumerate() {
                let c = &look.tokens.colours;
                assert!(
                    !looks[..at].iter().any(|l| l.tokens.colours.body == c.body),
                    "{theme}: {:?} twice",
                    c.body
                );
                for ink in [c.ink, c.ink_muted, c.on_text, c.accent_text] {
                    let reads = ink.contrast(c.body);
                    assert!(reads >= 4.5, "{theme}: {ink:?} {reads} on skin {at}");
                }
                for (ink, on) in [(c.pad_ink, c.pad), (c.ink, c.well), (c.ink, c.raised)] {
                    let reads = ink.contrast(on);
                    assert!(
                        reads >= 4.5,
                        "{theme}: {ink:?} {reads} on {on:?}, skin {at}"
                    );
                }
            }
        }
    }

    /// The picks for all colour every console, over its skin, and a
    /// console's own colour it alone, over those.
    #[test]
    fn a_console_wears_its_own_picks_over_those_for_all() {
        let set = four();
        let pick = |of: Option<&str>, group, name| Pick {
            of: of.map(str::to_owned),
            group,
            name,
        };
        let picks = [
            pick(Some("gb1-2"), "pads", "pal-abyss"),
            pick(None, "console", "pal-celadon"),
        ];
        let looks = Looks::new(STUDIO, &picks).expect("a theme");
        let palette = looks.all.tokens.palette;
        let named = |name| palette[PALETTE.iter().position(|&p| p == name).expect("a colour")];
        for tab in 0..5 {
            let look = looks.of(&set, tab);
            assert_eq!(look.tokens.colours.body, named("pal-celadon"), "tab {tab}");
            let own = look.tokens.colours.pad == named("pal-abyss");
            assert_eq!(own, set.key_at(tab) == "gb1-2", "tab {tab}");
        }
        assert_eq!(
            looks.of(&set, 0).id,
            looks.all.id,
            "a plain console is as all"
        );
        assert_ne!(looks.of(&set, 1).id, looks.all.id);
    }
}
