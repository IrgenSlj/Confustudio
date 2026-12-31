//! An instrument on the pads' place: every control on one page. A printed
//! face stands there as its [`Coat`] says, its picture at the left. The
//! others have their controls in groups in a grid, with a plate beside them;
//! they are those of its face beside the device, or of its plain sections.

use super::coat::{DARK, STRIPE, TALL, WIDE};
use super::control::{LEGEND_TYPE, Set, keys};
use super::*;
use crate::fittings::knob::turn;
use crate::fittings::{LINEN, Name, black, fit};
use crate::plain;
use confu_sdk::ParamDescriptor;
use egui::{Align2, Id};

/// The room round the groups, at the sides and over and under them.
const SIDE: f32 = 8.3;
const OVER: f32 = 8.0;
/// The plate's corners.
const CORNERS: [f32; 2] = [7.9, 27.5];
/// The width of the plate beside the controls.
const BROAD: f32 = 341.3;
/// The columns of the grid.
const COLUMNS: usize = 5;
/// A group's heading, and the room under its controls for their names, where
/// a page has three rows and where it has more.
const HEADS: [f32; 2] = [24.0, 16.0];
const NAMES: [f32; 2] = [28.0, 23.0];
/// The largest knob, by the same.
const KNOBS: [f32; 2] = [70.7, 54.0];
/// A key's height at most; between two keys.
const KEY: f32 = 39.0;
const APART: f32 = 3.0;
/// The name's place on the picture, and its type and its line's.
const NAME_AT: f32 = 12.0;
const NAME_TYPES: [f32; 2] = [15.0, 11.0];
const NAME_TALL: f32 = 22.0;
const LINE_TALL: f32 = 17.0;

/// The scale and the lefts of the name on a printed face, its top and that
/// of what it is, under it.
const TITLE_LEFT: [f32; 2] = [9.0, 4.0];
const TITLE: [f32; 2] = [10.0, 31.0];
/// The line where its picture ends, and its rim.
const SEAM: f32 = 1.6;
/// The baselines and the type of a printed group's head: at its left, on its
/// band, and on its tab.
const PLAIN: [f32; 3] = [4.0, 13.0, 11.8];
const BAND: [f32; 2] = [10.9, 10.4];
const TAB: [f32; 2] = [14.3, 12.4];
/// Between the names of two faders.
const NEAR: f32 = 3.0;
/// At the foot: over the group's end, and the type of a narrow and of a wide
/// group's.
const FOOT: [f32; 3] = [9.0, 10.0, 13.0];
const NARROW: f32 = 90.0;
/// The tab of the dark group: under its top, its size and its colour.
const DARK_TAB: [f32; 3] = [6.0, 71.4, 17.0];
const LEMON: Color32 = crate::fittings::hex(0xff_d91f);

