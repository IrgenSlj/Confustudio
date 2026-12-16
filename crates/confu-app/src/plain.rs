//! An instrument without a face of its own: its sound in sections, four
//! knobs to a row, as the first version laid its panel. A drum shows its
//! source; a melodic instrument its source, filter and amp envelope, with
//! Glide among the source's knobs and the level closing the envelope.

use confu_song::{Project, Track, TrackKind};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, Rect, Stroke, Ui, pos2, vec2};

use crate::banks::{self, Page};
use crate::control::Param;
use crate::pedal::{self, Cap};
use crate::view::Asks;

/// Knobs to a row.
const ROW: usize = 4;
/// A knob's share of its column, and its widest, in points.
const KNOB: f32 = 0.96;
const KNOB_MOST: f32 = 96.0;
/// The heading's height, a row's legend under its knobs, the gap between
/// rows and between sections, in points.
const HEAD: f32 = 20.0;
/// The machine's name over the sections, in points.
const TITLE: f32 = 24.0;
const LEGEND: f32 = 26.0;
const ROW_GAP: f32 = 10.0;
const GAP: f32 = 12.0;
/// The heading's type, in points.
const HEAD_TYPE: f32 = 11.0;
/// A knob's cap, inset a sixth of the knob each side.
const CAP: f32 = 1.0 - 2.0 * 0.17;

/// One section: its name, its heading and its knobs, in order.
#[derive(Clone, Debug)]
pub struct Section {
    /// What a screen reader calls it.
    pub name: Text,
    /// What its heading reads.
    pub heading: Text,
    /// Its knobs.
    pub knobs: Vec<Param>,
}

