//! Sheets that open over the device, one at a time, at their own size in
//! pixels whatever the zoom: a sheet is read, so it never shrinks with a
//! device fitted to a phone. The device waits under the sheet's shade;
//! Close, Escape or a tap on the shade closes it.

use confu_engine::Step;
use confu_engine::load;
use confu_engine::status::Status;
use egui::accesskit;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Mesh, Rect, Response, RichText, Role, Sense, Shape,
    Stroke, Ui, WidgetInfo, pos2, vec2,
};

use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Layer, Rgba, Tokens};

use crate::app::Action;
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
}

/// A sheet's widest, and the least room it leaves at the window's sides,
/// in pixels.
const WIDTH: f32 = 420.0;
const SIDES: f32 = 12.0;
/// Its corners.
const CORNER: f32 = 12.0;
/// The shade over the device under it.
const SHADE: Rgba = Rgba::hex(0x0d_0b_09_aa);
/// The Close key's width.
const CLOSE: f32 = 96.0;
/// How far a pressed key sinks.
const SINK: f32 = 3.0;
/// How far an on key's ring stands outside it.
const ON_RING: f32 = 2.0;

/// The stats' glass, in pixels: its height and inset, a graph's caption,
/// the gap under it and its dots' height, and a count's line.
const GLASS: f32 = 4.0 * GLASS_PAD + 2.0 * (CAPTION + CAPTION_GAP + GRAPH) + 5.0 * LINE;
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
        Sheet::Settings => (Text::ShowSettings, row),
        Sheet::Stats => (Text::Stats, px(GLASS)),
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
                    let cpu = device.settings.cpu;
                    if keys.key(ui, body, Text::CpuOnScreen, Some(cpu)).clicked() {
                        actions.push(Action::Settings(Settings {
                            cpu: !cpu,
                            ..*device.settings
                        }));
                    }
                }
                Sheet::Stats => {
                    // The figures move while the sheet is open.
                    ui.ctx().request_repaint();
                    stats(ui, body, device, (tokens, point));
                }
            }
            closed
        });
    if shown.inner || shown.should_close() {
        actions.push(Action::Sheet(None));
    }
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
                "{}  {}",
                Text::LoadIs.with(percent(e.load)),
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
    let lines = [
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
        let (c, s) = (&self.tokens.colours, &self.tokens.sizes);
        let px = |v: f32| v * self.point;
        let r = ui.interact(rect, ui.make_persistent_id(text), Sense::click());
        r.widget_info(|| match on {
            Some(on) => WidgetInfo::selected(Role::CheckBox, true, on, text.name()),
            None => WidgetInfo::labeled(Role::Button, true, text.name()),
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
        let (at, align) = match on {
            Some(_) => (inside.left_center(), Align2::LEFT_CENTER),
            None => (inside.center(), Align2::CENTER_CENTER),
        };
        painter.text(at, align, text.name().to_uppercase(), font.clone(), ink);
        if let Some(on) = on {
            let state = if on { Text::On } else { Text::Off };
            painter.text(
                inside.right_center(),
                Align2::RIGHT_CENTER,
                state.name().to_uppercase(),
                font,
                ink,
            );
        }
        if r.has_focus() {
            let ring = Stroke::new(px(s.stroke_bold), colour(c.focus));
            let around = face.expand(px(ON_RING));
            painter.rect_stroke(around, corners, ring, StrokeKind::Outside);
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
