//! The places of the screen that a screen reader reads by name: groups,
//! regions, lists and labels.

use egui::accesskit::{self, Role};
use egui::{Rect, Sense, Ui, UiBuilder};

/// A child of `ui` over `rect` that a screen reader reads as `role`.
pub(crate) fn node(ui: &mut Ui, rect: Rect, salt: &str, (role, label): (Role, &str)) -> Ui {
    let child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt(salt)
            .sense(Sense::hover())
            .accessibility_role(role)
            .accessibility_label(label),
    );
    child
        .ctx()
        .accesskit_node_builder(child.unique_id(), |node| {
            node.set_bounds(accesskit::Rect {
                x0: rect.min.x.into(),
                y0: rect.min.y.into(),
                x1: rect.max.x.into(),
                y1: rect.max.y.into(),
            });
        });
    child
}
