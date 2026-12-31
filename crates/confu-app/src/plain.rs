//! An instrument without a face of its own: its sound in sections, four
//! knobs to a row, as the first version laid its panel. A drum shows its
//! source; a melodic instrument its source, filter and amp envelope, with
//! Glide among the source's knobs and the level closing the envelope.

use confu_modules::kit;
use confu_song::{BlockId, Project, Track, TrackKind};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, Color32, Id, Painter, Pos2, Rect, Stroke, Ui, pos2, vec2};

use crate::asks::Asks;
use crate::banks::{self, Page};
use crate::caps::Place;
use crate::control::{Param, Target};
use crate::fittings::knob::{self, Cap, Look, Make};
use crate::fittings::{self, Name};
use crate::order;
use crate::room::INSIDE;

/// Knobs to a row.
const ROW: usize = 4;
/// How wide the panel is that the sizes below are for, in points: the
/// one on the bench. A phone's drawer has more points across, each of them
/// smaller, and everything grows with it.
const WIDE: f32 = INSIDE - 24.0;
/// A knob's share of its column.
const KNOB: f32 = 0.96;
/// The heading's height, a row's legend under its knobs, the gap between
/// rows and between sections.
const HEAD: f32 = 20.0;
/// The machine's name over the sections.
const TITLE: f32 = 24.0;
const LEGEND: f32 = 26.0;
const ROW_GAP: f32 = 10.0;
const GAP: f32 = 12.0;
/// The heading's type.
const HEAD_TYPE: f32 = 11.0;
/// A knob's cap, inset a sixth of the knob each side.
const CAP: f32 = 1.0 - 2.0 * 0.17;

/// One section: its name, its heading and its knobs, in order.
#[derive(Clone, Debug)]
pub struct Section {
    /// What the settings call it.
    pub id: &'static str,
    /// What a screen reader calls it.
    pub name: Text,
    /// What its heading reads.
    pub heading: Text,
    /// The drum of a kit it is, whose name heads it. Its knobs' legends
    /// then leave that name out.
    pub drum: Option<&'static str>,
    /// Whether its legends give their values too, as numbers to look up.
    pub told: bool,
    /// Its knobs.
    pub knobs: Vec<Param>,
}

impl Section {
    /// What its heading reads: a drum of a kit by its own name.
    pub fn head(&self) -> &'static str {
        self.drum.unwrap_or(self.heading.name())
    }

    /// The legend of its knob on `param`.
    pub fn legend(&self, project: &Project, param: &Param) -> String {
        let name = param.descriptor.name;
        if self.told {
            let value = Target::Param(*param).value(project);
            return format!("{name} {}", param.reads(value));
        }
        let last = self.drum.and_then(|_| name.rsplit(' ').next());
        last.unwrap_or(name).to_owned()
    }
}

