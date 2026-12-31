//! The echo's keys, on a raised plate over its foot: its mode, and one key a
//! playback head. The last head on stays on.

use confu_modules::echo::HEAD_SETS;
use confu_song::Block;
use confu_widgets::strings::Text;
use egui::accesskit::Role;
use egui::{Align, Id, Pos2, Rect, Ui, vec2};

use super::Face;
use super::key::Key;
use crate::asks::Asks;
use crate::control::Param;
use crate::fittings::{INK, Pen, key, words};
use crate::mode::Cx;

/// The plate: its left, width and height, and its inset.
const PLATE: [f32; 3] = [14.5, 253.5, 58.0];
const INSET: f32 = 10.0;
/// The groups' names: their baseline and type.
const NAMES: [f32; 2] = [14.6, 12.6];
/// The keys' top, height and type, the mode's share of the room, and the
/// gap between the groups.
const KEYS: [f32; 2] = [20.0, 29.0];
const TYPE: f32 = 13.6;
const MODE: f32 = 0.47;
const GAP: f32 = 8.0;

/// Draws the keys of `block`, an echo with the face `face`, `at` its left at
/// their top.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    face: &Face,
    asks: &mut Asks,
) {
    let (project, tokens) = (cx.session.project(), cx.tokens);
    let of = |id| Some(Param::of(project, block.id, id)?.within(cx.scene));
    let (Some(mode), Some(heads)) = (of("mode"), of("heads")) else {
        return;
    };
    let plate = Rect::from_min_size(at + vec2(PLATE[0], 0.0) * u, vec2(PLATE[1], PLATE[2]) * u);
    if !plate.intersects(clip) {
        return;
    }
    let painter = ui.painter_at(clip);
    let pen = Pen {
        painter: &painter,
        u,
    };
    pen.raised(plate);

    let picked = asks.curves.value(&mode, project).round() as usize;
    let set =
        HEAD_SETS[(asks.curves.value(&heads, project).round() as usize).min(HEAD_SETS.len() - 1)];
    let modes = (mode.descriptor.labels.iter().enumerate()).map(|(n, words)| Key {
        words: (*words).to_owned(),
        label: (*words).to_owned(),
        on: n == picked,
        edit: (n != picked || mode.in_scene(project)).then(|| mode.press(project, n as f64)),
    });
    let playing = (0..3).map(|head| {
        let next = set ^ (1 << head);
        Key {
            words: format!("{}", head + 1),
            label: Text::Head.with(head + 1),
            on: set & (1 << head) != 0,
            edit: (HEAD_SETS.iter().position(|&s| s == next)).map(|n| heads.set(n as f64)),
        }
    });
    let groups = [
        (
            (Role::RadioGroup, egui::Role::RadioButton),
            (mode.descriptor.name, Text::ModeOf.with(name)),
            modes.collect::<Vec<_>>(),
        ),
        (
            (Role::Group, egui::Role::CheckBox),
            (Text::Heads.name(), Text::HeadsOf.with(name)),
            playing.collect(),
        ),
    ];
    let room = PLATE[1] - 2.0 * INSET;
    let spans = [[0.0, room * MODE], [room * MODE + GAP, room]];
    let spot = |x: f32, y: f32| plate.min + vec2(INSET + x, y) * u;
    for (n, (((group, role), (title, label), keys), [from, to])) in
        groups.into_iter().zip(spans).enumerate()
    {
        let row = Rect::from_min_max(spot(from, KEYS[0]), spot(to, KEYS[0] + KEYS[1]));
        let shown = row.intersect(clip);
        if !shown.is_positive() {
            continue;
        }
        crate::sliders::node(ui, shown, &label, (group, &label));
        let title = (title, words(NAMES[1] * u));
        pen.say(spot(from, NAMES[0]), Align::Min, title, INK);
        key::bed(pen, row);
        let wide = vec2(row.width() / keys.len() as f32, 0.0);
        let first = Rect::from_min_size(row.min, vec2(wide.x, row.height()));
        for (k, key) in (0u8..).zip(keys) {
            let rect = first.translate(wide * f32::from(k));
            let id = Id::unique(("echo key", block.id, n, usize::from(k)));
            let look = ((face.keys(), INK), TYPE, tokens);
            key.show(ui, (rect, u, clip), 0.0, (id, role), look, asks);
        }
    }
}
