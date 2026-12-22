//! The glass right of the transport column (D4), as the first version
//! laid it: the head, with the selected track's name and where the
//! transport stands; the status line under it, with the tempo, the
//! metronome's CLICK light and the transport's state; and while playing,
//! the pattern the selected track plays, and the one cued while it has not
//! switched yet, unless a finger holds a control: then its name and value.
//! The pattern edited stands beside it. The details the first version folded away stay out: the
//! CLICK light is always seen.

use confu_engine::status::{self, Status};
use confu_sdk::Meter;
use confu_session::{Select, Session, State};
use confu_song::{PatternId, Project, slot_of};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::{self, Role};
use egui::epaint::{CornerRadius, Mesh, StrokeKind};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, WidgetInfo,
    pos2, vec2,
};
use std::sync::Arc;

use crate::app::Action;
use crate::clear::Target;
use crate::control;
use crate::seq::light;
use crate::settings::Settings;
use crate::sheet::Sheet;
use crate::view::{Press, tip};

/// Around the glass's content, and between its parts: tight, one gap.
const PAD: f32 = 12.0;
/// The display's share of the glass; the control wheel takes the rest.
const DISPLAY: f32 = 0.56;
/// The head's type and its row, a thumb's reach.
const BIG: f32 = 22.0;
const HEAD: f32 = 34.0;
/// The status line's type, its line height, and the space above it.
const MID: f32 = 15.0;
const LINE: f32 = 1.25;
const LINE_GAP: f32 = 6.0;
/// Between the status line's items, and inside the CLICK light's frame.
const ITEM_GAP: f32 = 14.0;
const CLICK_PAD: f32 = 4.0;
/// The CLICK light off: faded, not gone.
const CLICK_OFF: f32 = 0.45;
/// Between a state's glyph and what follows it.
const GLYPH_GAP: f32 = 6.0;
/// The head's glyph is set smaller than its figures.
const HEAD_GLYPH: f32 = 0.7;
/// How wide a key that turns to another pattern is.
const TURN: f32 = 28.0;
/// A glyph's size as a share of its type's.
const GLYPH: f32 = 0.6;
/// How far a recording glyph's red glow reaches, and how strong it starts.
const GLOW: f32 = 8.0;
const GLOW_FROM: f32 = 0.55;

/// Where the transport stands, as the screen shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The click counts in; recording starts on the downbeat.
    Counting,
    /// Armed and playing.
    Recording,
    /// Armed and stopped: Play counts in.
    Armed,
    /// Playing.
    Playing,
    /// Stopped.
    Stopped,
}

impl Phase {
    /// The session's transport, as the screen shows it.
    pub fn of(session: &Session) -> Self {
        let transport = session.transport();
        let state = transport.state();
        let playing = matches!(state, State::Playing | State::TapeStopping { .. });
        match state {
            State::CountingIn => Self::Counting,
            _ if transport.armed() && playing => Self::Recording,
            _ if transport.armed() => Self::Armed,
            _ if playing => Self::Playing,
            _ => Self::Stopped,
        }
    }

    /// What a screen reader hears, and the word the screen shows.
    fn words(self) -> (Text, Text) {
        match self {
            Self::Counting => (Text::Count, Text::Count),
            Self::Recording => (Text::Rec, Text::Rec),
            Self::Armed => (Text::Armed, Text::Rec),
            Self::Playing => (Text::Play, Text::Play),
            Self::Stopped => (Text::Stop, Text::Stop),
        }
    }

    /// Red while recording is near: armed, counting in or recording.
    fn red(self) -> bool {
        matches!(self, Self::Counting | Self::Recording | Self::Armed)
    }
}

/// The bar and the beat, from one, `ticks` into the song by the engine's
/// clock.
pub fn bar_beat(meter: &Meter, ticks: f64) -> (u64, u64) {
    let bar = meter.bar_at(ticks);
    (bar.index + 1, bar.beat_at(ticks) + 1)
}

/// Where the display sits on the glass: left of the slider wheel.
pub fn display(glass: Rect) -> Rect {
    let inner = glass.shrink(PAD);
    inner.with_max_x(inner.left() + (inner.width() - PAD) * DISPLAY)
}

/// Where the slider wheel sits on the glass: right of the display.
pub fn wheel(glass: Rect) -> Rect {
    let inner = glass.shrink(PAD);
    inner.with_min_x(display(glass).right() + PAD)
}

