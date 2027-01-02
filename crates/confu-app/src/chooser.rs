//! The preset bar over an instrument or a pedal: it shows the preset the
//! sound matches, or Custom sound. A tap on the name drops the list of them,
//! which ends on Save as preset, and over an instrument on the player's
//! presets as a file; a drag up or down on it goes through them
//! like a wheel, and loads the one it stops on. An instrument's bar has
//! arrows and a Save key beside it.

use confu_song::{Block, BlockId, Project};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::{
    Align2, FontId, Id, Key, Rect, Response, Sense, Shape, Stroke, TextEdit, Ui, WidgetInfo, pos2,
    vec2,
};

use crate::action::{Action, Ask};
use crate::actions::{self, key};
use crate::asks::Asks;
use crate::menu::{self, Came, Menu, Row};
use crate::presets::{self, NAME, Preset, Sounds};
use crate::pull::{self, State};
use crate::room::INSIDE;
use crate::settings::Settings;

/// The arrow keys' and Save's widths, and the gap between keys, in a row
/// [`INSIDE`] wide.
const ARROW: f32 = 40.0;
const SAVE: f32 = 72.0;
const GAP: f32 = 8.0;
/// How far a finger goes from one preset to the next, in a row a touch high.
const STEP: f32 = 14.0;
/// Half the width of the arrow that says a list drops.
const DROP: f32 = 0.3;

/// Keeps `block`'s sound under `name`, in place of one that has it.
pub(crate) fn keep(
    (project, block): (&Project, &Block),
    name: &str,
    settings: &Settings,
) -> Option<Action> {
    let preset = Preset::capture(project, block, name)?;
    let mut settings = settings.clone();
    settings.presets = presets::with(&settings.presets, preset);
    Some(Action::Settings(settings))
}

/// Gives `module`'s preset called `name` the name `to`.
fn rename(of: (&str, &str), to: &str, settings: &Settings) -> Option<Action> {
    let mut settings = settings.clone();
    settings.presets = presets::renamed(&settings.presets, of, to)?;
    Some(Action::Settings(settings))
}

/// How much of the bar there is room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// The name, its arrows and Save.
    Whole,
    /// The name alone.
    Name,
}

/// What the bar of one block is busy with.
enum Busy {
    /// The list is open.
    List(Menu),
    /// A name is being typed.
    Naming {
        draft: String,
        /// The preset it is for, by the name it has; a new one without.
        of: Option<String>,
    },
}

/// The preset bars of a panel, and what they hold between frames.
#[derive(Default)]
pub struct Chooser {
    busy: Option<(BlockId, Busy)>,
}

impl Chooser {
    /// Whether Escape is a bar's own: its list open, or a name being typed.
    pub fn hold_escape(&self) -> bool {
        self.busy.is_some()
    }

    /// Escape: stops naming; an open list shuts itself. Whether it is a
    /// bar's.
    pub fn escape(&mut self) -> bool {
        let own = self.busy.is_some();
        self.busy
            .take_if(|(_, busy)| matches!(busy, Busy::Naming { .. }));
        own
    }

    /// Whether a name is being typed for `block`, which takes more room.
    pub fn names(&self, block: BlockId) -> bool {
        matches!(&self.busy, Some((of, Busy::Naming { .. })) if *of == block)
    }

    /// Lets go of a bar that is busy with a block other than `shown`.
    pub fn only(&mut self, shown: &[BlockId]) {
        self.busy.take_if(|(of, _)| !shown.contains(of));
    }

