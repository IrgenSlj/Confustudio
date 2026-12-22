//! Sheets that open over the device, one at a time, at their own size in
//! pixels whatever the zoom: a sheet is read, so it never shrinks with a
//! device fitted to a phone. The device waits under the sheet's shade;
//! Close, Escape or a tap on the shade closes it.

use confu_engine::Step;
use confu_engine::load;
use confu_engine::status::Status;
use egui::accesskit;
use egui::epaint::text::LayoutJob;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Mesh, Rect, Response, RichText, Role, Sense, Shape,
    Stroke, Ui, WidgetInfo, pos2, vec2,
};

use confu_song::Project;
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Layer, PALETTE, Rgba, STAGE, Tokens};

use crate::app::Action;
use crate::keys::Command;
use crate::look::{self, GROUPS, Motion};
use crate::settings::Settings;
use crate::stats::{self, Ring, Stats};
use crate::view::tip;

/// A sheet over the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// The device's own settings.
    Settings,
    /// How the engine and the interface keep up.
    Stats,
    /// Which key runs which command, opened from the settings; while
    /// `listening`, the next key pressed goes to that command.
    Keyboard { listening: Option<Command> },
    /// The player's colours, opened from the settings, with the group
    /// the palette recolours.
    Colours { group: usize },
}

/// The key list's most rows shown at once, and a heading's height, in
/// pixels.
const KEY_ROWS: f32 = 8.0;
const HEADING: f32 = 28.0;

/// A sheet's widest, and the least room it leaves at the window's sides,
/// in pixels.
const WIDTH: f32 = 420.0;
const SIDES: f32 = 12.0;
/// Most lines a key's value takes.
const VALUE_ROWS: usize = 3;
/// Its corners.
const CORNER: f32 = 12.0;
/// The shade over the device under it.
const SHADE: Rgba = Rgba::hex(0x0d_0b_09_aa);
/// The colour groups' keys a row, and the gap between palette tiles, in
/// pixels.
const GROUP_COLUMNS: f32 = 3.0;
const TILE_GAP: f32 = 4.0;
/// The ink dot in a palette tile's corner, and its inset.
const INK_DOT: f32 = 6.0;
/// The Close key's width.
const CLOSE: f32 = 96.0;
/// How far a pressed key sinks.
const SINK: f32 = 3.0;
/// How far an on key's ring stands outside it.
const ON_RING: f32 = 2.0;

/// The stats' glass, in pixels: its height and inset, a graph's caption,
/// the gap under it and its dots' height, and a count's line.
const GLASS: f32 = 4.0 * GLASS_PAD + 2.0 * (CAPTION + CAPTION_GAP + GRAPH) + 6.0 * LINE;
const GLASS_PAD: f32 = 12.0;
const CAPTION: f32 = 16.0;
const CAPTION_GAP: f32 = 4.0;
const GRAPH: f32 = 48.0;
const LINE: f32 = 20.0;
/// A graph's dots and how far apart they stand, in pixels.
const DOT: f32 = 2.0;
const PITCH: f32 = 3.0;
/// How bright an unlit dot and a name are against the lit ink.
const UNLIT: f32 = 0.08;
const MUTED: f32 = 0.6;
/// The frames the figures average: a second of a display drawing sixty.
const FRAMES_SHOWN: usize = 60;
/// The frames' graph fills at this many milliseconds apart, a display
/// drawing twenty a second.
const FRAME_FULL_MS: f32 = 50.0;
/// A frame this many times as far apart as most is late.
const LATE_FRAME: f32 = 1.5;

/// What a sheet shows of the device.
pub struct Device<'a> {
    pub settings: &'a Settings,
    pub stats: &'a Stats,
    /// The engine's last report, while it is fresh.
    pub engine: Option<Status>,
    pub project: &'a Project,
}

