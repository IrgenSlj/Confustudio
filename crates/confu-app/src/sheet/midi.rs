//! The MIDI devices on the settings' audio page: each device that is there by its name, whether
//! its notes play, on which channel, and whether it hears the song's clock.

use super::settings::stepped;
use super::*;
use crate::midi::{BENDS, Clock, Setup};

/// How tall the devices are, or the line that says why there are none.
pub(super) fn tall(device: &Device<'_>, (row, gap): (f32, f32)) -> f32 {
    // Its name, its channel, its bend, and what goes out to it.
    let (mut count, mut there) = (0.0, 0.0);
    for d in device.midi.0.devices() {
        count += if d.input.is_some() { 4.0 } else { 2.0 };
        there += 1.0;
    }
    if there == 0.0 {
        row
    } else {
        count * (row + gap) + (there - 1.0) * gap - gap
    }
}

/// The devices from the top of `body`.
pub(super) fn midi(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let (rig, why) = device.midi;
    let s = &keys.tokens.sizes;
    let (row, gap) = (s.touch_min * keys.point, s.space_3 * keys.point);
    let there: Vec<_> = rig.devices().collect();
    if there.is_empty() {
        let line = body.with_max_y(body.top() + row);
        let why = if why.is_empty() {
            Text::NoMidi.name()
        } else {
            why
        };
        keys.words(ui, line, why);
        return;
    }
    let mut top = body.top();
    let mut line = |more: f32| {
        let rect = Rect::from_min_size(pos2(body.left(), top), vec2(body.width(), row));
        top += row + gap + more;
        rect
    };
    for d in &there {
        let now = device.settings.midi.of(d.key);
        let mut next = now;
        let name = rig.name(d.key);
        let own = Keys {
            whose: name,
            ..*keys
        };
        ui.push_id(d.key, |ui| {
            if d.input.is_some() {
                let plays = if now.notes {
                    Text::PlaysNotes
                } else {
                    Text::NoNotes
                };
                let key = (name, Some(plays.name()));
                if keys.named(ui, line(0.0), key, Some(now.notes)).clicked() {
                    next.notes = !now.notes;
                }
                let channel = channel(now);
                let ends = [Text::ChannelBefore, Text::ChannelAfter];
                let step = stepped(ui, line(0.0), &own, (Text::MidiChannel, &channel), ends);
                if step != 0.0 {
                    next.auto = after(now.auto, step > 0.0);
                }
                let bend = bend(now);
                let ends = [Text::Less, Text::More];
                let step = stepped(ui, line(0.0), &own, (Text::MidiBend, &bend), ends);
                if step != 0.0 {
                    next.bend = beside(now.bend, step > 0.0);
                }
            } else {
                label(ui, line(0.0), keys, name);
            }
            let foot = line(gap);
            let half = (foot.width() - gap) / 2.0;
            if let Some(out) = device
                .settings
                .midi
                .out(d.key)
                .filter(|_| d.output.is_some())
            {
                let out = Text::MidiOutIs.with(out + 1);
                label(ui, foot.with_max_x(foot.left() + half), &own, &out);
            }
            let clock = match now.clock {
                Clock::Off => Text::Off,
                Clock::In => Text::ClockIn,
                Clock::Out => Text::ClockOut,
            };
            let right = foot.with_min_x(foot.right() - half);
            if d.output.is_none() {
                own.later(ui, right, (Text::MidiClock, clock));
            } else if own.choice(ui, right, Text::MidiClock, clock).clicked() {
                next.clock = match now.clock {
                    Clock::Out => Clock::Off,
                    _ => Clock::Out,
                };
            }
        });
        if next != now {
            let mut settings = device.settings.clone();
            settings.midi.set(d.key, next);
            actions.push(Action::Settings(settings));
        }
    }
}

/// `text` in a row of its own, where the names of the values stand.
fn label(ui: &Ui, rect: Rect, keys: &Keys<'_>, text: &str) {
    let size = keys.tokens.styles.label_11.size * keys.point;
    let font = FontId::new(size, FontFamily::Proportional);
    let at = rect.left_center() + vec2(keys.tokens.sizes.space_3 * keys.point, 0.0);
    let ink = colour(keys.tokens.colours.ink);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.text(at, Align2::LEFT_CENTER, text.to_uppercase(), font, ink);
    let r = ui.interact(rect, ui.make_persistent_id(text), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, keys.said(text)));
}

/// The channel `setup` plays, as the player counts them.
fn channel(setup: Setup) -> String {
    match setup.auto {
        Some(auto) => (auto + 1).to_string(),
        None => Text::EveryChannel.name().to_owned(),
    }
}

/// How far `setup` bends, in words.
fn bend(setup: Setup) -> String {
    match setup.bend {
        1 => Text::OneSemitone.name().to_owned(),
        n => Text::Semitones.with(n),
    }
}

/// The bend `up` or down from `bend`; the widest and the narrowest are ends.
fn beside(bend: u8, up: bool) -> u8 {
    let mut steps = BENDS.into_iter();
    let next = if up {
        steps.find(|&b| b > bend)
    } else {
        steps.rev().find(|&b| b < bend)
    };
    next.unwrap_or(bend)
}

/// The channel `up` or down from `auto`, round by every channel.
fn after(auto: Option<u8>, up: bool) -> Option<u8> {
    let at = auto.map_or(0, |a| a + 1);
    let next = if up { at + 1 } else { at + 16 };
    (next % 17).checked_sub(1)
}
