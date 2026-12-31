//! Sound presets, as the first version had them: a module's param values
//! under a name, kept in the device's settings and never in a song. A
//! preset names its module, so it loads on any track that plays it, and
//! loading it is one undo step. The bar over the instrument shows the
//! preset the sound matches, or Custom sound; its arrows load the one
//! before or after, and Save keeps the sound under a name. The 16 drums and
//! the Strings come with sounds of ours, before the player's own.

use std::collections::BTreeMap;

use confu_json::Value;
use confu_modules::{kit, strings};
use confu_song::{Block, Command, Project, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{Align2, FontId, Id, Key, Rect, Sense, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::actions::key;
use crate::asks::Asks;
use crate::panel::INSIDE;
use crate::settings::Settings;

/// The most characters a preset's name keeps.
pub const NAME: usize = 40;

/// The arrow keys' and Save's widths, and the gap between keys, in a row
/// [`INSIDE`] wide.
const ARROW: f32 = 40.0;
const SAVE: f32 = 72.0;
const GAP: f32 = 8.0;

/// A module's sound under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    /// The module it is for.
    pub module: String,
    /// The module's descriptor version when it was kept.
    pub version: u16,
    /// Param id → value; a param left out plays its default.
    pub params: BTreeMap<String, f64>,
}

pub(crate) use confu_json::few::keyed;

impl Preset {
    /// The sounds that come with `module`.
    pub fn ours(module: &str) -> Vec<Self> {
        let knob = |(id, value): (&str, f32)| (id.to_owned(), f64::from(value));
        let sound = |name: &str, version, params| Self {
            name: name.to_owned(),
            module: module.to_owned(),
            version,
            params,
        };
        if module == kit::DESCRIPTOR.id {
            let version = kit::DESCRIPTOR.version;
            let kits = kit::KITS.iter();
            kits.map(|k| sound(k.name, version, keyed(k.knobs().map(knob))))
                .collect()
        } else if module == strings::DESCRIPTOR.id {
            let version = strings::DESCRIPTOR.version;
            let sounds = strings::SOUNDS.iter();
            sounds
                .map(|(name, knobs)| sound(name, version, keyed(knobs.iter().copied().map(knob))))
                .collect()
        } else {
            Vec::new()
        }
    }

    /// `block`'s sound in `project` as a preset named `name`; values at
    /// their default are left out, so it follows a later default.
    pub fn capture(project: &Project, block: &Block, name: &str) -> Option<Self> {
        let module = descriptor(block.module)?;
        let params = keyed((module.params.iter()).filter_map(|p| {
            let value = project.param(block.id, p.id)?;
            (value != f64::from(p.default)).then(|| (p.id.to_owned(), value))
        }));
        let name: String = name.trim().chars().take(NAME).collect();
        Some(Self {
            name: if name.is_empty() {
                Text::Untitled.name().to_owned()
            } else {
                name
            },
            module: block.module.to_owned(),
            version: module.version,
            params,
        })
    }

    /// The one undo step that gives `block` this sound: each param that
    /// differs set to the preset's value, in range, or back to its default.
    pub fn load(&self, project: &Project, block: &Block) -> Option<Command> {
        project.dress(block.id, &self.params)
    }

    /// Whether `block` plays this sound now.
    pub fn matches(&self, project: &Project, block: &Block) -> bool {
        self.load(project, block).is_none()
    }

    /// The preset as the settings keep it.
    pub fn value(&self) -> Value {
        let params = (self.params.iter())
            .map(|(id, &v)| (id.clone(), Value::Number(v)))
            .collect();
        Value::Object(vec![
            ("name".into(), Value::String(self.name.clone())),
            ("module".into(), Value::String(self.module.clone())),
            ("version".into(), Value::Number(f64::from(self.version))),
            ("params".into(), Value::Object(params)),
        ])
    }

    /// The preset `value` keeps, when it is whole and its module is known.
    /// Params the module no longer has are dropped.
    pub fn read(value: &Value) -> Option<Self> {
        let module = descriptor(value.get("module")?.as_str()?)?;
        let name: String = value.get("name")?.as_str()?.chars().take(NAME).collect();
        let version =
            (value.get("version").and_then(Value::as_f64)).map_or(module.version, |v| v as u16);
        let params = keyed(
            (value.get("params")?.as_object()?.iter())
                .filter(|(id, _)| module.params.iter().any(|p| p.id == id))
                .filter_map(|(id, v)| Some((id.clone(), v.as_f64()?))),
        );
        Some(Self {
            name,
            module: module.id.to_owned(),
            version,
            params,
        })
    }
}

/// The sounds there are for an instrument, ours and then the player's, and
/// the one it plays.
pub(crate) struct Sounds {
    all: Vec<Preset>,
    at: Option<usize>,
}

impl Sounds {
    /// Those of `block`.
    pub fn of(project: &Project, block: &Block, settings: &Settings) -> Self {
        let mine = || (settings.presets.iter()).filter(|p| p.module == block.module);
        let mut all = Preset::ours(block.module);
        // One the player kept under the same name stands in its place.
        all.retain(|p| !mine().any(|kept| kept.name == p.name));
        all.extend(mine().cloned());
        let at = all.iter().position(|p| p.matches(project, block));
        Self { all, at }
    }

    /// Whether there are any.
    pub fn any(&self) -> bool {
        !self.all.is_empty()
    }

    /// The name of the one it plays, or that it is the player's own.
    pub fn name(&self) -> &str {
        self.at
            .map_or(Text::CustomSound.name(), |i| self.all[i].name.as_str())
    }

    /// Loads the one `by` places on, round the list, on `block`.
    pub fn step(&self, project: &Project, block: &Block, by: isize) -> Option<Action> {
        let count = self.all.len().cast_signed();
        if count == 0 {
            return None;
        }
        let to = match self.at {
            Some(i) => (i.cast_signed() + by).rem_euclid(count),
            None if by < 0 => count - 1,
            None => 0,
        };
        let load = self.all[to.cast_unsigned()].load(project, block)?;
        Some(Action::Load(load))
    }
}

/// Keeps `block`'s sound under `name`, in place of one that has it.
pub(crate) fn keep(
    project: &Project,
    block: &Block,
    name: &str,
    settings: &Settings,
) -> Option<Action> {
    let preset = Preset::capture(project, block, name)?;
    let mut settings = settings.clone();
    let same = |p: &Preset| p.module == preset.module && p.name == preset.name;
    match settings.presets.iter_mut().find(|p| same(p)) {
        Some(kept) => *kept = preset,
        None => settings.presets.push(preset),
    }
    Some(Action::Settings(settings))
}

/// The preset bar, and what it holds between frames.
#[derive(Default)]
pub struct Bar {
    /// The name being typed for a new preset, and the block it is for.
    naming: Option<(confu_song::BlockId, String)>,
}

impl Bar {
    /// Whether Escape is the bar's own: a name being typed.
    pub fn hold_escape(&self) -> bool {
        self.naming.is_some()
    }

    /// Escape: stops naming. Whether it did.
    pub fn escape(&mut self) -> bool {
        self.naming.take().is_some()
    }

    /// The bar for `block`, which `track` names, in `row`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        (project, block, track): (&Project, &Block, &str),
        (settings, tokens): (&Settings, &Tokens),
        asks: &mut Asks,
    ) {
        let group = Text::SoundPresets.with(track);
        crate::sliders::node(ui, row, "sound presets", (Role::Group, &group));
        if self.naming.as_ref().is_some_and(|(id, _)| *id != block.id) {
            self.naming = None;
        }
        if self.naming.is_some() {
            self.name(ui, row, (project, block, track), (settings, tokens), asks);
            return;
        }
        let sounds = Sounds::of(project, block, settings);
        let u = row.width() / INSIDE;
        let left =
            |x: f32, width: f32| Rect::from_min_size(pos2(x, row.top()), vec2(width, row.height()));
        let save = left(row.right() - SAVE * u, SAVE * u);
        let back = left(row.left(), ARROW * u);
        let next = left(save.left() - (GAP + ARROW) * u, ARROW * u);
        let screen = Rect::from_min_max(
            pos2(back.right() + GAP * u, row.top()),
            pos2(next.left() - GAP * u, row.bottom()),
        );
        let any = sounds.any();
        let mut pick = None;
        let words = [
            (
                back,
                "previous preset",
                Text::PreviousPreset.with(track),
                "‹",
                -1,
            ),
            (next, "next preset", Text::NextPreset.with(track), "›", 1),
        ];
        for (rect, id, label, glyph, by) in words {
            let r = key(ui, rect, (id, glyph), (any, false), tokens);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, any, &label));
            if any && r.clicked() {
                pick = Some(by);
            }
        }
        let shown = sounds.name();
        let r = small_screen(ui, screen, ("preset screen", shown), tokens);
        r.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::ComboBox, true, Text::SoundPreset.with(track));
            info.current_text_value = Some(shown.to_owned());
            info
        });
        if r.has_focus() {
            let (up, down) =
                ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
            if up || down {
                pick = Some(if up { -1 } else { 1 });
            }
        }
        asks.actions
            .extend(pick.and_then(|by| sounds.step(project, block, by)));
        let r = key(
            ui,
            save,
            ("save preset", Text::KeepPreset.name()),
            (true, false),
            tokens,
        );
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, Text::SavePreset.with(track)));
        if r.clicked() {
            self.naming = Some((block.id, String::new()));
            ui.memory_mut(|m| m.request_focus(Id::unique("preset name")));
        }
    }

    /// The name field and its Save and Cancel: Enter or Save keeps the
    /// sound under the name, replacing a preset of the same name.
    fn name(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        (project, block, track): (&Project, &Block, &str),
        (settings, tokens): (&Settings, &Tokens),
        asks: &mut Asks,
    ) {
        let Some((_, draft)) = self.naming.as_mut() else {
            return;
        };
        let c = &tokens.colours;
        let u = row.width() / INSIDE;
        let left =
            |x: f32, width: f32| Rect::from_min_size(pos2(x, row.top()), vec2(width, row.height()));
        let cancel = left(row.right() - SAVE * u, SAVE * u);
        let save = left(cancel.left() - (GAP + SAVE) * u, SAVE * u);
        let field = Rect::from_min_max(row.min, pos2(save.left() - GAP * u, row.bottom()));
        let edit = TextEdit::singleline(draft)
            .id(Id::unique("preset name"))
            .char_limit(NAME)
            .font(FontId::proportional(tokens.styles.ui_13.size))
            .text_color(colour(c.ink))
            .align(Align2::LEFT_CENTER);
        let r = crate::actions::field(ui, field, edit, tokens);
        let label = Text::PresetName.with(track);
        ui.ctx()
            .accesskit_node_builder(r.id, |node| node.set_label(label.as_str()));
        let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let saved = key(
            ui,
            save,
            ("keep preset", Text::KeepPreset.name()),
            (true, false),
            tokens,
        )
        .clicked();
        let cancelled = key(
            ui,
            cancel,
            ("cancel preset", Text::Cancel.name()),
            (true, false),
            tokens,
        )
        .clicked();
        if cancelled {
            self.naming = None;
        } else if entered || saved {
            asks.actions.extend(keep(project, block, draft, settings));
            self.naming = None;
        }
    }
}

