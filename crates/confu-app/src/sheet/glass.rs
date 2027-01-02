//! The stats sheet: how the engine and the interface keep up.

use super::*;
use crate::stats::{self, Ring};
use confu_engine::Step;
use confu_engine::load;
use egui::{Color32, Mesh, Shape, accesskit};

/// The stats' glass, in pixels: its height and inset, a graph's caption,
/// the gap under it and its dots' height, and a count's line.
pub(super) const GLASS: f32 = 4.0 * GLASS_PAD + 2.0 * (CAPTION + CAPTION_GAP + GRAPH) + 6.0 * LINE;
const GLASS_PAD: f32 = 12.0;
const CAPTION: f32 = 16.0;
const CAPTION_GAP: f32 = 4.0;
const GRAPH: f32 = 48.0;
const LINE: f32 = 20.0;
/// A graph's dots and how far apart they stand, in pixels.
const DOT: f32 = 2.0;
const PITCH: f32 = 3.0;
/// How bright an unlit dot is against the lit ink.
const UNLIT: f32 = 0.08;
/// The frames the figures average: a second of a display drawing sixty.
const FRAMES_SHOWN: usize = 60;
/// The frames' graph fills at this many milliseconds apart, a display
/// drawing twenty a second.
const FRAME_FULL_MS: f32 = 50.0;
/// A frame this many times as far apart as most is late.
const LATE_FRAME: f32 = 1.5;

/// The stats on the screen's glass: the engine's load and the
/// interface's frames as graphs, then what went wrong, counted.
pub(super) fn stats(ui: &Ui, glass: Rect, device: &Device<'_>, (tokens, point): (&Tokens, f32)) {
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
    let ms = |ms: Option<f32>| ms.map_or_else(|| "--".to_owned(), |ms| format!("{ms:.1}"));
    let figure = format!(
        "{}  {}  {}",
        Text::FpsIs.with(fps),
        Text::MsIs.with(ms(stats.work.mean(FRAMES_SHOWN))),
        Text::P95Is.with(ms(stats.work.p95()))
    );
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
    let eased = engine.map_or(("--".to_owned(), false), |e| {
        let (text, amber) = if e.step() != Step::Full {
            (Text::PowerLight, false)
        } else if e.eased() {
            (Text::FewerPictures, true)
        } else {
            (Text::No, false)
        };
        (text.name().to_owned(), amber)
    });
    let memory = stats::memory().map_or_else(
        || "--".to_owned(),
        |bytes| format!("{:.1} MB", bytes as f64 / 1e6),
    );
    // A floor says so; a whole time gives its spread.
    let pressed = stats.pressed().map_or_else(
        || "--".to_owned(),
        |p| {
            if p.floor {
                format!(">= {:.0} ms", p.mean)
            } else {
                format!("{:.0} ms ({:.0}-{:.0})", p.mean, p.low, p.high)
            }
        },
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
        // The longest: alone in the last row, it has the whole width.
        (Text::PressToSound, (pressed, false)),
    ];
    let top = inside.top() + 2.0 * block;
    let half = (inside.width() - px(GLASS_PAD)) / 2.0;
    for (i, (text, (value, wrong))) in lines.into_iter().enumerate() {
        let x = inside.left() + (i % 2) as f32 * (half + px(GLASS_PAD));
        let y = top + (i / 2) as f32 * px(LINE);
        let wide = match text {
            Text::PressToSound => inside.width(),
            _ => half,
        };
        let rect = Rect::from_min_size(pos2(x, y), vec2(wide, px(LINE)));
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
