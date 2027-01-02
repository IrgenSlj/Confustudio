//! The products' faces, read from their boards and painted. The bar's tapes
//! above the device, one a kind of the set's ([`crate::set`]), put one on the
//! bench, and add and take away decks.

use std::cell::RefCell;
use std::sync::Arc;

use egui::epaint::Shape;
use egui::{Align2, FontFamily, Id, Pos2, TextureHandle, Ui, vec2};

use confu_widgets::board::{Board, Faces};
use confu_widgets::stretch::Stretch;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;

use crate::faces::{self, Live};
use crate::fonts::Laid;
use crate::look::Look;
use crate::set::{DECKS, Product};

mod tape;

pub use tape::bar;
pub(crate) use tape::{NAME, carried};

/// The board-drawn faces' files, by the names the page fetches them under:
/// each product's paint list, then its control sheet.
pub const FILES: [&str; 6] = [
    "pl1",
    "pl1-controls",
    "mx1-1ch",
    "mx1-2ch",
    "mx1-4ch",
    "mx1-controls",
];

type ReadFace = Result<Arc<Board>, ()>;

#[derive(Default)]
struct Delivery {
    files: [Option<Box<str>>; FILES.len()],
    /// The faces read, by product and look, the last to be read last.
    faces: Vec<(Product, u64, ReadFace)>,
    /// The faces painted so far.
    painted: u64,
}

thread_local! {
    static DELIVERY: RefCell<Delivery> = RefCell::new(Delivery::default());
}

/// Takes a received board file. A later delivery can replace a bad file.
pub fn give(name: &str, text: &str) -> bool {
    let Some(at) = FILES.iter().position(|&f| f == name) else {
        return false;
    };
    DELIVERY.with_borrow_mut(|delivery| {
        if delivery.files[at].as_deref() != Some(text) {
            delivery.files[at] = Some(text.into());
            (delivery.faces)
                .retain(|&(product, ..)| files(product).is_none_or(|f| !f.contains(&at)));
        }
    });
    true
}

/// The full face builds so far, excluding font updates.
pub fn painted() -> u64 {
    DELIVERY.with_borrow(|delivery| delivery.painted)
}

/// Whether any face already requested could not be read.
pub(crate) fn board_failed() -> bool {
    DELIVERY.with_borrow(|delivery| delivery.faces.iter().any(|(.., face)| face.is_err()))
}

/// The files the face of `product` is read from: its paint list and its
/// control sheet, by their places in [`FILES`].
fn files(product: Product) -> Option<[usize; 2]> {
    match product {
        Product::Pl1 => Some([0, 1]),
        Product::Mx1(1) => Some([2, 5]),
        Product::Mx1(2) => Some([3, 5]),
        Product::Mx1(3 | 4) => Some([4, 5]),
        _ => None,
    }
}

/// The most faces kept: every console's in a full set, in either look.
const KEPT_FACES: usize = 2 * (DECKS as usize + 1);

impl Delivery {
    fn file(&self, at: usize) -> Option<&str> {
        #[cfg(not(target_arch = "wasm32"))]
        const BUILT_IN: [&str; 6] = [
            include_str!("../../../assets/boards/pl1.json"),
            include_str!("../../../assets/boards/pl1-controls.json"),
            include_str!("../../../assets/boards/mx1-1ch.json"),
            include_str!("../../../assets/boards/mx1-2ch.json"),
            include_str!("../../../assets/boards/mx1-4ch.json"),
            include_str!("../../../assets/boards/mx1-controls.json"),
        ];
        let given = self.files[at].as_deref();
        #[cfg(not(target_arch = "wasm32"))]
        let given = given.or(Some(BUILT_IN[at]));
        given
    }

    fn face(&mut self, product: Product, look: &Look) -> Option<ReadFace> {
        let [json, sheet] = files(product)?;
        let mut kept = self.faces.iter();
        if let Some((.., face)) = kept.find(|(p, id, _)| (*p, *id) == (product, look.id)) {
            return Some(face.clone());
        }
        let board = if product == Product::Mx1(3) {
            self.face(Product::Mx1(4), look)?
                .and_then(|four| four.without_channel(4).map(Arc::new).ok_or(()))
        } else {
            let (json, sheet) = (self.file(json)?, self.file(sheet)?);
            let board = Board::parse_with(json, sheet, &look.tokens);
            board.map(Arc::new).map_err(|_| ())
        };
        if self.faces.len() == KEPT_FACES {
            drop(self.faces.remove(0));
        }
        self.faces.push((product, look.id, board.clone()));
        Some(board)
    }
}

#[cfg(test)]
pub(crate) fn board(product: Product, stage: bool) -> Option<Arc<Board>> {
    use confu_widgets::tokens::{STAGE, STUDIO};
    let theme = if stage { STAGE } else { STUDIO };
    let looks = crate::look::Looks::new(theme, &[]);
    let look = looks.expect("a built-in theme").all;
    DELIVERY
        .with_borrow_mut(|delivery| delivery.face(product, &look))
        .and_then(Result::ok)
}

/// A face painted from the origin, and the ramps it reads.
#[derive(Clone)]
struct Painted {
    /// The look, explicit zoom and how far the device grew.
    key: (u64, f32, f32),
    /// Its words, laid out for one density.
    laid: Laid,
    shapes: Arc<Vec<Shape>>,
    live: Arc<Live>,
    board: Arc<Board>,
    /// Held while the shapes are drawn.
    _atlas: TextureHandle,
}