/// A group of the grid: its row and column, its heading, and its params from
/// left to right.
type Written = (usize, usize, &'static str, &'static [&'static str]);

/// Strings' page.
const STRINGS: [Written; 4] = [
    (
        0,
        0,
        "Tone",
        &["instrument", "pressure", "place", "body", "level"],
    ),
    (1, 0, "Bow", &["stroke", "attack", "release", "glide"]),
    (2, 0, "Players", &["players", "drift", "width"]),
    (2, 3, "Hand", &["vibrato", "vibrato_speed"]),
];

/// What stands in a cell.
enum Stands {
    Knob(Param, Option<String>),
    /// A key for each setting.
    Keys(Param),
}

/// A group of controls at its row and column, under its heading; one may be
/// a param its module lacks.
struct Group {
    at: (usize, usize),
    head: String,
    cells: Vec<Option<Stands>>,
}

/// A page ready to draw: its rows and its groups.
struct Laid {
    rows: usize,
    groups: Vec<Group>,
}

impl Laid {
    /// Strings' page, `block`'s params in it.
    fn strings(project: &Project, block: &Block) -> Self {
        let stands = |id: &&str| {
            let param = Param::of(project, block.id, id)?;
            Some(if param.descriptor.labels.is_empty() {
                Stands::Knob(param, None)
            } else {
                Stands::Keys(param)
            })
        };
        let groups = (STRINGS.iter())
            .map(|&(row, column, head, ids)| Group {
                at: (row, column),
                head: head.to_owned(),
                cells: ids.iter().map(stands).collect(),
            })
            .collect();
        Self { rows: 3, groups }
    }

    /// The page of an instrument without a face: its plain `sections`, one
    /// after the other, each on a new row unless it fits on the last.
    fn plain(project: &Project, sections: &[plain::Section]) -> Self {
        let (mut row, mut column) = (0, 0);
        let mut groups = Vec::new();
        for section in sections {
            if column > 0 && column + section.knobs.len() > COLUMNS {
                (row, column) = (row + 1, 0);
            }
            for (n, knobs) in section.knobs.chunks(COLUMNS).enumerate() {
                if n > 0 {
                    (row, column) = (row + 1, 0);
                }
                let knob = |&param: &Param| {
                    let legend = Some(section.legend(project, &param));
                    Some(Stands::Knob(param, legend))
                };
                groups.push(Group {
                    at: (row, column),
                    head: section.head().to_owned(),
                    cells: knobs.iter().map(knob).collect(),
                });
                column += knobs.len();
            }
        }
        Self {
            rows: (row + 1).max(3),
            groups,
        }
    }
}

/// How the grid's controls look.
struct Inks<'a> {
    project: &'a Project,
    set: Set<'a>,
    cap: Color32,
    held: Option<Locks>,
}

/// Draws `block`'s page over `plate`, its `sections` where it has no face,
/// and asks for the edits its controls make, `held` locks, its lamps in
/// `light`. Returns the plate of its picture and what is free there under
/// its name.
pub fn show(
    ui: &mut Ui,
    plate: Rect,
    (project, block, sections): (&Project, &Block, &[plain::Section]),
    (held, light, tokens): (Option<Locks>, Rgba, &Tokens),
    asks: &mut Asks,
) -> [Rect; 2] {
    let face = face(block.module);
    let name = descriptor(block.module).map_or(block.module, |d| d.name);
    let ui = &mut crate::sliders::node(ui, plate, name, (Role::Group, name));
    if let Some((face, coat)) = face.and_then(|face| Some((face, face.coat?))) {
        let words = [name, face.kind.name()];
        let look = (colour(light), tokens);
        let stripe = printed(ui, plate, (project, block, held), (coat, words), look, asks);
        return [stripe, stripe];
    }
    let c = &tokens.colours;
    let u = (plate.width() / WIDE).min(plate.height() / TALL);
    let (laid, sky, cap) = match face {
        Some(_) => (
            Laid::strings(project, block),
            tokens.pedal.strings_sky,
            tokens.pedal.strings_cap,
        ),
        None => (
            Laid::plain(project, sections),
            tokens.pedal.paper,
            c.ink_800,
        ),
    };
    let inks = Inks {
        project,
        set: Set::plain(colour(print_ink(tokens)), tokens),
        cap: colour(cap),
        held,
    };
    let painter = ui.painter().clone();
    let corners = |less: f32| CornerRadius {
        se: round((CORNERS[1] - less) * u),
        ..CornerRadius::same(round((CORNERS[0] - less) * u))
    };
    painter.rect_filled(plate, corners(0.0), colour(c.grey_400));
    let cell = vec2(
        (plate.width() - (BROAD + 2.0 * SIDE) * u) / COLUMNS as f32,
        (plate.height() - 2.0 * OVER * u) / laid.rows as f32,
    );
    let from = plate.min + vec2(SIDE, OVER) * u;
    for group in &laid.groups {
        let (row, column) = group.at;
        let frame = Rect::from_min_size(
            from + vec2(column as f32, row as f32) * cell,
            vec2(group.cells.len() as f32, 1.0) * cell,
        );
        lay(ui, (frame, u), (group, laid.rows), &inks, asks);
    }
    // The picture's plate runs to the page's edges.
    let art = plate.with_min_x(plate.right() - BROAD * u).shrink(RIM * u);
    painter.rect_filled(art, corners(RIM), colour(sky));
    let at = art.min + vec2(NAME_AT, NAME_AT) * u;
    // A line longer than the plate is set smaller.
    let room = art.width() - 2.0 * (NAME_AT + 7.0) * u;
    let sized = |words: &str, size: f32| size * fit(&painter, words, (size * u, room));
    let name_set = name.to_uppercase();
    let type_ = (u, sized(&name_set, NAME_TYPES[0]), NAME_TALL);
    let mut under = decal(&painter, (at, name_set), type_, tokens);
    if let Some(face) = face {
        let at = under.left_bottom() + vec2(0.0, 4.0 * u);
        let kind = face.kind.name().to_uppercase();
        let type_ = (u, sized(&kind, NAME_TYPES[1]), LINE_TALL);
        under = decal(&painter, (at, kind), type_, tokens);
    }
    let free = art.shrink2(vec2(NAME_AT * u, 0.0));
    [art, free.with_min_y(under.bottom() + NAME_AT * u)]
}

/// Draws the printed face of `block` in its `coat` over `plate`: where that
/// has other proportions than the page the controls stand further apart, as
/// large. Returns where its picture is.
fn printed(
    ui: &mut Ui,
    plate: Rect,
    (project, block, held): (&Project, &Block, Option<Locks>),
    (coat, words): (&Coat, [&str; 2]),
    (light, tokens): (Color32, &Tokens),
    asks: &mut Asks,
) -> Rect {
    let apart = plate.size() / vec2(WIDE, TALL);
    let u = apart.min_elem();
    let clip = ui.clip_rect().intersect(plate);
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    let stripe = panel(pen, plate, coat, tokens);
    let worn = prints::worn(painter.ctx());
    let left = TITLE_LEFT[usize::from(coat.heads == Heads::Band)];
    let at = stripe.min + vec2(left, TITLE[0]) * u;
    let under = Some(stripe.top() + TITLE[1] * u);
    pen.title((at, under, 1.0), words, worn.then_some(coat.plate));
    let [scale, most] = coat.names;
    let params = descriptor(block.module).map_or(&[][..], |module| module.params);
    for group in coat.groups {
        let [x, y, w, h] = group.rect;
        let frame = Rect::from_min_size(plate.min + vec2(x, y) * apart, vec2(w, h) * apart);
        head(pen, frame, (coat, group.name));
        let dark = coat.heads == Heads::Tab && group.name == DARK;
        let set = Set {
            coat: Some(coat),
            ink: if dark { LINEN } else { coat.ink },
            light,
            scale: [scale; 2],
            room: most,
            under: coat.under,
            tokens,
        };
        let ui = &mut crate::sliders::node(ui, frame, group.name, (Role::Region, group.name));
        for item in group.items {
            let Some(param) = Param::of(project, block.id, item.param) else {
                continue;
            };
            let param = Param {
                lock: held,
                ..param
            };
            // The middle of the control, all its keys together, keeps its
            // place; from there it is as large as the page.
            let size = Vec2::from(item.size);
            let whole = item.kind.whole(size, param.descriptor.labels.len());
            let middle = plate.min + (Vec2::from(item.at) + whole / 2.0) * apart;
            let rect = Rect::from_min_size(middle - whole / 2.0 * u, size * u);
            let set = Set {
                room: most.min(room(pen, (item, group.items, params), (scale, apart.x / u))),
                ..set
            };
            control::show(ui, (rect, clip, u), (project, param, item), &set, asks);
        }
    }
    if let (Some([x, y, w, h]), Some(param)) = (coat.chorus, Param::of(project, block.id, "chorus"))
    {
        let size = vec2(w, h);
        let middle = plate.min + (vec2(x, y) + size / 2.0) * apart;
        let screen = Rect::from_center_size(middle, size * u);
        let param = Param {
            lock: held,
            ..param
        };
        let value = asks.curves.value(&param, project) as f32;
        preview::chorus(ui, (screen, clip, u), value, light);
    }
    stripe
}

/// The room in units for the name of the fader `item` beside those of the
/// other `items` in its row, at `scale` and as many units `apart`: what they
/// leave of it, and at least up to the middle.
fn room(
    pen: Pen<'_>,
    (item, items, params): (&Item, &[Item], &[ParamDescriptor]),
    (scale, apart): (f32, f32),
) -> f32 {
    let middle = |of: &Item| of.at[0] + of.size[0] / 2.0;
    let row = items.iter().filter(|other| {
        item.kind == Kind::Fader
            && other.param != item.param
            && (other.at[1] - item.at[1]).abs() < item.size[1] / 2.0
    });
    row.map(|other| {
        let away = (middle(other) - middle(item)).abs() * apart;
        let param = params.iter().find(|param| param.id == other.param);
        let name = other.name.or(param.map(|param| param.name));
        let wide = Name::new(name.unwrap_or_default(), None, scale).wide(pen);
        (2.0 * away - wide).max(away) - NEAR
    })
    .fold(f32::INFINITY, f32::min)
}

/// Draws the page of a `coat` over `plate` without its controls: its panel,
/// its picture at the left and its rim. Returns where the picture is.
fn panel(pen: Pen<'_>, plate: Rect, coat: &Coat, tokens: &Tokens) -> Rect {
    let (painter, u) = (pen.painter, pen.u);
    let corners = pen.corners(CORNERS);
    painter.rect_filled(plate, corners, coat.ground);
    let seam = plate.left() + plate.width() * STRIPE / WIDE;
    let (stripe, panel) = plate.split_left_right_at_x(seam);
    let show = |rect: Rect, corners, name: &str, uv| {
        let name = format!("{}-{name}", coat.print);
        prints::show(painter, (rect, corners), (&name, uv));
    };
    let right = CornerRadius {
        nw: 0,
        sw: 0,
        ..corners
    };
    show(panel, right, "pads-panel", prints::WHOLE);
    // The picture is cut at its sides or its ends, never stretched.
    let whole = vec2(STRIPE, TALL);
    let share = stripe.size() / whole;
    let kept = share / share.max_elem();
    let uv = Rect::from_center_size(pos2(0.5, 0.5), kept);
    let left = CornerRadius {
        ne: 0,
        se: 0,
        ..corners
    };
    let worn = prints::worn(painter.ctx());
    show(stripe, left, if worn { "pads" } else { "pads-bare" }, uv);
    let line = Stroke::new(SEAM * u, black(0.6));
    painter.line_segment([stripe.right_top(), stripe.right_bottom()], line);
    pen.edge(plate, CORNERS, (SEAM, colour(tokens.pedal.metal)));
    stripe
}

/// The head of the group `name` of a `coat` over its `frame`.
fn head(pen: Pen<'_>, frame: Rect, (coat, name): (&Coat, &str)) {
    let u = pen.u;
    let words = name.to_uppercase();
    let middle = frame.center().x;
    let say = |x: f32, y: f32, from: Align, size: f32, ink| {
        let room = frame.width() - 4.0 * u;
        let size = size * fit(pen.painter, &words, (size * u, room));
        pen.say(pos2(x, y), from, (words.as_str(), font(size * u)), ink);
    };
    match coat.heads {
        Heads::Plain => {
            let [x, y, size] = PLAIN;
            let at = frame.min + vec2(x, y) * u;
            say(at.x, at.y, Align::Min, size, coat.ink);
        }
        Heads::Foot => {
            let [over, small, large] = FOOT;
            let size = if frame.width() < NARROW * u {
                small
            } else {
                large
            };
            say(
                middle,
                frame.bottom() - over * u,
                Align::Center,
                size,
                coat.ink,
            );
        }
        Heads::Band => {
            let [base, size] = BAND;
            say(
                middle,
                frame.top() + base * u,
                Align::Center,
                size,
                Color32::WHITE,
            );
        }
        Heads::Tab => {
            let [base, size] = TAB;
            let mut ink = IVORY;
            let mut base = frame.top() + base * u;
            if name == DARK {
                let [top, wide, tall] = DARK_TAB;
                let at = pos2(middle, frame.top() + (top + tall / 2.0) * u);
                pen.fill(
                    Rect::from_center_size(at, vec2(wide, tall) * u),
                    [3.0; 2],
                    LEMON,
                );
                (ink, base) = (INK, base + 4.6 * u);
            }
            say(middle, base, Align::Center, size, ink);
        }
    }
}

/// The keyboard's ring round the picture's `plate`.
pub fn ring(painter: &egui::Painter, plate: Rect, tokens: &Tokens) {
    let line = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus));
    painter.rect_stroke(plate, round(CORNERS[0]), line, StrokeKind::Inside);
}

