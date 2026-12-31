//! An instrument's face in the instrument panel: its picture under its name
//! and what it is, then one section for each of its pages, top to bottom,
//! with each param's control where [`table`] has it. The controls are those
//! of [`control`]; what a printed face wears is its [`Coat`]. The screens
//! show what the module does to the sound.

use confu_song::{Block, Project, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::Role;
use egui::{
    Align, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::asks::Asks;
use crate::control::{Locks, Param};
use crate::fittings::plain::{decal, print_ink, screw};
use crate::fittings::{INK, IVORY, Pen, words as font};
use crate::{order, prints};

mod coat;
mod control;
pub mod page;
mod preview;
mod table;

use coat::{Coat, Heads};
pub use table::FACES;

/// A face's width, in its units.
pub const WIDTH: f32 = 336.0;
/// The rim round the picture and the sections.
const RIM: f32 = 5.5;
/// The corners of the enclosure and of its face inside the rim: three, and
/// the one at the bottom right; a plain face has the first at all four.
const OUTER: [f32; 2] = [12.0, 32.0];
const INNER: [f32; 2] = [7.0, 27.0];
const RADIUS: f32 = OUTER[0];
/// The picture's height under the rim.
const ART: f32 = 192.0;
/// The name and what it is, under it: their left and tops, and their scale.
const TITLE: [f32; 3] = [17.0, 23.0, 45.0];
const TITLE_SCALE: f32 = 1.1;
/// A plain face's: left, tops, heights, type.
const TITLE_X: f32 = 17.0;
const NAME: [f32; 3] = [21.0, 22.0, 15.0];
const KIND: [f32; 3] = [47.0, 17.0, 11.0];
/// The two screws at the top: how far in their middles are, their radius
/// and slots; a plain face's inset and size.
const SCREWS: f32 = 14.2;
const SCREW: f32 = 4.5;
const SLOTS: [f32; 2] = [24.0, 62.0];
const PLAIN_SCREW: [f32; 2] = [9.0, 10.5];
/// A section's head: its inset, its distance below the section's top,
/// its height and type; the screen's top under the section's.
const HEAD_X: f32 = 16.0 - RIM;
const HEAD_Y: f32 = 11.5;
const HEAD: f32 = 23.0;
const HEAD_TYPE: f32 = 12.0;
/// The baselines and the type of the heads on a band, on a tab and printed;
/// how high a band is, and a tab's top, height and the room at its ends.
const BAND: [f32; 3] = [15.8, 13.0, 22.0];
const TAB: [f32; 2] = [23.3, 13.4];
const TABBED: [f32; 3] = [9.0, 19.0, 18.0];
const PRINTED: [f32; 2] = [27.0, 12.6];
/// The screen: its left and width, its top under the section's, and its
/// height for a filter and for the chorus.
const SCREEN: [f32; 2] = [10.5, 315.0];
const SCREEN_Y: f32 = 43.0;
const FILTER: f32 = 115.0;
const CHORUS: f32 = 72.0;
/// The scale of a printed face's names and of its keys, how wide a name may
/// be, and how far under its keys its baseline is.
const SCALE: [f32; 2] = [1.04, 1.06];
const ROOM: f32 = 102.0;
const UNDER: f32 = 15.0;

/// An instrument's face.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    /// The module it shows.
    pub module: &'static str,
    /// What it is, under its name.
    pub kind: Text,
    /// Its height, in its units.
    pub height: f32,
    /// What it wears; Strings has no print yet.
    pub coat: Option<&'static Coat>,
    /// One section for each of its pages, in order.
    pub sections: &'static [Section],
}

impl Face {
    /// Draws its picture in a list, over `rect`.
    pub fn list(&self, painter: &Painter, place: (Rect, CornerRadius), tokens: &Tokens) {
        match self.coat {
            Some(coat) => prints::list(painter, place, coat.print, coat.plate),
            None => {
                painter.rect_filled(place.0, place.1, colour(tokens.pedal.strings_sky));
            }
        }
    }
}

/// One of a face's sections: the page of the same place in its module.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    /// Its top and height in the face.
    pub top: f32,
    pub height: f32,
    /// Whether a screen sits at its top.
    pub screen: bool,
    /// Its controls.
    pub items: &'static [Item],
}

