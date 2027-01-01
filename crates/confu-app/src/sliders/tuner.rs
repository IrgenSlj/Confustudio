//! The keys beside the tuner's slider: a plain tone to tune by, and the scale
//! the song or the track plays.

use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::StrokeKind;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo,
    pos2, vec2,
};

use confu_song::{Project, SongId, Track};

use super::{RIM, draw};
use crate::action::{Action, Ask, Tunes};
use crate::asks::{Asks, near, pressed, tip};

/// The key's height, and from its top the middle of its wave, its word and
/// its pitch.
pub(super) const KEY: f32 = 100.0;
const WAVE: f32 = 30.0;
const WORD: f32 = 62.0;
const PITCH: f32 = 82.0;
/// The wave's half width and height, and the two sizes of type.
const SWING: [f32; 2] = [36.0, 12.0];
const TYPE: [f32; 2] = [13.0, 11.0];
const WAVES: f32 = 2.0;
const POINTS: usize = 48;
/// The scale key's height, how far its two lines stand off its middle, what
/// its × takes at the right and the ×'s arm.
const FILE: f32 = 64.0;
const LINES: f32 = 10.0;
const CLEAR: f32 = 44.0;
const CROSS: f32 = 5.0;
/// The height of the two keys beneath it, and the room beside words.
const HALF: f32 = 44.0;
const SIDE: f32 = 6.0;

/// The key TONE at the top of `area`, lit while the tone is `on`: what it
/// asks for sounds as long as the key shows.
pub(super) fn tone(ui: &Ui, area: Rect, on: bool, tokens: &Tokens, asks: &mut Asks) {
    asks.tone = on;
    let key = area.with_max_y(area.top() + KEY);
    let r = ui.interact(key, Id::unique("tuner tone"), Sense::click());
    near(ui, &r);
    let name = Text::TunerTone.name();
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    if pressed(ui, &r) {
        asks.actions.push(Action::Tone);
    }
    let (painter, ink) = (ui.painter(), tile(ui, key, on, tokens));
    let at = |y: f32| pos2(key.center().x, key.top() + y);
    let wave = (0..=POINTS).map(|i| {
        let along = i as f32 / POINTS as f32 * 2.0 - 1.0;
        let up = (along * WAVES * core::f32::consts::PI).sin();
        at(WAVE) + vec2(along * SWING[0], -up * SWING[1])
    });
    painter.line(wave.collect(), Stroke::new(2.0, ink));
    let words = [
        (WORD, name.to_uppercase(), FontFamily::Proportional),
        (
            PITCH,
            Text::TunerPitch.name().to_owned(),
            FontFamily::Monospace,
        ),
    ];
    for ((y, word, family), size) in words.into_iter().zip(TYPE) {
        let font = FontId::new(size, family);
        painter.text(at(y), Align2::CENTER_CENTER, word, font, ink);
    }
    ends(ui, r, Text::TunerTone, tokens);
}

/// The key SCALE FILE at the top of `area` with the scale it has now, a × to
/// clear it, and beneath it whether it is the song's or the track's own.
pub(super) fn scale(
    ui: &Ui,
    area: Rect,
    project: &Project,
    (song, track, said): (SongId, &Track, Option<Tunes>),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let both = [Tunes::Song(song), Tunes::Track(track.seq)];
    let said = said.filter(|said| both.contains(said));
    let tunes = said.unwrap_or(both[usize::from(track.tuning.is_some())]);
    let (scale, none) = match tunes {
        Tunes::Song(_) => {
            let scale = project.song(song).and_then(|s| s.tuning.as_ref());
            (scale, Text::ScaleEqual)
        }
        Tunes::Track(_) => (track.tuning.as_ref(), Text::ScaleAsSong),
    };
    let name = scale.map_or(none.name(), |scale| &scale.name);
    let key = area.with_max_y(area.top() + FILE);
    let clear = key.with_min_x(key.right() - CLEAR);
    let file = match scale {
        Some(_) => key.with_max_x(clear.left()),
        None => key,
    };
    let painter = ui.painter();
    let ink = tile(ui, key, false, tokens);
    let r = ui.interact(file, Id::unique("scale file"), Sense::click());
    near(ui, &r);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, Text::ScaleFile.with(name)));
    if pressed(ui, &r) {
        asks.actions.push(Action::Page(Ask::LoadScale(tunes)));
    }
    let word = Text::ScaleWord.name().to_uppercase();
    let font = FontId::new(TYPE[0], FontFamily::Proportional);
    let at = file.center() - vec2(0.0, LINES);
    painter.text(at, Align2::CENTER_CENTER, word, font, ink);
    let font = FontId::new(TYPE[1], FontFamily::Monospace);
    let mut name = LayoutJob::simple_singleline(name.to_owned(), font, ink);
    name.wrap = TextWrapping::truncate_at_width(file.width() - 2.0 * SIDE);
    let name = painter.layout_job(name);
    let at = file.center() + vec2(0.0, LINES) - name.size() / 2.0;
    painter.galley(at, name, ink);
    ends(ui, r, Text::ScaleFile, tokens);
    if scale.is_some() {
        let r = ui.interact(clear, Id::unique("scale clear"), Sense::click());
        near(ui, &r);
        let name = Text::ScaleClear.name();
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        if pressed(ui, &r) {
            asks.actions.push(Action::Load(tunes.to(None)));
        }
        let (at, line) = (clear.center(), Stroke::new(2.0, ink));
        for arm in [vec2(CROSS, CROSS), vec2(CROSS, -CROSS)] {
            painter.line_segment([at - arm, at + arm], line);
        }
        ends(ui, r, Text::ScaleClear, tokens);
    }
    let row = Rect::from_min_size(key.left_bottom() + vec2(0.0, SIDE), vec2(key.width(), HALF));
    let halves = row.split_left_right_at_fraction(0.5);
    let words = [Text::SongWord, Text::TargetTrack];
    for (i, (half, text)) in [(halves.0, Text::ScaleSong), (halves.1, Text::ScaleTrack)]
        .into_iter()
        .enumerate()
    {
        let (to, on) = (both[i], both[i] == tunes);
        let r = ui.interact(half, Id::unique(("scale for", i)), Sense::click());
        near(ui, &r);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, text.name()));
        if pressed(ui, &r) {
            asks.actions.push(Action::Scale(to));
        }
        let ink = tile(ui, half, on, tokens);
        let font = FontId::new(TYPE[1], FontFamily::Proportional);
        let word = words[i].name().to_uppercase();
        painter.text(half.center(), Align2::CENTER_CENTER, word, font, ink);
        ends(ui, r, text, tokens);
    }
}

/// A key's face, lit while `on`; the ink for what stands on it.
fn tile(ui: &Ui, key: Rect, on: bool, tokens: &Tokens) -> Color32 {
    let c = &tokens.colours;
    let (fill, ink) = match on {
        true => (c.led, c.screen),
        false => (c.screen_tile_shade, c.led),
    };
    ui.painter().rect_filled(key, 2.0, colour(fill));
    if !on {
        let rim = Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RIM));
        ui.painter().rect_stroke(key, 2.0, rim, StrokeKind::Inside);
    }
    colour(ink)
}

/// The ring while the keyboard has a key, and what a long hold on it tells.
fn ends(ui: &Ui, r: Response, text: Text, tokens: &Tokens) {
    if r.has_focus() {
        draw::focus(ui.painter(), r.rect, 2.into(), colour(tokens.colours.led));
    }
    tip(r, text);
}
