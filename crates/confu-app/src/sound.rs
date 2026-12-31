//! A sampler's sound in the instrument panel: its name, the key that loads
//! another, and the keys that cut it into pieces.

use confu_song::{BlockId, Project};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, Id, Rect, Ui, pos2, vec2};

use crate::action::{Action, Ask};
use crate::actions;
use crate::app::drums;
use crate::asks::Asks;
use crate::cuts::{Cuts, Fit, Way};
use crate::fittings::words as font;
use crate::mic::Mic;
use crate::mode::Cx;
use crate::pull;

/// Whether `module` plays sounds of the song's bank.
pub fn plays(module: &str) -> bool {
    module == "confu.sampler"
}

/// The row of the sampler `block`: the sound's name, cut to its third, Load
/// sound, red while there is none, and the microphone's key.
pub fn show(
    ui: &mut Ui,
    row: Rect,
    (project, block, mic): (&Project, BlockId, Mic),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    asks.library = true;
    let sound = (project.sound_of(block)).and_then(|id| project.sounds().get(&id));
    let name = sound.map_or(Text::NoSoundYet.name(), |s| &s.name);
    let (gap, c) = (tokens.sizes.space_2, &tokens.colours);
    // The microphone stands over Tap, as wide; Load sound takes a third.
    let wide = (row.width() - 3.0 * gap) / 4.0;
    let right = row.right() - wide - gap;
    let load = right - row.width() / 3.0..=right;
    let label = row.with_max_x(load.start() - gap);
    if !mic.show(ui, label, tokens) {
        let ink = if sound.is_some() { c.ink } else { c.ink_muted };
        let painter = ui.painter_at(label);
        let words = pos2(label.left(), label.center().y);
        let font = font(tokens.styles.ui_13.size);
        painter.text(words, Align2::LEFT_CENTER, name, font, colour(ink));
        crate::sliders::node(ui, label, "sound name", (Role::Label, name));
    }
    mic.key(ui, row.with_min_x(row.right() - wide), block, tokens, asks);
    let key = Rect::from_x_y_ranges(load, row.y_range());
    // One recording at a time: the page brings it to the sampler that asked.
    let free = mic == Mic::Off;
    let look = (free, free && sound.is_none());
    let words = ("load sound", Text::LoadSound.name());
    let pressed = actions::key(ui, key, words, look, tokens);
    crate::asks::near(ui, &pressed);
    if pressed.clicked() && free {
        asks.actions.push(Action::FindSound(block));
    }
}

/// Our kits a row of [`kits`] offers.
const ACROSS: usize = 3;

/// Rows [`kits`] takes.
pub fn kit_rows() -> f32 {
    drums::kits().count().div_ceil(ACROSS) as f32
}

/// The rows of our kits, for the sampler `block` while it has no sound: a
/// tap records one for it.
pub fn kits(ui: &Ui, rect: Rect, block: BlockId, tokens: &Tokens, asks: &mut Asks) {
    let gap = tokens.sizes.space_2;
    let wide = (rect.width() - (ACROSS - 1) as f32 * gap) / ACROSS as f32;
    let size = vec2(wide, rect.height() / kit_rows());
    for (n, name) in drums::kits().enumerate() {
        let (row, column) = ((n / ACROSS) as f32, (n % ACROSS) as f32);
        let at = rect.min + vec2(column * (wide + gap), row * size.y);
        let tip = Text::OurKitTip.with(name);
        let words = (Id::unique(("our kit", n)), name, tip.as_str());
        let key = Rect::from_min_size(at, size);
        let pressed = actions::sign(ui, key, words, (true, false), tokens);
        crate::asks::near(ui, &pressed);
        if pressed.clicked() {
            asks.actions.push(Action::Page(Ask::OurKit(block, n)));
        }
    }
}