/// A control on a face, at its top left in the face.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// The param it sets.
    pub param: &'static str,
    pub at: [f32; 2],
    /// Its size, or its first key's.
    pub size: [f32; 2],
    pub kind: Kind,
    /// What it is called there, if not by its param's name.
    pub name: Option<&'static str>,
}

impl Item {
    const fn new(param: &'static str, at: [f32; 2], size: [f32; 2], kind: Kind) -> Self {
        Self {
            param,
            at,
            size,
            kind,
            name: None,
        }
    }

    /// A knob `size` wide.
    const fn knob(param: &'static str, at: [f32; 2], size: f32) -> Self {
        Self::new(param, at, [size, size], Kind::Knob)
    }

    /// A lamp in a room `size` wide.
    const fn lamp(param: &'static str, at: [f32; 2], size: f32) -> Self {
        Self::new(param, at, [size, size], Kind::Lamp)
    }

    /// A fader.
    const fn fader(param: &'static str, at: [f32; 2], size: [f32; 2]) -> Self {
        Self::new(param, at, size, Kind::Fader)
    }

    /// A key for each setting, each of `size`: how many side by side, and
    /// the gap between two.
    const fn keys(param: &'static str, at: [f32; 2], size: [f32; 2], of: (u8, f32)) -> Self {
        Self::new(param, at, size, Kind::Keys(of.0, of.1))
    }

    /// The same, called `name`.
    const fn named(self, name: &'static str) -> Self {
        Self {
            name: Some(name),
            ..self
        }
    }
}

/// What a control is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A round knob, turned.
    Knob,
    /// An upright fader.
    Fader,
    /// A key for each setting: how many side by side, and the gap between.
    Keys(u8, f32),
    /// A lamp, on or off.
    Lamp,
}

impl Kind {
    /// How large the whole control is, `count` keys of `size` together.
    fn whole(self, size: Vec2, count: usize) -> Vec2 {
        let Self::Keys(across, gap) = self else {
            return size;
        };
        let across = usize::from(across).max(1);
        let many = vec2(across as f32, count.div_ceil(across) as f32);
        size * many + (many - Vec2::splat(1.0)) * gap
    }
}

/// The face showing `module`, if one does.
pub fn face(module: &str) -> Option<&'static Face> {
    FACES.iter().find(|f| f.module == module)
}

/// A face as it is drawn now: its place, its units, and its inks.
struct Drawn<'a> {
    face: &'a Face,
    at: Pos2,
    pen: Pen<'a>,
    set: control::Set<'a>,
    tokens: &'a Tokens,
}

