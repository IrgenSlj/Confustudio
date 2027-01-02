//! The glass right of the transport column (D4), over the picture: one
//! line with the tempo, the engine's load, the selected track's name,
//! where the transport stands, and the pattern edited between the keys
//! that turn it. A tap on the tempo switches the metronome, a hold opens
//! how it clicks; its unit lights while it is on. The lines under the
//! picture are the [`card`](crate::card)'s.

use confu_engine::status::Status;
use confu_sdk::Meter;
use confu_session::{Select, Session, State};
use confu_song::Project;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::{self, Role};
use egui::epaint::{Mesh, StrokeKind};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use std::sync::Arc;

use crate::action::Action;
use crate::action::Target;
use crate::action::{Page, Sheet};
use crate::asks::near;
use crate::asks::{Press, tip};
use crate::seq::light;
use crate::settings::Settings;
use crate::sliders;

/// Around the glass's content, and at least between the head's items.
const PAD: f32 = 12.0;
const LEAST: f32 = 10.0;
/// The head's middle, its figures' type, their units' and the gap between.
const HEAD: f32 = 27.0;
const BIG: f32 = 20.5;
const UNIT: f32 = 12.0;
const UNIT_GAP: f32 = 4.0;
/// Between the transport's glyph and the figures it stands by.
const GLYPH_GAP: f32 = 7.0;
const GLYPH: f32 = 11.0;
/// How far the pattern's name stands from the chevrons that turn it, their
/// size, and one that turns no further.
const TURN: f32 = 13.0;
const ARM: Vec2 = vec2(4.0, 5.0);
const SPENT: f32 = 0.45;
/// Under the head and over the two lines at the foot: the picture's room.
const PICTURE: [f32; 2] = [50.0, 48.0];
/// A warning's type.
const MID: f32 = 15.0;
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
    /// Armed, and stopped or stopping: Play counts in.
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
            _ if transport.recording() => Self::Recording,
            _ if transport.armed() => Self::Armed,
            _ if playing => Self::Playing,
            _ => Self::Stopped,
        }
    }

    /// What a screen reader hears.
    fn heard(self) -> Text {
        match self {
            Self::Counting => Text::Count,
            Self::Recording => Text::Rec,
            Self::Armed => Text::Armed,
            Self::Playing => Text::Play,
            Self::Stopped => Text::Stop,
        }
    }

    /// Red while recording is near: armed, counting in or recording.
    fn red(self) -> bool {
        matches!(self, Self::Counting | Self::Recording | Self::Armed)
    }
}

/// The share of its time from which the engine's load shows.
const BUSY: f32 = 0.7;

/// The bar and the beat, from one, `ticks` into the song by the engine's
/// clock.
pub fn bar_beat(meter: &Meter, ticks: f64) -> (u64, u64) {
    let bar = meter.bar_at(ticks);
    (bar.index + 1, bar.beat_at(ticks) + 1)
}

/// Where the display sits on the glass: left of the slider wheel, or as
/// `wide` as the glass where there is none.
pub fn display(glass: Rect, wide: bool) -> Rect {
    let whole = glass.shrink(PAD);
    if wide {
        whole
    } else {
        whole.with_max_x(wheel(glass).left() - PAD)
    }
}

/// Where the slider wheel sits on the glass: right of the display.
pub fn wheel(glass: Rect) -> Rect {
    glass.with_min_x(glass.right() - sliders::WIDE)
}

/// Where the picture sits on `display`: between the head and the lines at
/// the foot.
pub fn body(glass: Rect, display: Rect) -> Rect {
    let [head, foot] = PICTURE;
    display
        .with_min_y(glass.top() + head)
        .with_max_y(glass.bottom() - foot)
}

