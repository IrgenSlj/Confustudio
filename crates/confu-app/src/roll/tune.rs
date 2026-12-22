//! The song's key and scale beside the piano, and the keys that fold the
//! rows and turn their octave.

use confu_session::Session;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::WidgetInfo;

use super::draw::turn;
use super::*;
use crate::bar::{self, Look};
use crate::dial::{self, Dial};

/// Each scale as its dial shows it and as it is read out, in
/// [`Shape::ALL`]'s order.
const SCALES: [(&str, &str); Shape::ALL.len()] = [
    ("OFF", "Chromatic"),
    ("MAJ", "Major"),
    ("MIN", "Minor"),
    ("DOR", "Dorian"),
    ("PHRY", "Phrygian"),
    ("LYD", "Lydian"),
    ("MIXO", "Mixolydian"),
    ("LOCR", "Locrian"),
    ("HARM", "Harmonic minor"),
    ("MELO", "Melodic minor"),
    ("MAJ5", "Major pentatonic"),
    ("MIN5", "Minor pentatonic"),
    ("BLUES", "Blues"),
];
/// Points of drag that turn a dial one.
const UNIT: f32 = 14.0;

/// The key's dial over the scale's: each sets the song's, for every
/// melodic track.
pub(super) fn show(
    ui: &Ui,
    (focus, place): (&Focus, Place),
    session: &Session,
    look: &Look,
    asks: &mut Asks,
) {
    let (song, now) = (session.selection().song(), focus.scale);
    let set = |scale: Scale| {
        let scale = (scale != now).then_some(Some(scale))?;
        Some(Command::SetScale { song, scale })
    };
    let room = place.layout.tune;
    let tall = (room.height() - SPACE) / 2.0;
    let half = |top: f32| Rect::from_min_size(pos2(room.left(), top), vec2(room.width(), tall));
    let id = Id::unique("roll tune");
    let last = SCALES.len() as i32 - 1;
    let shape = Shape::ALL.iter().position(|&s| s == now.shape);
    let key = Dial {
        name: Text::SongKey,
        caption: Text::KeyBox,
        value: Some(i32::from(now.key)),
        range: 0..=11,
        unit: UNIT,
        stride: 1,
        shown: &|key| (play::letter(key).to_owned(), play::letter(key).to_owned()),
    };
    let to = |key: i32| {
        set(Scale {
            key: key as u8,
            ..now
        })
    };
    dial::show(ui, (half(room.top()), id.with(0)), &key, &to, look, asks);
    let scale = Dial {
        name: Text::SongScale,
        caption: Text::ScaleBox,
        value: shape.map(|at| at as i32),
        range: 0..=last,
        unit: UNIT,
        stride: 1,
        shown: &|at| {
            let (short, spoken) = SCALES[at as usize];
            (short.to_owned(), spoken.to_owned())
        },
    };
    let to = |at: i32| {
        set(Scale {
            shape: Shape::ALL[at as usize],
            ..now
        })
    };
    let under = half(room.top() + tall + SPACE);
    dial::show(ui, (under, id.with(1)), &scale, &to, look, asks);
}

/// The key that folds the rows to the scale, over the octave keys.
pub(super) fn keys(ui: &Ui, place: Place, state: &mut State, look: &Look) {
    let rect = place.layout.keys;
    let tall = (rect.height() - 2.0 * SPACE) / 3.0;
    let part = |n: f32| {
        let top = rect.top() + n * (tall + SPACE);
        Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), tall))
    };
    let id = Id::unique("roll keys");
    let any = place.scale.shape != Shape::Chromatic;
    let at = part(0.0);
    let word = Text::FoldKey.name().to_uppercase();
    let r = bar::key(ui, (at, id), (Text::FoldRows, &word), any, look);
    r.widget_info(|| {
        let name = Text::FoldRows.name();
        WidgetInfo::selected(egui::Role::Button, any, place.folded, name)
    });
    if place.folded {
        let light = pos2(at.center().x, at.bottom() - 5.0);
        (ui.painter()).circle_filled(light, 2.0, colour(look.led));
    }
    if r.clicked() {
        state.folded = !state.folded;
    }
    for (n, text, face, by) in [(1.0, Text::RollUp, "+", 1), (2.0, Text::RollDown, "−", -1)] {
        let on = (0..=LAST).contains(&(state.octave + by));
        if bar::key(ui, (part(n), id.with(text)), (text, face), on, look).clicked() {
            turn(state, by);
        }
    }
}