    /// The bar for `block`, which `called` names, in `row`; its list drops
    /// within `room`.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        (row, room, form): (Rect, Rect, Form),
        (project, block, called): (&Project, &Block, &str),
        (settings, tokens): (&Settings, &Tokens),
        asks: &mut Asks,
    ) {
        let group = Text::SoundPresets.with(called);
        let salt = format!("sound presets {}", block.id);
        crate::node::node(ui, row, &salt, (Role::Group, &group));
        if self.names(block.id) {
            self.name(ui, row, (project, block, called), (settings, tokens), asks);
            return;
        }
        let sounds = Sounds::of(project, block, &settings.presets);
        let screen = match form {
            Form::Whole => {
                let (screen, by) = self.keys(ui, row, (block, called, sounds.any()), tokens);
                let load = by.and_then(|by| sounds.load(sounds.round(by)?, project, block));
                asks.actions.extend(load.map(Action::Load));
                screen
            }
            Form::Name => row,
        };
        let r = ui.interact(
            screen,
            Id::unique(("preset screen", block.id)),
            Sense::click_and_drag(),
        );
        // Up goes on, as a wheel under the finger; it loads where it stops.
        let pull = pull::of(ui, &r).filter(|p| p.slides && p.state != State::Cancelled);
        let at = pull.and_then(|p| {
            let by = -p.gone.y / (STEP * row.height() / tokens.sizes.touch_min);
            sounds.along(by as isize)
        });
        let shown = at.map_or(sounds.name(), |at| sounds.called(at));
        let open = matches!(&self.busy, Some((of, Busy::List(_))) if *of == block.id);
        paint(ui, &r, (shown, open), tokens);
        r.widget_info(|| {
            let label = Text::SoundPreset.with(called);
            let mut info = WidgetInfo::labeled(Role::ComboBox, true, label);
            info.current_text_value = Some(shown.to_owned());
            info
        });
        menu::drops(ui, &r, open);
        let mut chosen = at.filter(|_| pull.is_some_and(|p| p.state == State::Dropped));
        if r.has_focus() && !open {
            let (up, down) =
                ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
            if up || down {
                chosen = sounds.round(if up { -1 } else { 1 });
            }
        }
        if r.clicked() {
            self.busy = (!open).then(|| (block.id, Busy::List(Menu::default())));
        }
        chosen = chosen.or(self.list(
            ui,
            (&r, room, form),
            (block, &sounds),
            (settings, tokens),
            asks,
        ));
        let load = chosen.and_then(|at| sounds.load(at, project, block));
        asks.actions.extend(load.map(Action::Load));
    }

    /// The arrows and Save in `row`, for `block`, which `called` names and
    /// which has `any` presets: what they leave for the name, and which way
    /// an arrow goes.
    fn keys(
        &mut self,
        ui: &Ui,
        row: Rect,
        (block, called, any): (&Block, &str, bool),
        tokens: &Tokens,
    ) -> (Rect, Option<isize>) {
        let u = row.width() / INSIDE;
        let left =
            |x: f32, width: f32| Rect::from_min_size(pos2(x, row.top()), vec2(width, row.height()));
        let save = left(row.right() - SAVE * u, SAVE * u);
        let back = left(row.left(), ARROW * u);
        let next = left(save.left() - (GAP + ARROW) * u, ARROW * u);
        let mut way = None;
        for (rect, id, text, glyph, by) in [
            (
                back,
                "previous preset",
                Text::PreviousPreset,
                "\u{2039}",
                -1,
            ),
            (next, "next preset", Text::NextPreset, "\u{203a}", 1),
        ] {
            let label = text.with(called);
            let words = (Id::unique(id), glyph, &*label);
            let r = actions::sign(ui, rect, words, (any, false), tokens);
            if any && r.clicked() {
                way = Some(by);
            }
        }
        let label = Text::SavePreset.with(called);
        let words = (Id::unique("save preset"), Text::KeepPreset.name(), &*label);
        if actions::sign(ui, save, words, (true, false), tokens).clicked() {
            self.begin(ui, block.id, None);
        }
        let screen = Rect::from_min_max(
            pos2(back.right() + GAP * u, row.top()),
            pos2(next.left() - GAP * u, row.bottom()),
        );
        (screen, way)
    }

    /// The list under the name `key`, while it is open: the place of the
    /// preset chosen. Its last row starts a new one; the player's own can
    /// have another name or go.
    fn list(
        &mut self,
        ui: &Ui,
        (key, room, form): (&Response, Rect, Form),
        (block, sounds): (&Block, &Sounds),
        (settings, tokens): (&Settings, &Tokens),
        asks: &mut Asks,
    ) -> Option<usize> {
        let Some((of, Busy::List(menu))) = &mut self.busy else {
            return None;
        };
        if *of != block.id {
            return None;
        }
        let mut rows: Vec<Row<'_>> = (sounds.names().enumerate())
            .map(|(at, (words, on))| Row {
                words,
                on,
                apart: false,
                own: sounds.is_own(at),
            })
            .collect();
        let count = rows.len();
        rows.push(Row {
            words: Text::SaveAsPreset.name(),
            on: false,
            apart: count > 0,
            own: false,
        });
        // A pedal's stand under the rack, once for all of them.
        let mut files = Vec::with_capacity(2);
        if form == Form::Whole {
            if !settings.presets.is_empty() {
                files.push((Text::ExportPresets, Ask::SavePresets));
            }
            files.push((Text::ImportPresets, Ask::LoadPresets));
        }
        rows.extend(files.iter().enumerate().map(|(n, (text, _))| Row {
            words: text.name(),
            on: false,
            apart: n == 0,
            own: false,
        }));
        let words = (Text::PresetList, &rows[..]);
        match menu.show(ui, (key, room), words, tokens, asks) {
            Came::Open => None,
            Came::Shut(chosen) => {
                self.busy = None;
                if chosen == Some(count) {
                    self.begin(ui, block.id, None);
                }
                let file = chosen.and_then(|at| at.checked_sub(count + 1));
                if let Some((_, ask)) = file.and_then(|n| files.into_iter().nth(n)) {
                    asks.actions.push(Action::Page(ask));
                }
                chosen.filter(|&at| at < count)
            }
            Came::Rename(at) => {
                self.begin(ui, block.id, Some(sounds.called(at)));
                None
            }
            Came::Delete(at) => {
                let name = sounds.called(at);
                let mut settings = settings.clone();
                settings.presets = presets::without(&settings.presets, (block.module, name));
                asks.actions.extend([
                    Action::Settings(settings),
                    Action::Say(Text::DeletedSaid.with(name)),
                ]);
                None
            }
        }
    }

    /// Starts to type a name for a new preset of `block`, or another for the
    /// one called `of`.
    fn begin(&mut self, ui: &Ui, block: BlockId, of: Option<&str>) {
        let draft = of.unwrap_or_default().to_owned();
        actions::pick(ui, Id::unique("preset name"), &draft);
        let of = of.map(str::to_owned);
        self.busy = Some((block, Busy::Naming { draft, of }));
    }

    /// The name field and its Save and Cancel: Enter or Save keeps the
    /// sound under the name, replacing a preset of the same name, or gives
    /// the preset in hand its new one.
    fn name(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        (project, block, track): (&Project, &Block, &str),
        (settings, tokens): (&Settings, &Tokens),
        asks: &mut Asks,
    ) {
        let Some((_, Busy::Naming { draft, of })) = &mut self.busy else {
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
        let label = match of {
            Some(name) => Text::NewNameFor.with(&*name),
            None => Text::PresetName.with(track),
        };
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
            self.busy = None;
        } else if entered || saved {
            asks.actions.extend(match of {
                Some(name) => rename((block.module, name), draft, settings),
                None => keep((project, block), draft, settings),
            });
            self.busy = None;
        }
    }
}

