//! The tuner: the note the track plays, how far off its pitch it is, and
//! the track's member as the needle over a ruler. The engine reads the
//! instrument before its pedals, and only while this shows.

use confu_engine::status::{Picture, Show};
use confu_widgets::dots::Font;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::Role;
use egui::{Align2, Color32, Id, Painter, Pos2, Rect, Ui, pos2, vec2};

use super::{FACT, GAP, LINE, Scene, TYPE, hand, mono, sight};
use crate::asks::Asks;
use crate::node::node;
use crate::play;
use crate::seq::Focus;

/// How far off the ruler reaches either way, and within what a note is in
/// tune, in cents.
const SPAN: f32 = 50.0;
const IN_TUNE: f32 = 2.0;
/// The ruler's lines: one every five cents, a longer one with its number
/// every twenty-five.
const SMALL: i32 = 5;
const LARGE: i32 = 25;
/// How long a reading counts for the spread, and for the needle, in seconds.
const KEPT: f64 = 1.0;
const STEADY: f64 = 0.25;
/// The note's dots: from one to the next, and how wide each is.
const PITCH: f32 = 6.0;
const DOT: f32 = 4.6;
/// The cents' type, the ruler's lines, and the bar of the spread.
const FIGURE: f32 = 30.0;
const TALL: f32 = 18.0;
const SHORT: f32 = 9.0;
const BAR: f32 = 8.0;
/// From the ruler's ends to the picture's: half a member.
const SIDE: f32 = 26.0;

/// What the tuner heard of one note in the last second.
#[derive(Clone, Debug, Default, PartialEq)]
struct Heard {
    /// The key and its pitch now, in hertz.
    key: u8,
    hertz: f32,
    /// When it was so many cents off.
    readings: Vec<(f64, f32)>,
}

impl Heard {
    /// Takes the reading at `now`, and lets go of what is older than
    /// [`KEPT`]; another note starts over.
    fn hear(&mut self, now: f64, reading: Option<(u8, f32, f32)>) {
        self.readings.retain(|&(at, _)| now - at < KEPT);
        let Some((key, cents, hertz)) = reading else {
            return;
        };
        if key != self.key {
            self.readings.clear();
        }
        (self.key, self.hertz) = (key, hertz);
        self.readings.push((now, cents));
    }

    /// How far off it is: the middle of its last few readings, so a vibrato
    /// stands still.
    fn off(&self) -> Option<f32> {
        let last = self.readings.last()?.0;
        let (low, high) = ends(self.readings.iter().filter(|r| last - r.0 < STEADY))?;
        Some((low + high) / 2.0)
    }

    /// The lowest and the highest it was in the last second.
    fn spread(&self) -> Option<(f32, f32)> {
        ends(self.readings.iter())
    }
}

fn ends<'a>(readings: impl Iterator<Item = &'a (f64, f32)>) -> Option<(f32, f32)> {
    let cents = readings.map(|r| r.1);
    cents.fold(None, |ends, x| {
        let (low, high) = ends.unwrap_or((x, x));
        Some((low.min(x), high.max(x)))
    })
}

fn id(focus: &Focus) -> Id {
    Id::unique(("tuner", focus.track.seq))
}

/// What to do about what it hears, in a line.
pub fn hint(ctx: &egui::Context, scene: &Scene, focus: &Focus) -> Text {
    let song = scene.session.selection().song();
    let scaled = (scene.session.project().tuning(song, focus.track)).is_some();
    let heard: Option<Heard> = ctx.data(|d| d.get_temp(id(focus)));
    match heard.and_then(|heard| heard.off()) {
        None => Text::TunerWaits,
        Some(off) if off > IN_TUNE => Text::TunerHigh,
        Some(off) if off < -IN_TUNE => Text::TunerLow,
        Some(_) if scaled => Text::TunerScale,
        Some(_) => Text::TunerMiddle,
    }
}