/// Draws the head over `display`: `engine` is what the engine last said. It
/// names the track, or what stands in its place.
pub fn show(
    ui: &Ui,
    (glass, display, instead): (Rect, Rect, Option<String>),
    session: &Session,
    (engine, settings): (Option<&Status>, &Settings),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let c = &tokens.colours;
    let project = session.project();
    let phase = Phase::of(session);
    let ink = colour(c.screen_ink);
    let set = |words: &str| text(ui, words, BIG, ink);
    let unit = |words: Text, ink| text(ui, words.name(), UNIT, ink);
    let grey = colour(c.grey_400).gamma_multiply(0.8);

    let on = settings.metronome.on;
    let tempo = (project.song(session.cue().song)).map(|_| {
        let tempo = crate::app::tempo(session, engine.map(|status| status.led));
        set(&format!("{tempo:.0}"))
    });
    let bpm = unit(Text::Bpm, if on { colour(c.led) } else { grey });
    let load = engine.filter(|s| settings.status && busy(ui, s)).map(|s| {
        let strained = s.strained();
        let percent = (s.steady * 100.0).round().clamp(0.0, 999.0);
        let ink = if strained { colour(c.orange_led) } else { ink };
        (percent, text(ui, &format!("{percent:.0}%"), BIG, ink))
    });
    let cpu = unit(Text::Cpu, grey);
    let ticks = engine.map_or(0.0, |status| status.ticks);
    let (bar, beat) = bar_beat(&session.cue().meter(project), ticks);
    let stands = format!("{bar}.{beat}");
    let figures = set(&stands);
    let shown = session.selection().pattern();
    let pattern = project.pattern(shown).map(|p| set(&p.name.to_uppercase()));

    // Figures keep the room of their usual digits, so nothing moves as
    // they count.
    let digit = figures.size().x / stands.len() as f32;
    let room = |wide: f32, digits: f32| wide.max(digits * digit);
    let tempo_wide =
        room(tempo.as_ref().map_or(0.0, |g| g.size().x), 3.0) + UNIT_GAP + bpm.size().x;
    let load_wide = (load.as_ref()).map_or(0.0, |(_, g)| {
        room(g.size().x, 3.0) + UNIT_GAP + cpu.size().x
    });
    let stands_wide = GLYPH + GLYPH_GAP + room(figures.size().x, 4.0);
    let turns = 2.0 * (TURN + ARM.x);
    let pattern_wide = pattern.as_ref().map_or(0.0, |g| g.size().x + turns);
    let gaps = if load.is_some() { 4.0 } else { 3.0 };
    let rest = display.width() - tempo_wide - load_wide - stands_wide - pattern_wide;
    let room = (rest - gaps * LEAST).max(0.0);
    let name = match instead {
        Some(words) => Some(text(ui, &words.to_uppercase(), BIG, colour(c.led))),
        None => name(ui, room, session, tokens),
    };
    let gap = (rest - name.as_ref().map_or(0.0, |g| g.size().x)) / gaps;
    let y = glass.top() + HEAD;
    let foot = y + figures.size().y / 2.0;
    let painter = ui.painter();
    let big = |x: f32, galley: Arc<Galley>| {
        painter.galley(pos2(x, y - galley.size().y / 2.0), galley, ink);
    };
    // A unit stands on its figure's line.
    let small = |x: f32, galley: Arc<Galley>| {
        let up = (BIG - UNIT) * 0.27;
        painter.galley(pos2(x, foot - up - galley.size().y), galley, grey);
    };
    let reach = tokens.sizes.touch_min;
    let row = |from: f32, wide: f32| {
        Rect::from_center_size(pos2(from + wide / 2.0, y), vec2(wide, reach))
    };

    let mut x = display.left();
    if let Some(tempo) = tempo {
        let ends = x + tempo.size().x + UNIT_GAP;
        big(x, tempo);
        small(ends, bpm);
        click(ui, row(x, tempo_wide), settings, tokens, actions);
    }
    x += tempo_wide + gap;
    if let Some((percent, galley)) = load {
        let ends = x + galley.size().x + UNIT_GAP;
        big(x, galley);
        small(ends, cpu);
        meter(ui, row(x, load_wide), percent);
        x += load_wide + gap;
    }
    if let Some(name) = name {
        let wide = name.size().x;
        big(x, name);
        x += wide;
    }
    x += gap;
    let glyph = Rect::from_center_size(pos2(x + GLYPH / 2.0, y), Vec2::splat(GLYPH));
    let glyph_ink = if phase.red() { c.led_red } else { c.screen_ink };
    paint_glyph(painter, glyph.center(), GLYPH, phase, glyph_ink);
    label(ui, glyph, Text::Transport, phase.heard().name());
    let from = pos2(glyph.right() + GLYPH_GAP, y - figures.size().y / 2.0);
    label(
        ui,
        Rect::from_min_size(from, figures.size()),
        Text::Position,
        &stands,
    );
    painter.galley(from, figures, ink);
    if let Some(pattern) = pattern {
        let place = row(display.right() - pattern_wide, pattern_wide);
        edited(ui, place, session, pattern, tokens, actions);
    }
}

/// Whether the engine's steady load is worth a look: from [`BUSY`], until
/// it falls well under that.
fn busy(ui: &Ui, engine: &Status) -> bool {
    let id = egui::Id::unique("cpu busy");
    let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let least = if was { BUSY - 0.1 } else { BUSY };
    let busy = engine.steady >= least;
    if busy != was {
        ui.data_mut(|d| d.insert_temp(id, busy));
    }
    busy
}

/// What a screen reader hears at `rect`: `name` and its `value`.
pub(crate) fn label(ui: &Ui, rect: Rect, name: Text, value: &str) {
    let r = ui.interact(rect, ui.make_persistent_id(name.name()), Sense::hover());
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(accesskit::Role::Label);
        node.set_label(name.name());
        node.set_value(value);
    });
}