/// Where the picture sits: under the lines, `foot` points off the
/// display's foot.
pub fn body(glass: Rect, foot: f32) -> Rect {
    let display = display(glass);
    let lines = HEAD + 2.0 * (LINE_GAP + MID * LINE) + LINE_GAP * 2.0;
    let room = display.with_min_y(display.top() + lines);
    room.with_max_y((room.bottom() - foot - LINE_GAP).max(room.top()))
}

/// Draws the glass's content: `engine` is what the engine last said.
pub fn show(
    ui: &Ui,
    glass: Rect,
    session: &Session,
    (engine, settings, touched): (Option<Status>, &Settings, Option<&control::Target>),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let display = display(glass);
    let phase = Phase::of(session);
    let ticks = engine.map_or(0.0, |status| status.ticks);
    let head = Rect::from_min_size(display.min, vec2(display.width(), HEAD));
    let meter = session.cue().meter(session.project());
    let name_ends = position(ui, head, phase, bar_beat(&meter, ticks), tokens);
    name(ui, head.with_max_x(name_ends - PAD), session, tokens);
    let line = Rect::from_min_size(
        pos2(display.left(), head.bottom() + LINE_GAP),
        vec2(display.width(), MID * LINE),
    );
    status(ui, line, session, phase, settings, tokens, actions);
    let line = line.translate(vec2(0.0, line.height() + LINE_GAP));
    let from = edited(ui, line, session, tokens, actions);
    if let Some(touched) = touched {
        // A finger's control takes the line while it is held.
        let words = touched.says(session.project());
        let row = line.with_max_x(from - PAD);
        let r = ui.interact(row, ui.make_persistent_id("touched"), Sense::hover());
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(accesskit::Role::Label);
            node.set_label(words.clone());
        });
        let ink = colour(tokens.colours.milk_100);
        let galley = text(ui, &words.to_uppercase(), MID, ink);
        let at = pos2(row.left(), row.center().y - galley.size().y / 2.0);
        (ui.painter().with_clip_rect(row.expand2(vec2(0.0, 4.0)))).galley(at, galley, ink);
    } else if let Some(engine) = engine {
        playback(ui, line.with_max_x(from - PAD), session, &engine, tokens);
    }
}

/// The pattern edited, at the line's right end, between the keys that turn
/// to the one before and the one after. Returns where it begins.
fn edited(
    ui: &Ui,
    line: Rect,
    session: &Session,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) -> f32 {
    let c = &tokens.colours;
    let patterns = session.project().patterns();
    let shown = session.selection().pattern();
    let Some(at) = patterns.iter().position(|p| p.id == shown) else {
        return line.right();
    };
    let ink = colour(c.led);
    let name = text(ui, &patterns[at].name.to_uppercase(), MID, ink);
    let key = |right: f32| line.with_min_x(right - TURN).with_max_x(right);
    let next = key(line.right());
    let words = pos2(
        next.left() - name.size().x,
        line.center().y - name.size().y / 2.0,
    );
    let before = key(words.x);
    ui.painter().galley(words, name, ink);
    for (rect, to, label) in [
        (before, at.checked_sub(1), Text::PreviousPattern),
        (next, Some(at + 1), Text::NextPattern),
    ] {
        let to = to.and_then(|to| patterns.get(to)).map(|p| p.id);
        let sense = to.map_or(Sense::hover(), |_| Sense::click());
        let hit = rect.expand2(vec2(0.0, (tokens.sizes.touch_min - rect.height()) / 2.0));
        let r = ui.interact(hit, ui.make_persistent_id(label.name()), sense);
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, to.is_some(), label.name()));
        if let Some(to) = to.filter(|_| r.clicked()) {
            actions.push(Action::Select(Select::Pattern(to)));
        }
        let ink = ink.gamma_multiply(if to.is_some() { 1.0 } else { CLICK_OFF });
        let arm = vec2(
            if label == Text::NextPattern {
                -4.0
            } else {
                4.0
            },
            4.5,
        );
        let tip = rect.center() - vec2(arm.x / 2.0, 0.0);
        let ends = [tip + arm, tip, tip + vec2(arm.x, -arm.y)];
        ui.painter()
            .add(Shape::line(ends.to_vec(), Stroke::new(1.5, ink)));
        if r.has_focus() {
            let ring = Stroke::new(tokens.sizes.stroke_bold, colour(c.focus_led));
            let corner = CornerRadius::same(2);
            (ui.painter()).rect_stroke(rect, corner, ring, StrokeKind::Outside);
        }
    }
    before.left()
}

