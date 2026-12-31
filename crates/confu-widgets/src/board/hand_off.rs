use super::read::{items, layers};
use super::*;

const SHEETS: [&str; 2] = [
    include_str!("../../../../assets/boards/pl1-controls.json"),
    include_str!("../../../../assets/boards/mx1-controls.json"),
];

const JSON: [&str; 4] = [
    include_str!("../../../../assets/boards/pl1.json"),
    include_str!("../../../../assets/boards/mx1-1ch.json"),
    include_str!("../../../../assets/boards/mx1-2ch.json"),
    include_str!("../../../../assets/boards/mx1-4ch.json"),
];

/// Each board in each look, with its paint list.
fn boards() -> impl Iterator<Item = (Board, &'static str)> {
    use crate::tokens::{STAGE, STUDIO};
    let looks = [STUDIO, STAGE].map(|t| Tokens::built_in(t).unwrap());
    (JSON.iter()).flat_map(move |json| {
        looks
            .iter()
            .map(|t| (Board::parse(json, t).unwrap(), *json))
            .collect::<Vec<_>>()
    })
}

#[test]
fn the_colours_no_token_names_only_fall() {
    // A pair names two colours no token holds; as tokens take them
    // the count falls, and it may not rise.
    let (mut pairs, mut tokens) = (0, 0);
    for json in JSON {
        pairs += json.matches("pair(").count();
        tokens += json.matches("var(--").count();
    }
    assert!(pairs <= 930, "{pairs} pairs: lower the bound");
    assert!(tokens >= 719, "{tokens} tokens");
}

#[test]
fn a_board_names_the_shadows_it_shares() {
    use crate::tokens::{STAGE, STUDIO};
    let looks = [STUDIO, STAGE].map(|t| Tokens::built_in(t).unwrap());
    for json in JSON {
        let raw = confu_json::parse(json).unwrap();
        let [studio, stage] = looks.each_ref().map(|t| look(json, t).unwrap());
        let read =
            |root: &Value, i: usize| layers(items(root).unwrap()[i].get("shadows"), 1.0).unwrap();
        for (i, item) in items(&raw).unwrap().iter().enumerate() {
            if !matches!(item.get("shadows"), Some(Value::Array(_))) {
                continue;
            }
            let own = [read(&studio, i), read(&stage, i)];
            for name in Tokens::shadow_names() {
                let copies = (looks.iter().zip(&own)).all(|(t, o)| t.shadow(name) == Some(o));
                assert!(!copies, "item {i} copies --{name}: name it");
            }
        }
    }
    // A sheet's states paint each look on its own side; its colours are
    // read, its named shadows stay names.
    for json in SHEETS {
        let json = json.replace("\"var(--shadow-", "\"(--shadow-");
        for (t, side) in looks.iter().zip(["studio", "stage"]) {
            let sheet = look::sheet(&json, t).unwrap();
            let styles = sheet.get("styles").and_then(Value::as_object).unwrap();
            let states = styles
                .iter()
                .filter_map(|(_, s)| s.get("states")?.as_object());
            for (state, paints) in states.flatten() {
                let paints = paints.get(side).and_then(Value::as_array);
                for p in paints.into_iter().flatten() {
                    let Some(own @ Value::Array(_)) = p.get("shadows") else {
                        continue;
                    };
                    let own = layers(Some(own), 1.0).unwrap();
                    for name in Tokens::shadow_names() {
                        let copies = t.shadow(name) == Some(&own);
                        assert!(!copies, "{state} {side} copies --{name}: name it");
                    }
                }
            }
        }
    }
}

#[test]
fn every_hand_off_board_reads_whole() {
    for (board, json) in boards() {
        let items = confu_json::parse(json).unwrap();
        let items = items.get("items").and_then(Value::as_array).unwrap();
        // Every item past the chassis draws something, but a group.
        let drawn: std::collections::BTreeSet<u16> = board.looks.iter().map(|l| l.item).collect();
        let missing: Vec<usize> = (12..items.len())
            .filter(|&i| items[i].get("kind").and_then(Value::as_str) != Some("group"))
            .filter(|i| !drawn.contains(&(*i as u16)))
            .collect();
        assert!(missing.is_empty(), "{} {missing:?}", board.size.x);
        assert!(board.ramps.len() < 512, "{}", board.ramps.len());
    }
}

#[test]
fn every_label_has_room_for_a_letter_a_char_wide() {
    for (board, _) in boards() {
        for l in board.looks.iter().filter_map(|l| match &l.look {
            Look::Text(t) => Some(t),
            _ => None,
        }) {
            let wide = l.text.chars().count() as f32 * l.size / 2.0;
            assert!(l.room >= wide.min(l.size * 0.6), "{} {}", l.text, l.room);
        }
    }
}

#[test]
fn only_a_controls_legend_glows() {
    // Light means state: a printed caption is ink on the console, and
    // glow is kept for lit keys and readouts, which a control owns.
    for (board, _) in boards() {
        let printed: Vec<&str> = (board.looks.iter())
            .filter(|l| l.control.is_none())
            .filter_map(|l| match &l.look {
                Look::Text(t) if !t.glow.is_empty() => Some(&*t.text),
                _ => None,
            })
            .collect();
        assert!(printed.is_empty(), "{} {printed:?}", board.size.x);
    }
}

#[test]
fn the_chassis_is_the_first_twelve_items() {
    for (board, _) in boards() {
        let body = board.looks.iter().find(|l| l.item == 1).unwrap();
        let Look::Box(b) = &body.look else {
            panic!("body")
        };
        let device = Rect::from_min_size(Pos2::ZERO, board.size);
        assert!((b.rect.max - device.max).length() < 0.01, "{:?}", b.rect);
        let words: Vec<&str> = (board.looks.iter())
            .filter(|l| (10..12).contains(&l.item))
            .filter_map(|l| match &l.look {
                Look::Text(t) => Some(t.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(words, ["CONFU", "STUDIO"]);
    }
}
