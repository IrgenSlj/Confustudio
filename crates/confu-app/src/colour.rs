//! The track's colour key in the instrument panel, as the first version
//! had it: a chip of the track's colour that opens a small window of the
//! palette, a hue a row from dark to light, over Auto (the role's colour) and
//! RGB, which shows the player's own colour ([`rgb`]) in the palette's
//! place. A choice is one undo step and
//! saves with the song. Escape
//! or a tap outside shuts the window with no change, and the focus goes
//! back to the key.

use confu_song::{Command, Track};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::{self, Role};
use egui::epaint::StrokeKind;
use egui::{
    Align2, FontId, Id, Rect, Response, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

mod rgb;

use crate::action::Action;
use crate::asks::Asks;
use crate::hues::{self, HUES, SHADES};
use crate::seq::{light, lit_ink, tone};

/// A swatch's side and the gap between, the window's padding and its
/// corners, in the page's pixels: a finger's size however
/// small the device stands.
const SWATCH: f32 = 34.0;
const GAP: f32 = 6.0;
const PAD: f32 = 10.0;
const ROUND: f32 = 8.0;
/// The key's chip, and the gap to its word.
const CHIP: f32 = 7.0;
/// The window's gap from the key.
const BELOW: f32 = 8.0;

/// The colour key's window: shut, open, or open with a colour in the making.
#[derive(Default)]
pub struct Picker {
    open: bool,
    own: Option<rgb::Mix>,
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
        let name = Text::TrackColourOf.with(of(track, tokens));
        r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
        paint_key(ui, (key, r.has_focus()), track, tokens);
        self.under(ui, (&r, key, room), track, tokens, asks);
    }

    /// The window of the key `r` over `key`, which opens and shuts it, for
    /// `track`: under it, within `room`.
    pub fn under(
        &mut self,
        ui: &Ui,
        (r, key, room): (&Response, Rect, Rect),
        track: &Track,
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_has_popup(accesskit::HasPopup::Dialog);
            node.set_expanded(self.open);
        });
        if core::mem::take(&mut self.refocus) {
            ui.memory_mut(|m| m.request_focus(r.id));
        }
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
        // The hues, Auto and RGB at the foot, and an own colour's fields.
        let rows = HUES.len() + 1 + usize::from(self.own.is_some());
        let step = SWATCH + GAP;
        let size = vec2(SHADES as f32, rows as f32) * step + Vec2::splat(2.0 * PAD - GAP);
        // A low screen has it smaller, and higher than the key's foot.
        let fit = (room.size() / size).min_elem().min(asks.point);
        let least = pos2(key.left(), key.bottom() + BELOW).min(room.max - size * fit);
        let window = Rect::from_min_size(least.max(room.min), size * fit);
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
            .show(ui.ctx(), |ui| self.window(ui, (window, fit), track, tokens))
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

    /// The window over `rect`, `fit` points a pixel: the palette or an own
    /// colour, over Auto and RGB. The colour chosen, if one was.
    fn window(
        &mut self,
        ui: &mut Ui,
        (rect, fit): (Rect, f32),
        track: &Track,
        tokens: &Tokens,
    ) -> Option<Option<String>> {
        let c = &tokens.colours;
        let ui = &mut node(ui, rect, (Role::Dialog, Text::TrackColour));
        let painter = ui.painter();
        painter.rect_filled(rect.expand(2.0 * fit), (ROUND + 2.0) * fit, colour(c.shade));
        painter.rect_filled(rect, ROUND * fit, colour(c.screen));
        let inner = rect.shrink(PAD * fit);
        let mut chosen = None;
        let group = Rect::from_min_size(inner.min, vec2(inner.width(), inner.height()));
        let palette = node(ui, group, (Role::RadioGroup, Text::Palette));
        // The cells from column `from` to `to` of a row.
        let at = |row: usize, from: usize, to: usize| {
            let min = inner.min + vec2(from as f32, row as f32) * (SWATCH + GAP) * fit;
            let wide = (to - from) as f32 * (SWATCH + GAP) - GAP;
            Rect::from_min_size(min, vec2(wide, SWATCH) * fit)
        };
        let current = track.colour.as_deref();
        let worn = current.map(|_| tone(current, track, None, tokens)[0]);
        let swatches = HUES.iter().flatten().enumerate();
        for (n, &place) in swatches.filter(|_| self.own.is_none()) {
            let cap = tokens.palette[usize::from(place)];
            let on = worn == Some(cap);
            let rect = at(n / SHADES, n % SHADES, n % SHADES + 1);
            let r = palette.interact(rect, Id::unique(("swatch", n)), Sense::click());
            let label = hues::name(cap, tokens);
            r.widget_info(|| {
                let label = label.as_deref().unwrap_or_default();
                WidgetInfo::selected(egui::Role::RadioButton, true, on, label)
            });
            let light = hues::light(cap, tokens);
            swatch(&palette, (rect, &r, on), (cap, light), None, (fit, tokens));
            if r.clicked() {
                chosen = Some(Some(format!("#{:02x}{:02x}{:02x}", cap.r, cap.g, cap.b)));
            }
        }
        let foot = HUES.len();
        let auto = at(foot, 0, SHADES / 2);
        let r = palette.interact(auto, Id::unique("auto"), Sense::click());
        let on = current.is_none() && self.own.is_none();
        let word = Text::Auto.name();
        r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, on, word));
        let [cap, light] = tone(None, track, None, tokens);
        swatch(
            &palette,
            (auto, &r, on),
            (cap, light),
            Some(word),
            (fit, tokens),
        );
        if r.clicked() {
            chosen = Some(None);
        }
        let rgb = at(foot, SHADES / 2, SHADES);
        let hex = current.filter(|c| c.starts_with('#'));
        let own = worn.filter(|&cap| hex.is_some() && hues::name(cap, tokens).is_none());
        let r = palette.interact(rgb, Id::unique("rgb"), Sense::click());
        let pressed = self.own.is_some() || own.is_some();
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, pressed, "RGB"));
        let making = self.own.as_ref().map(rgb::Mix::colour);
        let face = making.or(own).unwrap_or(c.ink_700);
        swatch(
            &palette,
            (rgb, &r, pressed),
            (face, face),
            Some("RGB"),
            (fit, tokens),
        );
        if r.clicked() {
            let from = || rgb::Mix::new(tone(current, track, None, tokens)[0]);
            self.own = self.own.is_none().then(from);
        }
        let places = [
            at(0, 0, SHADES).union(at(foot - 2, 0, SHADES)),
            at(foot - 1, 0, SHADES),
            at(foot + 1, 0, SHADES),
        ];
        if let Some(own) = &mut self.own
            && let Some(hex) = own.show(ui, places, fit, tokens)
        {
            chosen = Some(Some(hex));
        }
        chosen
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
pub(crate) fn of(track: &Track, tokens: &Tokens) -> String {
    named(track.colour.as_deref(), track, tokens)
}