/// In place of the track, what the mixer's Delete key asks about: what
/// would go, and how it comes back.
pub fn warn(ui: &mut Ui, display: Rect, (target, project): (Target, &Project), tokens: &Tokens) {
    let c = &tokens.colours;
    let (heading, hue) = match target {
        Target::Mix => (Text::ResetAsked.name().to_owned(), c.acid_yellow),
        target => (Text::DeleteAsked.with(target.name(project)), c.led_red),
    };
    let warning = target.warning(project);
    let label = format!("{heading} {warning}");
    let ui = crate::sliders::node(ui, display, "clearing", (Role::Alert, &label));
    let painter = ui
        .painter()
        .with_clip_rect(display.intersect(ui.clip_rect()));
    let line = Stroke::new(1.0, colour(hue));
    painter.rect_stroke(display, 3.0, line, StrokeKind::Inside);
    let room = display.shrink2(vec2(10.0, 8.0));
    let lines = [
        (heading.to_uppercase(), MID * 1.3, colour(hue)),
        (warning, MID * 0.8, colour(c.led)),
        (
            Text::UndoLater.name().to_owned(),
            MID * 0.8,
            colour(c.led).gamma_multiply(0.8),
        ),
    ];
    let set = lines.map(|(words, size, ink)| {
        let font = FontId::new(size, FontFamily::Monospace);
        (painter.layout(words, font, ink, room.width()), ink)
    });
    let gap = 8.0;
    let tall: f32 = set.iter().map(|(g, _)| g.size().y).sum::<f32>() + 2.0 * gap;
    let mut top = (room.center().y - tall / 2.0).max(room.top());
    for (galley, ink) in set {
        let high = galley.size().y;
        painter.galley(pos2(room.left(), top), galley, ink);
        top += high + gap;
    }
}

/// While the engine plays, the pattern the selected track plays, and the
/// one cued while the track has not switched to it yet.
fn playback(ui: &Ui, line: Rect, session: &Session, engine: &Status, tokens: &Tokens) {
    let project = session.project();
    let head = (session.selection().track())
        .filter(|_| engine.flags & status::PLAYING != 0)
        .and_then(|seq| slot_of(project, seq))
        .and_then(|slot| engine.playheads.of(u16::try_from(slot).ok()?));
    let Some(head) = head else { return };
    let name = |id: PatternId| project.pattern(id).map(|p| p.name.as_str());
    let Some(playing) = name(PatternId(u32::from(head.pattern))) else {
        return;
    };
    let cued = session.cue().pattern;
    let queued = (cued.0 != u32::from(head.pattern))
        .then(|| name(cued))
        .flatten();
    let c = &tokens.colours;
    let mut x = line.left();
    let mut heard = Vec::new();
    for (words, ink) in [
        (Some(Text::PlayingIs.with(playing)), c.milk_100),
        (queued.map(|q| Text::QueuedIs.with(q)), c.led),
    ] {
        let Some(words) = words else { continue };
        let galley = text(ui, &words.to_uppercase(), MID, colour(ink));
        let at = pos2(x, line.center().y - galley.size().y / 2.0);
        x += galley.size().x + ITEM_GAP;
        ui.painter().galley(at, galley, colour(ink));
        heard.push(words);
    }
    let rect = line.with_max_x(x - ITEM_GAP);
    let r = ui.interact(rect, ui.make_persistent_id("playback"), Sense::hover());
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(accesskit::Role::Label);
        node.set_label(Text::Playback.name());
        node.set_value(heard.join(", "));
    });
}

/// The selected track's name in its own light, marked when it is muted,
/// cut short to fit.
fn name(ui: &Ui, rect: Rect, session: &Session, tokens: &Tokens) {
    let project = session.project();
    let Some(track) = (session.selection().track())
        .and_then(|seq| project.tracks().iter().find(|t| t.seq == seq))
    else {
        return;
    };
    let mut text = track.name.to_uppercase();
    if session.mutes().muted(track.seq) {
        text.push_str(" ·M");
    }
    let ink = colour(light(track, &tokens.colours)[1]);
    let mut job = LayoutJob::single_section(
        text,
        TextFormat::simple(FontId::new(BIG, FontFamily::Monospace), ink),
    );
    job.wrap = TextWrapping::truncate_at_width(rect.width().max(0.0));
    let galley = ui.painter().layout_job(job);
    let at = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, ink);
}

