//! What a track rolls in a pattern: a rhythm to put on its steps, drawn as
//! it would land, and how far the steps vary as they play.

use confu_song::{Command, Deal, Dice, STEPS, Step, TrackKind, Vary, reroll};
use egui::Rangef;

use super::settings::{rows, stepped};
use super::*;
use crate::action::Roll;
use crate::banks;

/// What a press moves an amount by: a tenth of it.
const TENTHS: f64 = 10.0;
/// Between two steps of the drawing, and the least a note is tall, in
/// pixels.
const APART: f32 = 2.0;
const NOTE: f32 = 6.0;

/// The rows of the sheet, from the top.
#[derive(Clone, Copy, PartialEq)]
enum Row {
    Drawing,
    Kinds,
    Hits,
    Turn,
    Put,
    Velocity,
    Timing,
    Length,
    Vary,
}

const ROWS: [Row; 9] = [
    Row::Drawing,
    Row::Kinds,
    Row::Hits,
    Row::Turn,
    Row::Put,
    Row::Velocity,
    Row::Timing,
    Row::Length,
    Row::Vary,
];

/// How many rows the sheet has.
pub(super) const COUNT: usize = ROWS.len();

/// What the sheet opens with: the rhythm `track` was last dealt in the
/// pattern, else one of its own.
pub fn start(dice: Dice, track: BlockId) -> Deal {
    dice.deal.unwrap_or(Deal {
        seed: reroll(track + 1),
        ..Deal::default()
    })
}

/// Shows what `roll` would put on the steps, and how they vary.
pub(super) fn show(
    ui: &mut Ui,
    body: Rect,
    project: &Project,
    roll: Roll,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let sequence = (project.pattern(roll.pattern)).and_then(|p| p.sequence(roll.track));
    let (Some(track), Some(sequence)) = (banks::track(project, roll.track), sequence) else {
        actions.push(Action::Sheet(None));
        return;
    };
    let mut deal = roll.deal;
    let dealt = deal.onto(track, sequence, roll.scale, roll.pad);
    let melodic = matches!(track.kind, TrackKind::Melodic { .. });
    let kept = sequence.dice;
    let mut vary = kept.vary.unwrap_or(Vary {
        velocity: 0.0,
        timing: 0.0,
        length: 0.0,
        seed: deal.seed,
    });
    let length = sequence.length;
    let set = |dice| Command::SetDice {
        track: roll.track,
        pattern: roll.pattern,
        dice,
    };
    rows(ui, body, keys, COUNT, &mut |ui, i, rect| {
        let row = ROWS[i];
        // Each row's keys go by their row: several share a name.
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(i));
        let ends = [Text::Less, Text::More];
        let by = |name: Text, value: &str| {
            let keys = Keys {
                whose: name.name(),
                ..*keys
            };
            stepped(ui, rect, &keys, (name, value), ends)
        };
        let amount = |name: Text, now: &mut f64| {
            let tenths = (*now * TENTHS).round();
            let value = Text::PercentIs.with(format!("{:.0}", tenths * 10.0));
            *now = (tenths + f64::from(by(name, &value))).clamp(0.0, TENTHS) / TENTHS;
        };
        match row {
            Row::Drawing => {
                if let Ok(steps) = &dealt {
                    let shown = &steps[..(length as usize).min(STEPS)];
                    draw(ui, rect, shown, roll.pad, keys);
                }
            }
            Row::Kinds => {
                let [rhythm, notes] = keys.halves(rect);
                let kind = [Text::Even, Text::DiceRandom][usize::from(deal.random)];
                if keys.choice(ui, rhythm, Text::DiceRhythm, kind).clicked() {
                    deal.random = !deal.random;
                }
                let from = [Text::DiceSame, Text::DiceScale][usize::from(deal.notes)];
                if !melodic {
                    keys.later(ui, notes, (Text::DiceNotes, Text::DiceSame));
                } else if keys.choice(ui, notes, Text::DiceNotes, from).clicked() {
                    deal.notes = !deal.notes;
                }
            }
            Row::Hits => {
                let now = deal.hits.min(length);
                let to = now as i32 + by(Text::DiceHits, &now.to_string()) as i32;
                if to != now as i32 {
                    deal.hits = to.clamp(1, length as i32) as u32;
                }
            }
            Row::Turn => {
                let now = deal.turn % length;
                let by = by(Text::DiceTurn, &now.to_string()) as i32;
                if by != 0 {
                    deal.turn = (now as i32 + by).rem_euclid(length as i32) as u32;
                }
            }
            Row::Put => {
                let [again, put] = keys.halves(rect);
                if !(deal.random || (deal.notes && melodic)) {
                    keys.later(ui, again, (Text::DiceRoll, Text::Off));
                } else if keys.key(ui, again, Text::DiceRoll, None).clicked() {
                    deal.seed = reroll(deal.seed);
                }
                if keys.key(ui, put, Text::DicePut, None).clicked() {
                    match &dealt {
                        Ok(steps) => {
                            let dice = Dice {
                                deal: Some(deal),
                                ..kept
                            };
                            let steps = Command::SetSteps {
                                track: roll.track,
                                pattern: roll.pattern,
                                steps: steps.clone(),
                            };
                            let both = vec![steps, set(dice)];
                            actions.push(Action::Edit(Command::Batch(both)));
                        }
                        Err(why) => actions.push(Action::Say(why.clone())),
                    }
                }
            }
            Row::Velocity => amount(Text::DiceVelocity, &mut vary.velocity),
            Row::Timing => amount(Text::DiceTiming, &mut vary.timing),
            Row::Length => amount(Text::DiceLength, &mut vary.length),
            Row::Vary => {
                if kept.vary.is_none() {
                    keys.later(ui, rect, (Text::DiceVary, Text::Off));
                } else if keys.key(ui, rect, Text::DiceVary, None).clicked() {
                    vary.seed = reroll(vary.seed);
                }
            }
        }
    });
    if deal != roll.deal {
        actions.push(Action::Sheet(Some(Sheet::Dice(Roll { deal, ..roll }))));
    }
    let still = vary.velocity == 0.0 && vary.timing == 0.0 && vary.length == 0.0;
    let vary = (!still).then_some(vary);
    if vary != kept.vary {
        actions.push(Action::Edit(set(Dice { vary, ..kept })));
    }
}

