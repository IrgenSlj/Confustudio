//! Draw only the visible consoles and share the groovebox's live view between
//! its tabs, which address the same session.

use std::rc::Rc;
use std::sync::Arc;

use egui::epaint::shape_transform::adjust_colors;
use egui::{Color32, Id, Sense, Shape, TextureId, UiBuilder};

use crate::product::Change;
use crate::setup::Console;
use crate::stage::OUTBOARD;

use super::*;

pub(super) fn draw_setup(
    ui: &mut Ui,
    bench: Bench,
    setup: Setup,
    looks: &Looks,
    mut draw: impl FnMut(&mut Ui, Bench, Option<usize>, &Look),
) -> Option<Action> {
    let screen = ui.clip_rect();
    let visible = |console: &Console| screen.intersects(console.rect(bench.room).expand(OUTBOARD));
    let faces = || setup.drawn().filter(|c| visible(c));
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
    let mut picked = None;
    for &console in faces() {
        let device = console.rect(bench.room);
        let local = Bench {
            device,
            product: console.product,
            tab: console.tab,
            ..bench
        };
        if console.product != Product::Gb1 {
            ui.scope_builder(UiBuilder::new().id_salt(("console", console.tab)), |ui| {
                let look = looks.of(&bench.set, console.tab);
                draw(ui, local, bench.set.slot_at(console.tab), &look);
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
            if copies.clone().next().is_some() {
                let source = looks.apart(&bench.set, console.tab);
                draw(ui, local, None, &source);
                ui.set_clip_rect(screen);
                let copies = copies.map(|c| (*c, looks.apart(&bench.set, c.tab)));
                repeat_groovebox(ui, first, (device, &source), bench.room, copies);
            } else {
                draw(ui, local, None, &looks.of(&bench.set, console.tab));
                ui.set_clip_rect(screen);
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
/// again for each of the `copies`, each in its own look, told apart as
/// the source is.
fn repeat_groovebox(
    ui: &Ui,
    first: usize,
    (source, worn): (Rect, &Look),
    room: Rect,
    copies: impl Iterator<Item = (Console, Rc<Look>)>,
) {
    let screen = ui.clip_rect();
    let layer = ui.layer_id();
    let copies: Vec<_> = copies
        .map(|(console, own)| {
            let dye = Dye::between(&worn.tokens, &own.tokens);
            (console, dye, crate::parts::worn(ui.ctx(), &own))
        })
        .collect();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        let shapes: Vec<_> = list.all_entries().skip(first).cloned().collect();
        for (console, dye, ramps) in copies {
            let by = console.rect(room).min - source.min;
            for drawn in &shapes {
                let clip = drawn.clip_rect.translate(by).intersect(screen);
                if clip.is_positive() {
                    let mut shape = drawn.shape.clone();
                    shape.translate(by);
                    if let Some(dye) = dye {
                        adjust_colors(&mut shape, move |c| dye.turn(c));
                        wear(&mut shape, &ramps);
                    }
                    list.add(clip, shape);
                }
            }
        }
    });
}

/// Gives the meshes of `shape` the second texture of each pair for the
/// first.
fn wear(shape: &mut Shape, ramps: &[(TextureId, TextureId)]) {
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| wear(shape, ramps)),
        Shape::Mesh(mesh) => {
            if let Some((_, own)) = ramps.iter().find(|(worn, _)| *worn == mesh.texture_id) {
                Arc::make_mut(mesh).texture_id = *own;
            }
        }
        _ => {}
    }
}

/// The most colours two looks differ in.
const DYES: usize = 96;

/// Turns the colours of one look into those of another, in shapes already
/// drawn. Small and flat, as egui's own recolouring wants it.
#[derive(Clone, Copy)]
struct Dye {
    from: [Color32; DYES],
    to: [Color32; DYES],
    len: usize,
}

impl Dye {
    /// Between two looks [told apart](Tokens::told_apart); none when they
    /// are one.
    fn between(worn: &Tokens, own: &Tokens) -> Option<Self> {
        let mut dye = Self {
            from: [Color32::TRANSPARENT; DYES],
            to: [Color32::TRANSPARENT; DYES],
            len: 0,
        };
        let named = Tokens::colour_names().filter_map(|n| Some((worn.colour(n)?, own.colour(n)?)));
        let caps = |look: &Tokens| crate::functions::caps(&look.colours);
        let cast = |look: &Tokens| {
            let shadows = Tokens::shadow_names().iter();
            let layers = shadows.flat_map(|name| look.shadow(name).unwrap_or(&[]).to_vec());
            layers.map(|layer| layer.colour).collect::<Vec<_>>()
        };
        let mixed = caps(worn).into_iter().zip(caps(own));
        for (from, to) in named
            .chain(mixed)
            .chain(cast(worn).into_iter().zip(cast(own)))
        {
            let (from, to) = (colour(from), colour(to));
            let known = dye.from[..dye.len].contains(&from);
            if from != to && !known {
                debug_assert!(dye.len < DYES, "room for every colour");
                if dye.len == DYES {
                    break;
                }
                (dye.from[dye.len], dye.to[dye.len]) = (from, to);
                dye.len += 1;
            }
        }
        (dye.len > 0).then_some(dye)
    }

    /// Turns `c`, at whatever strength it is drawn.
    fn turn(&self, c: &mut Color32) {
        let strength = c.a();
        if *c == Color32::PLACEHOLDER || strength == 0 {
            return;
        }
        if strength == u8::MAX {
            let known = self.from[..self.len].iter().position(|from| from == c);
            if let Some(at) = known {
                *c = self.to[at];
            }
            return;
        }
        let faded = |full: Color32| {
            if full.a() == strength {
                full
            } else {
                full.gamma_multiply(f32::from(strength) / f32::from(full.a()))
            }
        };
        // Drawn faint, a colour has lost a little of itself.
        let off = |from: Color32| {
            let (a, b) = (faded(from).to_array(), c.to_array());
            let off = [0, 1, 2].map(|i| a[i].abs_diff(b[i]));
            (off.iter().all(|&n| n <= 1)).then(|| off.iter().sum::<u8>())
        };
        let known = self.from[..self.len].iter().enumerate();
        let nearest = known.filter_map(|(at, &from)| Some((off(from)?, at))).min();
        if let Some((_, at)) = nearest {
            *c = faded(self.to[at]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::product::{Product, Set};
    use confu_widgets::tokens::STUDIO;

    /// A second groovebox drawn from the first wears its own look: its
    /// body, its keys at rest, and a colour drawn faint.
    #[test]
    fn a_console_drawn_again_wears_its_own_look() {
        let mut set = Set::default();
        set.change(Change::Add(Product::Gb1));
        let looks = Looks::new(STUDIO, &[]).expect("a theme");
        let (first, second) = (looks.apart(&set, 0), looks.apart(&set, 2));
        for (worn, own) in [(&first, &second), (&second, &first)] {
            let dye = Dye::between(&worn.tokens, &own.tokens).expect("they differ");
            let turned = |from: Color32| {
                let mut c = from;
                dye.turn(&mut c);
                c
            };
            let (from, to) = (&worn.tokens.colours, &own.tokens.colours);
            assert_eq!(turned(colour(from.body)), colour(to.body));
            let caps = |c| colour(crate::functions::caps(c)[0]);
            assert_eq!(turned(caps(from)), caps(to), "a key at rest");
            let faint = |c| colour(c).gamma_multiply(0.4);
            assert_eq!(turned(faint(from.body)), faint(to.body), "drawn faint");
            assert_eq!(
                turned(colour(from.on_led)),
                colour(to.on_led),
                "one both have"
            );
            // Both are orange on one of the two consoles.
            assert_eq!(turned(colour(from.knob_cap)), colour(to.knob_cap));
            assert_eq!(turned(colour(from.track_lead)), colour(to.track_lead));
        }
        assert!(Dye::between(&first.tokens, &first.tokens).is_none());
    }
}