/// The key that records the 16 drums of `track` for a sampler.
pub fn sample_kit(ui: &Ui, row: Rect, track: BlockId, tokens: &Tokens, asks: &mut Asks) {
    let words = (
        Id::unique("sample kit"),
        Text::SampleKit.name(),
        Text::SampleKitTip.name(),
    );
    let pressed = actions::sign(ui, row, words, (true, false), tokens);
    crate::asks::near(ui, &pressed);
    if pressed.clicked() {
        asks.actions.push(Action::Page(Ask::SampleKit(track)));
    }
}

/// Rows [`cuts`] takes.
pub const CUT_ROWS: f32 = 4.0;

/// The rows that cut its recording: how, then more or fewer pieces, and the
/// piece in hand split or joined, then its tuning, level and loop, then the
/// key that writes the pieces on the steps. They wait for the recording's study.
pub fn cuts(ui: &mut Ui, rect: Rect, cuts: &Cuts, cx: &Cx, asks: &mut Asks) {
    let (studies, tokens) = (cx.studies, cx.tokens);
    let hash = &cuts.file.hash;
    if studies.of(hash).is_none() {
        asks.study = Some(hash.clone());
    }
    let study = studies.get(hash);
    let gap = tokens.sizes.space_2;
    let row = |n: f32| {
        let tall = rect.height() / CUT_ROWS;
        Rect::from_min_size(rect.min + vec2(0.0, n * tall), vec2(rect.width(), tall))
    };
    let wide = (rect.width() - 3.0 * gap) / 4.0;
    // Tapping counts from the press, not from when the finger lifts. Red
    // while it takes them.
    let place = row(0.0).with_min_x(rect.right() - wide);
    let id = Id::unique("cut by tapping");
    asks.zones.push((id.value(), place));
    let words = (id, Text::CutTap.name(), Text::CutTapTip.name());
    let look = (study.is_some(), cx.taps.is_some());
    let pressed = actions::sign(ui, place, words, look, tokens);
    crate::asks::near(ui, &pressed);
    if pull::of(ui, &pressed).map_or(pressed.clicked(), |p| p.began) && study.is_some() {
        asks.actions.push(Action::TapCut);
    }
    let mut cut = |starts: Option<Vec<u32>>| {
        let edit = starts.and_then(|starts| cuts.cut(&starts));
        asks.actions.extend(edit.map(Action::Load));
    };

    let now = study.map(|s| cuts.way(s)).filter(|_| cx.taps.is_none());
    let ways = [
        (Way::Whole, Text::CutWhole),
        (Way::Hits, Text::CutHits),
        (Way::Equal, Text::CutEqual),
    ];
    for (n, (way, name)) in ways.into_iter().enumerate() {
        let place = row(0.0).with_max_x(rect.left() + wide);
        let place = place.translate(vec2(n as f32 * (wide + gap), 0.0));
        let words = (Id::unique(("cut way", n)), name.name());
        let pressed = actions::tab(ui, place, words, now == Some(way), tokens);
        crate::asks::near(ui, &pressed);
        if pressed.clicked() && now != Some(way) {
            cut(study.and_then(|s| cuts.first(s, way)));
        }
    }

    let touch = tokens.sizes.touch_min;
    let wide = (rect.width() - 2.0 * touch - 4.0 * gap) / 3.0;
    let mut left = rect.left();
    let mut place = |wide: f32| {
        let place = Rect::from_min_size(pos2(left, row(1.0).top()), vec2(wide, row(1.0).height()));
        left += wide + gap;
        place
    };
    let [fewer, count, more, split, join] = [touch, wide, touch, wide, wide].map(&mut place);
    let other = |more| study.and_then(|s| cuts.other(s, more));
    let keys = [
        (fewer, "\u{2212}", Text::FewerPieces, other(false)),
        (more, "+", Text::MorePieces, other(true)),
        (
            split,
            Text::SplitPiece.name(),
            Text::SplitPieceTip,
            study.and_then(|s| cuts.split(s)),
        ),
        (
            join,
            Text::JoinPiece.name(),
            Text::JoinPieceTip,
            cuts.join(),
        ),
    ];
    for (n, (place, face, name, starts)) in keys.into_iter().enumerate() {
        let words = (Id::unique(("cut again", n)), face, name.name());
        let pressed = actions::sign(ui, place, words, (starts.is_some(), false), tokens);
        crate::asks::near(ui, &pressed);
        if pressed.clicked() {
            cut(starts);
        }
    }
    let count_of = cx.taps.map_or(cuts.pieces.len(), |taps| taps.cuts().len());
    let words = match count_of {
        1 => Text::OnePiece.name().to_owned(),
        n => Text::PiecesOf.with(n),
    };
    let small = font(tokens.styles.ui_13.size);
    let ink = colour(tokens.colours.ink);
    let centre = count.center();
    ui.painter()
        .text(centre, Align2::CENTER_CENTER, &words, small, ink);
    crate::sliders::node(ui, count, "pieces", (Role::Label, &words));

    let (project, focus) = (cx.session.project(), cx.session.selection());
    let bar = focus.pages(project).bar();
    let tempo = project.song(focus.song()).map(|s| s.tempo);
    let steps = study.zip(tempo).map(|(s, t)| Cuts::steps(s, t, bar));
    let wide = (rect.width() - 2.0 * gap) / 3.0;
    let fits = [
        (Text::InTune, Text::InTuneTip, Fit::Tune),
        (Text::Even, Text::EvenTip, Fit::Even),
        (Text::FindLoop, Text::FindLoopTip, Fit::Loop),
    ];
    for (n, (face, name, fit)) in fits.into_iter().enumerate() {
        let edit = study.and_then(|s| cuts.fit(fit, s, studies));
        let edit = edit.filter(|_| cx.taps.is_none());
        let place = row(2.0).with_max_x(rect.left() + wide);
        let place = place.translate(vec2(n as f32 * (wide + gap), 0.0));
        let words = (Id::unique(("fit", n)), face.name(), name.name());
        let look = (edit.is_some(), edit.as_ref().is_some_and(|e| e.1));
        let pressed = actions::switch(ui, place, words, look, tokens);
        crate::asks::near(ui, &pressed);
        if pressed.clicked() {
            asks.actions.extend(edit.map(|(command, on)| match on {
                true => Action::Load(command),
                false => Action::FitSound(command, cuts.before(fit)),
            }));
        }
    }

    let last = row(3.0);
    let place = last.with_min_x(last.center().x + gap / 2.0);
    if cx.taps.is_some() {
        let words = ("taps done", Text::Done.name());
        let pressed = actions::key(ui, place, words, (true, false), tokens);
        crate::asks::near(ui, &pressed);
        if pressed.clicked() {
            asks.actions.push(Action::TapsDone);
        }
        return;
    }
    let words = (
        Id::unique("pieces to steps"),
        Text::ToSteps.name(),
        Text::ToStepsTip.name(),
    );
    let pressed = actions::sign(ui, place, words, (steps.is_some(), false), tokens);
    crate::asks::near(ui, &pressed);
    let Some((study, steps)) = study.zip(steps) else {
        return;
    };
    let long = match steps as usize {
        n if n == bar => Text::OneBar.name().to_owned(),
        n if n % bar == 0 => Text::BarCount.with(n / bar),
        n => Text::StepsLong.with(n),
    };
    let at = last.left_center();
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        &long,
        font(tokens.styles.ui_13.size),
        ink,
    );
    let label = last.with_max_x(place.left() - gap);
    crate::sliders::node(ui, label, "steps the pieces take", (Role::Label, &long));
    if pressed.clicked() {
        let edit = cuts.lay(study, (focus.song(), focus.pattern()), steps);
        asks.actions.extend(edit.map(Action::Load));
    }
}
