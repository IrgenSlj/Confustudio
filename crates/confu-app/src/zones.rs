//! Where each product grows in a tall window, as zones of its design
//! (see [`confu_widgets::stretch`]). Every device grows as far as GB-1, so
//! the set stands level, and shares the height out by one rule: equal
//! parts to what a finger works, each until its keys are square, the rest
//! on to what still has room ([`chassis::shares`]).

use confu_widgets::stretch::Zone;
use egui::pos2;

use crate::chassis;
use crate::product::Product;

/// PL-1's wheel, its rim's centre and radius, and how far it grows across
/// and down: as far as the columns beside it leave it room.
const WHEEL: (f32, f32, f32) = (486.0, 936.5, 311.0);
const WHEEL_GROWS: f32 = 40.0;
/// The middle of the tempo panel, and its fader's travel.
const TEMPO: f32 = 941.75;
const TEMPO_TRAVEL: [f32; 2] = [797.0, 1185.0];
/// The foot of the performance strip's keys.
const KEYS_FOOT: f32 = 607.7;
/// The hot cues' tops, what stretches in one under its light, and how much
/// taller makes one square.
const CUES: f32 = 1265.5;
const CUE: [f32; 2] = [1277.0, 1310.0];
const CUE_SQUARES: f32 = 34.44;
/// Between the left column's square keys, which stay under the performance
/// strip, and its round ones, which stay over the cue and play keys.
const LEFT: f32 = 849.0;
/// The left column's edge, clear of the first hot cue.
const LEFT_EDGE: f32 = 152.5;

/// PL-1: the screen as GB-1's, and the performance strip under it; the hot
/// cues, as the pads, until they are square; the wheel, and the tempo
/// fader beside it as far, in the middle between the strip's keys and the
/// hot cues.
fn player(grown: f32) -> Vec<Zone> {
    let frame = chassis::shares(grown);
    let (x, y, radius) = WHEEL;
    let (left, right) = (x - radius, x + radius);
    let middle = f32::midpoint(KEYS_FOOT, CUES);
    let cues = frame.pads.min(CUE_SQUARES);
    let free = grown - frame.screen - cues;
    let wheel = WHEEL_GROWS.min(free);
    let around = free - wheel;
    // The wheel stands in the middle by design, the tempo panel a little
    // under it: the first room goes under the panel, until it does too.
    let over = |at: f32| (around / 2.0 + middle - at).clamp(0.0, around);
    let gaps = |at: f32, from: f32, to: f32| {
        [
            Zone::gap(chassis::UNDER_FOOT + 8.0, over(at)).within(from, to),
            Zone::gap(CUES - 1.0, around - over(at)).within(from, to),
        ]
    };
    let mut zones = vec![
        chassis::screen(grown),
        Zone::gap(LEFT, free + cues).within(0.0, LEFT_EDGE),
        // Beside the wheel.
        Zone::gap(LEFT, free).within(LEFT_EDGE, left),
        Zone::round(pos2(x, y), radius, wheel),
        Zone::band(TEMPO_TRAVEL[0], TEMPO_TRAVEL[1], wheel).within(right, f32::INFINITY),
        Zone::band(CUE[0], CUE[1], cues).within(LEFT_EDGE, f32::INFINITY),
    ];
    zones.extend(gaps(y, left, right));
    zones.extend(gaps(TEMPO, right, f32::INFINITY));
    zones
}

