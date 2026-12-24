//! The track's colour key in the instrument panel, as the first version
//! had it: a chip of the track's colour that opens a small window of the
//! palette, Auto (the role's colour) and an RGB entry for the owner's own
//! `#rrggbb`. A choice is one undo step and saves with the song. Escape
//! or a tap outside shuts the window with no change, and the focus goes
//! back to the key.

use confu_song::{Command, TRACK_COLOURS, Track};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::{self, Role};
use egui::epaint::StrokeKind;
use egui::{
    Align2, FontId, Id, Key, Rect, Sense, Stroke, TextEdit, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::action::Action;
use crate::asks::Asks;
use crate::seq::tone;

/// A swatch's side and the gap between, the window's padding, its
/// corners, and swatches a row.
const SWATCH: f32 = 34.0;
const GAP: f32 = 6.0;
const PAD: f32 = 10.0;
const ROUND: f32 = 8.0;
const ACROSS: usize = 4;
/// The key's chip, and the gap to its word.
const CHIP: f32 = 7.0;
/// The window's gap from the key.
const BELOW: f32 = 8.0;

/// The colour key's window: shut, open, or open with the RGB entry.
#[derive(Default)]
pub struct Picker {
    open: bool,
    typing: bool,
    draft: String,
    error: bool,
    refocus: bool,
}

impl Picker {
    /// Whether its window shows.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Shuts the window with no change; the focus goes back to the key.
    pub fn shut(&mut self) {
        *self = Self {
            refocus: true,
            ..Self::default()
        };
    }

    /// The key over `key` for `track`, and its window under it, within
    /// `room`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        (key, room): (Rect, Rect),
        track: &Track,
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        let id = Id::unique("colour key");
        let r = ui.interact(key, id, Sense::click());
        let name = Text::TrackColourOf.with(named(track.colour.as_deref()));
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_has_popup(accesskit::HasPopup::Dialog);
            node.set_expanded(self.open);
        });
        if core::mem::take(&mut self.refocus) {
            ui.memory_mut(|m| m.request_focus(r.id));
        }
        paint_key(ui, (key, r.has_focus()), track, tokens);
        if r.clicked() {
            if self.open {
                self.shut();
            } else {
                self.open = true;
            }
        }
        if !self.open {
            return;
        }
        let rows = TRACK_COLOURS.len().div_ceil(ACROSS) + 1;
        let width = ACROSS as f32 * (SWATCH + GAP) - GAP + 2.0 * PAD;
        let swatches = rows as f32 * (SWATCH + GAP) - GAP;
        let entry = if self.typing { SWATCH + GAP } else { 0.0 };
        let size = vec2(width, swatches + entry + 2.0 * PAD);
        let left = key.left().min(room.right() - size.x).max(room.left());
        let window = Rect::from_min_size(pos2(left, key.bottom() + BELOW), size);
        // A tap outside the window and its key shuts it.
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && (i.pointer.interact_pos())
                    .is_some_and(|p| !window.contains(p) && !key.contains(p))
        });
        if outside {
            *self = Self::default();
            return;
        }
        let chosen = egui::Area::new(Id::unique("colour window"))
            .order(egui::Order::Foreground)
            .fixed_pos(window.min)
            .constrain(false)
            .show(ui.ctx(), |ui| self.window(ui, window, track, tokens))
            .inner;
        if let Some(colour) = chosen {
            if colour != track.colour {
                asks.actions.push(Action::Edit(Command::SetTrackColour {
                    track: track.seq,
                    colour,
                }));
            }
            self.shut();
        }
    }

    /// The window over `rect`: the palette, then the entry while typing.
    /// The colour chosen, if one was.
    fn window(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        track: &Track,
        tokens: &Tokens,
    ) -> Option<Option<String>> {
        let c = &tokens.colours;
        let ui = &mut node(ui, rect, (Role::Dialog, Text::TrackColour));
        let painter = ui.painter();
        painter.rect_filled(rect.expand(2.0), ROUND + 2.0, colour(c.shade));
        painter.rect_filled(rect, ROUND, colour(c.screen));
        let inner = rect.shrink(PAD);
        let mut chosen = None;
        let group = Rect::from_min_size(inner.min, vec2(inner.width(), inner.height()));
        let palette = node(ui, group, (Role::RadioGroup, Text::Palette));
        let at = |n: usize| {
            let (row, col) = (n / ACROSS, n % ACROSS);
            let min = inner.min + vec2(col as f32, row as f32) * (SWATCH + GAP);
            Rect::from_min_size(min, vec2(SWATCH, SWATCH))
        };
        let current = track.colour.as_deref();
        let names = (core::iter::once(None)).chain(TRACK_COLOURS.iter().map(|&n| Some(n)));
        for (n, name) in names.enumerate() {
            let [cap, led] = tone(name, track, c);
            let on = current == name;
            let label = named(name);
            let r = palette.interact(at(n), Id::unique(("swatch", n)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, &label));
            let mark = name.is_none().then_some("A");
            swatch(
                &palette,
                (at(n), &r, on),
                (colour(cap), colour(led)),
                mark,
                tokens,
            );
            if r.clicked() {
                chosen = Some(name.map(str::to_owned));
            }
        }
        let rgb = at(TRACK_COLOURS.len() + 1);
        let hex = current.filter(|c| c.starts_with('#'));
        let r = palette.interact(rgb, Id::unique("rgb"), Sense::click());
        let pressed = self.typing || hex.is_some();
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, pressed, "RGB"));
        let face = hex.map_or(colour(c.ink_700), |_| colour(tone(hex, track, c)[0]));
        swatch(
            &palette,
            (rgb, &r, pressed),
            (face, face),
            Some("RGB"),
            tokens,
        );
        if r.clicked() && !self.typing {
            self.typing = true;
            self.draft = hex.unwrap_or_default().to_owned();
            self.error = false;
        }
        if self.typing {
            let row = Rect::from_min_size(
                pos2(inner.left(), at(ACROSS * 2).bottom() + GAP),
                vec2(inner.width(), SWATCH),
            );
            if let Some(hex) = self.entry(ui, row, tokens) {
                chosen = Some(Some(hex));
            }
        }
        chosen
    }

    /// The RGB entry over `row`: a field and its Set key. The colour set,
    /// if a good one was.
    fn entry(&mut self, ui: &mut Ui, row: Rect, tokens: &Tokens) -> Option<String> {
        let c = &tokens.colours;
        let set = Rect::from_min_max(pos2(row.right() - 48.0, row.top()), row.max);
        let field = Rect::from_min_max(row.min, pos2(set.left() - GAP, row.bottom()));
        let id = Id::unique("hex colour");
        let edit = TextEdit::singleline(&mut self.draft)
            .id(id)
            .char_limit(7)
            .hint_text("#rrggbb")
            .font(FontId::monospace(13.0))
            .text_color(colour(c.led));
        let r = ui.put(field, edit);
        if r.changed() {
            self.error = false;
        }
        if !r.has_focus() && !r.lost_focus() && ui.memory(|m| m.focused().is_none()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let error = self.error;
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_label(Text::HexColour.name());
            if error {
                node.set_invalid(accesskit::Invalid::True);
            }
        });
        if error {
            let ring = Stroke::new(2.0, colour(c.led_red));
            ui.painter()
                .rect_stroke(field, 4.0, ring, StrokeKind::Inside);
        }
        let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let r = ui.put(set, egui::Button::new(Text::SetColour.name()));
        if !(entered || r.clicked()) {
            return None;
        }
        let hex = parse(&self.draft);
        if hex.is_none() {
            self.error = true;
            ui.memory_mut(|m| m.request_focus(id));
        }
        hex
    }
}

