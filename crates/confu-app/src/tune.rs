//! The song's key and scale on the ribbon, the key that folds the notes on
//! show to them, and how far a track is tuned.

use confu_session::Session;
use confu_song::{Command, FINE, Scale, Shape, Track};
use confu_widgets::strings::Text;
use confu_widgets::tokens::Tokens;
use egui::{Id, Rect, Ui, WidgetInfo};

use crate::action::Action;
use crate::asks::Asks;
use crate::asks::near;
use crate::bar::{self, Look};
use crate::black;
use crate::dial::{self, Dial};
use crate::play::{self, Function, Guide, Modes};
use crate::seq::light;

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
    ("H.MAJ", "Harmonic major"),
    ("PHR.D", "Phrygian dominant"),
    ("LYD.D", "Lydian dominant"),
    ("ALT", "Altered"),
    ("HUNG", "Hungarian minor"),
    ("UKR", "Ukrainian Dorian"),
    ("D.HRM", "Double harmonic"),
    ("WHOLE", "Whole tone"),
    ("DIM.W", "Diminished, whole step first"),
    ("DIM.H", "Diminished, half step first"),
    ("HIRA", "Hirajoshi"),
    ("INSEN", "In-sen"),
    ("IWATO", "Iwato"),
    ("KUMOI", "Kumoi"),
    ("PELOG", "Pelog"),
];
/// Points of drag that turn a dial one.
const UNIT: f32 = 14.0;
/// What the scale's dial reads while the scale guides nothing.
const OFF: &str = "OFF";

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
        rest: Some(i32::from(Scale::default().key)),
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
        rest: Shape::ALL
            .iter()
            .position(|&s| s == Shape::default())
            .map(|at| at as i32),
        unit: UNIT,
        stride: 1,
        shown: &|at| {
            let (short, spoken) = SCALES[at as usize];
            // A turn shows where it goes.
            let short = if dim && Some(at as usize) == shape {
                OFF
            } else {
                short
            };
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

/// Points of drag that turn the fine tuning a cent.
const CENT: f32 = 3.0;

/// The dial that tunes `track`, whatever it plays.
pub(crate) fn fine(ui: &Ui, row: Rect, track: &Track, tokens: &Tokens, asks: &mut Asks) {
    let look = Look {
        tokens,
        led: light(track, tokens)[1],
        ribbon: row,
    };
    let at = (row, Id::unique(("fine", track.seq)));
    dial::show(ui, at, &finely(track), &to_cents(track), &look, asks);
}

/// The same as a key in the column of a page, its cents under its word.
pub(crate) fn fine_key(ui: &Ui, slot: Rect, track: &Track, tokens: &Tokens, asks: &mut Asks) {
    let (at, dial) = ((slot, Id::unique(("fine", track.seq))), finely(track));
    let r = dial::turn(ui, at, &dial, &to_cents(track), 1.0, asks);
    let face = black::Face::of(&r, true, false);
    let words = (
        &*Text::TrackFine.name().to_uppercase(),
        Some(&*cents(track.fine.round() as i32).0),
    );
    black::standing(ui.painter(), slot, words, (face, r.has_focus()), tokens);
}

/// `cents` as they are shown and as they are read out.
fn cents(cents: i32) -> (String, String) {
    let shown = if cents > 0 {
        Text::CentsUp.with(cents)
    } else {
        cents.to_string()
    };
    (shown, Text::Cents.with(cents))
}

/// How `track`'s dial turns.
fn finely(track: &Track) -> Dial<'static> {
    Dial {
        name: Text::TrackFine,
        caption: Text::TrackFine,
        value: Some(track.fine.round() as i32),
        range: -(FINE as i32)..=FINE as i32,
        rest: Some(0),
        unit: CENT,
        stride: 10,
        shown: &cents,
        dim: false,
    }
}

/// What tunes it to some cents.
fn to_cents(track: &Track) -> impl Fn(i32) -> Option<Command> {
    let track = track.seq;
    move |cents| {
        Some(Command::SetTrackFine {
            track,
            cents: f64::from(cents),
        })
    }
}

/// The fold key, on while folded: a tap folds the `notes` on show to `scale`
/// and unfolds them, a hold or Shift puts the lights out. Without any to
/// fold its place is bare.
pub(crate) fn fold(
    ui: &Ui,
    rect: Rect,
    (scale, notes): (Scale, bool),
    modes: &Modes,
    look: &Look,
    asks: &mut Asks,
) {
    if !notes || scale.shape == Shape::Chromatic {
        return;
    }
    let word = Text::FoldKey.name().to_uppercase();
    let at = (rect, Id::unique("fold"));
    let folded = modes.folded(scale);
    let r = black::switch(ui, at, (Text::FoldRows, &word), (true, folded), look);
    near(ui, &r);
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, folded, Text::FoldRows.name()));
    if let Some(held) = bar::pressed(ui, &r) {
        let held = held || ui.input(|i| i.modifiers.shift);
        asks.actions.push(Action::Function(Function::Fold { held }));
    }
}
