//! An instrument on the pads' place: every control on one page, in groups
//! that stand in a grid, with the picture's plate beside them. The controls
//! are those of its face beside the device, or of its plain sections; only
//! where they stand is written here.

use super::*;
use crate::plain;
use confu_song::{Block, Project, descriptor};

/// The page's width in its units, as on the largest console, and how tall
/// it is at least.
const WIDE: f32 = 732.6;
const TALL: f32 = 477.0;
/// The room round the groups, at the sides and over and under them.
const SIDE: f32 = 8.3;
const OVER: f32 = 8.0;
/// The plate's corners.
const CORNERS: [f32; 2] = [7.9, 27.5];
/// The widths of the picture beside large controls and beside small ones.
const BROAD: f32 = 341.3;
const NARROW: f32 = 151.5;
/// The most columns and rows that make large controls.
const LARGE: usize = 5;
/// A group's heading, where a page has few rows and where it has many, and
/// the room under its controls for their names.
const HEADS: [f32; 2] = [24.0, 16.0];
const NAMES: [f32; 2] = [28.0, 23.0];
/// The largest knob, by rows: two, three, and more.
const KNOBS: [f32; 3] = [92.0, 70.7, 54.0];
/// A fader's width, a lamp's, and a key's height at most; between two keys.
const FADER: f32 = 40.0;
const LAMP: f32 = 39.0;
const KEY: f32 = 39.0;
const APART: f32 = 3.0;
/// The name's place on the picture, and its type and its line's.
const NAME_AT: f32 = 12.0;
const NAME_TYPES: [f32; 2] = [15.0, 11.0];
const NAME_TALL: f32 = 22.0;
const LINE_TALL: f32 = 17.0;

/// The poly's picture of its chorus, in place of a param.
const CHORUS: &str = "";

