//! The function keys beside the pads (S1): the column of black keys, from
//! the pads' top to their foot. From the top: the bar before and after,
//! sideways like time, or in Chromatic an octave up and down; Hold and
//! Chords; Chromatic, a whole key; the velocity key and Dice. A key that
//! stays on is amber. Chords turns too: a push and a drag picks the chord
//! it names under its word. The velocity key names its position there;
//! Dice opens a sheet, and is on while the steps vary.

use confu_widgets::strings::Text;
use confu_widgets::tokens::Tokens;
use egui::{
    EventFilter, Id, Modifiers, Rect, Response, Sense, Ui, UiBuilder, WidgetInfo, accesskit,
};

use crate::action::Action;
use crate::asks;
use crate::black::{self, Face};
use crate::kit::Kit;
use crate::pads::Grid;
use crate::play::{self, Function, Modes, REACH, VOICINGS, Velocity};
use crate::pull::{self, State};
use crate::seq::Focus;
use crate::{dial, locks, wheel};

/// The points of drag that turn the chord one.
const UNIT: f32 = 14.0;

/// One key of the column.
struct Key {
    function: Function,
    text: Text,
    face: &'static str,
    /// Whether it stays on, if it is a switch.
    on: Option<bool>,
    enabled: bool,
    /// What it is turned to, under its word.
    choice: Option<&'static str>,
}

impl Key {
    /// Whether a push and a drag turns it, too.
    fn turns(&self) -> bool {
        self.enabled && self.function == Function::Chords
    }
}

