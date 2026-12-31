//! The black keys beside the pads.

use super::*;
use crate::asks::tip;

/// One of them: its first half key of the eight and how many it takes, its
/// name for the keyboard, a screen reader and a tip, and what stands on it.
pub(super) struct Key<'a> {
    pub at: (usize, usize),
    pub text: Text,
    pub label: String,
    pub words: (&'a str, Option<&'a str>),
    pub enabled: bool,
    /// Whether it is on, if it stays so.
    pub on: Option<bool>,
    /// It asks to be pressed again.
    pub asks: bool,
}

/// Draws `key` over `tray`: whether it was pressed.
pub(super) fn key(ui: &Ui, tray: Rect, key: &Key<'_>, tokens: &Tokens) -> bool {
    let rect = black::slot(tray, key.at.0, key.at.1);
    let id = Id::unique("project keys").with(key.text);
    let sense = if key.enabled {
        Sense::click()
    } else {
        Sense::CLICK
    };
    let r = tip(ui.interact(rect, id, sense), key.text);
    r.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, key.enabled, &key.label);
        info.selected = key.on;
        info
    });
    let pressed = key.enabled && r.clicked();
    // A key that stays neither on nor in question shows that it worked.
    if pressed && key.on.is_none() && !key.asks {
        black::does(ui, id);
    }
    let on = key.on == Some(true) || black::done(ui, id);
    let face = if key.asks {
        Face::Ask
    } else {
        Face::of(&r, key.enabled, on)
    };
    black::standing(ui.painter(), rect, key.words, (face, r.has_focus()), tokens);
    pressed
}

/// The half keys of `halves` over `tray` that carry nothing.
pub(super) fn blank(ui: &Ui, tray: Rect, halves: &[usize], tokens: &Tokens) {
    for &half in halves {
        let (rect, look) = (black::slot(tray, half, 1), (Face::Off, false));
        black::standing(ui.painter(), rect, ("", None), look, tokens);
    }
}
