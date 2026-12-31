//! The colour window's own colour: the shades of one hue to drag through,
//! the hues under them, and the colour as three numbers and as `#rrggbb`.
//! They follow each other, and Set takes the colour.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Rgba, Tokens};
use egui::accesskit::Invalid;
use egui::epaint::{Mesh, StrokeKind};
use egui::text::CCursorRange;
use egui::text_edit::TextEditState;
use egui::{
    Align2, Color32, FontId, Id, Key, Pos2, Rect, Response, RichText, Role, Sense, Stroke,
    TextEdit, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::parse;

/// A number's field, the Set key and the gap between, in the page's pixels,
/// as all here; a field's type, and the room at a number's left for its
/// letter.
const NUMBER: f32 = 50.0;
const SET: f32 = 56.0;
const GAP: f32 = 6.0;
const TYPE: f32 = 13.0;
const LETTER: f32 = 16.0;
/// The ring where the colour stands.
const RING: f32 = 8.0;

/// A colour in the making.
pub(super) struct Mix {
    /// Its hue, how full it is and how light, each from 0 to 1.
    hsv: [f32; 3],
    numbers: [String; 3],
    hex: String,
    /// What was typed and set is no colour.
    error: bool,
    /// The entry has not had the keyboard yet.
    fresh: bool,
}

impl Mix {
    pub(super) fn new(from: Rgba) -> Self {
        let mut mix = Self {
            hsv: [0.0; 3],
            numbers: Default::default(),
            hex: String::new(),
            error: false,
            fresh: true,
        };
        mix.take(from);
        mix.write();
        mix
    }

    pub(super) fn colour(&self) -> Rgba {
        rgba(self.hsv)
    }

    /// Stands at `colour`; a grey keeps the hue it had.
    fn take(&mut self, colour: Rgba) {
        let [hue, full, light] = hsv(colour);
        let hue = if full > 0.0 { hue } else { self.hsv[0] };
        self.hsv = [hue, full, light];
    }

    /// Writes the colour in the fields.
    fn write(&mut self) {
        let c = self.colour();
        self.numbers = [c.r, c.g, c.b].map(|n| n.to_string());
        self.hex = format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
        self.error = false;
    }

    /// The shades over `shades`, the hues over `hues` and the fields over
    /// `row`, `fit` points a pixel. The colour set, if a good one was.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        [shades, hues, row]: [Rect; 3],
        fit: f32,
        tokens: &Tokens,
    ) -> Option<String> {
        let [hue, full, light] = self.hsv;
        let r = ui.interact(shades, Id::unique("colour shades"), Sense::DRAG);
        r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, Text::Shades.name()));
        if let Some([x, y]) = part(&r, shades) {
            self.hsv = [hue, x, 1.0 - y];
            self.write();
        }
        let r = ui.interact(hues, Id::unique("colour hues"), Sense::DRAG);
        r.widget_info(|| WidgetInfo::labeled(Role::ColorWell, true, Text::Hues.name()));
        if let Some([x, _]) = part(&r, hues) {
            self.hsv = [x, full, light];
            self.write();
        }
        self.paint(ui, [shades, hues], fit, tokens);
        self.fields(ui, row, fit, tokens)
    }

    fn paint(&self, ui: &Ui, [shades, hues]: [Rect; 2], fit: f32, tokens: &Tokens) {
        let painter = ui.painter();
        let [hue, full, light] = self.hsv;
        let (white, black) = (Color32::WHITE, Color32::BLACK);
        let pure = colour(rgba([hue, 1.0, 1.0]));
        painter.add(across(shades, [white, pure], [white, pure]));
        let none = Color32::TRANSPARENT;
        painter.add(across(shades, [none, none], [black, black]));
        for n in 0..6u8 {
            let ends = [n, n + 1].map(|n| f32::from(n) / 6.0);
            let [from, to] = ends.map(|n| egui::lerp(hues.x_range(), n));
            let inks = ends.map(|n| colour(rgba([n, 1.0, 1.0])));
            painter.add(across(hues.with_min_x(from).with_max_x(to), inks, inks));
        }
        let at = pos2(
            egui::lerp(shades.x_range(), full),
            egui::lerp(shades.y_range(), 1.0 - light),
        );
        let on = pos2(egui::lerp(hues.x_range(), hue), hues.center().y);
        for (at, ink) in [(at, self.colour()), (on, rgba([hue, 1.0, 1.0]))] {
            let c = &tokens.colours;
            painter.circle_filled(at, (RING + 1.0) * fit, colour(c.ink_950));
            painter.circle_filled(at, RING * fit, colour(c.milk_50));
            painter.circle_filled(at, (RING - 2.0) * fit, colour(ink));
        }
    }

    /// The three numbers, the hex and the Set key.
    fn fields(&mut self, ui: &mut Ui, row: Rect, fit: f32, tokens: &Tokens) -> Option<String> {
        let c = &tokens.colours;
        let mut left = row.left();
        let mut part = |wide: f32| {
            let min = pos2(left, row.top());
            left += (wide + GAP) * fit;
            Rect::from_min_size(min, vec2(wide * fit, row.height()))
        };
        let font = FontId::monospace(TYPE * fit);
        let mut typed = false;
        let mut entered = false;
        for (i, name) in [Text::Red, Text::Green, Text::Blue].into_iter().enumerate() {
            let rect = part(NUMBER);
            let edit = TextEdit::singleline(&mut self.numbers[i])
                .id(Id::unique(("colour number", i)))
                .char_limit(3)
                .font(font.clone())
                .align(Align2::LEFT_CENTER)
                .margin(egui::Margin {
                    left: (LETTER * fit) as i8,
                    ..egui::Margin::ZERO
                })
                .text_color(colour(c.led))
                .background_color(colour(c.ink_900));
            let r = ui.put(rect, edit);
            let good = self.numbers[i].parse::<u8>().is_ok();
            told(ui, &r, name, !good && !r.has_focus());
            typed |= r.changed();
            entered |= enter(ui, &r);
            let letter = &name.name()[..1];
            let at = r.rect.left_center() + vec2(LETTER / 2.0 * fit, 0.0);
            let ink = colour(c.grey_400);
            (ui.painter()).text(at, Align2::CENTER_CENTER, letter, font.clone(), ink);
        }
        if typed {
            let [r, g, b] = [0, 1, 2].map(|i| self.numbers[i].parse::<u8>().ok());
            if let (Some(r), Some(g), Some(b)) = (r, g, b) {
                let kept = self.numbers.clone();
                self.take(Rgba { r, g, b, a: 255 });
                self.write();
                self.numbers = kept;
            }
        }
        let wide = row.width() / fit - 3.0 * (NUMBER + GAP) - GAP - SET;
        let (field, set) = (part(wide), part(SET));
        entered |= self.hex(ui, field, (font, fit), tokens);
        let word = RichText::new(Text::SetColour.name()).size(12.0 * fit);
        let clicked = ui.put(set, egui::Button::new(word)).clicked();
        if !(entered || clicked) {
            return None;
        }
        let good = self.numbers.iter().all(|n| n.parse::<u8>().is_ok());
        let hex = parse(&self.hex).filter(|_| good);
        if hex.is_none() {
            self.error = true;
            ui.memory_mut(|m| m.request_focus(entry()));
        }
        hex
    }

    /// The hex field; whether Enter was pressed in it. It has the keyboard
    /// first, all of it picked.
    fn hex(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        (font, fit): (FontId, f32),
        tokens: &Tokens,
    ) -> bool {
        let c = &tokens.colours;
        if self.fresh {
            let mut state = TextEditState::load(ui.ctx(), entry()).unwrap_or_default();
            let all = CCursorRange::select_all_str(&self.hex);
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), entry());
            ui.memory_mut(|m| m.request_focus(entry()));
        }
        let edit = TextEdit::singleline(&mut self.hex)
            .id(entry())
            .char_limit(7)
            .hint_text(RichText::new("#rrggbb").font(font.clone()))
            .font(font)
            .align(Align2::LEFT_CENTER)
            .margin(vec2(8.0, 2.0) * fit)
            .text_color(colour(c.led))
            .background_color(colour(c.ink_900));
        let r = ui.put(rect, edit);
        self.fresh &= !r.has_focus();
        if r.changed() {
            self.error = false;
            if let Some(colour) = parse(&self.hex).and_then(|hex| read(&hex)) {
                let kept = self.hex.clone();
                self.take(colour);
                self.write();
                self.hex = kept;
            }
        }
        told(ui, &r, Text::HexColour, self.error);
        if self.error {
            let ring = Stroke::new(2.0, colour(c.led_red));
            (ui.painter()).rect_stroke(rect, 4.0, ring, StrokeKind::Inside);
        }
        enter(ui, &r)
    }
}

