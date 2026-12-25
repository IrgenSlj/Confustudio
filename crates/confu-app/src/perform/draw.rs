//! How the performance strip draws, from its own paint list. Its places are
//! the sheet's, in points from the band's corner.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::CornerRadius;
use egui::{FontFamily, Pos2, Rect, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};

use super::scenes::THROW;
use super::{Key, Part};
use crate::bar::{centred, word};
use crate::caps::{self, Place};
use crate::mixer::draw::{HELD, lit, ring, round};
use crate::parts::Parts;
use crate::pedal::SWEEP;

/// The strip's paint list.
pub static LIST: &str = include_str!("../../../../assets/boards/gb1-strip.json");

/// The stick's well, and its ball's reach from the middle and size.
const WELL: f32 = 88.0;
const BALL: f32 = 70.0;
const REACH: f32 = 22.0;
/// A knob's box, its lights: how many, how far out and how wide; and its
/// pointer, from the middle, and how wide.
const KNOB: f32 = 88.0;
const DOTS: usize = 21;
const DOTS_OUT: f32 = 41.0;
const DOT: f32 = 5.19;
const POINTER: [f32; 2] = [5.5, 25.3];
const POINTER_WIDTH: f32 = 5.1;
/// The radius of a cap put on it.
const CAP_RADIUS: f32 = 31.0;
/// Everything stands on the band's middle line: the round parts' top; the
/// keys' block's top and height, and each key's width.
const TOP: f32 = 8.0;
const BLOCK: [f32; 2] = [24.0, 56.0];
const KEY: f32 = 83.25;
/// The fader's cap at A: its left, its top, its width and height; and the
/// light over A or B, from its key's corner.
const CAP: [f32; 4] = [745.0, 36.0, 28.0, 32.0];
const LIGHT: [f32; 2] = [15.5, 7.0];
/// How far a finger's A and B reach over the fader's ends.
const OVER_END: f32 = 8.0;
/// The legends' type; their middles on one line under every part, and as
/// far over the band's middle line; and the stick's own, left of its well.
const LEGEND: f32 = 14.0;
const FOOT: f32 = 106.5;
const HEAD: f32 = 2.0 * (TOP + WELL / 2.0) - FOOT;
const BESIDE: f32 = 12.0;
/// How strong shows what does nothing now, and a legend at rest.
const FAINT: f32 = 0.4;
const REST: f32 = 0.7;

/// Where the strip's parts lie.
#[derive(Clone, Copy)]
pub struct Sheet(pub Pos2);

impl Sheet {
    fn part(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.0 + vec2(x, y), vec2(w, h))
    }

    /// Where `part` lies, and its corners.
    pub fn place(self, part: Part) -> (Rect, CornerRadius) {
        let [top, tall] = BLOCK;
        let key = |x: f32, w: f32| self.part(x, top, w, tall);
        let square = CornerRadius::ZERO;
        match part {
            Part::Stick => {
                let well = self.part(17.0, TOP, WELL, WELL);
                (well, round(well))
            }
            Part::Tempo => {
                let knob = self.part(138.0, TOP, KNOB, KNOB);
                (knob, round(knob))
            }
            Part::Swing => {
                let knob = self.part(240.0, TOP, KNOB, KNOB);
                (knob, round(knob))
            }
            Part::Key(Key::Fill) => {
                let corners = CornerRadius {
                    nw: 10,
                    sw: 10,
                    ..square
                };
                (key(361.0, KEY), corners)
            }
            Part::Key(Key::Repeat) => (key(444.25, KEY), square),
            Part::Key(Key::Arp) => (key(527.5, KEY), square),
            Part::Share => (key(610.75, KEY), square),
            Part::SceneA => (key(694.0, 40.0), square),
            Part::Fader => (key(734.0, 150.0), square),
            Part::SceneB => {
                let corners = CornerRadius {
                    ne: 10,
                    se: 22,
                    ..square
                };
                (key(884.0, 40.0), corners)
            }
        }
    }

    /// Where a finger takes `part`: A and B reach over the ends of
    /// the fader, where its cap never goes.
    pub fn reach(self, part: Part) -> Rect {
        let (rect, _) = self.place(part);
        match part {
            Part::SceneA => rect.with_max_x(rect.right() + OVER_END),
            Part::Fader => rect.shrink2(vec2(OVER_END, 0.0)),
            Part::SceneB => rect.with_min_x(rect.left() - OVER_END),
            _ => rect,
        }
    }

    /// Where the fader's cap lies at `x`, from A to B.
    pub fn cap(self, x: f32) -> Rect {
        self.part(CAP[0] + x * THROW, CAP[1], CAP[2], CAP[3])
    }

    /// Where the middle of the legend on a `side` of `part` lies.
    fn stands(self, part: Part, side: Side) -> Pos2 {
        let place = self.place(part).0;
        let at = place.center();
        match side {
            Side::Over => pos2(at.x, self.0.y + HEAD),
            Side::Under => pos2(at.x, self.0.y + FOOT),
            Side::Left => pos2(place.left() - BESIDE, at.y),
        }
    }

    /// The stick's push, up and right positive, within a circle of one,
    /// for a finger at `at`.
    pub fn push(self, at: Pos2) -> Vec2 {
        let (well, _) = self.place(Part::Stick);
        let push = (at - well.center()) / (WELL / 2.0);
        vec2(push.x, -push.y) / push.length().max(1.0)
    }
}

