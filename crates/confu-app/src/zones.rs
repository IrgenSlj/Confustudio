//! Where each product grows in a tall window, as zones of its design
//! (see [`confu_widgets::stretch`]). Each grows as far as GB-1, so the
//! set's devices stand equally tall side by side.

use confu_widgets::stretch::Zone;
use egui::pos2;

use crate::chassis::{self, REACH};
use crate::product::Product;

/// PL-1's wheel, its halo's centre and radius.
const WHEEL: (f32, f32, f32) = (486.0, 935.0, 333.5);
/// How far the wheel grows across and down: as far as the left column
/// and the tempo panel leave it room.
const WHEEL_GROWS: f32 = 40.0;

/// PL-1: a gap opens under the screen and under the performance strip,
/// each taking half of what the wheel leaves; the wheel grows round, and
/// the tempo fader beside it as far, so the two stay level; the cue and
/// play keys drop with the hot cues under the wheel.
const PLAYER: [Zone; 5] = {
    let (x, y, radius) = WHEEL;
    let gap = (REACH - WHEEL_GROWS) / 2.0;
    [
        Zone::gap(519.0, gap),
        Zone::gap(644.0, gap),
        Zone::round(pos2(x, y), radius, WHEEL_GROWS),
        // Between the search keys and the cue key.
        Zone::gap(1035.0, WHEEL_GROWS).within(0.0, x - radius),
        // The tempo fader's travel.
        Zone::band(767.0, 1185.0, WHEEL_GROWS).within(x + radius, f32::INFINITY),
    ]
};

/// MX-1: a gap opens above and below the filters, and the faders grow
/// longer; the side columns open a gap as long between their knobs.
fn mixer(width: f32) -> [Zone; 6] {
    // The left column ends, and the effects column starts.
    let (left, right) = (150.0, width - 175.0);
    let around = REACH / 4.0;
    let faders = REACH / 2.0;
    [
        Zone::gap(597.0, around),
        // Below the filters; in the left column, below its effect.
        Zone::gap(760.0, around).within(left, f32::INFINITY),
        Zone::gap(828.0, around).within(0.0, left),
        // The faders' travel.
        Zone::band(838.0, 1099.0, faders).within(left, right),
        Zone::gap(1062.0, faders).within(0.0, left),
        Zone::gap(1062.0, faders).within(right, f32::INFINITY),
    ]
}

/// Where `product` grows.
pub fn of(product: Product) -> Vec<Zone> {
    match product {
        Product::Gb1 => chassis::ZONES.to_vec(),
        Product::Pl1 => PLAYER.to_vec(),
        Product::Mx1(_) => mixer(product.size().x).to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use confu_widgets::board::{Board, Look};
    use confu_widgets::stretch::{self, Stretch};
    use confu_widgets::tokens::{STUDIO, Tokens};

    use super::*;

    const ALL: [Product; 6] = [
        Product::Gb1,
        Product::Pl1,
        Product::Mx1(1),
        Product::Mx1(2),
        Product::Mx1(3),
        Product::Mx1(4),
    ];

    fn board(product: Product) -> Option<Board> {
        let tokens = Tokens::built_in(STUDIO).unwrap();
        let sheet = include_str!("../../../assets/boards/mx1-controls.json");
        let (json, sheet) = match product {
            Product::Gb1 => return None,
            Product::Pl1 => (
                include_str!("../../../assets/boards/pl1.json"),
                include_str!("../../../assets/boards/pl1-controls.json"),
            ),
            Product::Mx1(1) => (include_str!("../../../assets/boards/mx1-1ch.json"), sheet),
            Product::Mx1(2) => (include_str!("../../../assets/boards/mx1-2ch.json"), sheet),
            Product::Mx1(3) => return board(Product::Mx1(4))?.without_channel(4),
            _ => (include_str!("../../../assets/boards/mx1-4ch.json"), sheet),
        };
        Board::parse_with(json, sheet, &tokens).ok()
    }

    #[test]
    fn every_product_grows_as_far_in_every_column() {
        for product in ALL {
            let zones = of(product);
            assert_eq!(stretch::reach(&zones), REACH, "{product:?}");
            let width = product.size().x;
            for x in (0..=100).map(|i| i as f32 / 100.0 * (width - 1.0)) {
                let column = stretch::column(&zones, x);
                assert!(
                    (column - REACH).abs() < 1e-3,
                    "{product:?} at {x}: {column}"
                );
            }
        }
    }

    #[test]
    fn no_gap_opens_through_a_control() {
        for product in ALL {
            let Some(board) = board(product) else {
                continue;
            };
            let grown = board.grown(&Stretch::new(&of(product), REACH));
            let mut moved: Vec<Option<f32>> = vec![None; board.controls.len()];
            let mut stretched = vec![false; board.controls.len()];
            for (was, now) in board.looks.iter().zip(&grown.looks) {
                let Some(c) = was.control.map(usize::from) else {
                    continue;
                };
                let (a, b) = (was.bounds, now.bounds);
                if (b.height() - a.height()).abs() > 0.01 {
                    // Stretched or grown whole with the wheel.
                    stretched[c] |= matches!(was.look, Look::Box(_) | Look::Art(_));
                    continue;
                }
                let by = b.center().y - a.center().y;
                let first = *moved[c].get_or_insert(by);
                let name = &board.controls[c];
                assert!(
                    stretched[c] || (by - first).abs() < 0.01 || &**name == "jog",
                    "{product:?}: {name} split, {first} and {by} at {a:?}"
                );
            }
        }
    }

    #[test]
    fn the_wheel_and_the_tempo_fader_stay_level() {
        let board = board(Product::Pl1).unwrap();
        let grown = board.grown(&Stretch::new(&of(Product::Pl1), REACH));
        let centre = |b: &Board, item: u16| {
            let p = b.looks.iter().find(|p| p.item == item).unwrap();
            p.bounds.center().y
        };
        // The halo and the tempo panel.
        let (wheel, tempo) = (131, 134);
        let before = centre(&board, wheel) - centre(&board, tempo);
        let after = centre(&grown, wheel) - centre(&grown, tempo);
        assert!((before - after).abs() < 0.01, "{before} then {after}");
        assert_eq!(grown.size.y, board.size.y + REACH);
    }
}