/// The engine's load at `rect`, for a screen reader, and its tip.
fn meter(ui: &Ui, rect: Rect, percent: f32) {
    let r = ui.interact(rect, ui.make_persistent_id("cpu"), Sense::hover());
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(accesskit::Role::Meter);
        node.set_label(Text::Cpu.name());
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_numeric_value(f64::from(percent));
        node.set_value(format!("{percent:.0}%"));
    });
    tip(r, Text::Cpu);
}

/// The pattern edited, its `name` in `place` between the keys that turn to
/// the one before and the one after: each a finger wide, from the name's
/// middle out.
fn edited(
    ui: &Ui,
    place: Rect,
    session: &Session,
    name: Arc<Galley>,
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let c = &tokens.colours;
    let patterns = session.project().patterns();
    let shown = session.selection().pattern();
    let Some(at) = patterns.iter().position(|p| p.id == shown) else {
        return;
    };
    let ink = colour(c.screen_ink);
    ui.painter()
        .galley(place.center() - name.size() / 2.0, name, ink);
    let wide = tokens.sizes.touch_min.max(place.width() / 2.0);
    let middle = place.center().x;
    for (from, by, to, label) in [
        (
            middle - wide,
            -1.0,
            at.checked_sub(1),
            Text::PreviousPattern,
        ),
        (middle, 1.0, Some(at + 1), Text::NextPattern),
    ] {
        let to = to.and_then(|to| patterns.get(to)).map(|p| p.id);
        let sense = to.map_or(Sense::hover(), |_| Sense::click());
        let hit = Rect::from_min_size(pos2(from, place.top()), vec2(wide, place.height()));
        let r = ui.interact(hit, ui.make_persistent_id(label.name()), sense);
        near(ui, &r);
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, to.is_some(), label.name()));
        if let Some(to) = to.filter(|_| r.clicked()) {
            actions.push(Action::Select(Select::Pattern(to)));
        }
        let ink = ink.gamma_multiply(if to.is_some() { 1.0 } else { SPENT });
        let tip = pos2(middle + by * place.width() / 2.0, place.center().y);
        let back = -by * ARM.x;
        let ends = [tip + vec2(back, ARM.y), tip, tip + vec2(back, -ARM.y)];
        (ui.painter()).add(Shape::line(ends.to_vec(), Stroke::new(2.0, ink)));
        if r.has_focus() {
            ring(ui, hit.shrink2(vec2(2.0, 10.0)), tokens);
        }
    }
}

/// The ring round what the keys move.
fn ring(ui: &Ui, rect: Rect, tokens: &Tokens) {
    let line = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
    ui.painter()
        .rect_stroke(rect, 2.0, line, StrokeKind::Outside);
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
    let ui = crate::node::node(ui, display, "clearing", (Role::Alert, &label));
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

/// The selected track's name in its own light, marked when it is muted,
/// cut short to fit `wide`.
fn name(ui: &Ui, wide: f32, session: &Session, tokens: &Tokens) -> Option<Arc<Galley>> {
    let project = session.project();
    let track = (session.selection().track())
        .and_then(|seq| project.tracks().iter().find(|t| t.seq == seq))?;
    let mut text = track.name.to_uppercase();
    if session.mutes().muted(track.seq) {
        text.push_str(" ·M");
    }
    let ink = colour(light(track, tokens)[1]);
    let mut job = LayoutJob::single_section(
        text,
        TextFormat::simple(FontId::new(BIG, FontFamily::Monospace), ink),
    );
    job.wrap = TextWrapping::truncate_at_width(wide);
    Some(ui.painter().layout_job(job))
}

/// The metronome's switch over the tempo at `rect`: a tap switches it, a
/// hold opens how it clicks.
fn click(ui: &Ui, rect: Rect, settings: &Settings, tokens: &Tokens, actions: &mut Vec<Action>) {
    let on = settings.metronome.on;
    let r = ui.interact(rect, ui.make_persistent_id("click"), Sense::click());
    near(ui, &r);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, Text::Click.name()));
    let r = tip(r, Text::Click);
    match crate::asks::press(ui, &r) {
        Some(Press::Tap) => {
            let mut next = settings.clone();
            next.metronome.on = !on;
            actions.push(Action::Settings(next));
        }
        Some(Press::Hold) => {
            let sheet = Sheet::Settings(Page::Metronome);
            actions.push(Action::Sheet(Some(sheet)));
        }
        None => {}
    }
    if r.has_focus() {
        ring(ui, rect.shrink2(vec2(0.0, 10.0)), tokens);
    }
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
