//! Draw only the visible consoles and share the groovebox's live view between
//! its tabs, which address the same session.

use egui::{Id, Sense, UiBuilder};

use crate::product::Change;
use crate::setup::Console;
use crate::stage::OUTBOARD;

use super::*;

pub(super) fn draw_setup(
    ui: &mut Ui,
    bench: Bench,
    setup: Setup,
    tokens: &Tokens,
    mut draw: impl FnMut(&mut Ui, Bench, Option<usize>),
) -> Option<Action> {
    let screen = ui.clip_rect();
    let visible = |console: &Console| screen.intersects(console.rect(bench.room).expand(OUTBOARD));
    let faces = || setup.consoles().iter().filter(|c| visible(c));
    let groovebox = faces()
        .filter(|c| c.product == Product::Gb1)
        .max_by(|a, b| {
            let rank = |c: &Console| {
                (
                    c.tab == bench.set.on(),
                    screen.intersect(c.rect(bench.room)).area(),
                )
            };
            let a = rank(a);
            let b = rank(b);
            a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1))
        });
    let body = |console: &Console| look::body(bench.set.skin_at(console.tab), tokens);
    let mut picked = None;
    for &console in faces() {
        let device = console.rect(bench.room);
        let local = Bench {
            device,
            product: console.product,
            body: body(&console),
            ..bench
        };
        if console.product != Product::Gb1 {
            ui.scope_builder(UiBuilder::new().id_salt(("console", console.tab)), |ui| {
                draw(ui, local, bench.set.slot_at(console.tab));
            });
        } else if groovebox.is_some_and(|gb| gb.tab == console.tab) {
            let copies = faces().filter(|c| c.product == Product::Gb1 && c.tab != console.tab);
            let first = ui
                .ctx()
                .graphics(|g| g.get(ui.layer_id()).map_or(0, |l| l.next_idx().0));
            let clip = copies.clone().fold(screen, |clip, c| {
                clip.union(screen.translate(device.min - c.rect(bench.room).min))
            });
            ui.set_clip_rect(clip);
            draw(ui, local, None);
            ui.set_clip_rect(screen);
            if copies.clone().next().is_some() {
                let copies = copies.map(|c| (*c, body(c)));
                repeat_groovebox(ui, first, (device, local.body), bench.room, copies);
            }
        } else {
            let r = ui.interact(
                device.intersect(screen),
                Id::unique(("groovebox seat", console.tab)),
                Sense::click(),
            );
            let name = Text::ShowConsole.with(bench.set.name_at(console.tab));
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
            if r.clicked() {
                picked = Some(Action::Set(Change::Show(console.tab)));
            }
        }
    }
    picked
}

/// Draws the shapes from `first` on, those of the groovebox at `source`,
/// again for each of the `copies`, each with its own body.
fn repeat_groovebox(
    ui: &Ui,
    first: usize,
    (source, body): (Rect, Rgba),
    room: Rect,
    copies: impl Iterator<Item = (Console, Rgba)>,
) {
    let body = colour(body);
    let screen = ui.clip_rect();
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        let shapes: Vec<_> = list.all_entries().skip(first).cloned().collect();
        for (console, own) in copies {
            let by = console.rect(room).min - source.min;
            for drawn in &shapes {
                let clip = drawn.clip_rect.translate(by).intersect(screen);
                if clip.is_positive() {
                    let mut shape = drawn.shape.clone();
                    shape.translate(by);
                    if let egui::Shape::Rect(r) = &mut shape
                        && r.fill == body
                    {
                        r.fill = colour(own);
                    }
                    list.add(clip, shape);
                }
            }
        }
    });
}