/// A name as a small screen shows it: focusable, not a control.
pub(crate) fn small_screen(
    ui: &Ui,
    rect: Rect,
    (salt, shown): (&str, &str),
    tokens: &Tokens,
) -> egui::Response {
    let c = &tokens.colours;
    let r = ui.interact(rect, Id::unique(salt), Sense::focusable_noninteractive());
    let painter = ui.painter();
    painter.rect_filled(rect, tokens.sizes.radius_sm, colour(c.screen));
    let font = FontId::monospace(tokens.styles.ui_13.size);
    let text = painter.layout_no_wrap(shown.to_owned(), font, colour(c.screen_ink));
    let clip = ui.painter_at(rect.shrink(tokens.sizes.space_2));
    let at = Align2::LEFT_CENTER
        .align_size_within_rect(text.size(), rect.shrink2(vec2(tokens.sizes.space_3, 0.0)));
    clip.galley(at.min, text, colour(c.screen_ink));
    crate::fittings::knob::ring(ui, &r, tokens);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use crate::panel::Instrument;
    use confu_session::{Actor, Select};
    use confu_song::TopologyEdit;
    use egui::Event;

    /// The panel's inside.
    const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 2000.0));

    /// The sounds listed here are those the control protocol gives by name.
    /// One list for both would cost the page 358 bytes.
    #[test]
    fn our_sounds_are_the_ones_agents_find() {
        for module in confu_modules::REGISTRY {
            let ours: Vec<_> = (Preset::ours(module.id).into_iter())
                .map(|p| (p.name, p.params))
                .collect();
            let knob = |(id, value): (&str, f32)| (id.to_owned(), f64::from(value));
            let theirs: Vec<_> = (confu_modules::sounds(module.id).into_iter())
                .map(|(name, knobs)| (name.to_owned(), keyed(knobs.into_iter().map(knob))))
                .collect();
            assert_eq!(ours, theirs, "{}", module.id);
        }
    }

    /// The Bass's instrument, with the Bass in focus.
    fn bass(h: &mut Harness) -> Block {
        let project = h.session.project();
        let track = (project.tracks().iter()).find(|t| t.name == "Bass");
        let track = track.expect("a bass");
        let block = (project.topology().voice(track.target)).expect("a voice");
        let block = block.instrument;
        let seq = track.seq;
        h.session.select(Select::Track(seq));
        block
    }

    /// Sets `block`'s cutoff to `value`.
    fn cutoff(h: &mut Harness, block: &Block, value: f64) {
        let edit = Command::SetParam {
            block: block.id,
            id: "cutoff".into(),
            value: Some(value),
        };
        (h.session.apply(Actor::User, None, edit, 0.0)).expect("the cutoff moves");
    }

    /// What the preset screen shows.
    fn shown(h: &Harness) -> String {
        let node = h.find(&Text::SoundPreset.with("Bass"), Role::ComboBox);
        let node = node.expect("the preset screen");
        node.value().expect("a value").to_owned()
    }

    /// The 16 drums come with kits: the arrow goes through them, and one
    /// kept under a kit's name stands in its place.
    #[test]
    fn a_kit_track_comes_with_kits() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        let block = bass(&mut h);
        let track = h.session.selection().track().expect("a track");
        let kind = confu_song::TrackKind::Kit;
        let edit = Command::Topology(TopologyEdit::ReplaceTrackMachine { track, kind });
        (h.session.apply(Actor::User, None, edit, 0.0)).expect("a kit");
        h.frame_in(&mut panel, TALL, Vec::new());
        let mut seen = vec![shown(&h)];
        for _ in 0..kit::KITS.len() {
            h.frame_in(&mut panel, TALL, Vec::new());
            let next = h.click(&Text::NextPreset.with("Bass"));
            let actions = h.frame_in(&mut panel, TALL, next);
            let [Action::Load(load)] = &actions[..] else {
                panic!("asked {actions:?}");
            };
            (h.session.apply(Actor::User, None, load.clone(), 0.0)).expect("a kit loads");
            h.frame_in(&mut panel, TALL, Vec::new());
            seen.push(shown(&h));
        }
        let names = kit::KITS.map(|k| k.name);
        assert_eq!(seen[..names.len()], names);
        assert_eq!(seen[names.len()], names[0], "round again");
        let project = h.session.project();
        let voice = project.topology().voice(block.id).expect("a voice");
        let last = names[names.len() - 1];
        let mut own = Preset::capture(project, &voice.instrument, last).expect("a sound");
        own.params = [("deep_tune".to_owned(), 71.0)].into();
        h.settings.presets.push(own);
        h.frame_in(&mut panel, TALL, Vec::new());
        let back = h.click(&Text::PreviousPreset.with("Bass"));
        let actions = h.frame_in(&mut panel, TALL, back);
        let [Action::Load(load)] = &actions[..] else {
            panic!("asked {actions:?}");
        };
        (h.session.apply(Actor::User, None, load.clone(), 0.0)).expect("it loads");
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(shown(&h), last);
        assert_eq!(h.session.project().param(block.id, "deep_tune"), Some(71.0));
    }

    #[test]
    fn instruments_saves_sound_preset_loads_back_one() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        let block = bass(&mut h);
        let module = descriptor(block.module).expect("a module");
        let range = module.params.iter().find(|p| p.id == "cutoff");
        let range = range.expect("a cutoff");
        let (low, high) = (f64::from(range.min), f64::from(range.max));
        cutoff(&mut h, &block, high);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert!(
            h.find(&Text::SoundPresets.with("Bass"), Role::Group)
                .is_some()
        );
        assert_eq!(shown(&h), Text::CustomSound.name());
        // Save asks a name; Enter keeps the sound under it.
        let save = h.click(&Text::SavePreset.with("Bass"));
        h.frame_in(&mut panel, TALL, save);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert!(
            h.find(&Text::PresetName.with("Bass"), Role::TextInput)
                .is_some()
        );
        h.frame_in(&mut panel, TALL, vec![Event::Text("Open wide".into())]);
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let actions = h.frame_in(&mut panel, TALL, vec![enter]);
        let [Action::Settings(settings)] = &actions[..] else {
            panic!("asked {actions:?}");
        };
        h.settings = settings.clone();
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(shown(&h), "Open wide");
        // Another sound is a custom one; the arrow loads the preset back in
        // one undo step.
        cutoff(&mut h, &block, low);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(shown(&h), Text::CustomSound.name());
        let next = h.click(&Text::NextPreset.with("Bass"));
        let actions = h.frame_in(&mut panel, TALL, next);
        let [Action::Load(load)] = &actions[..] else {
            panic!("asked {actions:?}");
        };
        (h.session.apply(Actor::User, None, load.clone(), 0.0)).expect("the preset loads");
        assert_eq!(h.session.project().param(block.id, "cutoff"), Some(high));
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(shown(&h), "Open wide");
        h.session.undo(Actor::User).expect("one undo");
        assert_eq!(h.session.project().param(block.id, "cutoff"), Some(low));
        // The settings keep it through a reload, for any track of its module.
        let kept = Settings::read(&h.settings.write());
        assert_eq!(kept, h.settings);
        assert_eq!(kept.presets.len(), 1);
        assert_eq!(kept.presets[0].params.get("cutoff"), Some(&high));
        let renamed = Settings::read(&h.settings.write().replace("Open wide", "Say \\\"hi\\\""));
        assert_eq!(renamed.presets[0].name, "Say \"hi\"");
    }
}
