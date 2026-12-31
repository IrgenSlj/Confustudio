//! The whole song on the screen, a block a section as long as it lasts, in
//! its pattern's colour, and the playhead over it.

use egui::epaint::StrokeKind;
use egui::{Color32, FontFamily, Stroke, vec2};

use super::*;
use crate::seq::lit_ink;

/// The least bars a line shows, the most lines there are, and the lines
/// that share the height at least.
const LINE: u32 = 16;
const LINES: u32 = 4;
const SHARE: u32 = 3;
/// The line over the map, and the space around a block.
const HEAD: f32 = 20.0;
const UNDER: f32 = 9.8;
const GAP: f32 = 2.6;
const BLOCK: CornerRadius = CornerRadius {
    nw: 3,
    ne: 3,
    sw: 3,
    se: 9,
};
/// How strong its colour is while it does not play.
const REST: f32 = 0.86;
/// A name's size and a length's, and their inset.
const NAME: f32 = 12.4;
const LENGTH: f32 = 10.5;
const IN: f32 = 6.0;
const PICK: f32 = 2.0;
/// The playhead, how far it goes past a block, and its glow.
const HEAD_WIDE: f32 = 2.6;
const PAST: f32 = 3.9;
const GLOW: [(f32, f32); 2] = [(9.0, 0.12), (5.0, 0.22)];

/// The bars a line shows of `bars` in all: few in a short song, and in a
/// long one as many as it takes to have it all in sight.
fn line(bars: u32) -> u32 {
    match bars {
        0..=32 => LINE,
        33..=128 => 2 * LINE,
        _ => {
            let mut line = 4 * LINE;
            while bars > LINES * line {
                line *= 2;
            }
            line
        }
    }
}

/// A part of the map: its section, where it lies, and whether that begins
/// here.
type Block = (usize, Rect, bool);

/// The blocks of `rows` in `room`, and how wide a bar and how high a line
/// is.
fn blocks(rows: &[Row], room: Rect) -> (Vec<Block>, egui::Vec2) {
    let all: u32 = rows.iter().map(|r| r.bars).sum();
    let line = line(all);
    let lines = all.div_ceil(line).max(SHARE);
    let unit = vec2(room.width() / line as f32, room.height() / lines as f32);
    let mut out = Vec::new();
    let mut at = 0;
    for (i, row) in rows.iter().enumerate() {
        let (from, to) = (at, at + row.bars);
        while at < to {
            let end = to.min((at / line + 1) * line);
            let min = room.min + vec2((at % line) as f32, (at / line) as f32) * unit;
            let size = vec2((end - at) as f32 * unit.x - GAP, unit.y - UNDER);
            out.push((
                i,
                Rect::from_min_size(min, size.max(vec2(1.0, 1.0))),
                at == from,
            ));
            at = end;
        }
    }
    (out, unit)
}

/// As many letters of `words` as fit in `wide`, none if that says nothing.
fn cut(words: &str, letter: f32, wide: f32) -> String {
    let fit = (wide / letter).floor().max(0.0) as usize;
    if fit < words.chars().count().min(2) {
        return String::new();
    }
    words.chars().take(fit).collect()
}

/// What the song plays, for the foot of the screen: the section, its bar
/// and the one after it, as shown and as heard.
pub fn plays(session: &Session, engine: Option<&Status>) -> Option<(String, String)> {
    let project = session.project();
    let song = project.song(session.cue().song)?;
    let (at, since) = Now::of(session, engine).section?;
    let row = &song.rows[at];
    let name = |row: &Row| project.pattern(row.pattern).map_or("", |p| &p.name);
    let bar = (since / bar(song, row)) as u32 + 1;
    let mut said = vec![
        Text::TheSong.name().to_owned(),
        format!("{} {bar} of {}", name(row), row.bars),
    ];
    if let Some(next) = song.rows.get(at + 1) {
        said.push(Text::NextIs.with(name(next)));
    }
    Some((said.join(" \u{b7} "), said.join(", ")))
}

/// The sixteenths of a bar of `row` in `song`.
fn bar(song: &Song, row: &Row) -> f64 {
    Pages::of(row.signature.unwrap_or(song.signature)).bar() as f64
}