/// A mixer channel's column and its meter's, at the column's left.
const CHANNEL: f32 = 131.75;
const METER: f32 = 25.0;
/// The meters' ends: a channel's and the master's.
const METERS: [[f32; 2]; 2] = [[142.0, 576.0], [290.0, 576.0]];
/// Where a gap opens over each knob: a channel's three bands and its
/// filter; the microphone's, its switch and the sound colour effects; the
/// beat effects' parts.
const KNOBS: [f32; 4] = [290.5, 392.5, 494.5, 597.0];
const MIC: [f32; 4] = [290.5, 392.5, 506.0, 583.0];
const EFFECTS: [f32; 4] = [426.0, 535.0, 636.0, 745.0];
/// Under the sound colour effects, over each part of the headphones'.
const PHONES: [f32; 4] = [828.0, 865.0, 1025.0, 1200.0];
/// The faders' travel, and the effects' level slider.
const FADERS: [f32; 2] = [840.0, 1095.0];
const LEVEL: [f32; 2] = [1056.0, 1200.0];

/// MX-1: the filters stay over the cue keys, as designed. Half of the
/// height spreads the knobs above them apart, in equal gaps, with the
/// meters beside them longer; half makes the faders longer. The side
/// columns open as much between their parts, and stand level with them.
fn mixer(width: f32, grown: f32) -> Vec<Zone> {
    // The channels' columns, then the master's, then the effects'.
    let (channels, master, effects) = (150.0, width - 302.0, width - 175.0);
    let half = grown / 2.0;
    let apart = |zones: &mut Vec<Zone>, at: [f32; 4], from: f32, to: f32| {
        zones.extend(at.map(|y| Zone::gap(y, half / 4.0).within(from, to)));
    };
    let meter = |[top, foot]: [f32; 2]| Zone::band(top, foot, half).whole();
    let mut zones = vec![
        meter(METERS[1]).within(master, effects),
        Zone::band(FADERS[0], FADERS[1], half).within(channels, effects),
        Zone::band(LEVEL[0], LEVEL[1], half).within(effects, f32::INFINITY),
    ];
    apart(&mut zones, MIC, 0.0, channels);
    apart(&mut zones, PHONES, 0.0, channels);
    apart(&mut zones, EFFECTS, effects, f32::INFINITY);
    let mut left = channels;
    while left + CHANNEL / 2.0 < master {
        let right = (left + CHANNEL).min(master);
        zones.push(meter(METERS[0]).within(left, left + METER));
        apart(&mut zones, KNOBS, left + METER, right);
        left = right;
    }
    zones
}

/// Where `product` grows, `grown` points taller than its design.
pub fn of(product: Product, grown: f32) -> Vec<Zone> {
    match product {
        Product::Gb1 => chassis::zones(grown).to_vec(),
        Product::Pl1 => player(grown),
        Product::Mx1(_) => mixer(product.size().x, grown),
    }
}

#[cfg(test)]
mod tests {
    use confu_widgets::board::{Board, Look, Placed};
    use confu_widgets::stretch::Stretch;
    use confu_widgets::tokens::{STUDIO, Tokens};
    use egui::{Rect, vec2};

