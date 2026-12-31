//! Sheets that open over the device, one at a time, at their own size in
//! pixels whatever the zoom: a sheet is read, so it never shrinks with a
//! device fitted to a phone. The device waits under the sheet's shade;
//! Close, Escape or a tap on the shade closes it.

use confu_engine::status::Status;
use egui::epaint::text::LayoutJob;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Align2, FontFamily, FontId, Id, Rect, Response, RichText, Role, Sense, Stroke, Ui, WidgetInfo,
    pos2, vec2,
};

use confu_song::stick::Way;
use confu_song::{BlockId, Project};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::{Layer, PALETTE, Rgba, STAGE, Tokens};

use crate::action::{Action, Ask};
use crate::action::{Page, Sheet};
use crate::action::{Throw, To};
use crate::asks::tip;
use crate::caps::Caps;
use crate::clear::Target;
use crate::deck::Take;
use crate::keys::Command;
use crate::look::Looks;
use crate::midi::Devices;
use crate::node::node;
use crate::outputs::Outputs;
use crate::presets::{Answer, Preset};
use crate::product::Set;
use crate::settings::Settings;
use crate::stats::Stats;

mod audio;
mod colours;
mod decks;
pub mod dice;
mod glass;
mod keyboard;
mod knobs;
mod midi;
mod settings;
mod sounds;
mod stick;

impl Page {
    /// The key list, no key awaited.
    pub const KEYBOARD: Self = Self::Keyboard { listening: None };
    /// The pages as their tabs open them, left to right.
    const ALL: [Self; 6] = [
        Self::General,
        Self::Audio,
        Self::Metronome,
        Self::Colours { group: 0, of: None },
        Self::KEYBOARD,
        Self::Decks { asks: false },
    ];

    /// Its tab's name.
    fn text(self) -> Text {
        match self {
            Self::General => Text::General,
            Self::Metronome => Text::Metronome,
            Self::Colours { .. } => Text::Colours,
            Self::Keyboard { .. } => Text::Keyboard,
            Self::Decks { .. } => Text::DecksView,
            Self::Audio => Text::AudioMidi,
        }
    }
}

/// A sheet's widest, and the least room it leaves at the window's sides,
/// in pixels.
const WIDTH: f32 = 420.0;
const SIDES: f32 = 12.0;
/// Most lines a key's value takes.
const VALUE_ROWS: usize = 3;
/// How much of a key's width its name takes at most beside a value.
const NAME_WIDE: f32 = 0.8;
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

/// How bright a name is against its ink.
const MUTED: f32 = 0.6;

/// What a sheet shows of the device.
pub struct Device<'a> {
    pub settings: &'a Settings,
    /// The MIDI devices, and what the page says of them.
    pub midi: (&'a Devices, &'a str),
    /// The audio's way out.
    pub outputs: &'a Outputs,
    /// The caps there are for the knobs.
    pub caps: &'a Caps,
    pub stats: &'a Stats,
    /// The recordings to load.
    pub library: &'a [Take],
    /// The preset from a file to ask about, and how many more wait.
    pub arrives: Option<(&'a Preset, usize)>,
    /// The engine's last report, while it is fresh.
    pub engine: Option<Status>,
    pub project: &'a Project,
    /// The consoles.
    pub set: &'a Set,
    /// What each wears.
    pub looks: &'a Looks,
    /// How large one stands, in points.
    pub console: egui::Vec2,
}

