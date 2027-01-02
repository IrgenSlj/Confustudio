//! The whole song on the screen, a block a section as long as it lasts, in
//! its pattern's colour, and the needle over it. A touch picks a part, a
//! drag takes it to another place, and a tap on the picked one puts the
//! needle there.

use egui::epaint::StrokeKind;
use egui::{Color32, FontFamily, Pos2, Response, Stroke, Vec2, vec2};

use super::*;
use crate::pull;
use crate::seq::lit_ink;
use crate::tile::RESTS;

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
/// A name's size and a length's, and their inset.
const NAME: f32 = 12.4;
const LENGTH: f32 = 10.5;
const IN: f32 = 6.0;
const PICK: f32 = 2.0;
/// How strong the place is that a dragged part would take.
const PLACE: f32 = 0.3;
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

/// How many bars on in the song a finger is that has gone `by`, a bar and a
/// line of `rows` as large as `unit`.
fn bars_of(by: Vec2, unit: Vec2, rows: &[Row]) -> f32 {
    let line = line(rows.iter().map(|r| r.bars).sum());
    by.x / unit.x + (by.y / unit.y).round() * line as f32
}

/// Where the part `from` of `rows` goes once it begins `by` bars from where
/// it did: past each other part of which it has crossed the middle.
fn lands(rows: &[Row], from: usize, by: f32) -> usize {
    let before: u32 = rows[..from].iter().map(|r| r.bars).sum();
    let begins = before as f32 + by;
    let mut at = 0.0;
    let others = rows.iter().enumerate().filter(|&(i, _)| i != from);
    others
        .take_while(|(_, row)| {
            let middle = at + row.bars as f32 / 2.0;
            at += row.bars as f32;
            middle < begins
        })
        .count()
}