/// The transport's glyph and the bar and beat, at the head's right end;
/// returns where they begin.
fn position(ui: &Ui, head: Rect, phase: Phase, (bar, beat): (u64, u64), tokens: &Tokens) -> f32 {
    let c = &tokens.colours;
    let value = format!("{bar}.{beat}");
    let ink = colour(c.led);
    let galley = text(ui, &value, BIG, ink);
    let figures = Rect::from_min_size(
        pos2(
            head.right() - galley.size().x,
            head.center().y - galley.size().y / 2.0,
        ),
        galley.size(),
    );
    let size = BIG * HEAD_GLYPH * GLYPH;
    let glyph_at = pos2(figures.left() - GLYPH_GAP - size / 2.0, head.center().y);
    let painter = ui.painter();
    painter.galley(figures.min, galley, ink);
    let glyph_ink = if phase.red() { c.led_red } else { c.milk_100 };
    paint_glyph(painter, glyph_at, size, phase, glyph_ink);
    let group = Rect::from_min_max(
        pos2(glyph_at.x - size / 2.0, head.top()),
        pos2(head.right(), head.bottom()),
    );
    let r = ui.interact(group, ui.make_persistent_id("position"), Sense::hover());
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(accesskit::Role::Label);
        node.set_label(Text::Position.name());
        node.set_value(value);
    });
    group.left()
}

/// The tempo, the CLICK light and the transport's state, in a row.
fn status(
    ui: &Ui,
    line: Rect,
    session: &Session,
    phase: Phase,
    settings: &Settings,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let c = &tokens.colours;
    let mut x = line.left();
    let project = session.project();
    if let Some(song) = project.song(session.cue().song) {
        let bpm = format!("{:.0}", song.tempo);
        let galley = text(ui, &Text::BpmIs.with(&bpm), MID, colour(c.led));
        let at = pos2(x, line.center().y - galley.size().y / 2.0);
        x += galley.size().x + ITEM_GAP;
        ui.painter().galley(at, galley, colour(c.led));
    }
    x = click(ui, line, x, settings, tokens, actions) + ITEM_GAP;
    let (heard, shown) = phase.words();
    let ink = if phase.red() { c.led_red } else { c.milk_100 };
    let size = MID * GLYPH;
    let glyph_at = pos2(x + size / 2.0, line.center().y);
    let galley = text(ui, &shown.name().to_uppercase(), MID, colour(ink));
    let word = pos2(
        glyph_at.x + size / 2.0 + GLYPH_GAP,
        line.center().y - galley.size().y / 2.0,
    );
    let end = word.x + galley.size().x;
    let painter = ui.painter();
    paint_glyph(painter, glyph_at, size, phase, ink);
    painter.galley(word, galley, colour(ink));
    let rect = Rect::from_min_max(pos2(x, line.top()), pos2(end, line.bottom()));
    let r = ui.interact(
        rect,
        ui.make_persistent_id("transport state"),
        Sense::hover(),
    );
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(accesskit::Role::Label);
        node.set_label(Text::Transport.name());
        node.set_value(heard.name());
    });
}