/// `#abc`, `abc`, `#aabbcc` or `aabbcc`, any case, as `#aabbcc`.
fn parse(text: &str) -> Option<String> {
    let hex = text.trim().to_ascii_lowercase();
    let hex = hex.strip_prefix('#').unwrap_or(&hex);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => Some(
            hex.chars()
                .flat_map(|c| [c, c])
                .fold("#".to_owned(), |mut s, c| {
                    s.push(c);
                    s
                }),
        ),
        6 => Some(format!("#{hex}")),
        _ => None,
    }
}

/// A colour as the key and the window name it.
fn named(colour: Option<&str>) -> String {
    let text = match colour {
        None => Text::Auto,
        Some("green") => Text::Green,
        Some("marine") => Text::Marine,
        Some("orange") => Text::Orange,
        Some("ember") => Text::Ember,
        Some("ice") => Text::Ice,
        Some("amber") => Text::Amber,
        Some(hex) => return hex.to_owned(),
    };
    text.name().to_owned()
}

/// A child of `ui` over `rect` that a screen reader reads as `role`.
fn node(ui: &mut Ui, rect: Rect, (role, label): (Role, Text)) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt(label)
            .accessibility_role(role)
            .accessibility_label(label.name()),
    )
}

/// The key: a text key with a chip of the track's colour before its word.
fn paint_key(ui: &Ui, (rect, focused): (Rect, bool), track: &Track, tokens: &Tokens) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let painter = ui.painter();
    let face = rect.shrink2(vec2(0.0, s.space_2));
    painter.rect(
        face,
        s.radius_round,
        colour(c.raised),
        Stroke::new(1.0, colour(c.edge)),
        StrokeKind::Inside,
    );
    let [cap, led] = tone(track.colour.as_deref(), track, &tokens.colours);
    let chip = pos2(face.left() + s.space_3 + CHIP, face.center().y);
    painter.circle(chip, CHIP + 2.0, colour(led), Stroke::NONE);
    painter.circle(chip, CHIP, colour(cap), Stroke::new(1.0, colour(c.raised)));
    painter.text(
        pos2(chip.x + CHIP + s.space_2, face.center().y),
        Align2::LEFT_CENTER,
        Text::Colour.name(),
        FontId::proportional(tokens.styles.ui_13.size),
        colour(c.ink),
    );
    if focused {
        let ring = Stroke::new(s.stroke_bold, colour(c.focus_led));
        painter.rect_stroke(face.expand(2.0), s.radius_round, ring, StrokeKind::Outside);
    }
}

/// A swatch: its cap with a line of its light at the foot, ringed when
/// chosen, and its mark.
fn swatch(
    ui: &Ui,
    (rect, r, on): (Rect, &egui::Response, bool),
    (cap, led): (egui::Color32, egui::Color32),
    mark: Option<&str>,
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, cap);
    let foot = Rect::from_min_max(
        pos2(rect.left() + 6.0, rect.bottom() - 6.0),
        pos2(rect.right() - 6.0, rect.bottom() - 4.0),
    );
    painter.rect_filled(foot, 1.0, led);
    if let Some(mark) = mark {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            mark,
            FontId::proportional(10.0),
            colour(c.milk_50),
        );
    }
    let ring = if r.has_focus() {
        Some(colour(c.focus_led))
    } else {
        on.then(|| colour(c.led))
    };
    if let Some(ring) = ring {
        painter.rect_stroke(
            rect.expand(2.0),
            7.0,
            Stroke::new(2.0, ring),
            StrokeKind::Outside,
        );
    }
}