/// Shows `sheet` over the device, a pixel being `point` points.
pub fn show(
    ui: &Ui,
    sheet: Sheet,
    device: &Device<'_>,
    (tokens, point): (&Tokens, f32),
    actions: &mut Vec<Action>,
) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let px = |v: f32| v * point;
    let gap = px(s.space_3);
    let room = ui.ctx().content_rect().width() - 2.0 * px(SIDES);
    let width = px(WIDTH).min(room);
    // A row a finger's height for the title with Close, then the body.
    let row = px(s.touch_min);
    let (title, body) = match sheet {
        Sheet::Settings => (Text::ShowSettings, 9.0 * row + 8.0 * gap),
        Sheet::Colours { .. } => {
            let tile = tile(width - 2.0 * gap, point);
            let groups = (GROUPS.len() as f32 / GROUP_COLUMNS).ceil();
            let tiles = 8.0 * tile + 7.0 * px(TILE_GAP);
            (Text::Colours, groups * (row + gap) + tiles + gap + row)
        }
        Sheet::Stats => (Text::Stats, px(GLASS)),
        Sheet::Keyboard { .. } => {
            let tall = ui.ctx().content_rect().height() - 2.0 * px(SIDES) - 4.0 * gap - 2.0 * row;
            (
                Text::Keyboard,
                (KEY_ROWS * row).min(tall).max(row) + gap + row,
            )
        }
    };
    let size = vec2(width, row + body + 3.0 * gap);
    let shown = egui::Modal::new(Id::unique("sheet"))
        .frame(egui::Frame::NONE)
        .backdrop_color(colour(SHADE))
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let raise = scaled(&tokens.shadows.raise, point);
            let corners = CornerRadius::same(round(px(CORNER)));
            paint::rounded_box(ui.painter(), rect, corners, c.body, &raise);
            let inner = rect.shrink(gap);
            let head = Rect::from_min_size(inner.min, vec2(inner.width(), row));
            let title = RichText::new(title.name())
                .size(px(tokens.styles.title_20.size))
                .family(FontFamily::Proportional)
                .color(colour(c.ink));
            // The title starts where the rows' words start.
            let words =
                Rect::from_min_size(head.min, vec2(head.width() - px(CLOSE), head.height()))
                    .shrink2(vec2(px(s.space_3), 0.0));
            let line = egui::Layout::left_to_right(egui::Align::Center);
            ui.scope_builder(egui::UiBuilder::new().max_rect(words).layout(line), |ui| {
                ui.add(egui::Label::new(title).selectable(false));
            });
            let close = Rect::from_min_max(pos2(head.right() - px(CLOSE), head.top()), head.max);
            let keys = Keys { tokens, point };
            let closed = keys.key(ui, close, Text::Close, None).clicked();
            let body = Rect::from_min_size(
                pos2(inner.left(), head.bottom() + gap),
                vec2(inner.width(), body),
            );
            match sheet {
                Sheet::Settings => {
                    let status = device.settings.status;
                    let first = Rect::from_min_size(body.min, vec2(body.width(), row));
                    if keys
                        .key(ui, first, Text::StatusOnScreen, Some(status))
                        .clicked()
                    {
                        actions.push(Action::Settings(Settings {
                            status: !status,
                            ..device.settings.clone()
                        }));
                    }
                    let reader = device.settings.reader;
                    let second = first.translate(vec2(0.0, row + gap));
                    if keys
                        .key(ui, second, Text::ScreenReader, Some(reader))
                        .clicked()
                    {
                        actions.push(Action::Settings(Settings {
                            reader: !reader,
                            ..device.settings.clone()
                        }));
                    }
                    let prefader = device.settings.prefader;
                    let third = second.translate(vec2(0.0, row + gap));
                    if keys
                        .key(ui, third, Text::PreFader, Some(prefader))
                        .clicked()
                    {
                        actions.push(Action::Settings(Settings {
                            prefader: !prefader,
                            ..device.settings.clone()
                        }));
                    }
                    let live = device.settings.live;
                    let fourth = third.translate(vec2(0.0, row + gap));
                    let held = live.then(|| held_back(device.project));
                    let state = held.as_deref().unwrap_or(Text::Off.name());
                    let key = (Text::LivePlaying, Some(state));
                    if keys.keyed(ui, fourth, key, Some(live)).clicked() {
                        actions.push(Action::Settings(Settings {
                            live: !live,
                            ..device.settings.clone()
                        }));
                    }
                    let theme = fourth.translate(vec2(0.0, row + gap));
                    let stage = tokens.theme == STAGE;
                    let named = if stage {
                        Text::ThemeStage
                    } else {
                        Text::ThemeStudio
                    };
                    if keys.choice(ui, theme, Text::Theme, named).clicked() {
                        actions.push(Action::Look);
                    }
                    let motion = theme.translate(vec2(0.0, row + gap));
                    let now = device.settings.motion;
                    if keys.choice(ui, motion, Text::Motion, now.text()).clicked() {
                        let at = Motion::ALL.iter().position(|&m| m == now).unwrap_or(0);
                        actions.push(Action::Settings(Settings {
                            motion: Motion::ALL[(at + 1) % Motion::ALL.len()],
                            ..device.settings.clone()
                        }));
                    }
                    let colours = motion.translate(vec2(0.0, row + gap));
                    if keys.key(ui, colours, Text::Colours, None).clicked() {
                        actions.push(Action::Sheet(Some(Sheet::Colours { group: 0 })));
                    }
                    let next = colours.translate(vec2(0.0, row + gap));
                    if keys.key(ui, next, Text::Keyboard, None).clicked() {
                        let keyboard = Sheet::Keyboard { listening: None };
                        actions.push(Action::Sheet(Some(keyboard)));
                    }
                    let last = next.translate(vec2(0.0, row + gap));
                    if keys.key(ui, last, Text::PreviewScreensaver, None).clicked() {
                        actions.push(Action::Preview);
                    }
                }
                Sheet::Keyboard { listening } => {
                    let list =
                        Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - row - gap));
                    key_list(ui, list, device, (&keys, listening), actions);
                    let reset =
                        Rect::from_min_max(pos2(body.left(), list.bottom() + gap), body.max);
                    if keys.key(ui, reset, Text::ResetKeys, None).clicked() {
                        actions.push(Action::Settings(Settings {
                            keys: crate::keys::Keymap::defaults(),
                            ..device.settings.clone()
                        }));
                    }
                }
                Sheet::Colours { group } => colours(ui, body, device, (&keys, group), actions),
                Sheet::Stats => {
                    // The figures move while the sheet is open.
                    ui.ctx().request_repaint();
                    stats(ui, body, device, (tokens, point));
                }
            }
            closed
        });
    if shown.inner || shown.should_close() {
        // The key list goes back to the settings it opened from.
        let back = matches!(sheet, Sheet::Keyboard { .. } | Sheet::Colours { .. })
            .then_some(Sheet::Settings);
        actions.push(Action::Sheet(back));
    }
}

