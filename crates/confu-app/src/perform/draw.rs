//! How the performance strip draws, from its own paint list. Its places are
//! the sheet's, in points from the band's corner.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::CornerRadius;
use egui::{FontFamily, Pos2, Rect, Ui, UiBuilder, Vec2, pos2, vec2};

use super::scenes::THROW;
use super::{Key, Part};
use crate::bar::{centred, word};
use crate::caps::{self, Place};
use crate::fittings::knob::SWEEP;
use crate::mixer::draw::{lit, ring, round};
use crate::parts::Parts;

/// The strip's paint list.
pub static LIST: &str = include_str!("../../../../assets/boards/gb1-strip.json");

/// The stick's well, and its ball's reach from the middle and size.
const WELL: f32 = 88.0;
const BALL: f32 = 70.0;
const REACH: f32 = 22.0;
/// A knob's box, its lights: how many, how far out and how wide; and the
/// dimple that points: how wide, and its middle's way from the knob's.
const KNOB: f32 = 88.0;
const DOTS: usize = 21;
const DOTS_OUT: f32 = 41.0;
const DOT: f32 = 5.19;
const DIMPLE: [f32; 2] = [8.5, 17.0];
/// The radius of a cap put on it.
const CAP_RADIUS: f32 = 31.0;
/// Everything stands on the band's middle line: the round parts' top; the
/// keys' block's top and height, and each key's width.
const TOP: f32 = 8.0;
const BLOCK: [f32; 2] = [22.0, 60.0];
const KEY: f32 = 78.75;
const END: f32 = 52.5;
const FADER: f32 = 143.0;
/// The fader's cap at A: its left, its top, its width and height.
const CAP: [f32; 4] = [733.7, 27.0, 30.0, 50.0];
/// A key's small words, over and under its middle.
const OVER: f32 = 17.0;
const UNDER: f32 = 16.5;
/// How far a finger's A and B reach over the fader's ends.
const OVER_END: f32 = 8.0;
/// The legends' middles on one line under the round parts, and as
/// far over the band's middle line; and the stick's own, left of its well.
const FOOT: f32 = 106.5;
const HEAD: f32 = 2.0 * (TOP + WELL / 2.0) - FOOT;
const BESIDE: f32 = 12.0;
/// From here on the words on A and B are dark.
pub const DARK: f32 = 0.45;
/// The small numbers under A and B.
const SMALL: f32 = 11.0;
/// How strong shows what does nothing now.
const FAINT: f32 = 0.4;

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
                let knob = self.part(131.8, TOP, KNOB, KNOB);
                (knob, round(knob))
            }
            Part::Swing => {
                let knob = self.part(246.2, TOP, KNOB, KNOB);
                (knob, round(knob))
            }
            Part::Key(Key::Fill) => {
                let corners = CornerRadius {
                    nw: 7,
                    sw: 7,
                    ..square
                };
                (key(361.0, KEY), corners)
            }
            Part::Key(Key::Repeat) => (key(439.75, KEY), square),
            Part::Key(Key::Arp) => (key(518.5, KEY), square),
            Part::Share => (key(597.25, KEY), square),
            Part::SceneA => (key(676.0, END), square),
            Part::Fader => (key(728.5, FADER), square),
            Part::SceneB => {
                let corners = CornerRadius {
                    ne: 7,
                    se: 22,
                    ..square
                };
                (key(871.5, END), corners)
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
        if !matches!(part, Part::Stick | Part::Tempo | Part::Swing) {
            return match side {
                Side::Over => at - vec2(0.0, OVER),
                _ => at + vec2(0.0, UNDER),
            };
        }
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
pub fn knob(ui: &Ui, (sheet, part): (Sheet, Part), (travel, held): (f32, bool), parts: &Parts) {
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
    let cap = if held { "knob-held" } else { "knob" };
    let place = if part == Part::Tempo {
        Place::Tempo
    } else {
        Place::Swing
    };
    if caps::wear(ui.painter(), place, (centre, CAP_RADIUS), travel) {
        return;
    }
    parts.stand(ui, cap, centre - Vec2::splat(KNOB / 2.0), 1.0);
    let [wide, out] = DIMPLE;
    let at = centre + way(travel) * out - Vec2::splat(wide / 2.0);
    parts.stand(ui, "dimple", at, 1.0);
}

/// A key of the block: lit whole while it is `down`, faint while it does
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
    label(ui, (sheet, part), (down, enabled), tokens);
}

