//! The settings' rows, and the metronome's own.

use super::*;
use crate::settings::{Metronome, TAPES};
use confu_engine::metronome::{LEVEL, MAX_CLICKS, Sound};

/// How many rows the settings have, and the metronome.
pub(super) const ROWS: usize = 11;
pub(super) const METRONOME_ROWS: usize = 6;
/// What a press on the level's keys adds, in dB.
const LEVEL_STEP: f32 = 3.0;
/// The width of each of those keys, in pixels.
const STEP_KEY: f32 = 72.0;
/// The most bars a count-in has.
const MOST_BARS: u16 = 2;

/// Lays `count` rows out from the top of `body`, scrolled when they are
/// taller than it.
pub(super) fn rows(
    ui: &mut Ui,
    body: Rect,
    keys: &Keys<'_>,
    count: usize,
    mut row: impl FnMut(&mut Ui, usize, Rect),
) {
    let s = &keys.tokens.sizes;
    let (tall, gap) = (s.touch_min * keys.point, s.space_3 * keys.point);
    // Room for a focus ring over the first row, and a shadow around all.
    let over = 2.0 * ON_RING * keys.point;
    let around = Rect::from_min_max(body.min - vec2(gap, over), body.max + vec2(gap, gap));
    ui.scope_builder(egui::UiBuilder::new().max_rect(around), |ui| {
        egui::ScrollArea::vertical()
            .max_height(around.height())
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let height = over + count as f32 * (tall + gap);
                let size = vec2(ui.available_width(), height);
                let (all, _) = ui.allocate_exact_size(size, Sense::hover());
                let first = all.min + vec2(gap, over);
                for i in 0..count {
                    let at = first + vec2(0.0, i as f32 * (tall + gap));
                    row(ui, i, Rect::from_min_size(at, vec2(body.width(), tall)));
                }
            });
    });
}

/// The device's settings.
pub(super) fn list(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let now = device.settings;
    let mut next = now.clone();
    rows(ui, body, keys, ROWS, |ui, i, rect| {
        let switch = |text, on: &mut bool| {
            if keys.key(ui, rect, text, Some(*on)).clicked() {
                *on = !*on;
            }
        };
        match i {
            0 => switch(Text::StatusOnScreen, &mut next.status),
            1 => switch(Text::ScreenReader, &mut next.reader),
            2 => switch(Text::PreFader, &mut next.prefader),
            3 => {
                let held = now.live.then(|| held_back(device.project));
                let state = held.as_deref().unwrap_or(Text::Off.name());
                let key = (Text::LivePlaying, Some(state));
                if keys.keyed(ui, rect, key, Some(now.live)).clicked() {
                    next.live = !now.live;
                }
            }
            4 => {
                if keys.key(ui, rect, Text::Metronome, None).clicked() {
                    let sheet = Sheet::Metronome { inside: true };
                    actions.push(Action::Sheet(Some(sheet)));
                }
            }
            5 => {
                let key = (Text::TapeOnStop, Some(&*beats(now.tape)));
                if keys.keyed(ui, rect, key, None).clicked() {
                    next.tape = after(&TAPES, now.tape);
                }
            }
            6 => {
                let named = if keys.tokens.theme == STAGE {
                    Text::ThemeStage
                } else {
                    Text::ThemeStudio
                };
                if keys.choice(ui, rect, Text::Theme, named).clicked() {
                    actions.push(Action::Look);
                }
            }
            7 => {
                let named = now.motion.text();
                if keys.choice(ui, rect, Text::Motion, named).clicked() {
                    next.motion = after(&Motion::ALL, now.motion);
                }
            }
            8 => {
                if keys.key(ui, rect, Text::Colours, None).clicked() {
                    actions.push(Action::Sheet(Some(Sheet::Colours { group: 0 })));
                }
            }
            9 => {
                if keys.key(ui, rect, Text::Keyboard, None).clicked() {
                    let keyboard = Sheet::Keyboard { listening: None };
                    actions.push(Action::Sheet(Some(keyboard)));
                }
            }
            _ => {
                if keys.key(ui, rect, Text::PreviewScreensaver, None).clicked() {
                    actions.push(Action::Preview);
                }
            }
        }
    });
    if next != *now {
        actions.push(Action::Settings(next));
    }
}