impl State {
    /// Draws the song in `room`. A tap on a section shows it on the pads.
    pub fn screen(
        &mut self,
        ui: &mut Ui,
        room: Rect,
        (session, engine): (&Session, Option<&Status>),
        tokens: &Tokens,
    ) {
        let project = session.project();
        let Some(song) = project.song(session.selection().song()) else {
            return;
        };
        let c = &tokens.colours;
        let (head, map) = room.split_top_bottom_at_y(room.top() + HEAD);
        let rows = &song.rows;
        let all: u32 = rows.iter().map(|r| r.bars).sum();
        let facts = [
            song.name.clone(),
            Text::SongRows.with(rows.len()),
            Text::SongBars.with(all),
        ];
        crate::picture::fact(ui, head, "context", &facts, colour(c.led));
        let map = map.with_min_y(map.top() + 6.0);
        let r = ui.interact(map, Id::unique("song map"), Sense::CLICK);
        r.widget_info(|| WidgetInfo::labeled(Role::Image, true, Text::SongMap.name()));
        let painter = ui.painter();
        if rows.is_empty() {
            let font = FontId::monospace(NAME);
            let (at, align) = (map.left_top(), Align2::LEFT_TOP);
            painter.text(at, align, Text::SongEmpty.name(), font, colour(c.grey_400));
            return;
        }
        let (blocks, unit) = blocks(rows, map);
        let plays = Now::of(session, engine).section;
        let plays = plays.filter(|_| session.cue().song == song.id);
        let black = c.screen;
        let mono = |size| FontId::new(size, FontFamily::Monospace);
        for &(i, rect, begins) in &blocks {
            let row = &rows[i];
            let hue = hues::pattern(index(project, row.pattern).unwrap_or(0), tokens);
            let on = plays.is_some_and(|(at, _)| at == i);
            let fill = crate::seq::mix(black, hue, if on { 1.0 } else { REST });
            painter.rect_filled(rect, BLOCK, colour(fill));
            if i == self.row {
                let line = Stroke::new(PICK, colour(c.milk_50));
                painter.rect_stroke(rect, BLOCK, line, StrokeKind::Inside);
            }
            if !begins {
                continue;
            }
            let ink = colour(lit_ink(fill, tokens));
            let name = project.pattern(row.pattern).map_or("", |p| &p.name);
            let write = |words: &str, size: f32, at, align| {
                let letter = painter
                    .layout_no_wrap("0".to_owned(), mono(size), ink)
                    .size()
                    .x;
                let words = cut(words, letter, rect.width() - 1.5 * IN);
                painter.text(at, align, words, mono(size), ink);
            };
            let inner = rect.shrink2(vec2(IN, 5.0));
            write(name, NAME, inner.left_top(), Align2::LEFT_TOP);
            let length = row.bars.to_string();
            write(&length, LENGTH, inner.left_bottom(), Align2::LEFT_BOTTOM);
        }
        if let Some((at, since)) = plays {
            let before: u32 = rows[..at].iter().map(|r| r.bars).sum();
            let bars = f64::from(before) + since / bar(song, &rows[at]);
            let line = f64::from(line(all));
            let x = map.left() + (bars % line) as f32 * unit.x;
            let top = map.top() + (bars / line).floor() as f32 * unit.y;
            let tall = top - PAST..=top + unit.y - UNDER + PAST;
            let over =
                |wide: f32| Rect::from_x_y_ranges(x - wide / 2.0..=x + wide / 2.0, tall.clone());
            for (wide, strong) in GLOW {
                let light = Color32::WHITE.gamma_multiply(strong);
                painter.rect_filled(over(wide), wide / 2.0, light);
            }
            painter.rect_filled(over(HEAD_WIDE), 1.0, Color32::WHITE);
        }
        let tapped = r.interact_pointer_pos().filter(|_| r.clicked());
        // The space beside a block counts as its own.
        let near = |rect: Rect, at| rect.expand2(vec2(GAP, UNDER) / 2.0).contains(at);
        if let Some(at) = tapped
            && let Some(&(row, ..)) = blocks.iter().find(|(_, rect, _)| near(*rect, at))
        {
            self.turn_to(Shows::Song);
            self.pick(row);
        }
    }

    /// What a press on the pads does, where that is not plain to see.
    pub fn hint(&self, session: &Session) -> Option<String> {
        let picked = session.selection().pattern();
        (self.open == Some(Open::Tracks))
            .then(|| Text::TapGives.with(place_of(session.project(), picked)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    const ROOM: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(774.7, 247.2));

    fn rows(bars: &[u32]) -> Vec<Row> {
        let row = |&bars| Row::new(PatternId(0), bars);
        bars.iter().map(row).collect()
    }

    /// Every song is in sight whole, in lines that are easy to read, one of
    /// 200 bars and the longest there can be too.
    #[test]
    fn the_map_shows_every_song_whole() {
        for (bars, per_line) in [
            (vec![4], 16),
            (vec![16, 16], 16),
            (vec![4, 4, 8, 8, 8, 4, 8, 8, 8, 1, 16, 4, 4], 32),
            (vec![8; 25], 64),
            (vec![64; 64], 1024),
        ] {
            let all: u32 = bars.iter().sum();
            assert_eq!(line(all), per_line, "{all} bars");
            let rows = rows(&bars);
            let (blocks, unit) = blocks(&rows, ROOM);
            assert!(all.div_ceil(per_line) <= LINES);
            for pair in blocks.windows(2) {
                let [(_, a, _), (_, b, _)] = pair else {
                    unreachable!()
                };
                assert!(!a.shrink(0.1).intersects(*b), "{all} bars: {a} on {b}");
            }
            assert!(
                blocks
                    .iter()
                    .all(|(_, r, _)| ROOM.expand(1.0).contains_rect(*r))
            );
            let begun = blocks.iter().filter(|b| b.2).count();
            assert_eq!(begun, bars.len(), "each is named once");
            assert!(unit.y >= 60.0, "{all} bars: lines of {}", unit.y);
        }
    }

    #[test]
    fn a_name_is_cut_at_its_block_and_never_to_a_letter() {
        assert_eq!(cut("Groove", 7.0, 100.0), "Groove");
        assert_eq!(cut("Groove", 7.0, 30.0), "Groo");
        assert_eq!(cut("Stop", 7.0, 13.0), "");
        assert_eq!(cut("8", 7.0, 8.0), "8");
        assert_eq!(cut("8", 7.0, 3.0), "");
    }
}