/// `track`'s sections, in the first version's order.
pub fn sections(project: &Project, track: &Track) -> Vec<Section> {
    let page = |page| -> Vec<Param> {
        (banks::sliders(project, track, page).into_iter())
            .filter_map(|s| s.target.param().copied())
            .collect()
    };
    let source = page(Page::Sound);
    let section = |(name, heading), knobs: Vec<Param>| {
        (!knobs.is_empty()).then_some(Section {
            name,
            heading,
            knobs,
        })
    };
    let module = project
        .topology()
        .voice(track.target)
        .map(|v| v.instrument.module);
    let drum = matches!(track.kind, TrackKind::Drum { .. });
    let heading = match module {
        Some("confu.sampler") => Text::Sample,
        _ if drum => Text::DrumVoice,
        _ => Text::Oscillator,
    };
    let named = (Text::SoundSource, heading);
    if drum {
        return section(named, source).into_iter().collect();
    }
    let level = |p: &Param| p.descriptor.id == "level";
    let amp = page(Page::Amp);
    // Glide plays with the source's pitch; the level closes the envelope.
    let glide = Param::of(project, track.target, "glide");
    let (mut source, amp) = if amp.is_empty() {
        (source, amp)
    } else {
        let volume = source.iter().chain(&amp).copied().find(level);
        let mut amp: Vec<Param> = amp.into_iter().filter(|p| !level(p)).collect();
        amp.extend(volume);
        (source.into_iter().filter(|p| !level(p)).collect(), amp)
    };
    source.extend(glide);
    [
        section(named, source),
        section(
            (Text::FilterSection, Text::FilterSection),
            page(Page::Filter),
        ),
        section((Text::AmpEnvelope, Text::AmpEnvelope), amp),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A knob's side and a row's height, in a panel `width` points wide.
fn knob(width: f32) -> (f32, f32) {
    let side = (width / ROW as f32 * KNOB).min(KNOB_MOST);
    (side, side + LEGEND)
}

/// How tall the machine's name and `sections` stand in a panel `width`
/// points wide.
pub fn height(sections: &[Section], width: f32) -> f32 {
    let (_, row) = knob(width);
    TITLE
        + (sections.iter())
            .map(|s| HEAD + s.knobs.len().div_ceil(ROW) as f32 * (row + ROW_GAP) + GAP)
            .sum::<f32>()
}

/// Draws the machine's name, then `sections`, from `at` across `width`
/// points, within `clip`.
pub fn show(
    ui: &mut Ui,
    (at, width, clip): (egui::Pos2, f32, Rect),
    (project, machine, sections): (&Project, &str, &[Section]),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    let ink = colour(c.ink);
    let cap = Cap(CAP, colour(c.grey_300));
    let painter = ui.painter_at(clip);
    let (side, row) = knob(width);
    let column = width / ROW as f32;
    let all = Rect::from_min_size(at, vec2(width, height(sections, width)));
    crate::sliders::node(ui, all.intersect(clip), machine, (Role::Group, machine));
    let font = pedal::font(tokens.styles.ui_13.size);
    let title = pos2(at.x, at.y + TITLE / 2.0);
    painter.text(title, Align2::LEFT_CENTER, machine, font, ink);
    let mut top = at.y + TITLE;
    for section in sections {
        let rows = section.knobs.len().div_ceil(ROW) as f32;
        let tall = HEAD + rows * (row + ROW_GAP);
        let frame = Rect::from_min_size(pos2(at.x, top), vec2(width, tall));
        if clip.intersects(frame) {
            let name = section.name.name();
            let head = pos2(at.x, top + HEAD / 2.0);
            let font = pedal::font(HEAD_TYPE);
            let words = section.heading.name().to_uppercase();
            let galley = painter.layout_no_wrap(words, font, ink);
            let rule = head.x + galley.size().x + 8.0;
            painter.galley(pos2(head.x, head.y - galley.size().y / 2.0), galley, ink);
            if rule < frame.right() {
                let stroke = Stroke::new(1.0, ink.gamma_multiply(0.4));
                painter.line_segment([pos2(rule, head.y), pos2(frame.right(), head.y)], stroke);
            }
            crate::sliders::node(ui, frame.intersect(clip), name, (Role::Group, name));
            for (i, &param) in section.knobs.iter().enumerate() {
                let x = at.x + (i % ROW) as f32 * column + (column - side) / 2.0;
                let y = top + HEAD + (i / ROW) as f32 * (row + ROW_GAP);
                let body = Rect::from_min_size(pos2(x, y), vec2(side, side));
                if clip.intersects(body.expand(LEGEND)) {
                    let look = (ink, cap, tokens);
                    pedal::turn(ui, (body, clip, 1.0), (project, param, true), look, asks);
                }
            }
        }
        top += tall + GAP;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    use crate::control::Target;
    use crate::mode::tests::Harness;
    use crate::panel::Instrument;
    use confu_session::{Actor, Select};
    use egui::accesskit::{self, ActionRequest, TreeId};
    use egui::{Event, Key, Modifiers};

    /// The panel's inside, tall enough for every section.
    const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 2000.0));

    /// Puts the track named `name` in focus.
    fn focus(h: &mut Harness, name: &str) {
        let seq = (h.session.project().tracks().iter())
            .find(|t| t.name == name)
            .map(|t| t.seq)
            .unwrap_or_else(|| panic!("no {name}"));
        h.session.select(Select::Track(seq));
    }

    #[test]
    fn instruments_synth_glides_between_notes_when_glide() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        focus(&mut h, "Lead");
        h.frame_in(&mut panel, TALL, Vec::new());
        // The first version's sections, Glide with the source.
        let lead = (h.session.project().tracks().iter()).find(|t| t.name == "Lead");
        let lead = lead.expect("a lead");
        let names: Vec<_> = (sections(h.session.project(), lead).iter())
            .map(|s| {
                (
                    s.name,
                    s.knobs.iter().map(|p| p.descriptor.id).collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(names[0].0, Text::SoundSource);
        assert!(names[0].1.contains(&"glide") && !names[0].1.contains(&"level"));
        assert_eq!(
            names[2],
            (
                Text::AmpEnvelope,
                vec!["attack", "decay", "sustain", "release", "level"]
            )
        );
        for name in [Text::SoundSource, Text::FilterSection, Text::AmpEnvelope] {
            assert!(
                h.find(name.name(), Role::Group).is_some(),
                "{name:?} is drawn"
            );
        }
        // Glide is fine near zero: a page step is a millisecond.
        let glide = h.node("Glide");
        let focus = Event::AccessKitActionRequest(ActionRequest {
            action: accesskit::Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: glide,
            data: None,
        });
        h.frame_in(&mut panel, TALL, vec![focus]);
        let page = Event::Key {
            key: Key::PageUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let actions = h.frame_in(&mut panel, TALL, vec![page]);
        let [Action::Edit(command)] = &actions[..] else {
            panic!("asked {actions:?}");
        };
        (h.session.apply(Actor::User, None, command.clone(), 0.0)).expect("glide goes up");
        let project = h.session.project();
        let lead = (project.tracks().iter())
            .find(|t| t.name == "Lead")
            .expect("a lead");
        let param = Param::of(project, lead.target, "glide").expect("glide");
        let target = Target::Param(param);
        let reads = target.reads(project, target.value(project));
        assert!(target.value(project) > 0.5, "glide is up: {reads}");
        assert!(!reads.starts_with('0'), "reads {reads}");
    }
}
