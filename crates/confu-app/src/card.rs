//! The status card at the display's foot: what the page says about the
//! engine and itself, a line a slot, with a cross that hides it. While it
//! is switched off, only what the page told, such as an engine that
//! stopped, still shows.

use confu_engine::status::Status;
use confu_engine::{Step, load};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit;
use egui::{Align2, FontFamily, FontId, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::app::Action;
use crate::view::tip;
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
/// The close key's cross, in lines across, and its stroke.
const CROSS: f32 = 2.0;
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
    let percent = engine.map(|s| (s.load * 100.0).round().clamp(0.0, 999.0));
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
    let height = PAD * 2.0 + line * lines.len() as f32;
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
        pos2(card.right() - CROSS * line - PAD, card.top() + PAD),
        vec2(CROSS * line, CROSS * line),
    );
    let text = painter.with_clip_rect(card.with_max_x(cross.left()).shrink(PAD / 2.0));
    for (i, said) in lines.iter().enumerate() {
        let state = i == 0 && on;
        let ink = if state && strained {
            colour(c.orange_led)
        } else {
            ink
        };
        let at = pos2(
            card.left() + PAD,
            card.top() + PAD + line * i as f32 + line / 2.0,
        );
        text.text(at, Align2::LEFT_CENTER, said, font.clone(), ink);
    }
    if let Some(percent) = percent.filter(|_| on) {
        let first = Rect::from_min_size(card.min, vec2(cross.left() - card.left(), PAD + line));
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
    let hit = cross.expand(PAD).intersect(card);
    let r = ui.interact(hit, ui.make_persistent_id("close status"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::CloseStatus.name()));
    let arm = cross.shrink(cross.width() * 0.22);
    let stroke = Stroke::new(
        CROSS_STROKE,
        if r.hovered() {
            colour(c.screen_ink)
        } else {
            ink
        },
    );
    painter.line_segment([arm.left_top(), arm.right_bottom()], stroke);
    painter.line_segment([arm.left_bottom(), arm.right_top()], stroke);
    if r.clicked() {
        actions.push(Action::Dismiss);
    }
}
