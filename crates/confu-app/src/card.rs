//! The two lines at the display's foot, and the status card they open. The
//! upper line says what a finger turns or a key would reach, else what the
//! picture's gestures are; the lower what plays, or what the page told. A
//! tap on them opens the card: every line the page says about the engine
//! and itself, as far as the display's top, a finger or the wheel
//! scrolling the rest through it, with a cross that closes it and lets go
//! of what was told. With the status off, only what the page told opens
//! it.

use confu_engine::status::{self, Status};
use confu_session::Session;
use confu_song::{PatternId, Project, Sequence, slot_of};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit;
use egui::{FontFamily, FontId, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::asks;
use crate::asks::tip;
use crate::pull;
use crate::sliders::draw;
use crate::stats::Pressed;
use crate::wheel;
use crate::wire::note;

/// The card stands this far under the display's top and over the glass's
/// foot.
const INSET: f32 = 8.0;
/// Its text stands this far in from its own edges.
const PAD: f32 = 6.0;
/// A line's height, as a share of the font's size.
const LEADING: f32 = 1.4;
/// The ink's opacity while the load is easy.
const INK: f32 = 0.8;
/// The least lines the card shows, the close key's cross beside them, in
/// lines across; and its stroke.
const SHOWN: f32 = 2.0;
const CROSS_STROKE: f32 = 2.0;
/// The glass goes on this far under the display.
const EDGE: f32 = 12.0;
/// The foot's two lines: their middles over the glass's foot, their type,
/// and how dim the lower.
const LINES: [f32; 2] = [36.0, 21.0];
const TYPE: f32 = 13.0;
const DIM: f32 = 0.75;
/// The key at their end while curves wait: its room, and its face.
const BACK: f32 = 64.0;
const PILL: Vec2 = vec2(52.0, 20.0);

/// The page's lines, by slot ([`note`]).
#[derive(Clone, Debug, Default)]
pub struct Notes([String; 6]);

impl Notes {
    /// Keeps `text` in `slot`; returns whether it changed. A slot past
    /// the last is let go.
    pub fn set(&mut self, slot: u32, text: String) -> bool {
        let line = usize::try_from(slot).ok().and_then(|i| self.0.get_mut(i));
        match line {
            Some(line) if *line != text => {
                *line = text;
                true
            }
            _ => false,
        }
    }

    /// Lets go of what the page told.
    pub fn dismiss(&mut self) {
        self.0[usize::from(note::TOLD)].clear();
    }

    /// What the page says of MIDI.
    pub fn midi(&self) -> &str {
        &self.0[usize::from(note::MIDI)]
    }

    fn told(&self) -> &str {
        &self.0[usize::from(note::TOLD)]
    }
}

/// How long a press takes to sound, as the card says it.
#[must_use]
pub fn pressed(pressed: &Pressed) -> String {
    let ms = pressed.mean.round();
    if pressed.floor {
        let why = Text::PressAtLeast.tip().unwrap_or_default();
        format!("{}. {why}", Text::PressAtLeast.with(ms))
    } else {
        format!("{}.", Text::PressIs.with(ms))
    }
}

/// What the foot's lines and the card read.
pub struct Foot<'a> {
    /// The song and where it plays.
    pub session: &'a Session,
    /// The engine's fresh status.
    pub engine: Option<&'a Status>,
    /// The page's lines.
    pub notes: &'a Notes,
    /// Whether the settings show the status.
    pub on: bool,
    /// What a finger turns, and its value, or what the key in hand reaches.
    pub touched: Option<String>,
    /// What the picture's points do.
    pub hint: Option<Text>,
    /// Whether curves wait for the hand.
    pub waits: bool,
    /// Whether the song is on show rather than a track.
    pub song: bool,
}

impl Foot<'_> {
    /// Whether there is a card to open.
    fn opens(&self) -> bool {
        let said = self.engine.is_some() || self.notes.0.iter().any(|l| !l.is_empty());
        !self.notes.told().is_empty() || (self.on && said)
    }
}

/// Where the card keeps whether it is open.
fn open_id(ui: &Ui) -> egui::Id {
    ui.make_persistent_id("status open")
}

