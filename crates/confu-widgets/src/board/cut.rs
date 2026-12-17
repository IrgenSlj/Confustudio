//! A mixer board one channel narrower: a channel's column comes out and
//! the board closes over it, so a width the design leaves out still has
//! a face.

use egui::{Rangef, Vec2, vec2};

use super::{Board, Look, Placed};

/// Slack when a look is weighed against a column, in points.
const SLACK: f32 = 0.05;
/// Slack when a look is weighed against the channel strip, in points.
const STRIP_SLACK: f32 = 8.0;

impl Board {
    /// The board without channel `n` (counted from 1): its column goes,
    /// the looks right of it close up, panels across the channel strip
    /// narrow, and the controls those panels hold stay centred in them.
    /// None for channel 1, whose column has no left neighbour to measure
    /// the pitch from, and for a channel the board lacks.
    pub fn without_channel(&self, n: u8) -> Option<Self> {
        let left = self.span(&format!("ch{}_", n.checked_sub(1)?))?;
        let this = self.span(&format!("ch{n}_"))?;
        let strip = self.strip()?;
        let pitch = this.min - left.min;
        let start = (left.max + this.min) / 2.0;
        let column = Rangef::new(start, start + pitch);
        let own = format!("_ch{n}");
        let covers = |p: &Placed, r: Rangef, slack: f32| {
            p.bounds.min.x <= r.min + slack && p.bounds.max.x >= r.max - slack
        };
        // Controls with a panel across the strip move as one, centred.
        let panels: Vec<u16> = (self.looks.iter())
            .filter(|p| covers(p, strip, STRIP_SLACK))
            .filter_map(|p| p.control)
            .collect();
        // Rows of channel keys that lose one, with their span before.
        let rows: Vec<(&str, Rangef)> = (self.controls.iter())
            .filter_map(|c| c.strip_suffix(&own))
            .filter_map(|row| {
                let keys = self.controls.iter().filter(|c| is_key(c, row));
                let spans = keys.filter_map(|c| self.span(c));
                Some((row, spans.reduce(Rangef::union)?))
            })
            .collect();
        let mut board = Self {
            size: self.size - vec2(pitch, 0.0),
            looks: Vec::with_capacity(self.looks.len()),
            controls: self.controls.clone(),
            ramps: self.ramps.clone(),
            kinds: self.kinds.clone(),
        };
        for p in &self.looks {
            let mut p = p.clone();
            let x = p.bounds.x_range();
            let name = p.control.map(|c| &*self.controls[usize::from(c)]);
            let panel = p.control.is_some_and(|c| panels.contains(&c));
            if covers(&p, strip, STRIP_SLACK) || (!panel && covers(&p, column, -SLACK)) {
                narrow(&mut p, pitch);
            } else if panel {
                shift(&mut p, -pitch / 2.0);
            } else if name.is_some_and(|c| c.ends_with(&own))
                || (x.min >= column.min - SLACK && x.max <= column.max + SLACK)
            {
                continue;
            } else if x.min >= column.max - SLACK {
                shift(&mut p, -pitch);
            }
            board.looks.push(p);
        }
        for (row, mut span) in rows {
            if span.min >= column.max - SLACK {
                span = Rangef::new(span.min - pitch, span.max - pitch);
            }
            board.spread(row, span);
        }
        Some(board)
    }

    /// Spreads the keys of `row` (named `row_ch1`, `row_ch2`…) across
    /// `span` again, keeping the gap between them.
    fn spread(&mut self, row: &str, span: Rangef) {
        let mut keys: Vec<(u16, Rangef)> = (self.controls.iter().enumerate())
            .filter(|(_, c)| is_key(c, row))
            .filter_map(|(at, c)| Some((at as u16, self.span(c)?)))
            .collect();
        keys.sort_by(|a, b| a.1.min.total_cmp(&b.1.min));
        let [(_, first), (_, second), ..] = keys[..] else {
            return;
        };
        let gap = second.min - first.max;
        let count = keys.len() as f32;
        let each = (span.span() - gap * (count - 1.0)) / count;
        for (j, (control, from)) in keys.into_iter().enumerate() {
            let start = span.min + j as f32 * (each + gap);
            let to = Rangef::new(start, start + each);
            for p in self.looks.iter_mut().filter(|p| p.control == Some(control)) {
                refit(p, from, to);
            }
        }
    }

    /// The span across the device of the looks whose control starts
    /// with `prefix`.
    fn span(&self, prefix: &str) -> Option<Rangef> {
        let mut looks = self.looks.iter().filter(|p| {
            p.control
                .is_some_and(|c| self.controls[usize::from(c)].starts_with(prefix))
        });
        let first = looks.next()?.bounds.x_range();
        Some(looks.fold(first, |r, p| r.union(p.bounds.x_range())))
    }