/// Draws `block`'s face with its top left at `at`, `u` points a unit,
/// clipped to `clip`, its sections in the player's `order` and its lamps in
/// `light`; asks for the edits its controls make. Returns the sections'
/// names in their new order, when the player moved one by its grip.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (project, block, face): (&Project, &Block, &Face),
    (order, held, light): (&[String], Option<Locks>, Rgba),
    tokens: &Tokens,
    asks: &mut Asks,
) -> Option<Vec<String>> {
    let rect = Rect::from_min_size(at, vec2(WIDTH, face.height) * u);
    if !clip.intersects(rect) {
        return None;
    }
    let module = descriptor(block.module)?;
    let painter = ui.painter_at(clip);
    let set = match face.coat {
        Some(coat) => control::Set {
            coat: face.coat,
            ink: coat.ink,
            light: colour(light),
            scale: SCALE,
            room: ROOM,
            under: UNDER,
            tokens,
        },
        None => control::Set::plain(colour(print_ink(tokens)), tokens),
    };
    let pen = Pen {
        painter: &painter,
        u,
    };
    let drawn = Drawn {
        face,
        at,
        pen,
        set,
        tokens,
    };
    drawn.shell(rect, [module.name, face.kind.name()]);
    let ui = &mut crate::sliders::node(
        ui,
        rect.intersect(clip),
        module.name,
        (Role::Group, module.name),
    );
    // Each section keeps its height and the gap after it, in its new place.
    let sections = face
        .sections
        .iter()
        .enumerate()
        .zip(module.block.pages.iter());
    let sections = order::ordered(sections.collect(), |((_, _), page)| page.name, order);
    let mut top = face.sections.first().map_or(0.0, |s| s.top);
    let placed: Vec<(f32, usize, &str)> = (sections.iter())
        .map(|&((index, section), page)| {
            let next = face.sections.get(index + 1);
            let gap = next.map_or(0.0, |n| n.top - section.top - section.height);
            let at = top;
            top += section.height + gap;
            (at, index, page.name)
        })
        .collect();
    let slots: Vec<Rect> = (placed.iter())
        .map(|&(top, index, _)| {
            let tall = face.sections[index].height;
            Rect::from_min_size(drawn.place([RIM, top]), vec2(WIDTH - 2.0 * RIM, tall) * u)
        })
        .collect();
    let mut moved = None;
    for (n, (&(top, index, name), &frame)) in placed.iter().zip(&slots).enumerate() {
        if !clip.intersects(frame) {
            continue;
        }
        let section = &face.sections[index];
        let ui = &mut crate::sliders::node(ui, frame.intersect(clip), name, (Role::Region, name));
        let (grip, ink) = drawn.head(
            frame,
            (index, name),
            (n + 1 == slots.len(), slots.len() > 1),
        );
        if slots.len() > 1 {
            let label = Text::MoveSection.with(name);
            let of = (name, n, &slots[..]);
            if let Some(to) = order::grip(ui, (grip, clip), of, (&label, ink), tokens) {
                let names: Vec<&str> = placed.iter().map(|&(_, _, name)| name).collect();
                moved = Some(order::moved(&names, n, to));
            }
        }
        if section.screen {
            let tall = if name == "Chorus" { CHORUS } else { FILTER };
            let size = vec2(SCREEN[1], tall) * u;
            let screen = Rect::from_min_size(drawn.place([SCREEN[0], top + SCREEN_Y]), size);
            if clip.intersects(screen) {
                let of = (project, block, held);
                preview::show(ui, (screen, clip, u), of, (name, drawn.set.light), asks);
            }
        }
        let shift = top - section.top;
        for item in section.items {
            let Some(param) = Param::of(project, block.id, item.param) else {
                continue;
            };
            let param = Param {
                lock: held,
                ..param
            };
            let at = drawn.place([item.at[0], item.at[1] + shift]);
            let rect = Rect::from_min_size(at, vec2(item.size[0], item.size[1]) * u);
            control::show(
                ui,
                (rect, clip, u),
                (project, param, item),
                &drawn.set,
                asks,
            );
        }
    }
    moved
}