/// Draws the tuner in `rect`, and has the engine listen to the track.
pub fn show(ui: &mut Ui, rect: Rect, scene: &Scene, focus: &Focus, asks: &mut Asks) {
    let (project, block) = (scene.session.project(), focus.track.target);
    asks.look = Some((block, Show::Pitch));
    let hertz = sight(scene, block).and_then(|sight| match sight.picture {
        Picture::Pitch(hertz) => hertz,
        _ => None,
    });
    let song = scene.session.selection().song();
    let reading = hertz.and_then(|hertz| {
        let (key, cents) = project.nearest_key(song, focus.track, hertz.into())?;
        Some((key, cents as f32, hertz))
    });
    let now = ui.input(|i| i.time);
    let heard = ui.data_mut(|d| {
        let heard = d.get_temp_mut_or_default::<Heard>(id(focus));
        heard.hear(now, reading);
        heard.clone()
    });
    let off = heard.off();
    if off.is_some() {
        ui.ctx().request_repaint_after_secs(STEADY as f32);
    }
    let note = play::called(heard.key.into());
    let cents = off.map(|off| signed(off.round() as i32));
    let hertz = Text::TunerHertz.with(format!("{:.1}", heard.hertz));
    let words = match &cents {
        Some(cents) => format!("{note} {cents} {hertz}"),
        None => Text::TunerWaits.name().to_owned(),
    };
    let ui = &node(ui, rect, "tuner", (Role::Image, &words));
    let c = &scene.tokens.colours;
    let (ink, faint) = (colour(c.led), colour(c.grey_400));
    let green = colour(c.green_led);
    let lit = match off {
        Some(off) if off.abs() <= IN_TUNE => green,
        _ => ink,
    };
    let painter = ui.painter();
    let top = rect.min + vec2(0.0, GAP);
    match &cents {
        Some(cents) => {
            dots(painter, top, (scene.font, &note), lit);
            let right = pos2(rect.right(), top.y);
            painter.text(right, Align2::RIGHT_TOP, cents, mono(FIGURE), lit);
            let under = right + vec2(0.0, FIGURE + GAP);
            painter.text(under, Align2::RIGHT_TOP, hertz, mono(TYPE), faint);
        }
        None => {
            let line = Rect::from_min_size(top + vec2(0.0, 3.0 * PITCH), vec2(66.0, DOT));
            painter.rect_filled(line, 0.0, faint.gamma_multiply(FACT));
        }
    }
    let line = rect.bottom() - LINE - GAP - TALL;
    let along = |cents: f32| {
        let (left, right) = (rect.left() + SIDE, rect.right() - SIDE);
        egui::remap_clamp(cents, -SPAN..=SPAN, left..=right)
    };
    ruler(painter, line, &along, [green, faint]);
    let light = crate::seq::light(focus.track, scene.tokens)[1];
    if let Some((low, high)) = heard.spread() {
        let bar = Rect::from_x_y_ranges(along(low)..=along(high), line..=line + BAR);
        let bar = bar.expand2(vec2(1.0, 0.0));
        painter.rect_filled(bar, 0.0, colour(light).gamma_multiply(0.7));
    }
    let x = along(off.unwrap_or(-SPAN));
    hand::stands(ui, scene, focus, (x, line - 1.0));
}

/// `cents` with its sign: in tune, a plain 0.
fn signed(cents: i32) -> String {
    if cents > 0 {
        Text::CentsUp.with(cents)
    } else {
        cents.to_string()
    }
}

/// `text` as the speaker spells it, its first dot at `top`.
fn dots(painter: &Painter, top: Pos2, (font, text): (&Font, &str), ink: Color32) {
    for (x, column) in font.columns(text).into_iter().enumerate() {
        for y in (0..confu_widgets::dots::ROWS).filter(|y| column >> y & 1 != 0) {
            let at = top + vec2(x as f32, y as f32) * PITCH + vec2(DOT, DOT) / 2.0;
            painter.circle_filled(at, DOT / 2.0, ink);
        }
    }
}

/// The ruler under `line`, green where a note is in tune.
fn ruler(painter: &Painter, line: f32, along: &dyn Fn(f32) -> f32, [green, ink]: [Color32; 2]) {
    let middle = along(-IN_TUNE)..=along(IN_TUNE);
    let middle = Rect::from_x_y_ranges(middle, line..=line + TALL);
    painter.rect_filled(middle, 0.0, green);
    let ends = SPAN as i32 / SMALL;
    for cents in (-ends..=ends).map(|n| n * SMALL) {
        let x = along(cents as f32);
        let large = cents % LARGE == 0;
        let tall = if large { TALL } else { SHORT };
        let strength = if large { 1.0 } else { 0.6 };
        painter.vline(
            x,
            line..=line + tall,
            egui::Stroke::new(1.0, ink.gamma_multiply(strength)),
        );
        if large {
            let foot = pos2(x, line + TALL + 2.0);
            painter.text(foot, Align2::CENTER_TOP, signed(cents), mono(TYPE), ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vibrato leaves the needle still and widens the bar; another note
    /// starts over, and a second of nothing forgets it.
    #[test]
    fn studio_tuner_holds_still_over_a_vibrato() {
        let mut heard = Heard::default();
        for n in 0..60 {
            let now = f64::from(n) / 60.0;
            let wave = (now * 5.0 * core::f64::consts::TAU).sin() as f32;
            heard.hear(now, Some((57, 4.0 + 10.0 * wave, 220.0)));
            if n > 15 {
                let off = heard.off().expect("a note");
                assert!((off - 4.0).abs() < 1.0, "{off} at {now}");
            }
        }
        let (low, high) = heard.spread().expect("a note");
        assert!(low < -5.5 && high > 13.5, "{low} to {high}");
        heard.hear(1.0, Some((58, -3.0, 233.0)));
        assert_eq!(
            (heard.off(), heard.spread()),
            (Some(-3.0), Some((-3.0, -3.0)))
        );
        heard.hear(1.5, None);
        assert_eq!(heard.off(), Some(-3.0), "a short rest holds it");
        heard.hear(2.1, None);
        assert_eq!(heard.off(), None);
    }
}