/// Draws the two lines under the picture and, while curves wait for the
/// hand, the key at their end that lets them go on.
pub fn lines(ui: &Ui, display: Rect, foot: &Foot, tokens: &Tokens, actions: &mut Vec<Action>) {
    let c = &tokens.colours;
    let reach = tokens.sizes.touch_min;
    let whole = Rect::from_x_y_ranges(
        display.x_range(),
        display.bottom() + EDGE - reach..=display.bottom() + EDGE,
    );
    let (rows, key) = match foot.waits {
        true => whole.split_left_right_at_x(whole.right() - BACK),
        false => (whole, Rect::NOTHING),
    };
    let font = FontId::new(TYPE, FontFamily::Monospace);
    let [upper, lower] = LINES.map(|up| pos2(display.left(), display.bottom() + EDGE - up));
    let line = |at: egui::Pos2, words: &str, ink| {
        let galley = paint::fitted(
            ui.painter(),
            words.to_owned(),
            (font.clone(), ink),
            rows.width(),
        );
        let rect = Rect::from_min_size(at - vec2(0.0, galley.size().y / 2.0), galley.size());
        ui.painter().galley(rect.min, galley, ink);
        rect
    };
    let hear = |rect, salt: &str, name: &str, value: Option<String>| {
        let r = ui.interact(rect, ui.make_persistent_id(salt), Sense::hover());
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(accesskit::Role::Label);
            node.set_label(name);
            if let Some(value) = value {
                node.set_value(value);
            }
        });
    };
    if let Some(words) = &foot.touched {
        let rect = line(upper, words, colour(c.screen_ink));
        hear(rect, "touched", words, None);
    } else if let Some(hint) = foot.hint {
        let rect = line(upper, hint.name(), colour(c.grey_400));
        hear(rect, "hint", hint.name(), None);
    }
    let song = (foot.song).then(|| crate::project::plays(foot.session, foot.engine));
    let plays = (song.flatten()).or_else(|| playing(foot.session, foot.engine?));
    let grey = colour(c.grey_400).gamma_multiply(DIM);
    if !foot.notes.told().is_empty() {
        line(lower, foot.notes.told(), colour(c.screen_ink));
    } else if let Some((shown, heard)) = plays {
        let rect = line(lower, &shown, grey);
        hear(rect, "playback", Text::Playback.name(), Some(heard));
    } else {
        let name = foot.session.project().pattern(foot.session.cue().pattern);
        let name = name.map_or("", |p| p.name.as_str());
        line(lower, &Text::StoppedAt.with(name), grey);
    }
    if foot.waits && back(ui, key, tokens) {
        actions.push(Action::Back);
    }
    if foot.opens() {
        let id = open_id(ui);
        let r = ui.interact(rows, id.with("key"), Sense::click());
        let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let label = Text::AllStatus.name();
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, open, label));
        if r.has_focus() {
            let ring = Stroke::new(tokens.sizes.stroke_bold, colour(c.focus_led));
            ui.painter()
                .rect_stroke(rows.shrink(4.0), 2.0, ring, egui::StrokeKind::Inside);
        }
        let r = tip(r, Text::AllStatus);
        if r.clicked() {
            ui.data_mut(|d| d.insert_temp(id, true));
            ui.ctx().request_repaint();
        }
    }
}

/// The key that lets the curves go on, amber as what is the whole song's.
fn back(ui: &Ui, rect: Rect, tokens: &Tokens) -> bool {
    let c = &tokens.colours;
    let r = ui.interact(rect, ui.make_persistent_id("back"), Sense::click());
    let name = Text::BackToCurves.name();
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    let pill = Rect::from_center_size(pos2(rect.right() - PILL.x / 2.0, rect.center().y), PILL);
    let ink = colour(c.led);
    let words = Text::BackKey.name().to_owned();
    draw::words(
        ui.painter(),
        (pill.center(), PILL.x),
        words,
        (ink, colour(c.screen)),
        true,
    );
    if r.has_focus() {
        draw::focus(ui.painter(), pill, draw::PILL, ink);
    }
    asks::pressed(ui, &tip(r, Text::BackToCurves))
}

/// While the engine plays, the pattern the selected track plays and its
/// bar, and the one cued while the track has not switched to it yet: as
/// shown, and as a screen reader hears it.
fn playing(session: &Session, engine: &Status) -> Option<(String, String)> {
    let project: &Project = session.project();
    let seq = session.selection().track()?;
    let head = (engine.flags & status::PLAYING != 0)
        .then(|| slot_of(project, seq))
        .flatten()
        .and_then(|slot| engine.playheads.of(u16::try_from(slot).ok()?))?;
    let name = |id: PatternId| project.pattern(id).map(|p| p.name.as_str());
    let plays = PatternId(u32::from(head.pattern));
    let words = Text::PlayingIs.with(name(plays)?);
    let (mut shown, mut heard) = (vec![words.clone()], vec![words]);
    let pages = session.selection().pages(project);
    let length = project
        .sequence(seq, plays)
        .map_or(Sequence::default().length, |s| s.length) as usize;
    let bars = length.div_ceil(pages.bar());
    if bars > 1 {
        let bar = usize::from(head.step) / pages.bar() + 1;
        shown.push(Text::BarNow.with(format!("{bar} of {bars}")));
    }
    // In song mode the sections choose the pattern, not the cue.
    let cue = session.cue();
    let sections = cue.song_mode && project.song(cue.song).is_some_and(|s| !s.rows.is_empty());
    let queued = (!sections && cue.pattern != plays).then(|| name(cue.pattern));
    if let Some(queued) = queued.flatten() {
        let words = Text::QueuedIs.with(queued);
        shown.push(words.clone());
        heard.push(words);
    }
    Some((shown.join(" · "), heard.join(", ")))
}