/// `ui`, or a fainter one where nothing can be done.
fn shown(ui: &mut Ui, enabled: bool) -> Ui {
    at_least(ui, enabled, FAINT)
}

/// `ui` for a legend, less strong while it rests.
fn worded(ui: &mut Ui, active: bool) -> Ui {
    at_least(ui, active, REST)
}

fn at_least(ui: &mut Ui, full: bool, strength: f32) -> Ui {
    let mut ui = ui.new_child(UiBuilder::new());
    if !full {
        ui.multiply_opacity(strength);
    }
    ui
}

/// What never moves: the wells, the keys' block and the fader.
pub fn base(ui: &Ui, sheet: Sheet, parts: &Parts) {
    parts.stand(ui, "base", sheet.0, 1.0);
}

/// The stick at `push`.
pub fn stick(ui: &mut Ui, sheet: Sheet, push: Vec2, enabled: bool, parts: &Parts) {
    let (well, _) = sheet.place(Part::Stick);
    let at = well.center() + vec2(push.x, -push.y) * REACH;
    parts.stand(
        &shown(ui, enabled),
        "ball",
        at - Vec2::splat(BALL / 2.0),
        1.0,
    );
}

/// The knob on `part`, turned to `travel`.
pub fn knob(
    ui: &Ui,
    (sheet, part): (Sheet, Part),
    (travel, held): (f32, bool),
    (tokens, parts): (&Tokens, &Parts),
) {
    let centre = sheet.place(part).0.center();
    let way = |travel: f32| {
        let angle = SWEEP * (2.0 * travel - 1.0);
        vec2(angle.sin(), -angle.cos())
    };
    let on = lit(travel, false);
    for i in 0..DOTS {
        let at = centre + way(i as f32 / (DOTS - 1) as f32) * DOTS_OUT;
        let dot = if on.contains(&i) { "dot-on" } else { "dot" };
        parts.stand(ui, dot, at - Vec2::splat(DOT / 2.0), 1.0);
    }
    let (cap, size) = if held {
        ("knob-held", HELD)
    } else {
        ("knob", 1.0)
    };
    let place = if part == Part::Tempo {
        Place::Tempo
    } else {
        Place::Swing
    };
    if caps::wear(ui.painter(), place, (centre, CAP_RADIUS * size), travel) {
        return;
    }
    parts.stand(ui, cap, centre - Vec2::splat(KNOB / 2.0 * size), size);
    let [from, end] = POINTER.map(|r| centre + way(travel) * r * size);
    let (ink, width) = (colour(tokens.colours.knob_pointer), POINTER_WIDTH * size);
    let painter = ui.painter();
    painter.line_segment([from, end], Stroke::new(width, ink));
    for tip in [from, end] {
        painter.circle_filled(tip, width / 2.0, ink);
    }
}

/// A key of the block: sunk while it is `down`, faint while it does
/// nothing.
pub fn key(
    ui: &mut Ui,
    (sheet, part): (Sheet, Part),
    (down, enabled): (bool, bool),
    (tokens, parts): (&Tokens, &Parts),
) {
    let (rect, _) = sheet.place(part);
    if down {
        let look = if part == Part::Key(Key::Fill) {
            "down-first"
        } else {
            "down"
        };
        parts.stand(ui, look, rect.min, 1.0);
    }
    let (name, size) = match part {
        Part::Key(Key::Fill) => (Text::Fill.name(), 15.0),
        Part::Key(Key::Repeat) => ("Repeat", 15.0),
        Part::Key(Key::Arp) => ("Arp", 15.0),
        Part::Share => (Text::ShareTake.name(), 15.0),
        Part::SceneA => ("A", 18.0),
        Part::SceneB => ("B", 18.0),
        Part::Stick | Part::Tempo | Part::Swing | Part::Fader => return,
    };
    let ink = colour(tokens.colours.ink);
    let job = word(
        &name.to_uppercase(),
        FontFamily::Proportional,
        size,
        0.04,
        ink,
    );
    centred(shown(ui, enabled).painter(), rect, job, ink);
}