/// The settings' size: this share of a console's, but no smaller than the
/// least, in pixels, where the window has it.
const SHARE: f32 = 0.8;
const LEAST: egui::Vec2 = vec2(WIDTH, 560.0);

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
    let room = ui.ctx().content_rect().size() - egui::Vec2::splat(2.0 * px(SIDES));
    // A row a finger's height for the title with Close, then the body.
    let row = px(s.touch_min);
    // A list of rows, no taller than the window leaves it.
    let list = |rows: usize| {
        let all = rows as f32 * (row + gap) - gap;
        all.min(room.y - row - 3.0 * gap).max(row)
    };
    let (title, body) = match sheet {
        Sheet::Settings(_) => (Text::ShowSettings, 0.0),
        Sheet::Knobs(..) => (Text::SwapKnobs, 0.0),
        Sheet::Stick { track, way } => {
            let rows = stick::rows(device.project, track, way);
            (way.map_or(Text::StickTrack, stick::text), list(rows))
        }
        Sheet::Dice(_) => (Text::Dice, list(dice::COUNT)),
        Sheet::Sounds(_) => (Text::Library, list(1 + device.library.len())),
        Sheet::Throw { .. } => (Text::StickMix, list(Throw::ALL.len())),
        Sheet::Take { apps } => (Text::ShareTheTake, list(To::all(apps).count())),
        Sheet::Delete(_) => (Text::DeleteAsked, list(3)),
        Sheet::Presets => (Text::PresetTwice, list(4)),
        Sheet::Elsewhere => (Text::OpenElsewhere, list(1)),
        Sheet::Newer => (Text::FromNewer, list(1)),
        Sheet::Stats => (Text::Stats, px(glass::GLASS)),
        Sheet::Break => (Text::NeedABreak, list(2)),
    };
    let title = match sheet {
        Sheet::Delete(target) => title.with(target.name(device.project)),
        Sheet::Presets => title.with(device.arrives.map_or("", |(p, _)| &p.name)),
        _ => title.name().to_owned(),
    };
    let size = if let Sheet::Settings(_) | Sheet::Knobs(..) = sheet {
        (device.console * SHARE).max(LEAST * point).min(room)
    } else {
        vec2(px(WIDTH).min(room.x), row + body + 3.0 * gap)
    };
    let shown = egui::Modal::new(Id::unique("sheet"))
        .frame(egui::Frame::NONE)
        .backdrop_color(colour(SHADE))
        .show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            // The page holds back what lies under it (`mirror.rs`).
            let ui = &mut node(ui, rect, "sheet", (Role::Dialog, &title));
            ui.ctx()
                .accesskit_node_builder(ui.unique_id(), |n| n.set_modal());
            let raise = scaled(&tokens.shadows.raise, point);
            let corners = CornerRadius::same(round(px(CORNER)));
            paint::rounded_box(ui.painter(), rect, corners, c.body, &raise);
            let inner = rect.shrink(gap);
            let head = Rect::from_min_size(inner.min, vec2(inner.width(), row));
            // The title starts where the rows' words start.
            let words =
                Rect::from_min_size(head.min, vec2(head.width() - px(CLOSE), head.height()))
                    .shrink2(vec2(px(s.space_3), 0.0));
            // Smaller where a phone leaves less room.
            let size = px(tokens.styles.title_20.size);
            let font = FontId::proportional(size);
            let whole = ui
                .painter()
                .layout_no_wrap(title.clone(), font, colour(c.ink));
            let title = RichText::new(&title)
                .size(size * (words.width() / whole.size().x).min(1.0))
                .family(FontFamily::Proportional)
                .color(colour(c.ink));
            let line = egui::Layout::left_to_right(egui::Align::Center);
            ui.scope_builder(egui::UiBuilder::new().max_rect(words).layout(line), |ui| {
                ui.add(egui::Label::new(title).selectable(false));
            });
            let close = Rect::from_min_max(pos2(head.right() - px(CLOSE), head.top()), head.max);
            let keys = Keys {
                tokens,
                point,
                whose: "",
            };
            let closed = keys.key(ui, close, Text::Close, None).clicked();
            let body = Rect::from_min_max(pos2(inner.left(), head.bottom() + gap), inner.max);
            match sheet {
                Sheet::Settings(page) => settings::pages(ui, body, device, (&keys, page), actions),
                Sheet::Knobs(place, asks) => {
                    knobs::knobs(ui, body, device, (&keys, place, asks), actions);
                }
                Sheet::Stick { track, way } => {
                    stick::show(ui, body, device.project, (track, way), &keys, actions);
                }
                Sheet::Dice(roll) => dice::show(ui, body, device.project, roll, &keys, actions),
                Sheet::Sounds(sampler) => {
                    sounds::show(ui, body, device.library, sampler, &keys, actions);
                }
                Sheet::Throw { mix, now } => {
                    settings::rows(ui, body, &keys, Throw::ALL.len(), &mut |ui, i, rect| {
                        let throw = Throw::ALL[i];
                        let on = Some(throw == now);
                        if keys.key(ui, rect, throw.text(), on).clicked() {
                            actions.push(Action::Throw(mix, throw));
                        }
                    });
                }
                Sheet::Take { apps } => {
                    let to: Vec<To> = To::all(apps).collect();
                    settings::rows(ui, body, &keys, to.len(), &mut |ui, i, rect| {
                        if keys.key(ui, rect, to[i].text(), None).clicked() {
                            actions.push(Action::Page(Ask::SendTake(to[i])));
                        }
                    });
                }
                Sheet::Delete(target) => delete(ui, body, (device.project, target), &keys, actions),
                Sheet::Presets => arrives(ui, body, device.arrives, &keys, actions),
                Sheet::Elsewhere | Sheet::Newer => {
                    let back = if sheet == Sheet::Newer {
                        Text::BackToMine
                    } else {
                        Text::GoOnHere
                    };
                    settings::rows(ui, body, &keys, 1, &mut |ui, _, rect| {
                        if keys.key(ui, rect, back, None).clicked() {
                            actions.push(Action::Page(Ask::Reopen));
                        }
                    });
                }
                Sheet::Break => {
                    settings::rows(ui, body, &keys, 2, &mut |ui, i, rect| {
                        if i == 0 {
                            keys.note(ui, rect, Text::LightIs);
                        } else if keys.key(ui, rect, Text::GoOnInLight, None).clicked() {
                            actions.push(Action::GoOnInLight);
                        }
                    });
                }
                Sheet::Stats => {
                    // The figures move while the sheet is open.
                    ui.ctx().request_repaint();
                    glass::stats(ui, body, device, (tokens, point));
                }
            }
            closed
        });
    if shown.inner || shown.should_close() {
        // One opened from another goes back to it.
        let back = match sheet {
            Sheet::Stick {
                track,
                way: Some(_),
            } => Some(Sheet::Stick { track, way: None }),
            Sheet::Knobs(..) => Some(Sheet::Settings(Page::General)),
            _ => None,
        };
        actions.push(Action::Sheet(back));
    }
}