    use super::*;
    use crate::chassis::{Chassis, REACH};
    use crate::stage::DEVICE;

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
        for (product, quarter) in ALL.into_iter().flat_map(|p| (1..=4).map(move |q| (p, q))) {
            let grown = REACH / 4.0 * quarter as f32;
            let zones = of(product, grown);
            assert!(
                zones.iter().all(|z| z.grows >= 0.0),
                "{product:?} {zones:?}"
            );
            let width = product.size().x;
            for x in (0..=100).map(|i| i as f32 / 100.0 * (width - 1.0)) {
                let column = Stretch::new(&zones).column(x);
                assert!(
                    (column - grown).abs() < 1e-3,
                    "{product:?} at {x}: {column} of {grown}"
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
            let grown = board.grown(&Stretch::new(&of(product, REACH)));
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

    /// The bounds of the looks `keep` picks, together.
    fn bounds(board: &Board, keep: impl Fn(&Placed) -> bool) -> Rect {
        (board.looks.iter().filter(|p| keep(p)))
            .map(|p| p.bounds)
            .reduce(Rect::union)
            .unwrap()
    }

    fn named(board: &Board, name: &str) -> Rect {
        let at = board.controls.iter().position(|c| &**c == name).unwrap();
        bounds(board, |p| p.control == Some(at as u16))
    }

    /// The item of the panel the control `name` stands on: the smallest box
    /// round it that is no control's.
    fn panel_of(board: &Board, name: &str) -> u16 {
        let on = named(board, name);
        let round = |p: &&Placed| p.control.is_none() && p.bounds.contains_rect(on);
        (board.looks.iter().filter(round))
            .min_by(|a, b| a.bounds.area().total_cmp(&b.bounds.area()))
            .unwrap()
            .item
    }

    #[test]
    fn the_player_keeps_the_grooveboxs_frame_and_centres_its_wheel() {
        let board = board(Product::Pl1).unwrap();
        let tempo = panel_of(&board, "sync");
        for quarter in 0..=4 {
            let grown = REACH / 4.0 * quarter as f32;
            let tall = board.grown(&Stretch::new(&of(Product::Pl1, grown)));
            assert!((tall.size.y - board.size.y - grown).abs() < 1e-3);
            let device = Rect::from_min_size(pos2(0.0, 0.0), DEVICE + vec2(0.0, grown));
            let frame = Chassis::of(device);
            let near = |a: f32, b: f32, what: &str| {
                assert!((a - b).abs() < 0.6, "{what} at {grown}: {a}, not {b}");
            };
            let screen = bounds(&tall, |p| p.item == 14);
            near(screen.bottom(), frame.screen.bottom(), "the screen's foot");
            let moved = named(&tall, "loop_in").top() - named(&board, "loop_in").top();
            near(
                moved,
                chassis::shares(grown).screen,
                "the performance strip",
            );
            // The wheel's rim and the tempo panel, between the strip and the
            // hot cues.
            let cue = named(&tall, "hot_cue_a");
            let middle = f32::midpoint(named(&tall, "loop_in").bottom(), cue.top());
            let wheel = named(&tall, "jog").center().y;
            near(wheel, middle, "the wheel");
            // Its recess grows round it.
            for (was, now) in board.looks.iter().zip(&tall.looks) {
                let (a, b) = (was.bounds, now.bounds);
                if a.width() > 600.0 && (a.center() - pos2(WHEEL.0, WHEEL.1)).length() < 5.0 {
                    let k = b.width() / a.width();
                    let off = (a.center().y - WHEEL.1) * k;
                    let what = format!("item {} {a:?} {b:?}", was.item);
                    near(b.center().y - off, middle, &what);
                    near(b.height(), b.width(), &what);
                    assert!(quarter < 4 || k > 1.0, "{what}");
                }
            }
            if quarter > 1 {
                near(
                    bounds(&tall, |p| p.item == tempo).center().y,
                    middle,
                    "the tempo",
                );
            }
            // The square keys stay up, the round ones over CUE.
            near(
                named(&tall, "slip").top(),
                named(&board, "slip").top() + moved,
                "slip",
            );
            let over = |b: &Board| named(b, "cue").top() - named(b, "search_back").bottom();
            near(over(&tall), over(&board), "the keys over CUE");
            if quarter == 4 {
                near(cue.height(), cue.width(), "a hot cue is square");
            }
        }
    }

    /// As a window grows, the wheel stays in the middle and the tempo panel
    /// comes to it, and nothing jumps or turns back.
    #[test]
    fn the_players_wheel_and_tempo_glide_as_the_window_grows() {
        let board = board(Product::Pl1).unwrap();
        let panel = panel_of(&board, "sync");
        let steps = 200;
        let step = REACH / steps as f32;
        let mut last: Option<[f32; 3]> = None;
        for n in 0..=steps {
            let grown = step * n as f32;
            let tall = board.grown(&Stretch::new(&of(Product::Pl1, grown)));
            let [foot, top] = [
                named(&tall, "loop_in").bottom(),
                named(&tall, "hot_cue_a").top(),
            ];
            let wheel = named(&tall, "jog");
            let tempo = bounds(&tall, |p| p.item == panel).center().y;
            let middle = f32::midpoint(foot, top);
            let off = (wheel.center().y - middle).abs();
            assert!(off < 0.6, "the wheel is {off} off at {grown}");
            let now = [wheel.center().y, tempo, wheel.width()];
            for (was, now) in last.into_iter().flatten().zip(now) {
                let by = now - was;
                assert!((-0.01..=step + 0.01).contains(&by), "{by} at {grown}");
            }
            last = Some(now);
        }
    }

    /// Every law of the mixer's faders ends at 0 dB, so its mark stands at
    /// the top of the slot, in a window of any height.
    #[test]
    fn the_mixers_zero_marks_stand_where_its_faders_end() {
        for channels in 1..=4 {
            let product = Product::Mx1(channels);
            let board = board(product).unwrap();
            for grown in [0.0, REACH] {
                let tall = board.grown(&Stretch::new(&of(product, grown)));
                let faders =
                    (tall.controls.iter().enumerate()).filter(|(_, name)| name.ends_with("_fader"));
                let mut marks = 0;
                for (fader, _) in faders {
                    let boxes = || {
                        (tall.looks.iter())
                            .filter(|p| p.control.map(usize::from) == Some(fader) && p.state == 0)
                            .map(|p| p.bounds)
                    };
                    // Three channels are four without the last, whose name stays.
                    let Some(slot) =
                        boxes().find(|b| (b.width() - 12.0).abs() < 0.1 && b.height() > 200.0)
                    else {
                        continue;
                    };
                    for mark in boxes().filter(|b| (b.size() - vec2(18.0, 4.0)).length() < 0.1) {
                        let off = mark.center().y - slot.top();
                        assert!(off.abs() < 0.5, "{product:?} at {grown}: {off} points off");
                        marks += 1;
                    }
                }
                assert_eq!(marks, 2 * (usize::from(channels) + 1));
            }
        }
    }

    #[test]
    fn the_mixers_filters_stay_over_the_cue_keys_and_its_knobs_spread() {
        for channels in 1..=4 {
            let product = Product::Mx1(channels);
            let board = board(product).unwrap();
            let tall = board.grown(&Stretch::new(&of(product, REACH)));
            let gap = |b: &Board, over: &str, under: &str| {
                named(b, under).top() - named(b, over).bottom()
            };
            let same = |over, under| (gap(&tall, over, under) - gap(&board, over, under)).abs();
            assert!(same("ch1_filter", "ch1_cue") < 0.01);
            assert!(same("master_filter", "master_cue") < 0.01);
            let spread = [
                "ch1_trim",
                "ch1_eq_hi",
                "ch1_eq_mid",
                "ch1_eq_low",
                "ch1_filter",
            ];
            for pair in spread.windows(2) {
                let more = same(pair[0], pair[1]);
                assert!((more - REACH / 8.0).abs() < 0.01, "{pair:?}: {more}");
            }
            // The meters and the faders' rails grow by half each, the
            // master's white line with its slot; no key changes its shape.
            for name in ["ch1_meter", "master_meter_l", "ch1_fader", "master_fader"] {
                let more = named(&tall, name).height() - named(&board, name).height();
                assert!((more - REACH / 2.0).abs() < 0.5, "{name}: {more}");
            }
            let line = |b: &Board| {
                bounds(b, |p| {
                    let own = p.control.map(|c| &*b.controls[usize::from(c)]);
                    own == Some("master_fader") && p.bounds.width() < 2.0
                })
                .height()
            };
            assert!((line(&tall) - line(&board) - REACH / 2.0).abs() < 0.01);
            for name in ["bfx_tap", "bfx_auto", "bfx_util", "bfx_beat_up"] {
                assert_eq!(
                    named(&tall, name).size(),
                    named(&board, name).size(),
                    "{name}"
                );
            }
        }
    }
}
