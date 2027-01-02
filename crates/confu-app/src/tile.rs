//! What a pad carries on a page that has the sixteen of them for something
//! else than steps: a pattern, a section, a track, an instrument or an
//! effect to choose, or what a press does.

use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::Role;
use egui::{Align2, Color32, FontFamily, FontId, Id, Rect, Response, Sense, Ui};
use egui::{WidgetInfo, pos2, vec2};

use crate::bar::{centred, word};
use crate::fittings::plain;
use crate::hues;
use crate::pads::Grid;
use crate::prints;
use crate::seq::{self, Cap, Faces};

/// The light of a pad that is there but does not play: as strong as the
/// song's parts on the screen. And of one that waits, between its flashes.
pub(crate) const RESTS: f32 = 0.86;
pub(crate) const WAITS: f32 = 0.1;
/// A name's size and its inset from the lower left; its corner's words'
/// from theirs.
const NAME: f32 = 19.0;
const IN: f32 = 10.0;
const FOOT: f32 = 11.0;
const TOP: f32 = 8.0;
/// A word in the middle, what stands under it and how far, and a plus.
const WORD: f32 = 15.0;
const UNDER: f32 = 11.8;
const BELOW: f32 = 18.0;
const PLUS: f32 = 34.0;
const TRACKING: f32 = 0.02;
/// What is written on a pad that does nothing.
const FAINT: f32 = 0.4;
/// How far under the middle a word with a sign over it stands, of a pad's
/// height.
const LOW: f32 = 0.24;
/// The ring round the picked one.
const PICKED: f32 = 2.6;
/// The lamp of a track that goes its own way, and from one to the next.
const LAMP: f32 = 2.5;
const LAMPS: f32 = 8.0;
/// A label's height and type.
const LABEL: f32 = 21.0;
const LABEL_TYPE: f32 = 14.0;