/// `track`'s sections, in the first version's order.
pub fn sections(project: &Project, track: &Track) -> Vec<Section> {
    let page = |page| -> Vec<Param> {
        (banks::sliders(project, track, page).into_iter())
            .filter_map(|s| s.target.param().copied())
            .collect()
    };
    let source = page(Page::Sound);
    let section = |(id, name, heading), knobs: Vec<Param>| {
        (!knobs.is_empty()).then_some(Section {
            id,
            name,
            heading,
            drum: None,
            told: false,
            knobs,
        })
    };
    let module = project
        .topology()
        .voice(track.target)
        .map(|v| v.instrument.module);
    if module == Some("confu.midi_out") {
        return gear(project, track.target);
    }
    let drum = !matches!(track.kind, TrackKind::Melodic { .. });
    let heading = match module {
        Some("confu.sampler") => Text::Sample,
        _ if drum => Text::DrumVoice,
        _ => Text::Oscillator,
    };
    let named = ("source", Text::SoundSource, heading);
    if drum {
        let of = match (module, &track.kind) {
            (Some("confu.kit"), TrackKind::Drum { note }) => kit::PADS.get(*note as usize),
            _ => None,
        };
        let mut only = section(named, source);
        if let Some(section) = &mut only {
            section.drum = of.map(|pad| pad.name);
        }
        return only.into_iter().collect();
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
            ("filter", Text::FilterSection, Text::FilterSection),
            page(Page::Filter),
        ),
        section(("amp", Text::AmpEnvelope, Text::AmpEnvelope), amp),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The sections of a MIDI out: where it sends, the controls of the gear
/// there and their numbers.
fn gear(project: &Project, block: BlockId) -> Vec<Section> {
    let section = |id, name, knobs: &[&str]| Section {
        id,
        name,
        heading: name,
        drum: None,
        told: id != "controls",
        knobs: (knobs.iter())
            .filter_map(|id| Param::of(project, block, id))
            .collect(),
    };
    vec![
        section("to", Text::Midi, &["port", "channel"]),
        section("controls", Text::BankControls, &["a", "b", "c", "d"]),
        section(
            "numbers",
            Text::ControlNumbers,
            &["a_number", "b_number", "c_number", "d_number"],
        ),
    ]
}

/// A panel's points a unit, a knob's side and a row's height in it, where
/// it is `width` points wide.
fn measure(width: f32) -> (f32, f32, f32) {
    let u = width / WIDE;
    let side = width / ROW as f32 * KNOB;
    (u, side, side + LEGEND * u)
}

/// How tall the machine's name and `sections` stand in a panel `width`
/// points wide.
pub fn height(sections: &[Section], width: f32) -> f32 {
    let (u, _, row) = measure(width);
    TITLE * u
        + (sections.iter())
            .map(|s| (HEAD + GAP) * u + s.knobs.len().div_ceil(ROW) as f32 * (row + ROW_GAP * u))
            .sum::<f32>()
}

/// Draws the machine's name, then `sections`, from `at` across `width`
/// points, within `clip`: the sections' ids in their new order, when the
/// player moved one by its grip.
pub fn show(
    ui: &mut Ui,
    (at, width, clip): (egui::Pos2, f32, Rect),
    (project, machine, sections): (&Project, &str, &[Section]),
    tokens: &Tokens,
    asks: &mut Asks,
) -> Option<Vec<String>> {
    let c = &tokens.colours;
    let ink = colour(c.ink);
    let look = Look {
        cap: Cap {
            make: Make::Plain(CAP),
            fill: colour(c.grey_300),
            ink,
            place: Place::Instruments,
        },
        ink,
        light: ink,
    };
    let painter = ui.painter_at(clip);
    let (u, side, row) = measure(width);
    let head_tall = HEAD * u;
    let column = width / ROW as f32;
    let all = Rect::from_min_size(at, vec2(width, height(sections, width)));
    crate::node::node(ui, all.intersect(clip), machine, (Role::Group, machine));
    let font = fittings::words(tokens.styles.ui_13.size);
    let title = pos2(at.x, at.y + TITLE / 2.0 * u);
    painter.text(title, Align2::LEFT_CENTER, machine, font, ink);
    let mut top = at.y + TITLE * u;
    let frames: Vec<Rect> = (sections.iter())
        .map(|section| {
            let rows = section.knobs.len().div_ceil(ROW) as f32;
            let tall = head_tall + rows * (row + ROW_GAP * u);
            let frame = Rect::from_min_size(pos2(at.x, top), vec2(width, tall));
            top += tall + GAP * u;
            frame
        })
        .collect();
    let mut moved = None;
    for (index, (section, &frame)) in sections.iter().zip(&frames).enumerate() {
        let top = frame.top();
        if clip.intersects(frame) {
            let name = section.name.name();
            let head = pos2(at.x, top + head_tall / 2.0);
            let grip = Rect::from_min_size(
                pos2(frame.right() - head_tall, top),
                vec2(head_tall, head_tall),
            );
            let end = if sections.len() > 1 {
                grip.left() - 4.0 * u
            } else {
                frame.right()
            };
            heading(&painter, section.head(), (head, end, u), ink);
            if sections.len() > 1 {
                let heading = section.heading.name();
                let label = Text::MoveSection.with(heading);
                let at = (section.id, index, &frames[..]);
                if let Some(to) = order::grip(ui, (grip, clip), at, (&label, colour(c.ink)), tokens)
                {
                    let ids: Vec<&str> = sections.iter().map(|s| s.id).collect();
                    moved = Some(order::moved(&ids, index, to));
                }
            }
            crate::node::node(ui, frame.intersect(clip), name, (Role::Group, name));
            for (i, &param) in section.knobs.iter().enumerate() {
                let x = at.x + (i % ROW) as f32 * column + (column - side) / 2.0;
                let y = top + head_tall + (i / ROW) as f32 * (row + ROW_GAP * u);
                let body = Rect::from_min_size(pos2(x, y), vec2(side, side));
                if clip.intersects(body.expand(LEGEND * u)) {
                    let id = Id::unique(("knob", param.block, param.descriptor.name));
                    let legend = section.legend(project, &param);
                    let name = Name::new(&legend, None, 1.0);
                    let what = (project, param, Some(&name));
                    knob::turn(ui, (id, body, clip, u), what, (&look, tokens), asks);
                }
            }
        }
    }
    moved
}

/// The heading `words` from `at`, middle left, with a rule on to `end`, `u`
/// points a unit.
pub(crate) fn heading(
    painter: &Painter,
    words: &str,
    (at, end, u): (Pos2, f32, f32),
    ink: Color32,
) {
    let font = fittings::words(HEAD_TYPE * u);
    let galley = painter.layout_no_wrap(words.to_uppercase(), font, ink);
    let rule = at.x + galley.size().x + 8.0 * u;
    painter.galley(at - vec2(0.0, galley.size().y / 2.0), galley, ink);
    if rule < end {
        let stroke = Stroke::new(u, ink.gamma_multiply(0.4));
        painter.line_segment([pos2(rule, at.y), pos2(end, at.y)], stroke);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;
    use crate::instrument::Instrument;
    use crate::mode::tests::Harness;
    use crate::settings::Settings;
    use confu_session::{Actor, Select};
    use confu_song::{Command, TopologyEdit};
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
        let [Action::Turn { command, .. }] = &actions[..] else {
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

    /// A knob shows its name, and its value in that place while a pointer
    /// is over it or a finger holds it.
    #[test]
    fn a_knob_in_use_reads_its_value_in_place_of_its_name() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        focus(&mut h, "Lead");
        h.frame_in(&mut panel, TALL, Vec::new());
        let glide = h.node("Glide");
        let node = (h.nodes.iter().find(|(id, _)| *id == glide)).map(|(_, n)| n.clone());
        let node = node.expect("the knob");
        let value = node.value().expect("a value").to_owned();
        let count = |h: &Harness, word: &str| h.words.iter().filter(|w| *w == word).count();
        let (names, values) = (count(&h, "Glide"), count(&h, &value));
        assert_eq!(names, 1);
        let reads = |h: &Harness| (count(h, "Glide"), count(h, &value));
        let b = node.bounds().expect("bounds");
        let over = pos2((b.x0 + b.x1) as f32 / 2.0, (b.y0 + b.y1) as f32 / 2.0);
        h.frame_in(&mut panel, TALL, vec![Event::PointerMoved(over)]);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(reads(&h), (0, values + 1), "under a pointer");
        h.frame_in(&mut panel, TALL, vec![Event::PointerGone]);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(reads(&h), (1, values), "let go");
        h.held = vec![glide.0];
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(reads(&h), (0, values + 1), "in a finger's hold");
    }

    /// The 16 drums' panel is headed by the drum in hand, and its knobs
    /// leave the drum's name out: four long names in a row would not fit.
    #[test]
    fn a_kits_panel_is_headed_by_its_drum() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        focus(&mut h, "Lead");
        let track = h.session.selection().track().expect("a track");
        let kind = TrackKind::Kit;
        let kit = Command::Topology(TopologyEdit::ReplaceTrackMachine { track, kind });
        (h.session.apply(Actor::User, None, kit, 0.0)).expect("a kit");
        h.frame_in(&mut panel, TALL, Vec::new());
        let has = |word: &str| h.words.iter().any(|w| w == word);
        assert!(has("DEEP KICK") && !has("DRUM VOICE"));
        assert!(has("Tune") && !has("Deep Kick Tune"));
        assert!(h.find("Deep Kick Tune", Role::Slider).is_some());
    }

    /// A press of `key` with `modifiers`.
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// The grips drawn, top to bottom.
    fn grips(h: &Harness) -> Vec<String> {
        (h.buttons().into_iter())
            .filter(|b| b.starts_with("Move the "))
            .collect()
    }

    /// The settings the frame's actions ask for, taken as the app takes them.
    fn settle(h: &mut Harness, actions: &[Action]) {
        let [Action::Settings(settings)] = actions else {
            panic!("asked {actions:?}");
        };
        h.settings = settings.clone();
    }

    #[test]
    fn instruments_synth_panel_sections_reorder_their_grips() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        focus(&mut h, "Lead");
        h.frame_in(&mut panel, TALL, Vec::new());
        let grip = |name: &str| Text::MoveSection.with(name);
        let [source, filter, amp] = ["Oscillator", "Filter", "Amp envelope"].map(grip);
        assert_eq!(grips(&h), [source.as_str(), &filter, &amp]);
        // Alt and an arrow move the focused section; it keeps the focus.
        let on = |node| {
            Event::AccessKitActionRequest(ActionRequest {
                action: accesskit::Action::Focus,
                target_tree: TreeId::ROOT,
                target_node: node,
                data: None,
            })
        };
        h.frame_in(&mut panel, TALL, vec![on(h.node(&amp))]);
        let actions = h.frame_in(&mut panel, TALL, vec![key(Key::ArrowUp, Modifiers::ALT)]);
        settle(&mut h, &actions);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(grips(&h), [source.as_str(), &amp, &filter]);
        let actions = h.frame_in(&mut panel, TALL, vec![key(Key::ArrowUp, Modifiers::ALT)]);
        settle(&mut h, &actions);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(grips(&h), [amp.as_str(), &source, &filter]);
        // The arrows alone and the ends move nothing.
        let actions = h.frame_in(&mut panel, TALL, vec![key(Key::ArrowUp, Modifiers::ALT)]);
        assert!(actions.is_empty(), "the top stays: {actions:?}");
        // A drag drops the section on the one under the pointer.
        let bounds = |h: &Harness, name: &str| {
            let b = h
                .find(name, Role::Button)
                .and_then(|n| n.bounds())
                .expect("drawn");
            pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
        };
        let (from, to) = (bounds(&h, &filter), bounds(&h, &amp) + vec2(0.0, 10.0));
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.frame_in(
            &mut panel,
            TALL,
            vec![Event::PointerMoved(from), press(from, true)],
        );
        for y in [from.y - 40.0, from.y - 120.0, to.y] {
            h.frame_in(&mut panel, TALL, vec![Event::PointerMoved(pos2(from.x, y))]);
        }
        let actions = h.frame_in(&mut panel, TALL, vec![press(pos2(from.x, to.y), false)]);
        settle(&mut h, &actions);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(grips(&h), [filter.as_str(), &amp, &source]);
        // The order outlives a reload; a drum's one section has no grip.
        let kept = Settings::read(&h.settings.write());
        assert_eq!(kept, h.settings);
        assert_eq!(kept.order("confu.synth"), ["filter", "amp", "source"]);
        focus(&mut h, "Kick");
        h.frame_in(&mut panel, TALL, Vec::new());
        assert!(h.find(Text::SoundSource.name(), Role::Group).is_some());
        assert!(grips(&h).is_empty(), "one section, no grip");
        focus(&mut h, "Lead");
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(grips(&h), [filter.as_str(), &amp, &source]);
    }
}
