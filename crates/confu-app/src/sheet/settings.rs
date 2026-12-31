//! The settings: their tabs, and the rows of the general page and the
//! metronome's.

use super::*;
use crate::action::Ask;
use crate::caps::Place;
use crate::look::{Motion, Power};
use crate::settings::{Metronome, TAPES};
use confu_engine::metronome::{LEVEL, MAX_CLICKS, Sound};
use egui::Pos2;

/// How many rows the settings have, and the metronome.
const ROWS: usize = 10;
const METRONOME_ROWS: usize = 6;
/// What a press on the level's keys adds, in dB.
const LEVEL_STEP: f32 = 3.0;
/// The width of each of those keys, in pixels.
const STEP_KEY: f32 = 72.0;
/// The most bars a count-in has.
const MOST_BARS: u16 = 2;

/// How tall the tabs are, in pixels, the line along the chosen one's top,
/// and the room at each side of the page.
const TAB: f32 = 40.0;
const TAB_LINE: f32 = 3.0;
/// The least room between two tabs' words, in pixels.
const APART: f32 = 8.0;

/// How much of its size the tabs' type keeps for `count` words, `words`
/// wide together, to stand `apart` from each other over `width`.
fn kept(words: f32, count: usize, width: f32, apart: f32) -> f32 {
    ((width - count as f32 * apart) / words).clamp(0.0, 1.0)
}

/// The tabs along the top of `body`, and `page` under them.
pub(super) fn pages(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    (keys, page): (&Keys<'_>, Page),
    actions: &mut Vec<Action>,
) {
    let tokens = keys.tokens;
    let s = &tokens.sizes;
    let px = |v: f32| v * keys.point;
    let (row, gap) = (px(s.touch_min), px(s.space_3));
    tabs(
        ui,
        body.with_max_y(body.top() + px(TAB)),
        (keys, page),
        actions,
    );
    let sheet = body.with_min_y(body.top() + px(TAB));
    let foot = round(px(s.radius_edge));
    let corners = CornerRadius {
        nw: 0,
        ne: 0,
        sw: foot,
        se: foot,
    };
    ui.painter()
        .rect_filled(sheet, corners, colour(tokens.colours.well));
    let inside = sheet.shrink(gap);
    ui.push_id(page.text(), |ui| match page {
        Page::General => list(ui, inside, device, keys, actions),
        Page::Metronome => metronome(ui, inside, device, keys, actions),
        Page::Colours { group, of } => {
            let consoles = device.set.row().count();
            let tall = colours::tall((inside.width(), consoles), (row, gap), keys.point);
            scrolled(ui, inside, keys, tall, &mut |ui, at| {
                let area = Rect::from_min_size(at, vec2(inside.width(), tall));
                colours::colours(ui, area, device, (keys, (group, of)), actions);
            });
        }
        Page::Keyboard { listening } => {
            keyboard::keyboard(ui, inside, device, (keys, listening), actions);
        }
        Page::Audio => audio::audio(ui, inside, device, keys, actions),
        Page::Decks { asks } => {
            let tall = decks::tall((row, gap), keys.point);
            scrolled(ui, inside, keys, tall, &mut |ui, at| {
                decks::decks(ui, (at, inside.width()), device, (keys, asks), actions);
            });
        }
    });
}

/// The pages' tabs over `rect`, each as wide as its name asks: the chosen
/// one runs into its page.
fn tabs(ui: &Ui, rect: Rect, (keys, page): (&Keys<'_>, Page), actions: &mut Vec<Action>) {
    let (c, s) = (&keys.tokens.colours, &keys.tokens.sizes);
    let px = |v: f32| v * keys.point;
    let painter = ui.painter();
    let laid = |share: f32| {
        let size = px(keys.tokens.styles.label_11.size) * share;
        let font = FontId::new(size, FontFamily::Proportional);
        let names = Page::ALL.map(|page| {
            let name = page.text().name().to_uppercase();
            painter.layout_no_wrap(name, font.clone(), colour(c.ink))
        });
        let words: f32 = names.iter().map(|name| name.size().x).sum();
        (names, words)
    };
    let (mut names, mut words) = laid(1.0);
    let share = kept(words, names.len(), rect.width(), px(APART));
    if share < 1.0 {
        (names, words) = laid(share);
    }
    let spare = (rect.width() - words) / names.len() as f32;
    let (mut left, mut before) = (rect.left(), true);
    for (to, name) in Page::ALL.into_iter().zip(names) {
        let on = to.text() == page.text();
        let tab = Rect::from_x_y_ranges(left..=left + name.size().x + spare, rect.y_range());
        left = tab.right();
        let r = ui.interact(tab, ui.make_persistent_id(to.text()), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, to.text().name()));
        let r = tip(r, to.text());
        let top = round(px(s.radius_edge));
        let corners = CornerRadius {
            nw: top,
            ne: top,
            sw: 0,
            se: 0,
        };
        // A hairline parts two names, where neither is the chosen one's.
        if !on && !before {
            let tall = tab.shrink2(vec2(0.0, tab.height() * 0.3)).y_range();
            let line = Stroke::new(px(1.0), colour(c.ink_muted).gamma_multiply(0.5));
            painter.vline(tab.left(), tall, line);
        }
        before = on;
        if on {
            painter.rect_filled(tab, corners, colour(c.well));
            let line = tab.with_max_y(tab.top() + px(TAB_LINE));
            painter.rect_filled(line, corners, colour(c.accent));
        }
        let at = tab.center() - name.size() / 2.0;
        let ink = colour(if on { c.ink } else { c.ink_muted });
        painter.galley_with_override_text_color(at, name, ink);
        if r.has_focus() {
            let ring = Stroke::new(px(s.stroke_bold), colour(c.focus));
            painter.rect_stroke(tab, corners, ring, StrokeKind::Inside);
        }
        if r.clicked() && !on {
            actions.push(Action::Sheet(Some(Sheet::Settings(to))));
        }
    }
}

/// Shows something `tall` in `body`, from the corner it is handed, and
/// scrolls it when it is taller than that.
pub(super) fn scrolled(
    ui: &mut Ui,
    body: Rect,
    keys: &Keys<'_>,
    tall: f32,
    add: &mut dyn FnMut(&mut Ui, Pos2),
) {
    let gap = keys.tokens.sizes.space_3 * keys.point;
    // Room for a focus ring over the first row, and a shadow around all.
    let over = 2.0 * ON_RING * keys.point;
    let around = Rect::from_min_max(body.min - vec2(gap, over), body.max + vec2(gap, gap));
    ui.scope_builder(egui::UiBuilder::new().max_rect(around), |ui| {
        egui::ScrollArea::vertical()
            .max_height(around.height())
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let size = vec2(ui.available_width(), over + tall + gap);
                let (all, _) = ui.allocate_exact_size(size, Sense::hover());
                add(ui, all.min + vec2(gap, over));
            });
    });
}