/// What stands large on a pad.
#[derive(Clone, Copy, Default)]
pub(crate) enum Says<'a> {
    #[default]
    Nothing,
    /// A name, at the lower left.
    Name(&'a str),
    /// What a press does, and what that is now.
    Word(&'a str, Option<&'a str>),
    /// The same under a sign, which its page draws.
    Low(&'a str),
    /// A name printed on a label, at the lower left.
    Label(&'a str),
    /// A press puts something here.
    Plus,
}

/// One pad. Its `label` is what a screen reader hears; one without only
/// lies there.
#[derive(Default)]
pub(crate) struct Tile<'a> {
    pub label: String,
    /// Whether it is on, if it can be, and whether as one of a choice.
    pub on: Option<bool>,
    pub choice: bool,
    pub enabled: bool,
    pub says: Says<'a>,
    /// Small at the upper left, the upper right and the lower right.
    pub corner: String,
    pub end: String,
    pub foot: String,
    pub cap: Cap,
    pub picked: bool,
    pub lamps: Vec<Rgba>,
    /// The face whose picture lies on it, and its coat.
    pub print: Option<(&'static str, Color32)>,
}

/// The `at`th pad's id: by place, so the keyboard stays put as they turn.
fn id(at: usize) -> Id {
    Id::unique(("project pad", at))
}

/// Draws `tile` on the `at`th of the pads.
pub(crate) fn show(
    ui: &Ui,
    (grid, at): (&Grid, usize),
    mut tile: Tile<'_>,
    faces: &mut Faces,
    tokens: &Tokens,
) -> Response {
    let c = &tokens.colours;
    let sense = if tile.enabled {
        Sense::click()
    } else {
        // Nothing to press, but no bare space either.
        Sense::CLICK
    };
    let r = ui.interact(grid.pads[at], id(at), sense);
    if !tile.label.is_empty() {
        let role = if tile.choice {
            Role::RadioButton
        } else {
            Role::Button
        };
        r.widget_info(|| {
            let mut info = WidgetInfo::labeled(role, tile.enabled, &tile.label);
            info.selected = tile.on;
            info
        });
    }
    tile.cap.live = tile.enabled;
    tile.cap.pressed = tile.enabled && r.is_pointer_button_down_on();
    let (rect, ink) = seq::cap(ui, grid.pads[at], tile.cap, faces, tokens);
    if let Some((print, coat)) = tile.print {
        prints::list(ui.painter(), (rect, seq::CORNERS), print, coat);
    }
    if tile.picked {
        seq::ring(ui.painter(), rect, 0.0, PICKED, c.ink);
    }
    if r.has_focus() {
        let gap = if tile.picked { PICKED } else { 1.0 };
        seq::ring(ui.painter(), rect, gap, tokens.sizes.stroke_bold, c.focus);
    }
    write(ui, rect, &tile, colour(ink), tokens);
    r
}

/// The words on a pad whose face lies at `rect`.
fn write(ui: &Ui, rect: Rect, tile: &Tile<'_>, ink: Color32, tokens: &Tokens) {
    let ink = if tile.enabled {
        ink
    } else {
        ink.gamma_multiply(FAINT)
    };
    let painter = ui.painter_at(rect.shrink2(vec2(IN, 0.0)));
    let font = FontId::monospace(tokens.styles.value_11.size);
    let small = |at, align, words: &str| painter.text(at, align, words, font.clone(), ink);
    let at = rect.min + vec2(IN, TOP);
    let corner = if tile.print.is_some() {
        // On a picture the words stand on a ground of their own.
        let c = &tokens.colours;
        let (ink, ground) = (colour(c.screen_ink), colour(c.screen));
        let galley = painter.layout_no_wrap(tile.corner.clone(), font.clone(), ink);
        let on = Rect::from_min_size(at, galley.size());
        painter.rect_filled(on.expand2(vec2(3.0, 1.0)), 2.0, ground);
        painter.galley(at, galley, ink);
        on
    } else {
        small(at, Align2::LEFT_TOP, &tile.corner)
    };
    small(
        rect.right_top() + vec2(-IN, TOP),
        Align2::RIGHT_TOP,
        &tile.end,
    );
    let foot = small(
        rect.max - vec2(IN + 2.0, TOP),
        Align2::RIGHT_BOTTOM,
        &tile.foot,
    );
    for (n, &lamp) in tile.lamps.iter().enumerate() {
        let at = pos2(corner.right() + (n as f32 + 1.0) * LAMPS, corner.center().y);
        painter.circle(at, LAMP, colour(lamp), egui::Stroke::new(1.0, ink));
    }
    let set = |words: &str, size| word(words, FontFamily::Proportional, size, TRACKING, ink);
    match tile.says {
        Says::Nothing => {}
        Says::Name(name) => {
            let galley = painter.layout_job(set(name, NAME));
            // It ends where the bars begin.
            let room = rect.with_max_x(foot.left().min(rect.right() - IN));
            let at = pos2(rect.left() + IN, rect.bottom() - FOOT - galley.size().y);
            painter.with_clip_rect(room).galley(at, galley, ink);
        }
        Says::Word(first, second) => {
            let wide = painter.layout_job(set(first, WORD)).size().x;
            let size = WORD * ((rect.width() - 2.0 * IN) / wide).min(1.0);
            centred(&painter, rect, set(first, size), ink);
            if let Some(second) = second {
                let under = rect.translate(vec2(0.0, BELOW));
                centred(&painter, under, set(second, UNDER), ink);
            }
        }
        Says::Low(name) => {
            let low = rect.translate(vec2(0.0, LOW * rect.height()));
            centred(&painter, low, set(name, WORD), ink);
        }
        Says::Label(name) => {
            let at = pos2(rect.left() + TOP, rect.bottom() - TOP - LABEL);
            plain::decal(
                &painter,
                (at, name.to_owned()),
                (1.0, LABEL_TYPE, LABEL),
                tokens,
            );
        }
        Says::Plus => centred(&painter, rect, set("+", PLUS), ink.gamma_multiply(0.6)),
    }
}

/// A place with nothing on it.
pub(crate) fn bare(corner: String) -> Tile<'static> {
    Tile {
        corner,
        ..Tile::default()
    }
}

/// The light a pattern at `index` of the bank gives its pad.
pub(crate) fn lit(index: usize, plays: bool, tokens: &Tokens) -> Cap {
    let strong = if plays { 1.0 } else { RESTS };
    light(hues::pattern(index, tokens), strong)
}

/// A pad all in the light of `hue`.
pub(crate) fn light(hue: Rgba, strong: f32) -> Cap {
    Cap {
        light: Some((hue, strong)),
        across: 1.0,
        ..Cap::default()
    }
}