/// A or B: sunk while it is `held`, its light on while its scene plays.
pub fn end(
    ui: &mut Ui,
    (sheet, part): (Sheet, Part),
    (held, lit): (bool, bool),
    (tokens, parts): (&Tokens, &Parts),
) {
    let (rect, _) = sheet.place(part);
    if held {
        let look = if part == Part::SceneA {
            "down-a"
        } else {
            "down-b"
        };
        parts.stand(ui, look, rect.min, 1.0);
    }
    if lit {
        parts.stand(ui, "light", rect.min + Vec2::from(LIGHT), 1.0);
    }
    key(ui, (sheet, part), (false, true), (tokens, parts));
}

/// The fader's cap at `x`, faint while the scenes do not play.
pub fn cap(ui: &mut Ui, sheet: Sheet, (x, plays): (f32, bool), parts: &Parts) {
    parts.stand(&shown(ui, plays), "cap", sheet.cap(x).min, 1.0);
}

/// The number `n` under the key `part`, as a legend: clear while it is
/// `active`.
pub fn number(
    ui: &mut Ui,
    (sheet, part): (Sheet, Part),
    (n, active): (usize, bool),
    tokens: &Tokens,
) {
    let (rect, _) = sheet.place(part);
    let ink = colour(tokens.colours.ink);
    let job = word(&n.to_string(), FontFamily::Proportional, LEGEND, 0.0, ink);
    let under = Rect::from_center_size(sheet.stands(part, Side::Under), rect.size());
    centred(worded(ui, active).painter(), under, job, ink);
}

/// Where a legend stands by its control.
#[derive(Clone, Copy)]
pub enum Side {
    Over,
    Under,
    Left,
}

/// The legend `name` on a `side` of `part`, always there: clear while it is
/// `active`, faint at rest.
pub fn legend(
    ui: &mut Ui,
    (sheet, part): (Sheet, Part),
    side: Side,
    (name, active): (&str, bool),
    parts: &Parts,
) {
    let at = sheet.stands(part, side);
    parts.stand(&worded(ui, active), name, at, 1.0);
}

/// The one word that stands by the stick for a param's `name`: its last,
/// unless another says more or that one is too long.
pub fn one_word(name: &str) -> &str {
    match name {
        "Accent Note" => "Accent",
        "Arpeggio" => "Arp",
        "Bend Filter" | "Bend Range" | "Pitch Bend" => "Bend",
        "Bridge Coupling" => "Bridge",
        "Character" => "Grain",
        "Env Amount" | "Env Mod" | "Env Polarity" => "Env",
        "Felt Hardness" => "Felt",
        "Filter LFO" => "Wobble",
        "High-pass" => "Highpass",
        "Key Track" => "Track",
        "Mod Amount" | "Mod Mix" | "Mod Osc" | "Mod Source A" | "Mod Source B" => "Mod",
        "Noise Color" => "Noise",
        "Osc LFO" => "Vibrato",
        "PWM Source" => "Pulse",
        "Resonance" => "Reso",
        "Retrigger" => "Trigger",
        "Soundboard" => "Board",
        "Waveform" => "Wave",
        _ => name.rsplit(' ').next().unwrap_or(name),
    }
}

/// The focus ring round `part`.
pub fn focus(ui: &Ui, (sheet, part): (Sheet, Part), tokens: &Tokens) {
    let (rect, corners) = sheet.place(part);
    ring(ui.painter(), rect, corners, tokens);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The legends under the keys stand on one line with those under the
    /// knobs, and the stick covers none of its own.
    #[test]
    fn the_legends_stand_on_one_line_clear_of_the_stick() {
        let sheet = Sheet(pos2(28.0, 527.0));
        let line = sheet.stands(Part::Tempo, Side::Under).y;
        for part in [
            Part::Stick,
            Part::Swing,
            Part::Key(Key::Repeat),
            Part::Key(Key::Arp),
            Part::Share,
            Part::SceneA,
            Part::SceneB,
        ] {
            assert_eq!(sheet.stands(part, Side::Under).y, line);
        }
        let well = sheet.place(Part::Stick).0;
        let left = sheet.stands(Part::Stick, Side::Left).x;
        assert!(left + LEGEND / 2.0 + 4.0 <= well.left(), "off the well");
        assert!(left - LEGEND / 2.0 >= sheet.0.x - 2.0, "in the band");
    }

    /// Whatever the stick moves, one short word stands by it.
    #[test]
    fn the_stick_is_named_in_one_word() {
        let voices = ["synth", "drums", "acid", "mono", "poly", "piano", "sampler"];
        for voice in voices {
            let id = format!("confu.{voice}");
            let params = confu_song::descriptor(&id).expect("a voice").params;
            for param in params {
                let word = one_word(param.name);
                let short = !word.contains(' ') && (2..=8).contains(&word.len());
                assert!(short, "{id}: {} is {word}", param.name);
            }
        }
    }
}