/// A group: its row and column, its heading, and its params from left to
/// right. One that is written twice is two columns wide.
type Written = (usize, usize, &'static str, &'static [&'static str]);

/// A page: its module, its columns and rows, the row its picture starts at,
/// and its groups.
type Page = (&'static str, usize, usize, usize, &'static [Written]);

const PAGES: [Page; 5] = [
    (
        "confu.piano",
        3,
        2,
        0,
        &[
            (0, 0, "Tone", &["hardness", "body", "bridge_coupling"]),
            (1, 0, "Tone", &["width", "level"]),
            (1, 2, "Pedal", &["sustain"]),
        ],
    ),
    (
        "confu.acid",
        4,
        3,
        0,
        &[
            (0, 0, "Voice", &["tuning", "slide", "waveform", "voicing"]),
            (1, 0, "Filter", &["cutoff", "resonance", "env_mod", "decay"]),
            (2, 0, "Accent", &["accent", "accented"]),
            (2, 2, "Output", &["level"]),
        ],
    ),
    (
        "confu.strings",
        5,
        3,
        0,
        &[
            (
                0,
                0,
                "Tone",
                &["instrument", "pressure", "place", "body", "level"],
            ),
            (1, 0, "Bow", &["stroke", "attack", "release", "glide"]),
            (2, 0, "Players", &["players", "drift", "width"]),
            (2, 3, "Hand", &["vibrato", "vibrato_speed"]),
        ],
    ),
    (
        "confu.poly",
        10,
        5,
        0,
        &[
            (
                0,
                0,
                "Oscillator",
                &[
                    "range",
                    "pwm_source",
                    "saw",
                    "pulse",
                    "osc_lfo",
                    "pw",
                    "sub",
                    "noise",
                ],
            ),
            (1, 0, "High-pass", &["hpf"]),
            (
                1,
                1,
                "Filter",
                &[
                    "cutoff",
                    "resonance",
                    "env_polarity",
                    "vel_cutoff",
                    "env_amount",
                    "filter_lfo",
                    "key_track",
                ],
            ),
            (2, 0, "Envelope", &["attack", "decay", "sustain", "release"]),
            (2, 4, "Amp", &["amp_mode", "vel_amp", "amp_level"]),
            (2, 7, "Output", &["level"]),
            (
                3,
                0,
                "Voice",
                &["voice_mode", "voice_mode", "detune", "glide"],
            ),
            (
                3,
                4,
                "Arpeggio",
                &["arp", "arp_range", "arp_rate", "arp_hold"],
            ),
            (4, 0, "LFO", &["lfo_rate", "lfo_delay", "lfo_sync"]),
            (4, 3, "Bender", &["bend", "bend_range", "bend_filter"]),
            (4, 6, "Chorus", &["chorus", CHORUS]),
        ],
    ),
    (
        "confu.mono",
        10,
        5,
        3,
        &[
            (
                0,
                0,
                "Oscillators",
                &[
                    "osc1_range",
                    "drift",
                    "osc1_wave",
                    "osc2_range",
                    "osc2_tune",
                    "osc2_wave",
                    "osc3_range",
                    "osc3_tune",
                    "osc3_wave",
                    "osc3_keys",
                ],
            ),
            (
                1,
                0,
                "Mixer",
                &[
                    "osc1_level",
                    "noise_level",
                    "osc2_level",
                    "noise_color",
                    "osc3_level",
                    "loop",
                ],
            ),
            (
                1,
                6,
                "Loudness",
                &["a_attack", "a_decay", "a_sustain", "decay_release"],
            ),
            (2, 0, "Controllers", &["glide", "mod_mix", "mod_amount"]),
            (
                2,
                3,
                "Modulation",
                &[
                    "mod_osc",
                    "mod_a",
                    "mod_b",
                    "lfo_rate",
                    "lfo_shape",
                    "lfo_sync",
                    "lfo_sync",
                ],
            ),
            (
                3,
                0,
                "Filter",
                &[
                    "cutoff",
                    "emphasis",
                    "contour",
                    "key_track",
                    "mod_filter",
                    "f_attack",
                    "f_decay",
                    "f_sustain",
                ],
            ),
            (
                4,
                0,
                "Strip",
                &[
                    "priority",
                    "retrigger",
                    "bend",
                    "bend_range",
                    "vel_cutoff",
                    "vel_contour",
                    "vel_loudness",
                ],
            ),
            (4, 7, "Output", &["level"]),
        ],
    ),
];

/// What stands in a cell.
enum Stands {
    Knob(Param, Option<String>),
    Fader(Param),
    /// A key for each setting.
    Keys(Param, usize),
    Lamp(Param),
    Chorus(Param),
}

/// A control, or none its module lacks, and how many columns it takes.
type Cell = (Option<Stands>, usize);

/// A group of them at its row and column, under its heading.
struct Group {
    at: (usize, usize),
    head: String,
    cells: Vec<Cell>,
}

/// A page ready to draw: its columns and rows, and the picture's first row.
struct Laid {
    columns: usize,
    rows: usize,
    art: usize,
    groups: Vec<Group>,
}

impl Laid {
    /// `block`'s page as written for its `face`.
    fn written(project: &Project, block: &Block, face: &Face) -> Option<Self> {
        let &(_, columns, rows, art, groups) = PAGES.iter().find(|p| p.0 == block.module)?;
        let items = || face.sections.iter().flat_map(|s| s.items);
        let stands = |id: &str| {
            if id == CHORUS {
                return Param::of(project, block.id, "chorus").map(Stands::Chorus);
            }
            let param = Param::of(project, block.id, id)?;
            Some(match items().find(|item| item.param == id)?.kind {
                Kind::Knob => Stands::Knob(param, None),
                Kind::Fader => Stands::Fader(param),
                Kind::Lamp => Stands::Lamp(param),
                Kind::Option(_) => {
                    Stands::Keys(param, items().filter(|item| item.param == id).count())
                }
            })
        };
        let groups = (groups.iter())
            .map(|&(row, column, head, ids)| Group {
                at: (row, column),
                head: head.to_owned(),
                cells: (ids.chunk_by(|a, b| a == b))
                    .map(|same| (stands(same[0]), same.len()))
                    .collect(),
            })
            .collect();
        Some(Self {
            columns,
            rows,
            art,
            groups,
        })
    }

    /// The page of an instrument without a face: its plain `sections`, one
    /// after the other, each on a new row unless it fits on the last.
    fn plain(project: &Project, sections: &[plain::Section]) -> Self {
        let (mut row, mut column) = (0, 0);
        let mut groups = Vec::new();
        for section in sections {
            if column > 0 && column + section.knobs.len() > LARGE {
                (row, column) = (row + 1, 0);
            }
            for (n, knobs) in section.knobs.chunks(LARGE).enumerate() {
                if n > 0 {
                    (row, column) = (row + 1, 0);
                }
                let knob = |&param: &Param| {
                    let legend = Some(section.legend(project, &param));
                    (Some(Stands::Knob(param, legend)), 1)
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
            columns: LARGE,
            rows: (row + 1).max(3),
            art: 0,
            groups,
        }
    }
}

/// How the page's controls look.
struct Inks<'a> {
    project: &'a Project,
    ink: Color32,
    cap: Cap,
    held: Option<Locks>,
    tokens: &'a Tokens,
}

/// Draws `block`'s page over `plate`, its `sections` where it has no face,
/// and asks for the edits its controls make, `held` locks. Returns the plate
/// of its picture and what is free there under its name.
pub fn show(
    ui: &mut Ui,
    plate: Rect,
    (project, block, sections): (&Project, &Block, &[plain::Section]),
    (held, tokens): (Option<Locks>, &Tokens),
    asks: &mut Asks,
) -> [Rect; 2] {
    let c = &tokens.colours;
    let u = (plate.width() / WIDE).min(plate.height() / TALL);
    let face = face(block.module);
    let laid = face
        .and_then(|face| Laid::written(project, block, face))
        .unwrap_or_else(|| Laid::plain(project, sections));
    let dark = face.is_some_and(|f| f.dark);
    let (body, well, ink) = if dark {
        (c.ink_950, c.ink_900, c.milk_100)
    } else {
        (c.grey_400, c.grey_300, print_ink(tokens))
    };
    let name = descriptor(block.module).map_or(block.module, |d| d.name);
    let ui = &mut crate::sliders::node(ui, plate, name, (Role::Group, name));
    let kit = face.map(|f| f.kit);
    let inks = Inks {
        project,
        ink: colour(ink),
        cap: kit.map_or(
            Cap(1.0 - 2.0 * 0.17, colour(c.ink_800), Place::Instruments),
            |kit| kit.cap(tokens),
        ),
        held,
        tokens,
    };
    let painter = ui.painter().clone();
    let corners = |less: f32| egui::CornerRadius {
        se: round((CORNERS[1] - less) * u),
        ..egui::CornerRadius::same(round((CORNERS[0] - less) * u))
    };
    painter.rect_filled(plate, corners(0.0), colour(body));
    let large = laid.columns <= LARGE;
    let art = if large { BROAD } else { NARROW };
    let wide = if large { WIDE - BROAD } else { WIDE };
    let cell = vec2(
        (plate.width() - (WIDE - wide + 2.0 * SIDE) * u) / laid.columns as f32,
        (plate.height() - 2.0 * OVER * u) / laid.rows as f32,
    );
    let from = plate.min + vec2(SIDE, OVER) * u;
    for group in &laid.groups {
        let columns: usize = group.cells.iter().map(|c| c.1).sum();
        let (row, column) = group.at;
        let frame = Rect::from_min_size(
            from + vec2(column as f32, row as f32) * cell,
            vec2(columns as f32, 1.0) * cell,
        );
        lay(
            ui,
            (frame, cell.x, u),
            group,
            (laid.rows, well),
            &inks,
            asks,
        );
    }
    // The picture's plate runs to the page's edges.
    let top = match laid.art {
        0 => plate.top(),
        row => from.y + row as f32 * cell.y,
    };
    let art = Rect::from_min_max(pos2(plate.right() - art * u, top), plate.max).shrink(RIM * u);
    let fill = kit.map_or(colour(tokens.pedal.paper), |kit| kit.sky(tokens));
    painter.rect_filled(art, corners(RIM), fill);
    let at = art.min + vec2(NAME_AT, NAME_AT) * u;
    // A line longer than a narrow picture is set smaller.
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

/// The keyboard's ring round the picture's `plate`.
pub fn ring(painter: &egui::Painter, plate: Rect, tokens: &Tokens) {
    let line = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus));
    painter.rect_stroke(plate, round(CORNERS[0]), line, StrokeKind::Inside);
}

/// How much of its size type of `size` keeps for `words` to fit in `room`.
fn fit(painter: &egui::Painter, words: &str, (size, room): (f32, f32)) -> f32 {
    let drawn = painter.layout_no_wrap(words.to_owned(), font(size), Color32::WHITE);
    (room / drawn.size().x).min(1.0)
}

/// Draws `group` in its `frame` of cells `wide`.
fn lay(
    ui: &mut Ui,
    (frame, wide, u): (Rect, f32, f32),
    group: &Group,
    (rows, well): (usize, confu_widgets::tokens::Rgba),
    inks: &Inks<'_>,
    asks: &mut Asks,
) {
    let small = usize::from(rows > 3);
    let painter = ui.painter().clone();
    let back = frame.shrink(1.5 * u);
    painter.rect_filled(back, round(5.0 * u), colour(well));
    let head = HEADS[small] * u;
    let at = pos2(frame.left() + 7.0 * u, frame.top() + (1.5 * u + head / 2.0));
    let words = group.head.to_uppercase();
    let size = LEGEND_TYPE * u;
    let room = frame.width() - 14.0 * u;
    let kept = fit(&painter, &words, (size, room));
    painter.text(at, Align2::LEFT_CENTER, words, font(size * kept), inks.ink);
    let ui = &mut crate::sliders::node(ui, frame, &group.head, (Role::Region, &group.head));
    let mut left = frame.left();
    for (stands, columns) in &group.cells {
        let cell = Rect::from_min_max(
            pos2(left, frame.top() + head),
            pos2(
                left + *columns as f32 * wide,
                frame.bottom() - NAMES[small] * u,
            ),
        );
        left = cell.right();
        if let Some(stands) = stands {
            control(ui, (cell, u), (stands, *columns, rows), inks, asks);
        }
    }
}

/// Draws what `stands` in `cell`, `columns` wide, its name under it.
fn control(
    ui: &mut Ui,
    (cell, u): (Rect, f32),
    (stands, columns, rows): (&Stands, usize, usize),
    inks: &Inks<'_>,
    asks: &mut Asks,
) {
    let (clip, tokens, ink) = (ui.clip_rect(), inks.tokens, inks.ink);
    let project = inks.project;
    let painter = ui.painter().clone();
    let locks = |param: &Param| Param {
        lock: inks.held,
        ..*param
    };
    let named = |name: &str| u * fit(&painter, name, (LEGEND_TYPE * u, cell.width() - 3.0 * u));
    let centre = cell.center();
    match stands {
        Stands::Knob(param, legend) => {
            let param = locks(param);
            let name = legend.as_deref().unwrap_or(param.descriptor.name);
            let most = KNOBS[rows.clamp(2, 4) - 2] * u;
            let size = (cell.width() - 14.0 * u).min(cell.height()).min(most);
            let body = Rect::from_center_size(centre, vec2(size, size));
            let id = Id::unique(("knob", param.block, param.descriptor.name));
            let look = (ink, inks.cap, tokens);
            let at = (id, body, clip, named(name));
            turn(ui, at, (project, param, Some(name)), look, asks);
        }
        Stands::Fader(param) => {
            let param = locks(param);
            let foot = pos2(centre.x + FADER / 2.0 * u, cell.bottom() + LEGEND * u);
            let body = Rect::from_min_max(pos2(centre.x - FADER / 2.0 * u, cell.top()), foot);
            fader(ui, (body, clip, u), (project, param), (ink, tokens), asks);
        }
        Stands::Lamp(param) => {
            let param = locks(param);
            let body = Rect::from_center_size(centre, vec2(LAMP, LAMP) * u);
            lamp(ui, (body, clip, u), (project, param), tokens, asks);
            under(&painter, (body, u), (project, param), inks, asks);
        }
        Stands::Keys(param, count) => {
            let param = locks(param);
            let across = match count {
                4 => 2,
                5.. => 4,
                _ if columns > 1 => *count,
                _ => 1,
            };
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
            for index in 0..*count {
                let at = vec2(
                    (index % across) as f32 * wide,
                    (index / across) as f32 * tall,
                );
                let key = Rect::from_min_size(all.min + at, vec2(wide, tall) - vec2(gap, gap));
                let what = (project, param, index as u8);
                option(ui, (key, clip, u * kept), what, (ink, tokens), asks);
            }
            let name = param.descriptor.name;
            under(&painter, (all, named(name)), (project, param), inks, asks);
        }
        Stands::Chorus(param) => {
            let c = &tokens.colours;
            let screen = cell.shrink2(vec2(4.0, 2.0) * u);
            let line = Stroke::new(1.5 * u, colour(c.screen_bezel));
            painter.rect(
                screen,
                round(5.0 * u),
                colour(c.screen),
                line,
                StrokeKind::Outside,
            );
            let value = asks.curves.value(&locks(param), project) as f32;
            preview::chorus(ui, screen, clip, 0.6 * u, value, tokens);
        }
    }
}

/// `param`'s name under `body`, and the mark of a curve on it.
fn under(
    painter: &egui::Painter,
    (body, u): (Rect, f32),
    (project, param): (&Project, Param),
    inks: &Inks<'_>,
    asks: &mut Asks,
) {
    let words = (body, param.descriptor.name, param.in_scene(project));
    legend_of(painter, words, u, (inks.ink, inks.tokens));
    asks.curves
        .mark(painter, body, u, inks.ink, &Target::Param(param));
}