/// The names of the pedals live playing holds back, each once.
fn held_back(project: &Project) -> String {
    let mut names: Vec<&str> = Vec::new();
    for block in confu_song::held_back(project) {
        let name = confu_song::descriptor(block.module).map_or(block.module, |d| d.name);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

/// A palette tile's side across `width`, a pixel being `point` points.
fn tile(width: f32, point: f32) -> f32 {
    (width - 7.0 * TILE_GAP * point) / 8.0
}

/// The colour groups as keys, each over a bar of its colour, the chosen
/// one down; under them the palette, each tile with a dot of the ink it
/// wears and the chosen group's colour ringed; then Reset to theme.
fn colours(
    ui: &Ui,
    body: Rect,
    device: &Device<'_>,
    (keys, chosen): (&Keys<'_>, usize),
    actions: &mut Vec<Action>,
) {
    let tokens = keys.tokens;
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let px = |v: f32| v * keys.point;
    let (row, gap) = (px(s.touch_min), px(s.space_3));
    let wide = (body.width() - (GROUP_COLUMNS - 1.0) * gap) / GROUP_COLUMNS;
    let columns = GROUP_COLUMNS as usize;
    let mut bottom = body.top();
    for (i, group) in GROUPS.iter().enumerate() {
        let (column, line) = ((i % columns) as f32, (i / columns) as f32);
        let at = body.min + vec2(column * (wide + gap), line * (row + gap));
        let rect = Rect::from_min_size(at, vec2(wide, row));
        bottom = rect.bottom();
        if keys
            .keyed(ui, rect, (group.text, None), Some(i == chosen))
            .clicked()
        {
            actions.push(Action::Sheet(Some(Sheet::Colours { group: i })));
        }
        let bar = Rect::from_min_max(
            pos2(rect.left() + gap, rect.bottom() - px(s.space_3)),
            pos2(rect.right() - gap, rect.bottom() - px(s.space_2)),
        );
        let corners = CornerRadius::same(round(px(s.radius_sm)));
        ui.painter()
            .rect_filled(bar, corners, colour((group.of)(c)));
    }
    let group = &GROUPS[chosen.min(GROUPS.len() - 1)];
    let now = (group.of)(c);
    let side = tile(body.width(), keys.point);
    let step = side + px(TILE_GAP);
    let top = bottom + gap;
    let corners = CornerRadius::same(round(px(s.radius_sm)));
    let outline = Stroke::new(px(1.0), colour(c.ink).gamma_multiply(MUTED / 4.0));
    for (i, name) in PALETTE.iter().enumerate() {
        let at = pos2(
            body.left() + (i % 8) as f32 * step,
            top + (i / 8) as f32 * step,
        );
        let rect = Rect::from_min_size(at, vec2(side, side));
        let fill = tokens.palette[i];
        let r = ui.interact(rect, ui.make_persistent_id(("palette", i)), Sense::click());
        let label = name.trim_start_matches("pal-").replace('-', " ");
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, fill == now, &label));
        let r = r.on_hover_text(&label);
        let painter = ui.painter();
        painter.rect_filled(rect, corners, colour(fill));
        painter.rect_stroke(rect, corners, outline, StrokeKind::Inside);
        let ink = tokens.palette[look::ink(&tokens.palette, fill)];
        let dot = rect.right_bottom() - vec2(1.0, 1.0) * px(INK_DOT + TILE_GAP / 2.0);
        painter.circle_filled(dot, px(INK_DOT / 2.0), colour(ink));
        if fill == now || r.has_focus() {
            let ring = Stroke::new(px(ON_RING), colour(c.focus));
            painter.rect_stroke(rect, corners, ring, StrokeKind::Outside);
        }
        if r.clicked() {
            let mut picks = device.settings.colours.clone();
            picks.insert(group.id.to_owned(), (*name).to_owned());
            actions.push(Action::Settings(Settings {
                colours: picks,
                ..device.settings.clone()
            }));
        }
    }
    let reset = Rect::from_min_max(pos2(body.left(), body.bottom() - row), body.max);
    if keys.key(ui, reset, Text::ResetColours, None).clicked() {
        actions.push(Action::Settings(Settings {
            colours: Default::default(),
            ..device.settings.clone()
        }));
    }
}

/// Every command with its keys, under its group's heading, scrolled in
/// `rect`: pressing one listens for its new key.
fn key_list(
    ui: &mut Ui,
    rect: Rect,
    device: &Device<'_>,
    (keys, listening): (&Keys<'_>, Option<Command>),
    actions: &mut Vec<Action>,
) {
    let (c, s) = (&keys.tokens.colours, &keys.tokens.sizes);
    let px = |v: f32| v * keys.point;
    let row = px(s.touch_min);
    let font = FontId::new(
        px(keys.tokens.styles.label_11.size),
        FontFamily::Proportional,
    );
    let muted = colour(c.ink).gamma_multiply(MUTED);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        egui::ScrollArea::vertical()
            .max_height(rect.height())
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, px(s.space_2));
                let width = ui.available_width();
                let mut group = None;
                for command in Command::all() {
                    if group != Some(command.group()) {
                        group = Some(command.group());
                        let (head, _) =
                            ui.allocate_exact_size(vec2(width, px(HEADING)), Sense::hover());
                        let name = command.group().name().to_uppercase();
                        let at = head.left_bottom() + vec2(px(s.space_3), -px(s.space_2));
                        ui.painter()
                            .text(at, Align2::LEFT_BOTTOM, name, font.clone(), muted);
                    }
                    let (at, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
                    let combos: Vec<String> = device
                        .settings
                        .keys
                        .combos(command)
                        .map(|c| c.label())
                        .collect();
                    let shown = if listening == Some(command) {
                        Text::PressAKey.name().to_owned()
                    } else if combos.is_empty() {
                        Text::NoKey.name().to_owned()
                    } else {
                        combos.join(", ")
                    };
                    let name = command.name();
                    if keys.binding(ui, at, command, (&name, &shown)).clicked() {
                        let next = Sheet::Keyboard {
                            listening: Some(command),
                        };
                        actions.push(Action::Sheet(Some(next)));
                    }
                }
            });
    });
}