/// Asks whether the recordings only `target` plays go with it.
fn delete(
    ui: &mut Ui,
    body: Rect,
    (project, target): (&Project, Target),
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let recordings = target.recordings(project);
    let mut names = (recordings.iter()).filter_map(|id| project.recordings().get(id));
    let (says, all, keep) = match (names.next(), names.next()) {
        (Some(one), None) => (
            Text::OnlyPlays.with(&one.name),
            Text::DeleteRecording,
            Text::KeepRecording,
        ),
        _ => (
            Text::OnlyPlaysMany.with(recordings.len()),
            Text::DeleteRecordings,
            Text::KeepRecordings,
        ),
    };
    settings::rows(ui, body, keys, 3, &mut |ui, i, rect| {
        let (text, recordings) = match i {
            0 => return keys.words(ui, rect, &says),
            1 => (all, true),
            _ => (keep, false),
        };
        if keys.key(ui, rect, text, None).clicked() {
            actions.push(Action::Remove { target, recordings });
        }
    });
}

/// Asks what becomes of a preset whose name another sound has, with how many
/// more wait.
fn arrives(
    ui: &mut Ui,
    body: Rect,
    asked: Option<(&Preset, usize)>,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let Some((preset, left)) = asked else {
        return;
    };
    let whose = confu_song::descriptor(&preset.module).map_or("", |d| d.name);
    let mut says = Text::PresetOther.with(whose);
    if left > 0 {
        says = format!("{says}\n{}", Text::PresetsLeft.with(left));
    }
    settings::rows(ui, body, keys, 4, &mut |ui, i, rect| {
        let (text, answer) = match i {
            0 => return keys.words(ui, rect, &says),
            1 => (Text::PresetReplace, Answer::Replace),
            2 => (Text::PresetBoth, Answer::Both),
            _ => (Text::PresetSkip, Answer::Skip),
        };
        if keys.key(ui, rect, text, None).clicked() {
            actions.push(Action::Preset(answer));
        }
    });
}

/// The text keys on a sheet: their look, and the sheet's pixel.
struct Keys<'a> {
    tokens: &'a Tokens,
    point: f32,
    /// Whose they are, said before each name where a sheet has several of
    /// one name; else empty.
    whose: &'a str,
}

