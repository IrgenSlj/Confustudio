//! The status card at the display's foot: what the page says about the
//! engine and itself, a line a slot, with a cross that hides it. It is as
//! tall as the cross, two lines, and a finger or the wheel scrolls the
//! rest through it; while there are more, a key beside the cross grows it
//! to every line, as far as the display's top, and back. While it is
//! switched off, only what the page told, such as an engine that stopped,
//! still shows.

use confu_engine::status::Status;
use confu_engine::{Step, load};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit;
use egui::{Align2, FontFamily, FontId, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::app::Action;
use crate::pull;
use crate::view::tip;
use crate::wheel;
use crate::wire::note;

/// The card stands this far in from the display's edges.
const INSET: f32 = 8.0;
/// Its text stands this far in from its own edges.
const PAD: f32 = 6.0;
/// A line's height, as a share of the font's size.
const LEADING: f32 = 1.4;
/// The ink's opacity while the load is easy, and the card's.
const INK: f32 = 0.8;
const GROUND: f32 = 0.92;
/// The lines in view at once, and the close key's cross beside them, in
/// lines across; and its stroke.
const SHOWN: f32 = 2.0;
const CROSS_STROKE: f32 = 2.0;

/// The page's lines, by slot ([`note`]).
#[derive(Clone, Debug, Default)]
pub struct Notes([String; 6]);

impl Notes {
    /// Keeps `text` in `slot`; returns whether it changed. A slot past
    /// the last is let go.
    pub fn set(&mut self, slot: u32, text: String) -> bool {
        let line = usize::try_from(slot).ok().and_then(|i| self.0.get_mut(i));
        match line {
            Some(line) if *line != text => {
                *line = text;
                true
            }
            _ => false,
        }
    }

    /// Lets go of what the page told.
    pub fn dismiss(&mut self) {
        self.0[usize::from(note::TOLD)].clear();
    }

    fn told(&self) -> &str {
        &self.0[usize::from(note::TOLD)]
    }
}

/// How much of the display's foot the card takes at rest: none while it
/// does not show.
pub fn rests((engine, notes, on): (bool, &Notes, bool), tokens: &Tokens) -> f32 {
    let told = !notes.told().is_empty();
    if !told && !(on && (engine || notes.0.iter().any(|l| !l.is_empty()))) {
        return 0.0;
    }
    let line = tokens.styles.value_11.size * LEADING;
    INSET + PAD * 2.0 + line * SHOWN
}

/// Draws the card on `display`: `engine` is the engine's fresh status,
/// `on` whether the settings show the card.
pub fn show(
    ui: &Ui,
    display: Rect,
    (engine, notes, on): (Option<&Status>, &Notes, bool),
    tokens: &Tokens,
    actions: &mut Vec<Action>,
) {
    let c = &tokens.colours;
    let percent = engine.map(|s| (s.steady * 100.0).round().clamp(0.0, 999.0));
    let mut lines: Vec<String> = if on {
        (notes.0.iter())
            .filter(|l| !l.is_empty())
            .cloned()
            .collect()
    } else if notes.told().is_empty() {
        Vec::new()
    } else {
        vec![notes.told().to_owned()]
    };
    // A host that says nothing still shows the load.
    if on
        && notes.0[usize::from(note::STATE)].is_empty()
        && let Some(percent) = percent
    {
        lines.insert(0, Text::CpuIs.with(format!("{percent:.0}%")));
    }
    if lines.is_empty() {
        return;
    }
    let strained = engine.is_some_and(|s| s.load >= load::HIGH || s.step() != Step::Full);
    let ink = colour(c.screen_ink).gamma_multiply(INK);
    let font = FontId::new(tokens.styles.value_11.size, FontFamily::Monospace);
    let line = font.size * LEADING;
    let grown_id = ui.make_persistent_id("status grown");
    let grown = ui.data(|d| d.get_temp::<bool>(grown_id)).unwrap_or(false);
    let rows = if grown { lines.len() as f32 } else { 0.0 }.max(SHOWN);
    let height = (PAD * 2.0 + line * rows).min(display.height() - 2.0 * INSET);
    let card = Rect::from_min_max(
        pos2(display.left() + INSET, display.bottom() - INSET - height),
        display.right_bottom() - vec2(INSET, INSET),
    );
    let painter = ui.painter_at(card);
    painter.rect_filled(card, 4.0, colour(c.screen).gamma_multiply(GROUND));
    painter.rect_stroke(
        card,
        4.0,
        Stroke::new(1.0, ink.gamma_multiply(0.3)),
        egui::StrokeKind::Inside,
    );
    let cross = Rect::from_min_size(
        pos2(card.right() - SHOWN * line - PAD, card.top() + PAD),
        vec2(SHOWN * line, SHOWN * line),
    );
    // The grow key stands left of the cross while there is more to show.
    let grow = (grown || lines.len() as f32 > SHOWN)
        .then(|| cross.translate(vec2(-cross.width() - PAD, 0.0)));
    let keys = grow.unwrap_or(cross).left();
    let view = card.with_max_x(keys).shrink(PAD / 2.0);
    let reach = (PAD * 2.0 + line * lines.len() as f32 - card.height()).max(0.0);
    let scroll = scroll(ui, view, reach, &lines.join("\n"));
    let text = painter.with_clip_rect(view);
    for (i, said) in lines.iter().enumerate() {
        let state = i == 0 && on;
        let ink = if state && strained {
            colour(c.orange_led)
        } else {
            ink
        };
        let at = pos2(
            card.left() + PAD,
            card.top() + PAD + line * i as f32 + line / 2.0 - scroll,
        );
        text.text(at, Align2::LEFT_CENTER, said, font.clone(), ink);
    }
    let first = Rect::from_min_size(card.min, vec2(keys - card.left(), PAD + line))
        .translate(vec2(0.0, -scroll));
    // The figure's tip and meter stand on its line while it is in view.
    if let Some(percent) = percent.filter(|_| on && view.contains(first.center())) {
        let r = ui.interact(first, ui.make_persistent_id("cpu"), Sense::hover());
        let value = format!("{percent:.0}%");
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(accesskit::Role::Meter);
            node.set_label(Text::Cpu.name());
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(100.0);
            node.set_numeric_value(f64::from(percent));
            node.set_value(value);
        });
        tip(r, Text::Cpu);
    }
    let stroke = |r: &egui::Response| {
        let ink = if r.hovered() {
            colour(c.screen_ink)
        } else {
            ink
        };
        Stroke::new(CROSS_STROKE, ink)
    };
    if let Some(grow) = grow {
        let hit = grow.expand(PAD / 2.0).intersect(card);
        let r = ui.interact(hit, grown_id.with("key"), Sense::click());
        let label = Text::AllStatus.name();
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, grown, label));
        // A chevron that points the way the card will go.
        let arm = grow.shrink(grow.width() * 0.28);
        let (point, ends) = if grown {
            (arm.center_bottom(), arm.top())
        } else {
            (arm.center_top(), arm.bottom())
        };
        let ends = [pos2(arm.left(), ends), pos2(arm.right(), ends)];
        painter.line(vec![ends[0], point, ends[1]], stroke(&r));
        tip(r.clone(), Text::AllStatus);
        if r.clicked() {
            ui.data_mut(|d| d.insert_temp(grown_id, !grown));
            ui.ctx().request_repaint();
        }
    }
    let hit = cross.expand(PAD).intersect(card);
    let r = ui.interact(hit, ui.make_persistent_id("close status"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::CloseStatus.name()));
    let arm = cross.shrink(cross.width() * 0.22);
    painter.line_segment([arm.left_top(), arm.right_bottom()], stroke(&r));
    painter.line_segment([arm.left_bottom(), arm.right_top()], stroke(&r));
    if r.clicked() {
        actions.push(Action::Dismiss);
    }
}

/// How far the lines under `view` are scrolled, in points up to `reach`:
/// a drag carries them with the finger, the wheel slides them. View
/// state, kept between frames and never saved. A screen reader reads
/// every line, `said`, scrolled or not.
fn scroll(ui: &Ui, view: Rect, reach: f32, said: &str) -> f32 {
    let id = ui.make_persistent_id("status scroll");
    let board = ui.interact(view, id, Sense::DRAG);
    board.widget_info(|| WidgetInfo::labeled(egui::Role::Log, true, Text::StatusLines.name()));
    ui.ctx()
        .accesskit_node_builder(board.id, |node| node.set_value(said));
    let (was, held) = ui
        .data(|d| d.get_temp::<(f32, f32)>(id))
        .unwrap_or_default();
    let rolled = wheel::slide(ui, &board, (was, reach), ui.ctx().pixels_per_point(), true);
    let pull = pull::of(ui, &board);
    let held = if pull.is_some_and(|p| p.began) {
        was
    } else {
        held
    };
    let now = match pull.filter(|p| p.slides) {
        Some(pull) => held - pull.gone.y,
        None => was + rolled,
    }
    .clamp(0.0, reach);
    ui.data_mut(|d| d.insert_temp(id, (now, held)));
    now
}