/// The stats on the screen's glass: the engine's load and the
/// interface's frames as graphs, then what went wrong, counted.
fn stats(ui: &Ui, glass: Rect, device: &Device<'_>, (tokens, point): (&Tokens, f32)) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let px = |v: f32| v * point;
    let corners = CornerRadius::same(round(px(s.radius_sm)));
    let shade = scaled(&tokens.shadows.screen, point);
    paint::rounded_box(ui.painter(), glass, corners, c.screen, &shade);
    let look = Glass {
        ink: colour(c.screen_ink),
        strain: colour(c.orange_led),
        label: FontId::new(px(tokens.styles.label_11.size), FontFamily::Proportional),
        value: FontId::new(px(tokens.styles.value_11.size), FontFamily::Monospace),
        point,
    };
    let inside = glass.shrink(px(GLASS_PAD));
    let block = px(CAPTION + CAPTION_GAP + GRAPH + GLASS_PAD);
    let at = |i: f32| {
        Rect::from_min_size(
            inside.min + vec2(0.0, i * block),
            vec2(inside.width(), block - px(GLASS_PAD)),
        )
    };
    let engine = device.engine;
    let percent = |v: f32| format!("{:.0}%", (v * 100.0).clamp(0.0, 999.0));
    let figure = engine.map_or_else(
        || Text::NotRunning.name().to_owned(),
        |e| {
            format!(
                "{}  {}  {}",
                Text::LoadIs.with(percent(e.steady)),
                Text::PeakIs.with(percent(e.load)),
                Text::WorstIs.with(percent(e.worst))
            )
        },
    );
    look.graph(
        ui,
        at(0.0),
        (Text::Engine, &figure),
        &device.stats.load,
        (1.0, load::HIGH),
    );
    let stats = device.stats;
    let fps = stats
        .fps()
        .map_or_else(|| "--".to_owned(), |f| format!("{f:.0}"));
    let work =
        (stats.work.mean(FRAMES_SHOWN)).map_or_else(|| "--".to_owned(), |w| format!("{w:.1}"));
    let figure = format!("{}  {}", Text::FpsIs.with(fps), Text::MsIs.with(work));
    // A frame half again as far apart as most missed the display's beat.
    let late = stats
        .frames
        .mean(FRAMES_SHOWN)
        .map_or(f32::INFINITY, |m| m * LATE_FRAME);
    look.graph(
        ui,
        at(1.0),
        (Text::Interface, &figure),
        &stats.frames,
        (FRAME_FULL_MS, late),
    );
    let count = |n: Option<u64>| n.map_or(("--".to_owned(), false), |n| (n.to_string(), n > 0));
    let counted = |f: fn(&Status) -> u64| count(engine.as_ref().map(f));
    let eased = engine.map_or(("--".to_owned(), false), |e| match e.step() {
        Step::Full => (Text::No.name().to_owned(), false),
        Step::Shed => (Text::FewerVoices.name().to_owned(), true),
        Step::Draft => (Text::DraftSound.name().to_owned(), true),
    });
    let memory = stats::memory().map_or_else(
        || "--".to_owned(),
        |bytes| format!("{:.1} MB", bytes as f64 / 1e6),
    );
    // A floor says so; a whole time gives its spread.
    let pressed = stats.pressed().map_or_else(
        || "--".to_owned(),
        |(mean, low, high)| {
            if stats.whole {
                format!("{mean:.0} ms ({low:.0}-{high:.0})")
            } else {
                format!(">= {mean:.0} ms")
            }
        },
    );
    let lines = [
        (Text::PressToSound, (pressed, false)),
        (Text::LateEvents, counted(|e| e.counters.late_events)),
        (Text::SilentFrames, counted(|e| e.dropped_frames)),
        (Text::DroppedEvents, counted(|e| e.counters.dropped_events)),
        (Text::TimerErrors, counted(|e| e.timer_errors)),
        (Text::MidiDropped, counted(|e| e.counters.dropped_midi)),
        (Text::GuardTrips, counted(|e| u64::from(e.counters.trips))),
        (Text::MidiLost, counted(|e| e.counters.lost_midi)),
        (Text::EasesOff, eased),
        (Text::Underruns, counted(|e| e.xruns)),
        (Text::Memory, (memory, false)),
    ];
    let top = inside.top() + 2.0 * block;
    let half = (inside.width() - px(GLASS_PAD)) / 2.0;
    for (i, (text, (value, wrong))) in lines.into_iter().enumerate() {
        let x = inside.left() + (i % 2) as f32 * (half + px(GLASS_PAD));
        let y = top + (i / 2) as f32 * px(LINE);
        let rect = Rect::from_min_size(pos2(x, y), vec2(half, px(LINE)));
        look.line(ui, rect, text, &value, wrong);
    }
}