/// The metronome's light at `x` on the line: lit and framed when on,
/// faded when off; a tap switches it. Returns where it ends.
fn click(
    ui: &Ui,
    line: Rect,
    x: f32,
    settings: &Settings,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) -> f32 {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let on = settings.metronome.on;
    let ink = if on {
        colour(c.led)
    } else {
        colour(c.milk_100).gamma_multiply(CLICK_OFF)
    };
    let galley = text(ui, &Text::Click.name().to_uppercase(), MID, ink);
    let rect = Rect::from_min_size(
        pos2(x, line.top()),
        vec2(galley.size().x + 2.0 * CLICK_PAD, line.height()),
    );
    // The light is small; its hit area is a finger, around it.
    let hit = Rect::from_center_size(
        rect.center(),
        rect.size().max(egui::Vec2::splat(s.touch_min)),
    );
    let r = ui.interact(hit, ui.make_persistent_id("click"), Sense::click());
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, Text::Click.name()));
    let r = tip(r, Text::Click);
    match crate::view::press(ui, &r) {
        Some(Press::Tap) => {
            let mut next = settings.clone();
            next.metronome.on = !on;
            actions.push(Action::Settings(next));
        }
        Some(Press::Hold) => {
            let sheet = Sheet::Metronome { inside: false };
            actions.push(Action::Sheet(Some(sheet)));
        }
        None => {}
    }
    let painter = ui.painter();
    let corner = CornerRadius::same(2);
    if on {
        painter.rect_stroke(rect, corner, Stroke::new(1.0, ink), StrokeKind::Inside);
    }
    let at = pos2(
        rect.left() + CLICK_PAD,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(at, galley, ink);
    if r.has_focus() {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus_led));
        painter.rect_stroke(rect.expand(2.0), corner, ring, StrokeKind::Outside);
    }
    rect.right()
}

/// One line of the values' type.
fn text(ui: &Ui, text: &str, size: f32, ink: Color32) -> Arc<Galley> {
    let font = FontId::new(size, FontFamily::Monospace);
    ui.painter().layout_no_wrap(text.to_owned(), font, ink)
}

/// The transport's glyph, `size` across at `centre`: a quarter-filled
/// ring counting in, a dot recording, a ring armed, a triangle playing,
/// a square stopped. Drawn, not set, so it needs no font to carry it;
/// near recording it glows.
fn paint_glyph(painter: &Painter, centre: Pos2, size: f32, phase: Phase, ink: Rgba) {
    let r = size / 2.0;
    if phase.red() {
        painter.add(halo(
            centre,
            r + GLOW,
            colour(ink).gamma_multiply(GLOW_FROM),
        ));
    }
    let ink = colour(ink);
    let ring = Stroke::new((size * 0.14).max(1.0), ink);
    match phase {
        Phase::Counting => {
            painter.circle_stroke(centre, r - ring.width / 2.0, ring);
            painter.add(quarter(centre, r, ink));
        }
        Phase::Recording => {
            painter.circle_filled(centre, r, ink);
        }
        Phase::Armed => {
            painter.circle_stroke(centre, r - ring.width / 2.0, ring);
        }
        Phase::Playing => {
            let points = vec![
                pos2(centre.x - r * 0.8, centre.y - r),
                pos2(centre.x + r, centre.y),
                pos2(centre.x - r * 0.8, centre.y + r),
            ];
            painter.add(Shape::convex_polygon(points, ink, Stroke::NONE));
        }
        Phase::Stopped => {
            let square = Rect::from_center_size(centre, vec2(size, size) * 0.85);
            painter.rect_filled(square, 0.0, ink);
        }
    }
}

/// The upper right quarter of the disc at `centre`.
fn quarter(centre: Pos2, r: f32, ink: Color32) -> Mesh {
    const SIDES: u32 = 8;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(centre, ink);
    for i in 0..=SIDES {
        let a = -core::f32::consts::FRAC_PI_2 * (1.0 - i as f32 / SIDES as f32);
        mesh.colored_vertex(centre + r * vec2(a.cos(), a.sin()), ink);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    mesh
}

/// A soft disc `reach` round `centre`, `ink` at the middle, clear at the
/// edge: a light's glow on the glass.
fn halo(centre: Pos2, reach: f32, ink: Color32) -> Mesh {
    const SIDES: u32 = 24;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(centre, ink);
    for i in 0..SIDES {
        let a = i as f32 / SIDES as f32 * core::f32::consts::TAU;
        mesh.colored_vertex(
            centre + reach * vec2(a.cos(), a.sin()),
            Color32::TRANSPARENT,
        );
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SIDES);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::PPQ;

    #[test]
    fn bars_and_beats_count_from_one_in_four_four() {
        let bar_beat = |ticks| bar_beat(&Meter::default(), ticks);
        assert_eq!(bar_beat(0.0), (1, 1));
        assert_eq!(bar_beat(PPQ - 0.5), (1, 1));
        assert_eq!(bar_beat(PPQ), (1, 2));
        assert_eq!(bar_beat(3.0 * PPQ), (1, 4));
        assert_eq!(bar_beat(4.0 * PPQ), (2, 1));
        assert_eq!(bar_beat(-1.0), (1, 1));
    }
}