/// Lays `count` rows out from the top of `body`, scrolled when they are
/// taller than it.
pub(super) fn rows(
    ui: &mut Ui,
    body: Rect,
    keys: &Keys<'_>,
    count: usize,
    row: &mut dyn FnMut(&mut Ui, usize, Rect),
) {
    let s = &keys.tokens.sizes;
    let (tall, gap) = (s.touch_min * keys.point, s.space_3 * keys.point);
    let all = count as f32 * (tall + gap) - gap;
    scrolled(ui, body, keys, all, &mut |ui, first| {
        for i in 0..count {
            let at = first + vec2(0.0, i as f32 * (tall + gap));
            row(ui, i, Rect::from_min_size(at, vec2(body.width(), tall)));
        }
    });
}

/// The general page.
fn list(ui: &mut Ui, body: Rect, device: &Device<'_>, keys: &Keys<'_>, actions: &mut Vec<Action>) {
    let now = device.settings;
    let mut next = now.clone();
    rows(ui, body, keys, ROWS, &mut |ui, i, rect| {
        let switch = |rect, text, on: &mut bool| {
            if keys.key(ui, rect, text, Some(*on)).clicked() {
                *on = !*on;
            }
        };
        match i {
            0 => {
                let [swap, preview] = keys.halves(rect);
                if keys.key(ui, swap, Text::SwapKnobs, None).clicked() {
                    actions.push(Action::Sheet(Some(Sheet::Knobs(Place::Tempo, false))));
                }
                if keys
                    .key(ui, preview, Text::PreviewScreensaver, None)
                    .clicked()
                {
                    actions.push(Action::Preview);
                }
            }
            1 => switch(rect, Text::StatusOnScreen, &mut next.status),
            2 => {
                let [reader, pads] = keys.halves(rect);
                switch(reader, Text::ScreenReader, &mut next.reader);
                switch(pads, Text::OnPads, &mut next.on_pads);
            }
            3 => switch(rect, Text::Artwork, &mut next.artwork),
            4 => switch(rect, Text::PreFader, &mut next.prefader),
            5 => {
                let held = now.live.then(|| held_back(device.project));
                let state = held.as_deref().unwrap_or(Text::Off.name());
                let key = (Text::LivePlaying, Some(state));
                if keys.keyed(ui, rect, key, Some(now.live)).clicked() {
                    next.live = !now.live;
                }
            }
            6 => {
                let key = (Text::TapeOnStop, Some(&*beats(now.tape)));
                if keys.keyed(ui, rect, key, None).clicked() {
                    next.tape = after(&TAPES, now.tape);
                }
            }
            7 => {
                let named = now.motion.text();
                if keys.choice(ui, rect, Text::Motion, named).clicked() {
                    next.motion = after(&Motion::ALL, now.motion);
                }
            }
            8 => {
                if (keys.choice(ui, rect, Text::Power, now.power.text())).clicked() {
                    next.power = after(&Power::ALL, now.power);
                }
            }
            _ => {
                let [save, load] = keys.halves(rect);
                if keys.key(ui, save, Text::SaveSettings, None).clicked() {
                    actions.push(Action::Page(Ask::SaveSettings));
                }
                if keys.key(ui, load, Text::LoadSettings, None).clicked() {
                    actions.push(Action::Page(Ask::LoadSettings));
                }
            }
        }
    });
    if next != *now {
        actions.push(Action::Settings(next));
    }
}

/// How the metronome clicks.
fn metronome(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let now = device.settings.metronome;
    let mut next = now;
    rows(ui, body, keys, METRONOME_ROWS, &mut |ui, i, rect| match i {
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
    let label = format!("{}: {value}", keys.said(name));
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Six words that would touch give way until they stand apart; with
    /// room to spare they keep their size.
    #[test]
    fn the_tabs_words_stand_apart_on_a_phone() {
        for width in [270.0, 345.0, 380.0] {
            let share = kept(338.0, 6, width, APART);
            assert!(share < 1.0, "{width}");
            assert!((width - 338.0 * share) / 6.0 >= APART - 1e-3, "{width}");
        }
        assert_eq!(kept(338.0, 6, 464.0, APART), 1.0);
    }
}