/// How the stats read on the glass.
struct Glass {
    ink: Color32,
    strain: Color32,
    label: FontId,
    value: FontId,
    point: f32,
}

impl Glass {
    /// A caption and its figure over a graph of `ring`, newest at the
    /// right, in the screen's dots: a column a sample, filled to its share
    /// of `full`, amber from `strain`.
    fn graph(
        &self,
        ui: &Ui,
        rect: Rect,
        (caption, figure): (Text, &str),
        ring: &Ring,
        (full, strain): (f32, f32),
    ) {
        let px = |v: f32| v * self.point;
        let painter = ui.painter();
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), px(CAPTION)));
        self.words(painter, head, caption.name(), figure, false);
        let field =
            Rect::from_min_max(pos2(rect.left(), head.bottom() + px(CAPTION_GAP)), rect.max);
        let (pitch, dot) = (px(PITCH), px(DOT));
        let columns = (field.width() / pitch).floor() as usize;
        let rows = (field.height() / pitch).floor() as usize;
        let unlit = self.ink.gamma_multiply(UNLIT);
        let mut mesh = Mesh::default();
        let mut newest = ring.iter().rev();
        for column in (0..columns).rev() {
            let x = field.left() + column as f32 * pitch;
            let sample = newest.next();
            let lit = sample.map_or(0, |v| {
                ((v / full).clamp(0.0, 1.0) * rows as f32).ceil() as usize
            });
            let ink = if sample.is_some_and(|v| v >= strain) {
                self.strain
            } else {
                self.ink
            };
            for row in 0..rows {
                let y = field.bottom() - (row + 1) as f32 * pitch;
                let at = Rect::from_min_size(pos2(x, y), vec2(dot, dot));
                mesh.add_colored_rect(at, if row < lit { ink } else { unlit });
            }
        }
        painter.add(Shape::mesh(mesh));
        let r = ui.interact(rect, ui.make_persistent_id(caption), Sense::hover());
        let label = caption.name();
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(accesskit::Role::Meter);
            node.set_label(label);
            node.set_value(figure);
        });
    }

    /// A count: its name at the left, the figure at the right, amber when
    /// something went `wrong`.
    fn line(&self, ui: &Ui, rect: Rect, text: Text, value: &str, wrong: bool) {
        self.words(ui.painter(), rect, text.name(), value, wrong);
        let r = ui.interact(rect, ui.make_persistent_id(text), Sense::hover());
        let label = format!("{}: {value}", text.name());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    }

    /// `name` at the left of `rect` and `figure` at its right.
    fn words(&self, painter: &egui::Painter, rect: Rect, name: &str, figure: &str, wrong: bool) {
        let muted = self.ink.gamma_multiply(MUTED);
        painter.text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            name.to_uppercase(),
            self.label.clone(),
            muted,
        );
        let ink = if wrong { self.strain } else { self.ink };
        painter.text(
            rect.right_center(),
            Align2::RIGHT_CENTER,
            figure.to_uppercase(),
            self.value.clone(),
            ink,
        );
    }
}