impl Keys<'_> {
    /// `rect` as the places of two keys side by side.
    fn halves(&self, rect: Rect) -> [Rect; 2] {
        let half = (rect.width() - self.tokens.sizes.space_3 * self.point) / 2.0;
        [
            rect.with_max_x(rect.left() + half),
            rect.with_min_x(rect.right() - half),
        ]
    }

    /// `name` as a screen reader says it.
    fn said(&self, name: &str) -> String {
        if self.whose.is_empty() {
            name.to_owned()
        } else {
            format!("{}: {name}", self.whose)
        }
    }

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
        tip(self.named(ui, rect, (text.name(), value), on), text)
    }

    /// A line of words over `rect`, wrapped in it.
    fn note(&self, ui: &Ui, rect: Rect, text: Text) {
        self.words(ui, rect, text.name());
    }

    /// The same for words that are no one's own text.
    fn words(&self, ui: &Ui, rect: Rect, text: &str) {
        let size = self.tokens.styles.label_11.size * self.point;
        let font = FontId::new(size, FontFamily::Proportional);
        let ink = colour(self.tokens.colours.ink);
        let mut job = LayoutJob::simple(text.to_owned(), font, ink, rect.width());
        job.halign = egui::Align::Center;
        let words = ui.painter().layout_job(job);
        let top = rect.center().y - words.size().y / 2.0;
        ui.painter().galley(pos2(rect.center().x, top), words, ink);
        let r = ui.interact(rect, ui.make_persistent_id(text), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, self.said(text)));
    }

    /// A key for what is not built yet, greyed, with the value it keeps.
    fn later(&self, ui: &Ui, rect: Rect, (text, value): (Text, Text)) {
        let (c, s) = (&self.tokens.colours, &self.tokens.sizes);
        let size = self.tokens.styles.label_11.size * self.point;
        let font = FontId::new(size, FontFamily::Proportional);
        let ink = colour(c.ink_muted).gamma_multiply(0.6);
        let painter = ui.painter();
        let line = Stroke::new(s.stroke * self.point, ink);
        let corner = round(s.radius_edge * self.point);
        painter.rect_stroke(rect, corner, line, StrokeKind::Inside);
        let inside = rect.shrink2(vec2(s.space_3 * self.point, 0.0));
        for (at, align, words) in [
            (inside.left_center(), Align2::LEFT_CENTER, text),
            (inside.right_center(), Align2::RIGHT_CENTER, value),
        ] {
            painter.text(at, align, words.name().to_uppercase(), font.clone(), ink);
        }
        let r = ui.interact(rect, ui.make_persistent_id(text), Sense::hover());
        let label = format!("{}: {}", self.said(text.name()), value.name());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, false, &label));
        tip(r, text);
    }

    /// A key by a `name` the sheet has once.
    fn named(
        &self,
        ui: &Ui,
        rect: Rect,
        (name, value): (&str, Option<&str>),
        on: Option<bool>,
    ) -> Response {
        let (c, s) = (&self.tokens.colours, &self.tokens.sizes);
        let px = |v: f32| v * self.point;
        let r = ui.interact(rect, ui.make_persistent_id(name), Sense::click());
        let said = self.said(name);
        r.widget_info(|| match (on, value) {
            (Some(on), value) => WidgetInfo {
                current_text_value: value.map(str::to_owned),
                ..WidgetInfo::selected(Role::CheckBox, true, on, &said)
            },
            (None, Some(value)) => {
                WidgetInfo::labeled(Role::Button, true, format!("{said}: {value}"))
            }
            (None, None) => WidgetInfo::labeled(Role::Button, true, &said),
        });
        in_sight(&r);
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
        let (at, align, wide) = match value {
            Some(_) => (inside.left_center(), Align2::LEFT_CENTER, NAME_WIDE),
            None => (inside.center(), Align2::CENTER_CENTER, 1.0),
        };
        let look = (font.clone(), ink);
        // The value's longest word stays whole beside it.
        let whole = |word: &str| {
            let word = word.to_uppercase();
            let galley = painter.layout_no_wrap(word, font.clone(), ink);
            galley.size().x + px(s.space_3)
        };
        let words = value.into_iter().flat_map(|value| value.split(' '));
        let taken = words.map(whole).fold(0.0, f32::max);
        let wide = (inside.width() * wide).min(inside.width() - taken);
        let words = paint::fitted(painter, name.to_uppercase(), look, wide);
        let name = align.anchor_size(at, words.size());
        painter.galley(name.min, words, ink);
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

/// Scrolls the list `r` is in to it as the focus reaches it.
fn in_sight(r: &Response) {
    if r.gained_focus() {
        r.scroll_to_me(None);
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