/// The face of a board-drawn product at `zoom` past fit, from the
/// origin, to be moved where its device stands: its board past the
/// chassis, which GB-1's own code draws, less the controls a finger
/// works, which it hands back to draw as they stand. Grown `grown` points
/// taller as its zones say. Resizing within a layout can change label
/// density without rebuilding the board geometry or its hit areas. Each
/// skin of a product keeps a painted face of its own.
pub fn face(
    ui: &Ui,
    look: &Look,
    (zoom, grown): (f32, f32),
    (product, skin): (Product, u8),
) -> Arc<Live> {
    let tokens = &look.tokens;
    let face = DELIVERY.with_borrow_mut(|delivery| delivery.face(product, look));
    let board = match face {
        Some(Ok(board)) => board,
        loading => {
            let ink = colour(tokens.colours.ink);
            let at = (product.size() / 2.0).to_pos2();
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                product.name(),
                egui::FontId::proportional(48.0),
                ink,
            );
            let status = if loading.is_none() {
                Text::FaceLoading
            } else {
                Text::FaceUnavailable
            };
            ui.painter().text(
                at + vec2(0.0, 42.0),
                Align2::CENTER_CENTER,
                status.name(),
                egui::FontId::proportional(18.0),
                ink,
            );
            return Arc::default();
        }
    };
    let key = (look.id, zoom, grown);
    let id = Id::unique(("board face", product, skin));
    let kept = ui
        .data(|d| d.get_temp::<Painted>(id))
        .filter(|p| p.key == key && Arc::ptr_eq(&p.board, &board));
    let painted = if let Some(mut painted) = kept {
        // The board's ramps and meshes outlast its words: only those are
        // laid out again.
        if !painted.laid.stands(ui.ctx()) {
            ui.ctx().fonts_mut(|fonts| {
                for shape in Arc::make_mut(&mut painted.shapes) {
                    faces::relabel(shape, fonts);
                }
                Arc::make_mut(&mut painted.live).relabel(fonts);
            });
            painted.laid = Laid::now(ui.ctx());
            ui.data_mut(|d| d.insert_temp(id, painted.clone()));
        }
        painted
    } else {
        let ctx = ui.ctx();
        let zones = crate::zones::of(product, grown);
        let tall = board.grown(&Stretch::new(&zones));
        let atlas = tall.atlas(ctx);
        let faces = Faces {
            sans: FontFamily::Proportional,
            mono: FontFamily::Monospace,
            display: FontFamily::Name(crate::fonts::DISPLAY.into()),
        };
        // Feathering is expressed in design points at the explicit zoom,
        // so resize history cannot change the geometry of a cached face.
        let at = (Pos2::ZERO, zoom, &atlas);
        let live = faces::live(ctx, &tall, &faces, at);
        let shapes = tall.shapes(ctx, &faces, at, |i, p| {
            p.item >= CHASSIS && p.state == 0 && !live.hides(i, p)
        });
        let painted = Painted {
            key,
            laid: Laid::now(ctx),
            shapes: Arc::new(shapes),
            live: Arc::new(live),
            board,
            _atlas: atlas,
        };
        ui.data_mut(|d| d.insert_temp(id, painted.clone()));
        DELIVERY.with_borrow_mut(|delivery| delivery.painted += 1);
        painted
    };
    ui.painter().extend(painted.shapes.iter().cloned());
    painted.live
}

/// The paint list's first items, the chassis every product shares: the
/// gear, the body, its screws, the wordmark and the speaker.
const CHASSIS: u16 = 14;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chassis::Chassis;
    use confu_widgets::dots::Grille;

    #[test]
    fn every_product_has_the_speaker_its_width_holds() {
        let cols = |product: Product| {
            let device = egui::Rect::from_min_size(Pos2::ZERO, product.size());
            Chassis::of(device).grille_cols(Grille::WIDE.pitch)
        };
        assert_eq!(cols(Product::Gb1), Some(Grille::WIDE.cols));
        assert_eq!(cols(Product::Pl1), Some(Grille::WIDE.cols));
        // Too short to read a word, the narrowest mixers have none.
        let mixers = [1, 2, 3, 4].map(|n| cols(Product::Mx1(n)));
        assert_eq!(mixers, [None, None, Some(51), Some(68)]);
    }

    #[test]
    fn a_bad_face_can_be_replaced_without_restarting_the_interface() {
        const FACE: &str = include_str!("../../../assets/boards/pl1.json");
        // Use the same hand-in and reader as the running interface.
        assert!(give("pl1", "{}"));
        assert!(board(Product::Pl1, false).is_none());
        assert!(board_failed());
        assert!(give("pl1", FACE));
        assert!(board(Product::Pl1, false).is_some());
        assert!(!board_failed());
    }

    #[test]
    fn the_page_fetches_every_face_file() {
        let page = include_str!("../../confu-web/js/ui.js");
        let list = page.split("export const FACES = [").nth(1).unwrap();
        let names: Vec<&str> = (list.split(']').next().unwrap().split(','))
            .map(|n| n.trim().trim_matches('\''))
            .collect();
        assert_eq!(names, FILES);
    }
}
