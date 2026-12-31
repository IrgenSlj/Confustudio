//! The ribbon over the glass: the curves by name and a key for a new one,
//! the picked control's value now, how long the curve goes round, and Undo
//! and Redo.

use confu_song::automation::Every;
use confu_widgets::strings::Text;
use egui::{Id, Ui, WidgetInfo};

use super::State;
use super::page::{Over, Tab, Track};
use super::sheet::Sheet;
use crate::action::Action;
use crate::asks::Asks;
use crate::bar::Look;
use crate::black::{self, page};
use crate::control::Target;
use crate::mode::Cx;

/// The parts from the left and their widths, on [`page`]'s ribbon: a curve,
/// the key for a new one, the value, and the lengths.
const CURVE: f32 = 91.6;
const NAMED: usize = 3;
const ADD: f32 = 45.8;
const VALUE: (f32, f32) = (324.5, 125.6);
const BEAT: (f32, f32) = (453.4, 63.5);
const BAR: (f32, f32) = (516.9, 53.7);
const PATTERN: (f32, f32) = (570.6, 89.0);
const SONG: (f32, f32) = (659.6, 60.2);
/// UNDO and REDO: the column under them is as wide as the last.
pub(super) const ENDS: [(f32, f32); 2] = [(719.8, 98.1), (817.9, 98.2)];

pub(super) fn show(
    ui: &Ui,
    (cx, track): (&Cx, &Track),
    tabs: &[Tab],
    state: &mut State,
    look: &Look<'_>,
    asks: &mut Asks,
) {
    let ribbon = look.ribbon;
    // With more than have room, the three round the picked one.
    let now = tabs.iter().position(|tab| state.tab == Some(*tab));
    let first = now.unwrap_or(0).saturating_sub(1);
    let first = first.min(tabs.len().saturating_sub(NAMED));
    let mut lined = Vec::new();
    let mut left = 0.0;
    let mut next = |wide: f32| {
        let rect = page::part(ribbon, (left, wide));
        left += wide;
        rect
    };
    for &tab in tabs.iter().skip(first).take(NAMED) {
        let rect = next(CURVE);
        let on = state.tab == Some(tab);
        let at = (rect, Id::unique(("automation tab", tab)));
        let lit = on && state.sheet.is_none();
        let r = black::switch(
            ui,
            at,
            (Text::CurveNamed, &track.short(tab)),
            (true, lit),
            look,
        );
        let label = Text::CurveNamed.with(track.said(tab));
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, &label));
        lined.push(rect);
        if r.clicked() {
            state.sheet = None;
            state.show_tab(Some(tab));
        }
    }
    let rect = next(ADD);
    let on = matches!(state.sheet, Some((Sheet::Add, _)));
    let at = (rect, Id::unique("automation add"));
    lined.push(rect);
    let r = black::switch(ui, at, (Text::AddCurve, "+"), (true, on), look);
    let name = Text::AddCurve.name();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, name));
    if r.clicked() {
        state.open(Sheet::Add);
    }

    value(ui, cx, track, state, look, asks);

    let over = match state.tab {
        Some(Tab::Lane(control, over)) => Some((control, over)),
        _ => None,
    };
    for (at, text, face, to, every) in [
        (BEAT, Text::LengthBeat, "BEAT", Over::Pattern, Every::Beat),
        (BAR, Text::LengthBar, "BAR", Over::Pattern, Every::Bar),
        (
            PATTERN,
            Text::LengthPattern,
            "PATTERN",
            Over::Pattern,
            Every::Loop,
        ),
        (SONG, Text::LengthSong, "SONG", Over::Song, Every::Loop),
    ] {
        let rect = page::part(ribbon, at);
        let tab = over.map(|(control, _)| Tab::Lane(control, to));
        let there = tab.is_some_and(|tab| match (to, every) {
            (Over::Song, _) => track.song().is_some(),
            (Over::Pattern, Every::Loop) => true,
            // A song keeps the length with what is drawn.
            (Over::Pattern, _) => track.has(tab),
        });
        let now = over.is_some_and(|(_, over)| over == to);
        let on = now && tab.is_some_and(|tab| track.every(tab) == every);
        let at = (rect, Id::unique(("automation length", text)));
        let r = black::switch(ui, at, (text, face), (there, on), look);
        r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, there, on, text.name()));
        lined.push(rect);
        if let Some(tab) = tab.filter(|_| r.clicked() && !on) {
            // PATTERN alone shows the pattern's curve as it is.
            if now || every != Every::Loop {
                let edit = track.go_round(tab, every);
                asks.actions.extend(edit.map(Action::Edit));
            }
            state.show_tab(Some(tab));
        }
    }
    let ends = page::history(cx, ui, ENDS, look, asks);
    lined.extend(ends);
    lined.retain(|key| key.left() > ribbon.left() + 1.0);
    black::parted(ui.painter(), &lined, look.tokens);
}

/// The small screen with the picked control and where it stands now.
fn value(ui: &Ui, cx: &Cx, track: &Track, state: &State, look: &Look<'_>, asks: &Asks) {
    let rect = page::inlay(look.ribbon, VALUE);
    let param = state.tab.and_then(|tab| track.target(tab));
    let (caption, value) = param.map_or(("", "--".to_owned()), |p| {
        let project = cx.session.project();
        let (value, _) = asks.curves.shown(&Target::Param(p), project);
        (Track::control_name(&p), p.reads(value))
    });
    page::named(ui, rect, (Text::ControlNow, caption, &value), look);
}