/// The text keys on a sheet: their look, and the sheet's pixel.
struct Keys<'a> {
    tokens: &'a Tokens,
    point: f32,
}

impl Keys<'_> {
    /// A key named `text` over `rect`: a plain key, or a switch showing
    /// whether it is `on` at its right end. It sinks while pressed, and a
    /// switch that is on stays down, ringed.
    fn key(&self, ui: &Ui, rect: Rect, text: Text, on: Option<bool>) -> Response {
        let state = on.map(|on| if on { Text::On } else { Text::Off }.name());
        self.keyed(ui, rect, (text, state), on)
    }

    /// A key named `text` that shows its `value` at its right end, and
    /// moves to the next value when pressed.
    fn choice(&self, ui: &Ui, rect: Rect, text: Text, value: Text) -> Response {
        self.keyed(ui, rect, (text, Some(value.name())), None)
    }

    fn keyed(
        &self,
        ui: &Ui,
        rect: Rect,
        (text, value): (Text, Option<&str>),
        on: Option<bool>,
    ) -> Response {
        let (c, s) = (&self.tokens.colours, &self.tokens.sizes);
        let px = |v: f32| v * self.point;
        let r = ui.interact(rect, ui.make_persistent_id(text), Sense::click());
        r.widget_info(|| match (on, value) {
            (Some(on), value) => WidgetInfo {
                current_text_value: value.map(str::to_owned),
                ..WidgetInfo::selected(Role::CheckBox, true, on, text.name())
            },
            (None, Some(value)) => {
                let name = format!("{}: {value}", text.name());
                WidgetInfo::labeled(Role::Button, true, name)
            }
            (None, None) => WidgetInfo::labeled(Role::Button, true, text.name()),
        });
        let r = tip(r, text);
        let pressed = r.is_pointer_button_down_on();
        let down = pressed || on == Some(true);
        let shadow = if down {
            &self.tokens.shadows.press
        } else {
            &self.tokens.shadows.raise
        };
        let face = rect.translate(vec2(0.0, if pressed { px(SINK) } else { 0.0 }));
        let edge = round(px(s.radius_edge));
        let corners = CornerRadius {
            nw: edge,
            ne: edge,
            sw: edge,
            se: round(px(s.radius_sm)),
        };
        let painter = ui.painter();
        paint::rounded_box(
            painter,
            face,
            corners,
            c.raised,
            &scaled(shadow, self.point),
        );
        if on == Some(true) {
            let ring = Stroke::new(px(ON_RING), colour(c.focus));
            painter.rect_stroke(face, corners, ring, StrokeKind::Outside);
        }
        let label = &self.tokens.styles.label_11;
        let font = FontId::new(px(label.size), FontFamily::Proportional);
        let ink = colour(c.ink);
        let inside = face.shrink2(vec2(px(s.space_3), 0.0));
        let (at, align) = match value {
            Some(_) => (inside.left_center(), Align2::LEFT_CENTER),
            None => (inside.center(), Align2::CENTER_CENTER),
        };
        let name = painter.text(at, align, text.name().to_uppercase(), font.clone(), ink);
        if let Some(state) = value {
            // A long value wraps in the room its name leaves.
            let room = inside.right() - name.right() - px(s.space_3);
            let mut job = LayoutJob::simple(state.to_uppercase(), font, ink, room);
            job.wrap.max_rows = VALUE_ROWS;
            job.halign = egui::Align::RIGHT;
            let words = painter.layout_job(job);
            let top = inside.center().y - words.size().y / 2.0;
            painter.galley(pos2(inside.right(), top), words, ink);
        }
        if r.has_focus() {
            let ring = Stroke::new(px(s.stroke_bold), colour(c.focus));
            let around = face.expand(px(ON_RING));
            painter.rect_stroke(around, corners, ring, StrokeKind::Outside);
        }
        r
    }
}