/// The ticks from the start of `song` to the `bar`th bar of its part `at`.
fn ticks(song: &Song, at: usize, bar: u32) -> f64 {
    let before: f64 = song.rows[..at].iter().map(|r| r.ticks(song)).sum();
    let row = &song.rows[at];
    before + row.ticks(song) * f64::from(bar) / f64::from(row.bars.max(1))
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
    /// Draws the song in `room`. A touch on a part picks it, here and on the
    /// pads; a drag takes it along, and the others make room.
    pub fn screen(
        &mut self,
        ui: &mut Ui,
        room: Rect,
        (session, engine): (&Session, Option<&Status>),
        tokens: &Tokens,
        asks: &mut Asks,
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
        let r = ui.interact(map, Id::unique("song map"), Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::labeled(Role::Image, true, Text::SongMap.name()));
        let painter = ui.painter();
        if rows.is_empty() {
            let font = FontId::monospace(NAME);
            let (at, align) = (map.left_top(), Align2::LEFT_TOP);
            painter.text(at, align, Text::SongEmpty.name(), font, colour(c.grey_400));
            return;
        }
        let (still, unit) = blocks(rows, map);
        let plays = Now::of(session, engine).section;
        let plays = plays.filter(|_| session.cue().song == song.id);
        // At rest the needle shows where the song would start.
        let needle = plays.or_else(|| {
            let (cue, at) = (
                session.cue(),
                engine.filter(|s| s.flags & status::PLAYING == 0)?,
            );
            cue.section(project, at.ticks)
                .filter(|_| cue.song == song.id)
        });
        let drag = self.touch(ui, &r, (session, song), (&still, unit), asks);
        // While a part is dragged the song shows as it would be.
        let to = drag.map(|by| lands(rows, self.row, bars_of(by, unit, rows)));
        // Where each part was that shows at each place now.
        let mut order: Vec<usize> = (0..rows.len()).collect();
        if let Some(to) = to {
            let from = order.remove(self.row);
            order.insert(to, from);
        }
        let shown: Vec<Row> = order.iter().map(|&i| rows[i].clone()).collect();
        let (blocks, _) = self::blocks(&shown, map);
        let black = c.screen;
        let mono = |size| FontId::new(size, FontFamily::Monospace);
        let part = |(i, rect, begins): Block, strong: f32| {
            let row = &rows[i];
            let hue = hues::pattern(index(project, row.pattern).unwrap_or(0), tokens);
            let fill = crate::seq::mix(black, hue, strong);
            painter.rect_filled(rect, BLOCK, colour(fill));
            if i == self.row {
                let line = Stroke::new(PICK, colour(c.milk_50));
                painter.rect_stroke(rect, BLOCK, line, StrokeKind::Inside);
            }
            if !begins {
                return;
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
        };
        let strong = |i: usize| match plays {
            Some((at, _)) if at == i => 1.0,
            _ => RESTS,
        };
        for &(place, rect, begins) in &blocks {
            let i = order[place];
            let held = to.is_some() && i == self.row;
            let strong = if held { PLACE } else { strong(i) };
            part((i, rect, begins && !held), strong);
        }
        if let Some((at, since)) = needle {
            let place = order.iter().position(|&i| i == at).unwrap_or(at);
            let before: u32 = shown[..place].iter().map(|r| r.bars).sum();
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
        // The dragged one lies under the finger, over all else.
        if let Some(by) = drag {
            for &(i, rect, begins) in still.iter().filter(|b| b.0 == self.row) {
                part((i, rect.translate(by), begins), strong(i));
            }
        }
    }

    /// What a finger does on the map `r`, whose parts lie in `blocks`, a bar
    /// and a line as large as `unit`: how far it has dragged the picked part.
    fn touch(
        &mut self,
        ui: &Ui,
        r: &Response,
        (session, song): (&Session, &Song),
        (blocks, unit): (&[Block], Vec2),
        asks: &mut Asks,
    ) -> Option<Vec2> {
        // The space beside a block counts as its own.
        let near = |rect: Rect, at| rect.expand2(vec2(GAP, UNDER) / 2.0).contains(at);
        let under = |at: Pos2| blocks.iter().find(|(_, rect, _)| near(*rect, at));
        let pull = pull::of(ui, r);
        if let Some(pull) = pull.filter(|p| p.began) {
            let on = under(pull.at - pull.gone).map(|b| b.0);
            self.hold = on.map(|row| (row, row == self.row));
            if let Some(row) = on {
                self.turn_to(Shows::Song);
                self.pick(row);
            }
        }
        let tapped = r.interact_pointer_pos().filter(|_| r.clicked());
        if let Some(at) = tapped
            && let Some(&(row, rect, _)) = under(at)
        {
            let held = self.hold.take().filter(|h| h.0 == row);
            let again = held.map_or(row == self.row, |h| h.1);
            self.turn_to(Shows::Song);
            self.pick(row);
            if again {
                let first = blocks.iter().filter(|b| b.0 == row);
                // The bars of it on the lines above.
                let above: f32 = first
                    .take_while(|b| b.1 != rect)
                    .map(|b| ((b.1.width() + GAP) / unit.x).round())
                    .sum();
                let bar = above + ((at.x - rect.left()) / unit.x).max(0.0).floor();
                let bar = (bar as u32).min(song.rows[row].bars.saturating_sub(1));
                let cue = Cue {
                    song: song.id,
                    song_mode: true,
                    ..session.cue()
                };
                if cue != session.cue() {
                    asks.actions.push(Action::Cue(cue));
                }
                asks.actions.push(Action::Locate(ticks(song, row, bar)));
            }
            return None;
        }
        let pull = pull.filter(|p| p.slides && self.hold.is_some_and(|h| h.0 == self.row))?;
        match pull.state {
            pull::State::Held => Some(pull.gone),
            pull::State::Cancelled => None,
            pull::State::Dropped => {
                let to = lands(&song.rows, self.row, bars_of(pull.gone, unit, &song.rows));
                if to != self.row {
                    let mut rows = song.rows.clone();
                    let row = rows.remove(self.row);
                    rows.insert(to, row);
                    set_rows(song, rows, asks);
                    self.pick(to);
                }
                None
            }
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

    /// A part lands past each other part of which it has crossed the middle,
    /// and stays where it is under a finger that barely moved.
    #[test]
    fn a_dragged_part_lands_where_it_crossed_the_middle() {
        let rows = rows(&[4, 8, 2, 16]);
        for (from, by, to) in [
            (1, 0.0, 1),
            (1, 0.9, 1),
            (1, 1.5, 2),
            (1, 9.0, 2),
            (1, 11.0, 3),
            (1, -1.5, 1),
            (1, -2.5, 0),
            (0, 99.0, 3),
            (3, -99.0, 0),
        ] {
            assert_eq!(lands(&rows, from, by), to, "{from} by {by}");
        }
        let unit = vec2(10.0, 50.0);
        assert_eq!(bars_of(vec2(-20.0, 60.0), unit, &rows), 14.0, "a line on");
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