/// Draws `steps` over `rect` as they would land, a kit's by `pad` alone:
/// each a mark, as high as its note.
fn draw(ui: &Ui, rect: Rect, steps: &[Option<Step>], pad: Option<i32>, keys: &Keys<'_>) {
    let c = &keys.tokens.colours;
    let px = |v: f32| v * keys.point;
    let on = |step: &Option<Step>| {
        let step = step.as_ref()?;
        match pad {
            Some(pad) => step.pads().contains(&pad).then_some(0),
            None => Some(step.note.unwrap_or(0)),
        }
    };
    let wide = rect.width() / steps.len() as f32;
    let painter = ui.painter();
    let flat = !steps.iter().filter_map(on).any(|note| note != 0);
    for (i, step) in steps.iter().enumerate() {
        let left = rect.left() + i as f32 * wide;
        let across = Rangef::new(left, left + wide - px(APART).min(wide / 3.0));
        let slot = Rect::from_x_y_ranges(across, rect.y_range());
        painter.rect_filled(slot, 0.0, colour(c.ink).gamma_multiply(0.1));
        let Some(note) = on(step) else {
            continue;
        };
        let mark = if flat {
            slot
        } else {
            let room = slot.height() - px(NOTE);
            let up = room * (note as f32 / 12.0).clamp(0.0, 1.0);
            let bottom = slot.bottom() - up;
            slot.with_max_y(bottom).with_min_y(bottom - px(NOTE))
        };
        painter.rect_filled(mark, 0.0, colour(c.accent));
    }
    let count = steps.iter().filter_map(on).count();
    let said = Text::DiceDrawn.with(count);
    let r = ui.interact(rect, ui.make_persistent_id("drawn"), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &said));
}