impl Drawn<'_> {
    /// Where `place` in the face's units is.
    fn place(&self, [x, y]: [f32; 2]) -> Pos2 {
        self.at + vec2(x, y) * self.pen.u
    }

    /// The enclosure over `rect` with its picture, its screws and `words`:
    /// its name and what it is.
    fn shell(&self, rect: Rect, words: [&str; 2]) {
        let (pen, tokens) = (self.pen, self.tokens);
        let (painter, u) = (pen.painter, pen.u);
        let size = vec2(WIDTH - 2.0 * RIM, ART) * u;
        let art = Rect::from_min_size(self.place([RIM, RIM]), size);
        let corner = round(INNER[0] * u);
        let Some(coat) = self.face.coat else {
            let body = colour(tokens.colours.grey_400);
            painter.rect_filled(rect, round(RADIUS * u), body);
            painter.rect_filled(art, corner, colour(tokens.pedal.strings_sky));
            let [inset, size] = PLAIN_SCREW;
            for x in [inset, WIDTH - inset - size] {
                let centre = self.place([x + size / 2.0, inset + size / 2.0]);
                screw(painter, (centre, size * u, 45.0), u, tokens);
            }
            for (words, [top, tall, size]) in words.into_iter().zip([NAME, KIND]) {
                let at = self.place([TITLE_X, top]);
                decal(painter, (at, words.to_uppercase()), (u, size, tall), tokens);
            }
            return;
        };
        pen.shell(rect, OUTER, tokens);
        pen.fill(rect.shrink(RIM * u), INNER, coat.ground);
        let corners = CornerRadius {
            nw: corner,
            ne: corner,
            ..CornerRadius::ZERO
        };
        let worn = prints::worn(painter.ctx());
        let side = if worn { "side" } else { "side-bare" };
        let name = format!("{}-{side}", coat.print);
        prints::show(painter, (art, corners), (&name, prints::WHOLE));
        for (x, turned) in [SCREWS, WIDTH - SCREWS].into_iter().zip(SLOTS) {
            pen.screw(self.place([x, SCREWS]), SCREW, turned);
        }
        let [x, y, under] = TITLE;
        let under = self.place([x, under]).y;
        let at = (self.place([x, y]), Some(under), TITLE_SCALE);
        pen.title(at, words, worn.then_some(coat.plate));
    }

    /// The panel of the section `index` over `frame` and its `name` at its
    /// head, `last` or not of the sections and among `more`; where its grip
    /// is, and in which ink.
    fn head(
        &self,
        frame: Rect,
        (index, name): (usize, &str),
        (last, more): (bool, bool),
    ) -> (Rect, Color32) {
        let (pen, ink) = (self.pen, self.set.ink);
        let u = pen.u;
        let middle = |y: f32| {
            let x = frame.right() - (HEAD_X + HEAD / 2.0) * u;
            Rect::from_center_size(pos2(x, frame.top() + y * u), vec2(HEAD, HEAD) * u)
        };
        let Some(coat) = self.face.coat else {
            let grip = middle(HEAD_Y + HEAD / 2.0);
            self.plain(frame, name, if more { grip } else { Rect::NOTHING });
            return (grip, colour(self.tokens.colours.ink));
        };
        let foot = if last { INNER } else { [0.0; 2] };
        let corners = CornerRadius {
            sw: round(foot[0] * u),
            se: round(foot[1] * u),
            ..CornerRadius::ZERO
        };
        let print = format!("{}-side-{index}", coat.print);
        prints::show(pen.painter, (frame, corners), (&print, prints::WHOLE));
        let words = name.to_uppercase();
        let say = |[y, size]: [f32; 2], from: Align, ink| {
            let x = if from == Align::Min {
                frame.left() + HEAD_X * u
            } else {
                frame.center().x
            };
            let set = (words.as_str(), font(size * u));
            pen.say(pos2(x, frame.top() + y * u), from, set, ink);
        };
        match coat.heads {
            Heads::Band => {
                let [base, size, tall] = BAND;
                say([base, size], Align::Center, Color32::WHITE);
                (middle(tall / 2.0), Color32::WHITE)
            }
            Heads::Tab => {
                let set = pen
                    .painter
                    .layout_no_wrap(words.clone(), font(TAB[1] * u), ink);
                let [top, tall, ends] = TABBED;
                let size = vec2(set.size().x + ends * u, tall * u);
                let at = pos2(frame.center().x - size.x / 2.0, frame.top() + top * u);
                pen.fill(Rect::from_min_size(at, size), [3.0; 2], INK);
                say(TAB, Align::Center, IVORY);
                (middle(top + tall / 2.0), ink)
            }
            Heads::Plain | Heads::Foot => {
                say(PRINTED, Align::Min, ink);
                (middle(PRINTED[0] - 0.35 * PRINTED[1]), ink)
            }
        }
    }

    /// The section `name` of a face without a print, a line from its name to
    /// its `grip` or its end.
    fn plain(&self, frame: Rect, name: &str, grip: Rect) {
        let (painter, u, ink) = (self.pen.painter, self.pen.u, self.set.ink);
        let edge = Stroke::new(u, Color32::from_black_alpha(40));
        painter.rect(
            frame.shrink(RIM / 2.0 * u),
            round((RADIUS - RIM) * u),
            colour(self.tokens.colours.grey_300),
            edge,
            StrokeKind::Inside,
        );
        let head = frame.min + vec2(HEAD_X, HEAD_Y + HEAD / 2.0) * u;
        let galley = painter.layout_no_wrap(name.to_uppercase(), font(HEAD_TYPE * u), ink);
        let from = head.x + galley.size().x + HEAD_X * u;
        painter.galley(pos2(head.x, head.y - galley.size().y / 2.0), galley, ink);
        let to = if grip.is_positive() {
            grip.left() - HEAD_X / 2.0 * u
        } else {
            frame.right() - HEAD_X * u
        };
        if from < to {
            let line = Stroke::new(u, ink.gamma_multiply(0.4));
            painter.line_segment([pos2(from, head.y), pos2(to, head.y)], line);
        }
    }
}

#[cfg(test)]
mod tests;