/// The hex field's.
fn entry() -> Id {
    Id::unique("hex colour")
}

fn enter(ui: &Ui, r: &Response) -> bool {
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// Names a field, and says when it holds no colour.
fn told(ui: &Ui, r: &Response, name: Text, wrong: bool) {
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_label(name.name());
        if wrong {
            node.set_invalid(Invalid::True);
        }
    });
}

/// Where in `rect` the finger on it is, from 0 to 1 each way.
fn part(r: &Response, rect: Rect) -> Option<[f32; 2]> {
    let at: Pos2 = r
        .interact_pointer_pos()
        .filter(|_| r.is_pointer_button_down_on())?;
    let part: Vec2 = (at - rect.min) / rect.size();
    Some([part.x, part.y].map(|n| n.clamp(0.0, 1.0)))
}

/// `rect` in the inks of its corners, from the left, along the top and
/// along the foot.
fn across(rect: Rect, top: [Color32; 2], foot: [Color32; 2]) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top[0]);
    mesh.colored_vertex(rect.right_top(), top[1]);
    mesh.colored_vertex(rect.left_bottom(), foot[0]);
    mesh.colored_vertex(rect.right_bottom(), foot[1]);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    mesh
}

/// `#rrggbb` as a colour.
fn read(hex: &str) -> Option<Rgba> {
    let n = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
    Some(Rgba::hex(n << 8 | 0xff))
}