/// How the metronome clicks.
pub(super) fn metronome(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let now = device.settings.metronome;
    let mut next = now;
    rows(ui, body, keys, METRONOME_ROWS, |ui, i, rect| match i {
        0 => {
            if keys.key(ui, rect, Text::Click, Some(now.on)).clicked() {
                next.on = !now.on;
            }
        }
        1 => {
            let value = Text::DbIs.with(signed(now.click.level));
            let ends = [Text::Softer, Text::Louder];
            let step = stepped(ui, rect, keys, (Text::ClickLevel, &value), ends);
            let moved = now.click.level + step * LEVEL_STEP;
            next.click.level = moved.clamp(LEVEL[0], LEVEL[1]);
        }
        2 => {
            let named = sound(now.click.sound);
            if keys.choice(ui, rect, Text::ClickSound, named).clicked() {
                next.click.sound = after(&Sound::ALL, now.click.sound);
            }
        }
        3 => {
            let accent = now.click.accent;
            if keys
                .key(ui, rect, Text::ClickAccent, Some(accent))
                .clicked()
            {
                next.click.accent = !accent;
            }
        }
        4 => {
            let clicks = now.click.clicks;
            let key = (Text::ClicksABeat, Some(&*clicks.to_string()));
            if keys.keyed(ui, rect, key, None).clicked() {
                next.click.clicks = clicks % MAX_CLICKS + 1;
            }
        }
        _ => {
            let bars = match now.count_in {
                0 => Text::Off.name().to_owned(),
                1 => Text::OneBar.name().to_owned(),
                n => Text::BarsIs.with(n),
            };
            let key = (Text::CountIn, Some(&*bars));
            if keys.keyed(ui, rect, key, None).clicked() {
                next.count_in = (now.count_in + 1) % (MOST_BARS + 1);
            }
        }
    });
    if next != now {
        actions.push(Action::Settings(Settings {
            metronome: Metronome { ..next },
            ..device.settings.clone()
        }));
    }
}

/// `v` as a whole number, its minus a true one.
pub(super) fn signed(v: f32) -> String {
    format!("{v:.0}").replace('-', "\u{2212}")
}

/// A value by its name, with a key at each end that lowers and raises it.
/// Returns the steps to move it.
pub(super) fn stepped(
    ui: &Ui,
    rect: Rect,
    keys: &Keys<'_>,
    (name, value): (Text, &str),
    [less, more]: [Text; 2],
) -> f32 {
    let tokens = keys.tokens;
    let (wide, gap) = (STEP_KEY * keys.point, tokens.sizes.space_3 * keys.point);
    let end = |right: f32| rect.with_max_x(right).with_min_x(right - wide);
    let raise = end(rect.right());
    let lower = end(raise.left() - gap);
    let words = rect.with_max_x(lower.left()).shrink2(vec2(gap, 0.0));
    let font = FontId::new(
        tokens.styles.label_11.size * keys.point,
        FontFamily::Proportional,
    );
    let ink = colour(tokens.colours.ink);
    let painter = ui.painter();
    let name = name.name();
    let left = words.left_center();
    painter.text(
        left,
        Align2::LEFT_CENTER,
        name.to_uppercase(),
        font.clone(),
        ink,
    );
    painter.text(words.right_center(), Align2::RIGHT_CENTER, value, font, ink);
    let r = ui.interact(words, ui.make_persistent_id(name), Sense::hover());
    let label = format!("{name}: {value}");
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    let by = |key, text| f32::from(u8::from(keys.key(ui, key, text, None).clicked()));
    by(raise, more) - by(lower, less)
}

/// The tape's length as its row shows it.
fn beats(tape: f64) -> String {
    if tape <= 0.0 {
        Text::Off.name().to_owned()
    } else if tape == 1.0 {
        Text::OneBeat.name().to_owned()
    } else {
        Text::BeatsIs.with(tape)
    }
}

/// What the interface calls `sound`.
fn sound(sound: Sound) -> Text {
    match sound {
        Sound::Beep => Text::Beep,
        Sound::Tick => Text::Tick,
        Sound::Wood => Text::Wood,
        Sound::Low => Text::LowClick,
    }
}

/// The choice after `now`, round to the first.
fn after<T: Copy + PartialEq>(all: &[T], now: T) -> T {
    let at = all.iter().position(|&v| v == now).unwrap_or(0);
    all[(at + 1) % all.len()]
}
