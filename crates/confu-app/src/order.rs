//! The order of an instrument's sections, a view preference the player
//! sets with each section's grip: drawn up or down past the others, or
//! moved by Alt and an arrow while it has the focus. The settings keep it
//! by module, never the song, so a song sounds the same everywhere.

use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{
    Color32, EventFilter, Id, Key, Modifiers, Painter, Rect, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo,
};

use crate::fittings::knob::ring;
use crate::pull::{self, State};

/// The grip's dots: two columns of three, in a sixteenth of its side.
const DOTS: [f32; 3] = [3.5, 8.0, 12.5];
const COLUMNS: [f32; 2] = [5.5, 10.5];
const DOT: f32 = 1.5;

/// `items` in `order`; those it does not name keep their own order after
/// the named ones.
pub fn ordered<T>(items: Vec<T>, name: impl Fn(&T) -> &str, order: &[String]) -> Vec<T> {
    let mut ranked: Vec<(usize, T)> = (items.into_iter().enumerate())
        .map(|(i, item)| {
            let at = order.iter().position(|n| n == name(&item));
            (at.unwrap_or(order.len() + i), item)
        })
        .collect();
    confu_widgets::sort_few_by(&mut ranked, |a, b| a.0 > b.0);
    ranked.into_iter().map(|(_, item)| item).collect()
}

/// `names` with the one at `from` moved to `to`.
pub fn moved(names: &[&str], from: usize, to: usize) -> Vec<String> {
    let mut next: Vec<String> = names.iter().map(|&n| n.to_owned()).collect();
    if from < next.len() {
        let name = next.remove(from);
        next.insert(to.min(next.len()), name);
    }
    next
}

/// A grip's dots in `ink`, as large as `rect` holds: what a finger may
/// drag looks the same everywhere.
pub(crate) fn dots(painter: &Painter, rect: Rect, ink: Color32) {
    let side = rect.width().min(rect.height());
    let corner = rect.center() - egui::Vec2::splat(side / 2.0);
    for y in DOTS {
        for x in COLUMNS {
            let at = corner + egui::vec2(x, y) * side / 16.0;
            painter.circle_filled(at, DOT * side / 16.0, ink);
        }
    }
}

/// The grip of the section `index` named `name`, in `rect`, among the
/// sections drawn in `slots`, one under the other or side by side, its dots
/// in `ink`: where the player moved it, if they did.
pub fn grip(
    ui: &mut Ui,
    (rect, clip): (Rect, Rect),
    (name, index, slots): (&str, usize, &[Rect]),
    (label, ink): (&str, Color32),
    tokens: &Tokens,
) -> Option<usize> {
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return None;
    }
    let id = Id::unique(("section grip", name));
    let r = ui.interact(shown, id, Sense::DRAG | Sense::focusable_noninteractive());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let c = &tokens.colours;
    let painter = ui.painter();
    let pull = pull::of(ui, &r);
    let strong = r.hovered() || pull.is_some();
    let ink = ink.gamma_multiply(if strong { 1.0 } else { 0.6 });
    dots(&painter.with_clip_rect(clip), rect, ink);
    ring(ui, &r, tokens);
    let last = slots.len().saturating_sub(1);
    let across = matches!(slots, [a, b, ..] if b.left() >= a.right());
    let mut to = None;
    if r.has_focus() {
        // Alt and the arrows move it; the arrows alone keep the focus.
        let filter = EventFilter {
            vertical_arrows: !across,
            horizontal_arrows: across,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        let [back, on] = match across {
            true => [Key::ArrowLeft, Key::ArrowRight],
            false => [Key::ArrowUp, Key::ArrowDown],
        };
        let (back, on) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::ALT, back),
                i.consume_key(Modifiers::ALT, on),
            )
        });
        if back && index > 0 {
            to = Some(index - 1);
        } else if on && index < last {
            to = Some(index + 1);
        }
    }
    // A drag drops it on the section the finger is over.
    let over = pull.and_then(|pull| {
        let before = |s: &Rect| match across {
            true => pull.at.x < s.right(),
            false => pull.at.y < s.bottom(),
        };
        let at = slots.iter().position(before).unwrap_or(last);
        (at != index).then_some((at, pull.state))
    });
    match over {
        Some((at, State::Held)) => {
            let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(c.focus_led));
            let slot = slots[at].expand(2.0);
            painter.rect_stroke(slot, 4.0, stroke, StrokeKind::Outside);
        }
        Some((at, State::Dropped)) => to = Some(at),
        Some((_, State::Cancelled)) | None => {}
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_keep_the_order_given_and_their_own_after_it() {
        let order = ["amp", "source"].map(str::to_owned);
        let items = vec!["source", "filter", "amp"];
        assert_eq!(ordered(items, |s| s, &order), ["amp", "source", "filter"]);
        assert_eq!(
            moved(&["source", "filter", "amp"], 2, 1),
            ["source", "amp", "filter"]
        );
        assert_eq!(
            moved(&["source", "filter", "amp"], 0, 9),
            ["filter", "amp", "source"]
        );
    }
}
