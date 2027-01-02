//! The pictures on the faces of the pedals and the instruments. The page
//! has the files: a face names the picture it shows, the page fetches it the
//! first time and fills a texture with it, and lets it go some time after it
//! was last shown. Until it is there, and with the artwork off, a face is
//! whole in its plain colour.

use egui::emath::Rot2;
use egui::epaint::{Mesh, RectShape};
use egui::{Color32, Context, CornerRadius, Id, Painter, Rect, TextureId, Vec2, pos2, vec2};

/// How many pictures stay for a while though no face shows them: a face the
/// player comes back to is there at once.
const SPARE: usize = 12;
/// A whole picture.
pub const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// A picture the page has or fetches, and the frame that last showed it.
#[derive(Clone)]
struct Print {
    name: String,
    id: TextureId,
    seen: u64,
}

/// The pictures of one context.
#[derive(Clone, Default)]
struct Wall {
    /// The artwork is off: the faces wear their coats.
    bare: bool,
    frame: u64,
    /// The next picture's number: none is used twice.
    next: u64,
    prints: Vec<Print>,
    asked: Vec<(TextureId, String)>,
}

fn wall<R>(ctx: &Context, with: impl FnOnce(&mut Wall) -> R) -> R {
    ctx.data_mut(|d| with(d.get_temp_mut_or_default(Id::NULL)))
}

/// Starts a frame whose faces wear their `artwork`, or not.
pub fn hang(ctx: &Context, artwork: bool) {
    wall(ctx, |w| {
        w.bare = !artwork;
        w.frame += 1;
    });
}

/// Whether the faces drawn in `ctx` wear their artwork.
pub fn worn(ctx: &Context) -> bool {
    !wall(ctx, |w| w.bare)
}

/// Ends the frame: the pictures the page is to fetch, and those it lets go,
/// which no face has shown for longest.
pub fn turn(ctx: &Context) -> (Vec<(TextureId, String)>, Vec<TextureId>) {
    wall(ctx, |w| {
        let mut gone = Vec::new();
        loop {
            let spare = || w.prints.iter().filter(|p| p.seen < w.frame);
            if spare().count() <= SPARE {
                break;
            }
            let Some(old) = spare().map(|p| p.seen).min() else {
                break;
            };
            let at = w.prints.iter().position(|p| p.seen == old);
            gone.extend(at.map(|at| w.prints.remove(at).id));
        }
        (core::mem::take(&mut w.asked), gone)
    })
}

/// The texture of the picture `name`.
pub(crate) fn texture(ctx: &Context, name: &str) -> TextureId {
    wall(ctx, |w| {
        if let Some(print) = w.prints.iter_mut().find(|p| p.name == name) {
            print.seen = w.frame;
            return print.id;
        }
        let id = TextureId::User(w.next);
        w.next += 1;
        w.asked.push((id, name.to_owned()));
        w.prints.push(Print {
            name: name.to_owned(),
            id,
            seen: w.frame,
        });
        id
    })
}

/// Shows the part `uv` of the picture `name` over `rect`, where any of it is
/// seen.
pub fn show(painter: &Painter, (rect, corners): (Rect, CornerRadius), (name, uv): (&str, Rect)) {
    if painter.clip_rect().intersects(rect) {
        let shape = RectShape::filled(rect, corners, Color32::WHITE)
            .with_texture(texture(painter.ctx(), name), uv);
        painter.add(shape);
    }
}

/// The same with its corners square, turned by `angle` about its middle, the
/// picture with it.
pub fn turned(painter: &Painter, (rect, angle): (Rect, f32), (name, uv): (&str, Rect)) {
    if painter.clip_rect().intersects(rect) {
        painter.add(mesh(painter.ctx(), (rect, angle), (name, uv)));
    }
}

/// That, for whoever draws it.
pub fn mesh(ctx: &Context, (rect, angle): (Rect, f32), (name, uv): (&str, Rect)) -> Mesh {
    let mut mesh = Mesh::with_texture(texture(ctx, name));
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    mesh.rotate(Rot2::from_angle(angle), rect.center());
    mesh
}