/// Draws the card on `display` and over the foot's lines, while it is open.
pub fn show(ui: &Ui, display: Rect, foot: &Foot, tokens: &Tokens, actions: &mut Vec<Action>) {
    let (engine, notes, on) = (foot.engine, foot.notes, foot.on);
    let open = open_id(ui);
    if !ui.data(|d| d.get_temp::<bool>(open)).unwrap_or(false) {
        return;
    }
    if !foot.opens() {
        ui.data_mut(|d| d.remove::<bool>(open));
        return;
    }
    let c = &tokens.colours;
    let percent = engine.map(|s| (s.steady * 100.0).round().clamp(0.0, 999.0));
    let mut lines: Vec<String> = if on {
        (notes.0.iter())
            .filter(|l| !l.is_empty())
            .cloned()
            .collect()
    } else if notes.told().is_empty() {
        Vec::new()
    } else {
        vec![notes.told().to_owned()]
    };
    // A host that says nothing still shows the load.
    if on
        && notes.0[usize::from(note::STATE)].is_empty()
        && let Some(percent) = percent
    {
        lines.insert(0, Text::CpuIs.with(format!("{percent:.0}%")));
    }
    if lines.is_empty() {
        return;
    }
    let strained = engine.is_some_and(|s| s.strained());
    let ink = colour(c.screen_ink).gamma_multiply(INK);
    let font = FontId::new(tokens.styles.value_11.size, FontFamily::Monospace);
    let line = font.size * LEADING;
    // Its words start where the foot's lines do, which it covers.
    let foot = display.bottom() + EDGE - INSET;
    let room = Rect::from_x_y_ranges(display.x_range().expand(PAD), display.top() + INSET..=foot);
    let across = room.width() - SHOWN * line - 3.0 * PAD;
    let said: Vec<_> = (lines.iter().enumerate())
        .map(|(i, said)| {
            let state = i == 0 && on;
            let ink = if state && strained {
                colour(c.orange_led)
            } else {
                ink
            };
            ui.painter().layout(said.clone(), font.clone(), ink, across)
        })
        .collect();
    let gap = line - font.size;
    let tall: f32 = said.iter().map(|g| g.size().y + gap).sum::<f32>() - gap;
    let height = (PAD * 2.0 + tall.max(SHOWN * line)).min(room.height());
    let card = room.with_min_y(room.bottom() - height);
    let painter = ui.painter_at(card);
    painter.rect_filled(card, 4.0, colour(c.screen));
    painter.rect_stroke(
        card,
        4.0,
        Stroke::new(1.0, ink.gamma_multiply(0.3)),
        egui::StrokeKind::Inside,
    );
    let cross = Rect::from_min_size(
        pos2(card.right() - SHOWN * line - PAD, card.top() + PAD),
        vec2(SHOWN * line, SHOWN * line),
    );
    let view = card.with_max_x(cross.left()).shrink(PAD / 2.0);
    let reach = (PAD * 2.0 + tall - card.height()).max(0.0);
    let scroll = scroll(ui, view, reach, &lines.join("\n"));
    let text = painter.with_clip_rect(view);
    let mut y = card.top() + PAD - scroll;
    for galley in said {
        let down = galley.size().y + gap;
        text.galley(pos2(card.left() + PAD, y), galley, ink);
        y += down;
    }
    let stroke = |r: &egui::Response| {
        let ink = if r.hovered() {
            colour(c.screen_ink)
        } else {
            ink
        };
        Stroke::new(CROSS_STROKE, ink)
    };
    let hit = cross.expand(PAD).intersect(card);
    let r = ui.interact(hit, ui.make_persistent_id("close status"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::CloseStatus.name()));
    let arm = cross.shrink(cross.width() * 0.22);
    painter.line_segment([arm.left_top(), arm.right_bottom()], stroke(&r));
    painter.line_segment([arm.left_bottom(), arm.right_top()], stroke(&r));
    if r.clicked() {
        ui.data_mut(|d| d.remove::<bool>(open));
        actions.push(Action::Dismiss);
    }
}

/// How far the lines under `view` are scrolled, in points up to `reach`:
/// a drag carries them with the finger, the wheel slides them. View
/// state, kept between frames and never saved. A screen reader reads
/// every line, `said`, scrolled or not.
fn scroll(ui: &Ui, view: Rect, reach: f32, said: &str) -> f32 {
    let id = ui.make_persistent_id("status scroll");
    let board = ui.interact(view, id, Sense::DRAG);
    board.widget_info(|| WidgetInfo::labeled(egui::Role::Log, true, Text::StatusLines.name()));
    ui.ctx()
        .accesskit_node_builder(board.id, |node| node.set_value(said));
    let (was, held) = ui
        .data(|d| d.get_temp::<(f32, f32)>(id))
        .unwrap_or_default();
    let rolled = wheel::slide(ui, &board, (was, reach), ui.ctx().pixels_per_point(), true);
    let pull = pull::of(ui, &board);
    let held = if pull.is_some_and(|p| p.began) {
        was
    } else {
        held
    };
    let now = match pull.filter(|p| p.slides) {
        Some(pull) => held - pull.gone.y,
        None => was + rolled,
    }
    .clamp(0.0, reach);
    ui.data_mut(|d| d.insert_temp(id, (now, held)));
    now
}
