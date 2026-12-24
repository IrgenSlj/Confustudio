//! What the stick's four ways move on a track, and one way's own page: how
//! much, and which of the track's params.

use confu_song::stick::{Push, Stick};
use confu_song::{Command, Track, TrackKind};

use super::settings::{rows as laid, signed, stepped};
use super::*;
use crate::banks::{self, Page};

/// What a way moves its param by when it is first given one, and what a
/// press on the amount's keys adds.
const FIRST: f64 = 0.5;
const STEP: f64 = 0.1;

/// What the interface calls `way`.
pub(super) fn text(way: Way) -> Text {
    match way {
        Way::Up => Text::StickUp,
        Way::Down => Text::StickDown,
        Way::Left => Text::StickLeft,
        Way::Right => Text::StickRight,
    }
}

/// The params the stick may move on `track`: its instrument's, or on a
/// one-drum track that drum's.
fn params(project: &Project, track: &Track) -> Vec<(&'static str, &'static str)> {
    if !matches!(track.kind, TrackKind::Drum { .. }) {
        let params = track.target_descriptor().params.iter();
        return params.map(|p| (p.id, p.name)).collect();
    }
    let sliders = banks::sliders(project, track, Page::Sound);
    (sliders.iter())
        .filter_map(|s| s.target.param())
        .map(|p| (p.descriptor.id, p.descriptor.name))
        .collect()
}

/// How many rows the sheet has.
pub(super) fn rows(project: &Project, track: BlockId, way: Option<Way>) -> usize {
    match (way, banks::track(project, track)) {
        // The amount, then Off and the params, two in a row.
        (Some(_), Some(track)) => 1 + (1 + params(project, track).len()).div_ceil(2),
        // Start over.
        _ => Way::ALL.len() + 1,
    }
}

/// `amount` as a share of a param's range.
fn percent(amount: f64) -> String {
    Text::PercentIs.with(signed((amount * 100.0).round() as f32))
}

/// The four ways as `track` has them now, its own or those it starts with.
fn stick(track: &Track) -> Stick {
    Stick(Way::ALL.map(|way| {
        let (param, amount) = track.pushed(way)?;
        Some(Push {
            param: param.to_owned(),
            amount,
        })
    }))
}

/// The four ways, or `way`'s own page.
pub(super) fn show(
    ui: &mut Ui,
    body: Rect,
    project: &Project,
    (seq, way): (BlockId, Option<Way>),
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    let Some(track) = banks::track(project, seq) else {
        actions.push(Action::Sheet(None));
        return;
    };
    let count = rows(project, seq, way);
    let set = |stick| Action::Edit(Command::SetStick { track: seq, stick });
    let Some(way) = way else {
        let descriptor = track.target_descriptor();
        let named = |id| {
            descriptor
                .param_index(id)
                .map(|i| descriptor.params[i].name)
        };
        laid(ui, body, keys, count, &mut |ui, i, rect| {
            let Some(&way) = Way::ALL.get(i) else {
                if keys.key(ui, rect, Text::StickReset, None).clicked() && track.stick.is_some() {
                    actions.push(set(None));
                }
                return;
            };
            let moves = (track.pushed(way))
                .and_then(|(id, amount)| Some(format!("{} {}", named(id)?, percent(amount))));
            let value = moves.as_deref().unwrap_or(Text::Off.name());
            if keys
                .keyed(ui, rect, (text(way), Some(value)), None)
                .clicked()
            {
                let way = Some(way);
                actions.push(Action::Sheet(Some(Sheet::Stick { track: seq, way })));
            }
        });
        return;
    };
    let params = params(project, track);
    let mut next = stick(track);
    let now = next.0[way as usize].take();
    let mut picked = now.clone();
    laid(ui, body, keys, count, &mut |ui, i, rect| {
        if i == 0 {
            let amount = now.as_ref().map_or(0.0, |push| push.amount);
            let ends = [Text::Less, Text::More];
            let value = (Text::StickAmount, &*percent(amount));
            let by = f64::from(stepped(ui, rect, keys, value, ends));
            if let Some(push) = picked.as_mut().filter(|_| by != 0.0) {
                // Whole tenths, so nothing gathers along the way.
                push.amount = ((amount / STEP).round() + by).clamp(-10.0, 10.0) * STEP;
            }
            return;
        }
        let gap = keys.tokens.sizes.space_3 * keys.point;
        let wide = (rect.width() - gap) / 2.0;
        let left = rect.with_max_x(rect.left() + wide);
        for (at, key) in [left, left.translate(vec2(wide + gap, 0.0))]
            .into_iter()
            .enumerate()
        {
            // Off comes first, then the params.
            let param = match (2 * (i - 1) + at).checked_sub(1) {
                Some(i) => match params.get(i) {
                    Some(&param) => Some(param),
                    None => return,
                },
                None => None,
            };
            let id = param.map(|(id, _)| id);
            let on = now.as_ref().map(|push| &*push.param) == id;
            let name = param.map_or(Text::Off.name(), |(_, name)| name);
            if keys.named(ui, key, (name, None), Some(on)).clicked() && !on {
                picked = id.map(|id| Push {
                    param: id.to_owned(),
                    amount: now.as_ref().map_or(FIRST, |push| push.amount),
                });
            }
        }
    });
    if picked != now {
        next.0[way as usize] = picked;
        actions.push(set(Some(next)));
    }
}