/// The faces on the one picture that has them all for the lists: the pedals
/// in rows, the instruments under them.
const LISTED: [&str; 19] = [
    "delay",
    "reverb",
    "punch",
    "eq",
    "compressor",
    "echo",
    "fuzz",
    "overdrive",
    "distortion",
    "saturator",
    "ensemble",
    "ducker",
    "autopan",
    "limiter",
    "multiband",
    "piano",
    "acid",
    "poly",
    "mono",
];
/// How many of them are pedals, and stand in a row; a pedal's size there, an
/// instrument's, and the whole picture's.
const PEDALS: usize = 15;
const ACROSS: usize = 5;
const PEDAL: [f32; 2] = [120.0, 80.0];
const INSTRUMENT: f32 = 148.0;
const LIST: [f32; 2] = [600.0, 388.0];

/// Where the face `print` stands on the lists' picture.
fn listed(print: &str) -> Option<Rect> {
    let n = LISTED.iter().position(|p| *p == print)?;
    let (at, size) = if n < PEDALS {
        let place = [n % ACROSS, n / ACROSS].map(|n| n as f32);
        ([place[0] * PEDAL[0], place[1] * PEDAL[1]], PEDAL)
    } else {
        let top = PEDALS.div_ceil(ACROSS) as f32 * PEDAL[1];
        let left = (n - PEDALS) as f32 * INSTRUMENT;
        ([left, top], [INSTRUMENT, INSTRUMENT])
    };
    let whole = vec2(LIST[0], LIST[1]);
    let (at, size) = (Vec2::from(at) / whole, Vec2::from(size) / whole);
    Some(Rect::from_min_size(at.to_pos2(), size))
}

/// The face `print` in a list, over `rect`: its picture, or its `coat` until
/// that is here and with the artwork off.
pub fn list(painter: &Painter, (rect, corners): (Rect, CornerRadius), print: &str, coat: Color32) {
    painter.rect_filled(rect, corners, coat);
    if let Some(uv) = listed(print).filter(|_| worn(painter.ctx())) {
        show(painter, (rect, corners), ("list", uv));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame that shows the pictures `names`; what the page fetches and
    /// what it lets go.
    fn frame(ctx: &Context, names: &[String]) -> (Vec<String>, usize) {
        hang(ctx, true);
        for name in names {
            texture(ctx, name);
        }
        let (asked, gone) = turn(ctx);
        (asked.into_iter().map(|a| a.1).collect(), gone.len())
    }

    #[test]
    fn a_picture_is_fetched_once_and_let_go_when_many_came_after_it() {
        let ctx = Context::default();
        let names: Vec<String> = (0..SPARE + 2).map(|n| n.to_string()).collect();
        assert_eq!(frame(&ctx, &names[..1]), (vec!["0".to_owned()], 0));
        assert_eq!(frame(&ctx, &names[..1]), (vec![], 0), "it is here");
        for name in &names[1..=SPARE] {
            assert_eq!(frame(&ctx, core::slice::from_ref(name)).1, 0);
        }
        // One more, and the first has waited longest.
        assert_eq!(frame(&ctx, &names[SPARE + 1..]).1, 1);
        assert_eq!(frame(&ctx, &names[..1]).0, ["0"], "fetched again");
    }

    #[test]
    fn the_lists_picture_has_every_face() {
        for print in LISTED {
            let place = listed(print).expect("it is on the picture");
            assert!(
                WHOLE.expand(1e-6).contains_rect(place),
                "{print}: {place:?}"
            );
        }
        for face in crate::pedal::FACES {
            assert!(listed(face.print).is_some(), "{}", face.module);
        }
    }

    #[test]
    fn what_is_out_of_sight_is_not_fetched() {
        let ctx = Context::default();
        let seen = Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0));
        let painter = Painter::new(ctx.clone(), egui::LayerId::background(), seen);
        hang(&ctx, true);
        let far = seen.translate(egui::vec2(20.0, 0.0));
        show(&painter, (far, CornerRadius::ZERO), ("far", WHOLE));
        show(&painter, (seen, CornerRadius::ZERO), ("near", WHOLE));
        let asked = turn(&ctx).0;
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].1, "near");
    }
}