impl Keys<'_> {
    /// A command's row in the key list: its name at the left and its keys
    /// at the right, on a key that listens for a new one.
    fn binding(
        &self,
        ui: &Ui,
        rect: Rect,
        command: Command,
        (name, keys): (&str, &str),
    ) -> Response {
        let (c, s) = (&self.tokens.colours, &self.tokens.sizes);
        let px = |v: f32| v * self.point;
        let r = ui.interact(rect, ui.make_persistent_id(command.id()), Sense::click());
        let label = format!("{name}: {keys}. {}", Text::Change.name());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        let pressed = r.is_pointer_button_down_on();
        let face = rect.translate(vec2(0.0, if pressed { px(SINK) } else { 0.0 }));
        let corners = CornerRadius::same(round(px(s.radius_edge)));
        let shadow = if pressed {
            &self.tokens.shadows.press
        } else {
            &self.tokens.shadows.raise
        };
        let painter = ui.painter();
        paint::rounded_box(
            painter,
            face,
            corners,
            c.raised,
            &scaled(shadow, self.point),
        );
        let font = FontId::new(
            px(self.tokens.styles.label_11.size),
            FontFamily::Proportional,
        );
        let ink = colour(c.ink);
        let inside = face.shrink2(vec2(px(s.space_3), 0.0));
        painter.text(
            inside.left_center(),
            Align2::LEFT_CENTER,
            name.to_uppercase(),
            font.clone(),
            ink,
        );
        let mono = FontId::new(px(self.tokens.styles.value_11.size), FontFamily::Monospace);
        painter.text(
            inside.right_center(),
            Align2::RIGHT_CENTER,
            keys.to_uppercase(),
            mono,
            ink,
        );
        if r.has_focus() {
            let ring = Stroke::new(px(s.stroke_bold), colour(c.focus));
            painter.rect_stroke(face.expand(px(ON_RING)), corners, ring, StrokeKind::Outside);
        }
        r
    }
}

/// `layers` at a pixel being `point` points.
fn scaled(layers: &[Layer], point: f32) -> Vec<Layer> {
    let by = |v: f32| v * point;
    (layers.iter())
        .map(|l| Layer {
            offset: l.offset.map(by),
            blur: by(l.blur),
            spread: by(l.spread),
            ..*l
        })
        .collect()
}