fn rgba([hue, full, light]: [f32; 3]) -> Rgba {
    let channel = |n: f32| {
        let k = (n + hue * 6.0) % 6.0;
        let part = light - light * full * k.min(4.0 - k).clamp(0.0, 1.0);
        (part * 255.0).round() as u8
    };
    Rgba {
        r: channel(5.0),
        g: channel(3.0),
        b: channel(1.0),
        a: 255,
    }
}

fn hsv(c: Rgba) -> [f32; 3] {
    let [r, g, b] = [c.r, c.g, c.b].map(|n| f32::from(n) / 255.0);
    let most = r.max(g).max(b);
    let range = most - r.min(g).min(b);
    if range == 0.0 {
        return [0.0, 0.0, most];
    }
    let hue = if most == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if most == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    [hue / 6.0, range / most, most]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every colour comes back from its hue, fullness and light.
    #[test]
    fn a_colour_survives_the_gradient() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let c = Rgba { r, g, b, a: 255 };
                    assert_eq!(rgba(hsv(c)), c);
                    assert_eq!(Mix::new(c).colour(), c);
                }
            }
        }
    }

    #[test]
    fn a_grey_keeps_the_hue_it_had() {
        let mut mix = Mix::new(Rgba::hex(0x2040_ffff));
        let hue = mix.hsv[0];
        mix.take(Rgba::hex(0x8080_80ff));
        assert_eq!(mix.hsv[0], hue);
    }
}
