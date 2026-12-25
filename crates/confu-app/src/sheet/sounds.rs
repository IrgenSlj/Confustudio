//! The library for a sampler: a key that brings in a file, then the
//! recordings, the newest first, each with its length.

use confu_song::BlockId;
use confu_widgets::strings::Text;
use egui::{Rect, Ui};

use super::{Keys, settings};
use crate::action::{Action, Ask};
use crate::deck::Take;

pub fn show(
    ui: &mut Ui,
    body: Rect,
    library: &[Take],
    sampler: BlockId,
    keys: &Keys<'_>,
    actions: &mut Vec<Action>,
) {
    settings::rows(ui, body, keys, 1 + library.len(), &mut |ui, i, rect| {
        let Some(take) = i.checked_sub(1).map(|i| &library[i]) else {
            if keys.key(ui, rect, Text::OpenFile, None).clicked() {
                actions.push(Action::Page(Ask::Sound(sampler)));
            }
            return;
        };
        let long = take.clock().unwrap_or_default();
        let name = &take.sample.name;
        if keys.named(ui, rect, (name, Some(&long)), None).clicked()
            && let Some(key) = confu_assets::parse_key(&take.sample.hash)
        {
            actions.push(Action::Page(Ask::LoadSound(sampler, key)));
        }
    });
}