fn named(colour: Option<&str>, track: &Track, tokens: &Tokens) -> String {
    let text = match colour {
        None => Text::Auto,
        Some("green") => Text::Green,
        Some("marine") => Text::Marine,
        Some("orange") => Text::Orange,
        Some("ember") => Text::Ember,
        Some("ice") => Text::Ice,
        Some("amber") => Text::Amber,
        Some(hex) => {
            let cap = tone(colour, track, None, tokens)[0];
            return hues::name(cap, tokens).unwrap_or_else(|| hex.to_owned());
        }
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
    let [cap, led] = light(track, tokens);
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

/// A swatch, `fit` points a pixel: its cap with a line of its light at the foot, ringed when
/// chosen, and its mark.
fn swatch(
    ui: &Ui,
    (rect, r, on): (Rect, &egui::Response, bool),
    (cap, led): (Rgba, Rgba),
    mark: Option<&str>,
    (fit, tokens): (f32, &Tokens),
) {
    let c = &tokens.colours;
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0 * fit, colour(cap));
    let foot = Rect::from_min_max(
        pos2(rect.left() + 6.0 * fit, rect.bottom() - 6.0 * fit),
        pos2(rect.right() - 6.0 * fit, rect.bottom() - 4.0 * fit),
    );
    painter.rect_filled(foot, fit, colour(led));
    if let Some(mark) = mark {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            mark,
            FontId::proportional(12.0 * fit),
            colour(lit_ink(cap, tokens)),
        );
    }
    let ring = if r.has_focus() {
        Some(colour(c.focus_led))
    } else {
        on.then(|| colour(c.led))
    };
    if let Some(ring) = ring {
        painter.rect_stroke(
            rect.expand(2.0 * fit),
            7.0 * fit,
            Stroke::new(2.0 * fit, ring),
            StrokeKind::Outside,
        );
    }
}