/// The name on its small screen `r`, with the arrow of a list that drops,
/// or of one that is `open`.
fn paint(ui: &Ui, r: &Response, (shown, open): (&str, bool), tokens: &Tokens) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let (painter, rect) = (ui.painter(), r.rect.shrink2(vec2(0.0, s.space_1)));
    painter.rect_filled(rect, s.radius_sm, colour(c.screen));
    let ink = colour(c.screen_ink);
    let tip = pos2(rect.right() - s.space_3, rect.center().y);
    let half = DROP * tokens.styles.ui_13.size;
    let high = if open { -half } else { half } / 2.0;
    painter.add(Shape::convex_polygon(
        vec![
            tip + vec2(-half, -high),
            tip + vec2(half, -high),
            tip + vec2(0.0, high),
        ],
        ink,
        Stroke::NONE,
    ));
    let font = FontId::monospace(tokens.styles.ui_13.size);
    let text = painter.layout_no_wrap(shown.to_owned(), font, ink);
    let room = rect
        .with_min_x(rect.left() + s.space_3)
        .with_max_x(tip.x - half - s.space_2);
    let at = Align2::LEFT_CENTER.align_size_within_rect(text.size(), room);
    painter
        .with_clip_rect(room.intersect(ui.clip_rect()))
        .galley(at.min, text, ink);
    crate::fittings::knob::ring(ui, r, tokens);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instrument::Instrument;
    use crate::mode::tests::Harness;
    use confu_modules::kit;
    use confu_session::{Actor, Select};
    use confu_song::{Command, TopologyEdit, descriptor};
    use egui::Event;

    /// The panel's inside.
    const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(320.0, 2000.0));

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
        let block = drums(&mut h);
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

    /// A track of the 16 drums, and its instrument.
    fn drums(h: &mut Harness) -> Block {
        let block = bass(h);
        let track = h.session.selection().track().expect("a track");
        let kind = confu_song::TrackKind::Kit;
        let edit = Command::Topology(TopologyEdit::ReplaceTrackMachine { track, kind });
        (h.session.apply(Actor::User, None, edit, 0.0)).expect("a kit");
        let voice = h.session.project().topology().voice(block.id);
        voice.expect("a voice").instrument
    }

    /// The mouse, down or up at `pos`.
    fn button(pos: egui::Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Where the preset screen is.
    fn screen(h: &Harness) -> egui::Pos2 {
        let node = h.find(&Text::SoundPreset.with("Bass"), Role::ComboBox);
        let at = node.and_then(|n| n.bounds()).expect("the screen");
        pos2(at.x0 as f32 + 20.0, ((at.y0 + at.y1) / 2.0) as f32)
    }

    /// The rows of the open list, top to bottom.
    fn rows(h: &Harness) -> Vec<String> {
        let mut all: Vec<_> = (h.nodes.iter())
            .filter(|(_, n)| n.role() == Role::ListBoxOption)
            .filter_map(|(_, n)| Some((n.bounds()?.y0, h.name(n)?)))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|(_, name)| name).collect()
    }

    /// A tap on the name drops the list: a row loads its preset and shuts
    /// it, the last one asks a name, a tap elsewhere changes nothing.
    #[test]
    fn a_tap_on_the_name_drops_the_list_of_presets() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        let block = drums(&mut h);
        h.frame_in(&mut panel, TALL, Vec::new());
        let tap = |h: &mut Harness, panel: &mut Instrument, at| {
            let mut asked =
                h.frame_in(panel, TALL, vec![Event::PointerMoved(at), button(at, true)]);
            asked.extend(h.frame_in(panel, TALL, vec![button(at, false)]));
            asked.extend(h.frame_in(panel, TALL, Vec::new()));
            asked
        };
        let at = screen(&h);
        assert!(tap(&mut h, &mut panel, at).is_empty());
        let mut names: Vec<_> = kit::KITS.iter().map(|k| k.name.to_owned()).collect();
        names.push(Text::SaveAsPreset.name().to_owned());
        names.push(Text::ImportPresets.name().to_owned());
        assert_eq!(rows(&h), names);
        assert!(panel.hold_escape(), "Escape shuts the list first");
        let choose = h.click(&names[2]);
        let asked = h.frame_in(&mut panel, TALL, choose);
        let [Action::Load(load)] = &asked[..] else {
            panic!("asked {asked:?}");
        };
        (h.session.apply(Actor::User, None, load.clone(), 0.0)).expect("it loads");
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(shown(&h), names[2]);
        assert!(rows(&h).is_empty());
        // Elsewhere: it shuts, and the sound stays.
        assert!(tap(&mut h, &mut panel, at).is_empty() && !rows(&h).is_empty());
        let away = pos2(at.x, 1400.0);
        assert!(tap(&mut h, &mut panel, away).is_empty() && rows(&h).is_empty());
        // The last row asks a name.
        tap(&mut h, &mut panel, at);
        let save = h.click(Text::SaveAsPreset.name());
        assert!(h.frame_in(&mut panel, TALL, save).is_empty());
        h.frame_in(&mut panel, TALL, Vec::new());
        let field = h.find(&Text::PresetName.with("Bass"), Role::TextInput);
        assert!(field.is_some());
        assert!(panel.presets().names(block.id));
    }

    /// A drag up on the name goes on through the presets and loads the one
    /// it stops on, once; past the last it stays there.
    #[test]
    fn a_drag_on_the_name_scrolls_the_presets_and_loads_one() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        drums(&mut h);
        h.frame_in(&mut panel, TALL, Vec::new());
        let names = kit::KITS.map(|k| k.name);
        assert_eq!(shown(&h), names[0]);
        let from = screen(&h);
        h.frame_in(
            &mut panel,
            TALL,
            vec![Event::PointerMoved(from), button(from, true)],
        );
        for (steps, name) in [(2, names[2]), (99, names[names.len() - 1]), (1, names[1])] {
            let to = from - vec2(0.0, STEP * steps as f32 + 1.0);
            let asked = h.frame_in(&mut panel, TALL, vec![Event::PointerMoved(to)]);
            assert!(asked.is_empty(), "nothing loads on the way");
            assert_eq!(shown(&h), name);
        }
        let to = from - vec2(0.0, STEP + 1.0);
        let asked = h.frame_in(&mut panel, TALL, vec![button(to, false)]);
        let [Action::Load(load)] = &asked[..] else {
            panic!("asked {asked:?}");
        };
        (h.session.apply(Actor::User, None, load.clone(), 0.0)).expect("it loads");
        h.frame_in(&mut panel, TALL, Vec::new());
        assert_eq!(shown(&h), names[1]);
        assert!(rows(&h).is_empty(), "a drag is no tap");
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
