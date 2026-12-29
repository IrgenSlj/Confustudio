//! What COPY, PASTE or CLEAR reaches, for the screen's upper line: said
//! while a pointer or the keyboard's focus is on the key, before it acts,
//! so that a finger which meant another can still slide off.

use confu_session::{Clip, Session};
use confu_widgets::strings::Text;
use egui::{Context, Id};

/// The key that `text` names in the bar over the pads and the roll.
pub(crate) fn key(text: Text) -> Id {
    Id::unique("tools").with(text)
}

/// What the key in hand reaches: the held `scene`, else the picked steps of
/// the track in focus, else the pattern that shows, on every track.
pub(crate) fn says(ctx: &Context, session: &Session, scene: Option<usize>) -> Option<String> {
    // One slid off is still hovered while it is down, and does nothing.
    let in_hand = |text: &Text| {
        ctx.read_response(key(*text))
            .is_some_and(|r| (r.hovered() && r.contains_pointer()) || r.has_focus())
    };
    let tool = [Text::Copy, Text::Paste, Text::Clear]
        .into_iter()
        .find(in_hand)?;
    let (project, selection) = (session.project(), session.selection());
    let pages = selection.pages(project);
    let steps = match (tool, session.clip()) {
        (Text::Paste, clip) => matches!(clip?, Clip::Steps(_)),
        _ => !selection.picks().is_empty(),
    };
    let what = if let Some(index) = scene {
        Text::SceneIs.with(index + 1)
    } else if steps {
        let track = (project.tracks().iter()).find(|t| Some(t.seq) == selection.track())?;
        let picks = || selection.picks().iter();
        let shown = pages.steps(selection.bar()).start;
        let first = picks().next().unwrap_or(shown) + 1;
        let which = match (tool, picks().count()) {
            (Text::Paste, _) => Text::ReachFrom.with(first),
            (_, 1) => Text::StepOf.with(first),
            (_, n) => Text::StepsLong.with(n),
        };
        format!("{}, {which}", track.name)
    } else {
        let of = &project.pattern(selection.pattern())?.name;
        let part = match tool {
            Text::Clear => Text::ReachAll.name().to_owned(),
            _ => Text::BarNow.with(pages.name(selection.bar())),
        };
        format!("{part} {}", Text::ReachOf.with(of))
    };
    Some(format!("{}: {what}", tool.name()))
}
