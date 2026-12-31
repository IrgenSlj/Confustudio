//! The black column beside the glass, eight keys tall: how a finger draws
//! and on which grid, the shapes, the curve itself, and what the last two
//! do to the whole curve or, while one is picked, to a range or a point.

use confu_sdk::curve::{HOLD, REST};
use confu_widgets::strings::Text;

use super::*;
use crate::black::page::{self, Key};

/// What a point can do till the next.
const AFTER: [(f64, Text, &str); 3] = [
    (0.0, Text::AfterLine, "LINE"),
    (HOLD as f64, Text::AfterHold, "HOLD"),
    (REST as f64, Text::AfterRest, "LET GO"),
];

pub(super) fn show(
    ui: &Ui,
    tray: Rect,
    (cx, track): (&Cx, &Track),
    tab: Tab,
    state: &mut State,
    asks: &mut Asks,
) {
    let tokens = cx.tokens;
    crate::black::column(ui.painter(), tray, tokens);
    let lane = matches!(tab, Tab::Lane(..));
    let points = track.all(tab);
    let none = points.iter().all(Vec::is_empty);
    let stepped = track.stretches(tab).first().is_some_and(|s| s.kind.stepped);
    let press = |key: Key| page::key(ui, tray, &key, tokens);
    let plain = |at, text: Text, words| Key {
        at,
        text,
        label: text.name().to_owned(),
        words,
        enabled: true,
        on: None,
        asks: false,
    };

    // How a finger draws: a switch only takes steps.
    let steps = state.steps || stepped;
    let word = if steps { "STEPS" } else { "LINE" };
    let key = Key {
        label: format!("{}: {word}", Text::CurveDraw.name()),
        enabled: !stepped,
        ..plain((0, 1), Text::CurveDraw, ("DRAW", Some(word)))
    };
    if press(key) {
        state.steps = !state.steps;
    }

    let grids = match tab {
        Tab::Lane(_, Over::Song) => draw::SONG_GRIDS,
        _ => draw::GRIDS,
    };
    let grid = grids[state.grid.min(grids.len() - 1)];
    let key = Key {
        label: format!("{}: {grid}", Text::PointGrid.name()),
        enabled: lane,
        ..plain((1, 1), Text::PointGrid, ("GRID", lane.then_some(grid)))
    };
    if press(key) {
        state.grid = (state.grid + 1) % grids.len();
    }

    let open = state.sheet.map(|(sheet, _)| sheet);
    let key = Key {
        on: Some(open == Some(Sheet::Shapes)),
        ..plain(
            (2, 1),
            Text::CurveShapes,
            ("SHAPES", state.range.map(|_| "IN THE RANGE")),
        )
    };
    if press(key) {
        state.open(Sheet::Shapes);
    }

    // The app cannot reach an agent yet.
    let key = Key {
        enabled: false,
        ..plain((3, 1), Text::CurveAsk, ("ASK", Some("NO AGENT")))
    };
    press(key);

    let waits = draw::waits(track, tab, &asks.curves);
    let key = if waits {
        plain((4, 2), Text::BackToCurves, ("BACK", Some("TO THE CURVE")))
    } else {
        let on = !none && !track.off(tab);
        let word = match (none, on) {
            (true, _) => "NONE YET",
            (false, true) => "ON",
            (false, false) => "OFF",
        };
        Key {
            label: format!("{}: {word}", Text::CurveSwitch.name()),
            enabled: !none && lane,
            on: Some(on),
            ..plain((4, 2), Text::CurveSwitch, ("CURVE", Some(word)))
        }
    };
    if press(key) {
        let switch = || track.switch(tab).map(Action::Edit);
        (asks.actions).extend(if waits { Some(Action::Back) } else { switch() });
    }

    let picked = state.picked.filter(|&spot| has(&points, spot));
    if let Some((n, i)) = picked.filter(|_| lane) {
        after(
            ui,
            tray,
            (track, tab),
            (n, &points[n], i),
            stepped,
            (cx, asks),
        );
    } else if let Some(range) = state.range {
        let stretches = track.stretches(tab);
        let end: f64 = stretches.iter().map(|s| s.kind.end).sum();
        let key = Key {
            enabled: !none && range.to < end,
            ..plain((6, 1), Text::RepeatRange, ("REPEAT", Some("TO THE END")))
        };
        if press(key) {
            let all = range.repeated(&stretches, &points);
            let edit = track.set(tab, all.into_iter().enumerate().collect());
            asks.actions.extend(edit.map(Action::Edit));
            state.sheet = None;
        }
    } else {
        // An LFO has one control: the pads turn it to another.
        let (text, word, sheet) = match tab {
            Tab::Lane(..) => (Text::CopyCurve, "COPY TO", Sheet::Copy),
            Tab::Lfo(_) => (Text::AimLfo, "MOVES", Sheet::Aim),
        };
        let key = Key {
            enabled: !none,
            on: Some(open == Some(sheet)),
            ..plain((6, 1), text, (word, None))
        };
        if press(key) {
            state.open(sheet);
        }
    }

    if (picked.is_some() || state.range.is_some()) && open.is_none() {
        let removal = state.removal(cx.session);
        let (text, words) = match picked {
            Some(_) => (Text::RemovePoint, ("\u{2212} POINT", None)),
            None => (Text::RemoveRange, ("REMOVE", Some("THE RANGE"))),
        };
        let key = Key {
            enabled: removal.is_some(),
            ..plain((7, 1), text, words)
        };
        if press(key) {
            state.picked = None;
            asks.actions.extend(removal.map(Action::Edit));
        }
        return;
    }
    let sure = state.sure.asks(tab);
    let text = if lane {
        Text::RemoveCurve
    } else {
        Text::RemoveLfo
    };
    let label = if sure { Text::ConfirmRemove } else { text };
    let key = Key {
        label: label.name().to_owned(),
        enabled: !none,
        asks: sure,
        ..plain(
            (7, 1),
            text,
            (if sure { "CONFIRM" } else { "REMOVE" }, None),
        )
    };
    if press(key) && state.sure.press(ui, tab) {
        asks.actions.extend(track.remove(tab).map(Action::Edit));
        state.sheet = None;
        state.show_tab(None);
    }
}

/// The key that says what follows the picked point: a press takes the next.
fn after(
    ui: &Ui,
    tray: Rect,
    (track, tab): (&Track, Tab),
    (n, points, i): (usize, &[Breakpoint], usize),
    stepped: bool,
    (cx, asks): (&Cx, &mut Asks),
) {
    let now = AFTER
        .iter()
        .rposition(|(kind, ..)| *kind == points[i].tension);
    let now = now.unwrap_or(0);
    let (_, said, word) = AFTER[now];
    let key = Key {
        at: (6, 1),
        text: Text::PointAfter,
        label: format!("{}: {}", Text::PointAfter.name(), said.name()),
        words: ("AFTER", Some(word)),
        enabled: true,
        on: None,
        asks: false,
    };
    if page::key(ui, tray, &key, cx.tokens) {
        // A switch has no lines.
        let next = (now + 1) % AFTER.len();
        let mut points = points.to_vec();
        points[i].tension = AFTER[next.max(usize::from(stepped))].0;
        let edit = track.set(tab, vec![(n, points)]);
        asks.actions.extend(edit.map(Action::Edit));
    }
}
