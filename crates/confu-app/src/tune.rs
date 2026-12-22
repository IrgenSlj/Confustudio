//! The song's key and scale on the ribbon, and the key that folds the notes
//! on show to them.

use confu_session::Session;
use confu_song::{Command, Scale, Shape};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::{Id, Rect, Ui, WidgetInfo, pos2};

use crate::app::Action;
use crate::bar::{self, Look};
use crate::dial::{self, Dial};
use crate::play::{self, Function, Guide, Modes};
use crate::view::Asks;

/// Each scale as its dial shows it and as it is read out, in
/// [`Shape::ALL`]'s order.
const SCALES: [(&str, &str); Shape::ALL.len()] = [
    ("CHR", "Chromatic"),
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
/// The fold key's light: its size, and how bright it is unfolded.
const LIGHT: f32 = 2.5;
const LIT: f32 = 0.45;

/// The key's dial and the scale's: each sets the song's, for every melodic
/// track. Both are faint while the scale guides nothing.
pub(crate) fn dials(
    ui: &Ui,
    [key_at, scale_at]: [Rect; 2],
    session: &Session,
    modes: &Modes,
    look: &Look,
    asks: &mut Asks,
) {
    let song = session.selection().song();
    let now = session.project().scale(song);
    let set = |scale: Scale| {
        let scale = (scale != now).then_some(Some(scale))?;
        Some(Command::SetScale { song, scale })
    };
    let id = Id::unique("tune");
    let dim = modes.guide == Guide::Off;
    let key = Dial {
        name: Text::SongKey,
        caption: Text::KeyBox,
        value: Some(i32::from(now.key)),
        range: 0..=11,
        unit: UNIT,
        stride: 1,
        shown: &|key| (play::letter(key).to_owned(), play::letter(key).to_owned()),
        dim,
    };
    let to = |key: i32| {
        set(Scale {
            key: key as u8,
            ..now
        })
    };
    dial::show(ui, (key_at, id.with(0)), &key, &to, look, asks);
    let shape = Shape::ALL.iter().position(|&s| s == now.shape);
    let scale = Dial {
        name: Text::SongScale,
        caption: Text::ScaleBox,
        value: shape.map(|at| at as i32),
        range: 0..=SCALES.len() as i32 - 1,
        unit: UNIT,
        stride: 1,
        shown: &|at| {
            let (short, spoken) = SCALES[at as usize];
            (short.to_owned(), spoken.to_owned())
        },
        dim,
    };
    let to = |at: i32| {
        set(Scale {
            shape: Shape::ALL[at as usize],
            ..now
        })
    };
    dial::show(ui, (scale_at, id.with(1)), &scale, &to, look, asks);
}

/// The fold key: a tap folds the `notes` on show to `scale` and unfolds
/// them, a hold or Shift puts the scale's lights out.
pub(crate) fn fold(
    ui: &Ui,
    rect: Rect,
    (scale, notes): (Scale, bool),
    modes: &Modes,
    look: &Look,
    asks: &mut Asks,
) {
    let any = notes && scale.shape != Shape::Chromatic;
    let word = Text::FoldKey.name().to_uppercase();
    let at = (rect, Id::unique("fold"));
    let r = bar::key(ui, at, (Text::FoldRows, &word), any, look);
    let folded = any && modes.folded(scale);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, any, folded, Text::FoldRows.name()));
    if any && modes.guide != Guide::Off {
        let at = pos2(rect.center().x, rect.bottom() - 9.0);
        let share = if folded { 1.0 } else { LIT };
        (ui.painter()).circle_filled(at, LIGHT, colour(look.led).gamma_multiply(share));
    }
    if let Some(held) = bar::pressed(ui, &r) {
        let held = held || ui.input(|i| i.modifiers.shift);
        asks.actions.push(Action::Function(Function::Fold { held }));
    }
}