    /// The span of every channel's looks, from the first to the last.
    fn strip(&self) -> Option<Rangef> {
        let first = self.span("ch1_")?;
        let last = (2..=9)
            .map_while(|n| self.span(&format!("ch{n}_")))
            .last()?;
        Some(first.union(last))
    }
}

/// Whether `control` is a channel key of `row`: `row_ch` and a number.
fn is_key(control: &str, row: &str) -> bool {
    (control
        .strip_prefix(row)
        .and_then(|c| c.strip_prefix("_ch")))
    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Maps a look from the span `from` across the device onto `to`: boxes
/// and text stretch, other looks keep their size and move with the
/// middle.
fn refit(p: &mut Placed, from: Rangef, to: Rangef) {
    let map = |x: f32| to.min + (x - from.min) * to.span() / from.span();
    let stretch = |r: &mut egui::Rect| {
        (r.min.x, r.max.x) = (map(r.min.x), map(r.max.x));
    };
    match &mut p.look {
        Look::Box(b) => stretch(&mut b.rect),
        Look::Text(t) => stretch(&mut t.rect),
        _ => {
            let middle = p.bounds.center().x;
            return shift(p, map(middle) - middle);
        }
    }
    stretch(&mut p.bounds);
}

/// Moves a look across the device.
fn shift(p: &mut Placed, dx: f32) {
    let by = vec2(dx, 0.0);
    p.bounds = p.bounds.translate(by);
    match &mut p.look {
        Look::Box(b) => b.rect = b.rect.translate(by),
        Look::Text(t) => t.rect = t.rect.translate(by),
        Look::Ring(r) => r.centre += by,
        Look::Curved(c) => c.centre += by,
        Look::Art(a) => {
            let icon = &mut a.icon;
            icon.view = icon.view.translate(by);
            let outlines = icon.outlines.iter_mut().flatten();
            let lines = icon.lines.iter_mut().flat_map(|l| &mut l.points);
            for point in outlines.chain(lines) {
                *point += by;
            }
        }
    }
}

/// Narrows a look across the strip by `by`, from its right; a look that
/// cannot narrow moves to stay centred.
fn narrow(p: &mut Placed, by: f32) {
    let less = Vec2::new(by, 0.0);
    match &mut p.look {
        Look::Box(b) => b.rect.max -= less,
        Look::Text(t) => t.rect.max -= less,
        _ => return shift(p, -by / 2.0),
    }
    p.bounds.max -= less;
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUR: &str = include_str!("../../../../assets/boards/mx1-4ch.json");
    const TWO: &str = include_str!("../../../../assets/boards/mx1-2ch.json");

    fn studio() -> crate::tokens::Tokens {
        crate::tokens::Tokens::built_in(crate::tokens::STUDIO).unwrap()
    }

    /// Every look of `made` that has no look of `drawn` at its place.
    fn unmatched<'a>(made: &'a Board, drawn: &Board) -> Vec<&'a Placed> {
        let near = |a: &Placed, b: &Placed| {
            (a.bounds.min - b.bounds.min).length() < 0.3
                && (a.bounds.size() - b.bounds.size()).length() < 0.3
        };
        (made.looks.iter())
            .filter(|a| !drawn.looks.iter().any(|b| near(a, b)))
            .collect()
    }

    #[test]
    fn two_channels_cut_from_four_are_the_designed_two_but_the_crossfader() {
        let four = Board::parse(FOUR, &studio()).unwrap();
        let two = Board::parse(TWO, &studio()).unwrap();
        let cut = four.without_channel(4).unwrap().without_channel(3).unwrap();
        assert!((cut.size.x - two.size.x).abs() < 0.1, "{}", cut.size.x);
        // The design draws the crossfader again for its width; the cut
        // keeps it whole and centred in its narrower panel.
        let crossfader = cut.control("crossfader");
        let wrong: Vec<u16> = unmatched(&cut, &two)
            .into_iter()
            .filter(|p| p.control != crossfader)
            .map(|p| p.item)
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
        let crossfader = two.control("crossfader");
        let missing = unmatched(&two, &cut);
        let missing: Vec<u16> = (missing.iter())
            .filter(|p| p.control != crossfader)
            .map(|p| p.item)
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn the_first_channel_cannot_be_cut() {
        assert!(
            Board::parse(TWO, &studio())
                .unwrap()
                .without_channel(1)
                .is_none()
        );
    }
}