/// The word on a key, in its exact middle.
fn label(ui: &mut Ui, (sheet, part): (Sheet, Part), (lit, enabled): (bool, bool), tokens: &Tokens) {
    let (rect, _) = sheet.place(part);
    let (name, size) = match part {
        Part::Key(Key::Fill) => (Text::Fill.name(), 14.0),
        Part::Key(Key::Repeat) => ("Repeat", 14.0),
        Part::Key(Key::Arp) => ("Arp", 14.0),
        Part::Share => (Text::ShareTake.name(), 14.0),
        Part::SceneA => ("A", 14.0),
        Part::SceneB => ("B", 14.0),
        Part::Stick | Part::Tempo | Part::Swing | Part::Fader => return,
    };
    let ink = on(lit, tokens);
    let job = word(
        &name.to_uppercase(),
        FontFamily::Proportional,
        size,
        0.04,
        ink,
    );
    centred(shown(ui, enabled).painter(), rect, job, ink);
}

/// What a word on a key is written in: dark on a lit one, in both looks.
fn on(lit: bool, tokens: &Tokens) -> egui::Color32 {
    colour(if lit {
        tokens.colours.pad_ink
    } else {
        tokens.colours.ink_muted
    })
}

/// A or B, lit as strongly as the fader is near it.
pub fn end(
    ui: &mut Ui,
    (sheet, part): (Sheet, Part),
    near: f32,
    (tokens, parts): (&Tokens, &Parts),
) {
    let (rect, _) = sheet.place(part);
    if near > 0.0 {
        let look = if part == Part::SceneA {
            "down-a"
        } else {
            "down-b"
        };
        parts.stand(&at_least(ui, false, near), look, rect.min, 1.0);
    }
    label(ui, (sheet, part), (near >= DARK, true), tokens);
}

/// The fader's cap at `x`, faint while the scenes do not play.
pub fn cap(ui: &mut Ui, sheet: Sheet, (x, plays): (f32, bool), parts: &Parts) {
    parts.stand(&shown(ui, plays), "cap", sheet.cap(x).min, 1.0);
}

/// The number `n` under the word of the key `part`, dark on a lit one.
pub fn number(ui: &mut Ui, (sheet, part): (Sheet, Part), (n, lit): (usize, bool), tokens: &Tokens) {
    let (rect, _) = sheet.place(part);
    let ink = on(lit, tokens);
    let job = word(&n.to_string(), FontFamily::Proportional, SMALL, 0.0, ink);
    let under = Rect::from_center_size(sheet.stands(part, Side::Under), rect.size());
    centred(ui.painter(), under, job, ink);
}

/// Where a legend stands by its control.
#[derive(Clone, Copy)]
pub enum Side {
    Over,
    Under,
    Left,
}

/// The small word `name` inside a key, over or under its own: dark on a lit
/// key.
pub fn small(
    ui: &Ui,
    (sheet, part): (Sheet, Part),
    side: Side,
    (name, lit): (&str, bool),
    parts: &Parts,
) {
    let at = sheet.stands(part, side);
    if lit {
        parts.stand(ui, &format!("{name} on"), at, 1.0);
    } else {
        parts.stand(ui, name, at, 1.0);
    }
}

/// The legend `name` on a `side` of `part`, as strong as it `shows`.
pub fn legend(
    ui: &mut Ui,
    (sheet, part): (Sheet, Part),
    side: Side,
    (name, shows): (&str, f32),
    parts: &Parts,
) {
    let at = sheet.stands(part, side);
    parts.stand(&at_least(ui, false, shows), name, at, 1.0);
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

    /// The size of the round parts' names.
    const LEGEND: f32 = 14.0;

    /// The names under the knobs stand on one line, a key's small words
    /// inside it, and the stick covers none of its own.
    #[test]
    fn the_legends_stand_on_one_line_clear_of_the_stick() {
        let sheet = Sheet(pos2(28.0, 527.0));
        let line = sheet.stands(Part::Tempo, Side::Under).y;
        for part in [Part::Stick, Part::Swing] {
            assert_eq!(sheet.stands(part, Side::Under).y, line);
        }
        for part in [
            Part::Key(Key::Repeat),
            Part::Key(Key::Arp),
            Part::Share,
            Part::SceneA,
            Part::SceneB,
        ] {
            let (key, at) = (sheet.place(part).0, sheet.stands(part, Side::Under));
            assert!(key.contains(at), "inside its key");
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