/// Draws the function keys for `focus`, showing `bar`, or for the `kit` on
/// the pads, and asks for what they do. A kit in hand is `ready` to go on
/// the pads.
pub fn show(
    ui: &mut Ui,
    grid: &Grid,
    (focus, bar): (&Focus<'_>, usize),
    (kit, ready): (Option<&Kit<'_>>, bool),
    modes: &Modes,
    tokens: &Tokens,
    asks: &mut asks::Asks,
) {
    let keys = kit.is_some() || modes.keys(focus.track);
    let melodic = matches!(focus.track.kind, confu_song::TrackKind::Melodic { .. });
    let bars = focus.pages.count(focus.length());
    let (up, down) = if let Some(kit) = kit {
        (kit.turn + 1 < kit.turns, kit.turn > 0)
    } else if keys {
        (modes.base < REACH, modes.base > -REACH)
    } else {
        (bar > 0, bar + 1 < bars)
    };
    let [(up_text, up_face), (down_text, down_face)] = if kit.is_some() {
        [(Text::KitUp, "PADS +"), (Text::KitDown, "PADS \u{2212}")]
    } else if keys {
        [
            (Text::OctaveUp, "OCT +"),
            (Text::OctaveDown, "OCT \u{2212}"),
        ]
    } else {
        [
            (Text::PreviousBar, "\u{2039} BAR"),
            (Text::NextBar, "BAR \u{203a}"),
        ]
    };
    let position = match modes.velocity {
        None => ("OFF", Text::Off.name()),
        Some(Velocity::Accent) => ("ACCENT", Text::Accent.name()),
        Some(Velocity::Fixed) => ("90", "90%"),
    };
    let key = |function, text, face, on, enabled| Key {
        function,
        text,
        face,
        on,
        enabled,
        choice: None,
    };
    let dice = focus.dice();
    let half = |from| black::slot(grid.tray, from, 1);
    let column = [
        (half(0), key(Function::Up, up_text, up_face, None, up)),
        (
            half(1),
            key(Function::Down, down_text, down_face, None, down),
        ),
        (
            half(2),
            key(
                Function::Hold,
                Text::HoldNotes,
                "HOLD",
                Some(modes.hold),
                true,
            ),
        ),
        (
            half(3),
            Key {
                choice: Some(play::voicing(modes.voicing).0),
                ..key(
                    Function::Chords,
                    Text::Chords,
                    "CHORDS",
                    Some(modes.chords),
                    melodic && kit.is_none(),
                )
            },
        ),
        (
            black::slot(grid.tray, 4, 2),
            key(
                Function::Chromatic,
                Text::ChromaticPads,
                "CHROMATIC",
                Some(keys),
                melodic || ready,
            ),
        ),
        (
            half(6),
            Key {
                choice: Some(position.0),
                ..key(
                    Function::Velocity,
                    Text::VelocityKey,
                    "VEL",
                    Some(modes.velocity.is_some()),
                    true,
                )
            },
        ),
        (
            half(7),
            key(
                Function::Dice,
                Text::Dice,
                "DICE",
                Some(dice.vary.is_some()),
                kit.is_none(),
            ),
        ),
    ];
    let group = ui.new_child(
        UiBuilder::new()
            .max_rect(grid.tray)
            .id_salt("functions")
            .accessibility_role(egui::accesskit::Role::Group)
            .accessibility_label(Text::PadFunctions.name()),
    );
    for (rect, key) in column {
        let r = draw(&group, rect, &key, tokens);
        if key.function == Function::Velocity {
            ui.ctx()
                .accesskit_node_builder(r.id, |node| node.set_value(position.1));
        }
        let tapped = if key.turns() {
            turn(&group, &r, modes, asks)
        } else {
            r.clicked()
        };
        if tapped {
            asks.actions.push(Action::Function(key.function));
        }
    }
}

/// Turns the chord on the Chords key: a push and a drag, the wheel, the
/// arrows and assistive tools. Returns whether it was tapped instead.
fn turn(ui: &Ui, r: &Response, modes: &Modes, asks: &mut asks::Asks) -> bool {
    let (now, last) = (modes.voicing as i32, VOICINGS as i32 - 1);
    let mut to = |at: i32, on: bool| {
        let at = at.clamp(0, last);
        if (at, on) != (now, modes.chords) {
            let at = at as usize;
            (asks.actions).push(Action::Function(Function::Voicing { at, on }));
        }
    };
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_value(play::voicing(modes.voicing).1);
        node.add_action(accesskit::Action::Increment);
        node.add_action(accesskit::Action::Decrement);
    });
    if let Some(pull) = pull::of(ui, r) {
        if pull.began {
            ui.data_mut(|d| d.insert_temp(r.id, (now, modes.chords)));
        }
        let (from, on) = ui.data(|d| d.get_temp(r.id)).unwrap_or((now, modes.chords));
        match pull.state {
            State::Cancelled => to(from, on),
            _ if pull.slides => {
                let by = locks::quickened(-pull.gone.y) / UNIT;
                to(from + by.round() as i32, true);
            }
            State::Held => {}
            State::Dropped => return true,
        }
        return false;
    }
    let mut by = wheel::steps(ui, r);
    if r.has_focus() {
        let filter = EventFilter {
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        by += ui.input_mut(|i| dial::arrows(i, Modifiers::NONE));
    }
    by += ui.input(|i| {
        let asked = |action| i.num_accesskit_action_requests(r.id, action);
        asks::count(
            asked(accesskit::Action::Increment),
            asked(accesskit::Action::Decrement),
        )
    });
    if by != 0 {
        to(now + by, true);
    }
    r.clicked()
}

/// One key: a press when enabled, a switch's state for assistive tools,
/// and its face.
fn draw(ui: &Ui, rect: Rect, key: &Key, tokens: &Tokens) -> Response {
    let sense = if key.turns() {
        Sense::click_and_drag()
    } else if key.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let id = Id::unique("functions").with(key.text);
    let r = asks::tip(ui.interact(rect, id, sense), key.text);
    let name = key.text.name();
    r.widget_info(|| match key.on {
        Some(on) => WidgetInfo::selected(egui::Role::Button, key.enabled, on, name),
        None => WidgetInfo::labeled(egui::Role::Button, key.enabled, name),
    });
    let face = Face::of(&r, key.enabled, key.on == Some(true));
    let look = (face, r.has_focus());
    black::standing(ui.painter(), rect, (key.face, key.choice), look, tokens);
    r
}