/// Draws `group` in its `frame` on a page of `rows`.
fn lay(
    ui: &mut Ui,
    (frame, u): (Rect, f32),
    (group, rows): (&Group, usize),
    inks: &Inks<'_>,
    asks: &mut Asks,
) {
    let small = usize::from(rows > 3);
    let painter = ui.painter().clone();
    let back = frame.shrink(1.5 * u);
    let well = colour(inks.set.tokens.colours.grey_300);
    painter.rect_filled(back, round(5.0 * u), well);
    let head = HEADS[small] * u;
    let at = pos2(frame.left() + 7.0 * u, frame.top() + (1.5 * u + head / 2.0));
    let words = group.head.to_uppercase();
    let size = LEGEND_TYPE * u;
    let kept = fit(&painter, &words, (size, frame.width() - 14.0 * u));
    let type_ = font(size * kept);
    painter.text(at, Align2::LEFT_CENTER, words, type_, inks.set.ink);
    let ui = &mut crate::sliders::node(ui, frame, &group.head, (Role::Region, &group.head));
    let wide = frame.width() / group.cells.len() as f32;
    for (n, stands) in group.cells.iter().enumerate() {
        let left = frame.left() + n as f32 * wide;
        let cell = Rect::from_min_max(
            pos2(left, frame.top() + head),
            pos2(left + wide, frame.bottom() - NAMES[small] * u),
        );
        if let Some(stands) = stands {
            control(ui, (cell, u), (stands, KNOBS[small]), inks, asks);
        }
    }
}

/// Draws what `stands` in `cell`, a knob at `most` so large, its name under
/// it.
fn control(
    ui: &mut Ui,
    (cell, u): (Rect, f32),
    (stands, most): (&Stands, f32),
    inks: &Inks<'_>,
    asks: &mut Asks,
) {
    let clip = ui.clip_rect();
    let (project, set) = (inks.project, &inks.set);
    let painter = ui.painter().clone();
    let locks = |param: &Param| Param {
        lock: inks.held,
        ..*param
    };
    let named = |name: &str| fit(&painter, name, (LEGEND_TYPE * u, cell.width() - 3.0 * u));
    let centre = cell.center();
    match stands {
        Stands::Knob(param, legend) => {
            let param = locks(param);
            let name = legend.as_deref().unwrap_or(param.descriptor.name);
            let size = (cell.width() - 14.0 * u).min(cell.height()).min(most * u);
            let body = Rect::from_center_size(centre, vec2(size, size));
            let id = Id::unique(("knob", param.block, param.descriptor.name));
            let at = (id, body, clip, u * named(name));
            let name = Name::new(name, None, 1.0);
            let look = (&set.look(inks.cap), set.tokens);
            turn(ui, at, (project, param, Some(&name)), look, asks);
        }
        Stands::Keys(param) => {
            let param = locks(param);
            let count = param.descriptor.labels.len();
            let across = if count == 4 { 2 } else { 1 };
            let down = count.div_ceil(across);
            let gap = APART * u;
            let wide = (cell.width() - 8.0 * u + gap) / across as f32;
            let tall = ((cell.height() + gap) / down as f32).min(KEY * u + gap);
            let size = vec2(wide, tall) * vec2(across as f32, down as f32) - vec2(gap, gap);
            let all = Rect::from_center_size(centre, size);
            // Every key's words in one size: the longest's.
            let kept = (param.descriptor.labels.iter())
                .map(|words| fit(&painter, words, (LEGEND_TYPE * u, wide - gap - 4.0 * u)))
                .fold((tall / u / 17.0).min(1.0), f32::min);
            let at = |n: usize| {
                let place = vec2((n % across) as f32, (n / across) as f32) * vec2(wide, tall);
                Rect::from_min_size(all.min + place, vec2(wide, tall) - vec2(gap, gap))
            };
            let name = param.descriptor.name;
            let set = Set {
                scale: [named(name), kept],
                ..*set
            };
            let what = (project, param, name);
            keys(ui, (&at, count, clip, u), what, &set, asks);
        }
    }
}
