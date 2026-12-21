//! The track strip (D1, D2): a key a track along the chassis's lowest
//! band, in a rail that scrolls sideways.
//!
//! A tap selects the track and a double tap mutes it, at the next bar
//! while the song plays, at once with Shift. A finger that rests lifts its
//! key: the key follows it, the others stand aside, and where it lets go
//! the track goes, in one undo step; near either end the rail scrolls
//! under it. A finger that slides before it rests scrolls the rail
//! instead. Every finger is its own press (TOUCH).

use confu_session::{Select, Session};
use confu_song::{BlockId, Command, TopologyEdit, Track, TrackKind};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Rgba, Tokens};
use confu_widgets::vector::Icons;
use egui::accesskit;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    EventFilter, FontFamily, FontId, Id, Key, Modifiers, Painter, Pos2, Rect, Sense, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::app::Action;
use crate::keys;
use crate::seq::light;
use crate::view::{self, Asks};
use crate::wheel;

/// Keys the rail shows at once: the mixer's strips line up with them.
pub const VISIBLE: usize = 10;
/// Around and between the keys: a panel's inset is its children's gap.
pub const SPACE: f32 = 8.0;
/// A press resting this long lifts its key.
pub const HOLD_MS: f64 = 380.0;
/// Two taps on a key closer than this are a double tap.
pub const DOUBLE_MS: f64 = 320.0;
/// Points a press slides sideways before it scrolls instead of resting.
pub const SLOP: f32 = 8.0;
/// A lifted key this near either end of the rail scrolls it, by
/// `EDGE_RATE` points a millisecond for each point it is in, up to `FAST`:
/// a key held at the very end goes by about one a tenth of a second.
const EDGE: f32 = 40.0;
const EDGE_RATE: f32 = 0.02;
const FAST: f32 = 0.84;
/// The longest step the rail scrolls by alone: a late frame does not
/// throw it.
const LATE_MS: f64 = 50.0;

/// Where the strip's parts lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rail {
    /// The well, the whole band.
    pub well: Rect,
    /// What shows of the rail: the keys scroll under it.
    pub view: Rect,
    /// A key's width.
    pub width: f32,
}

impl Rail {
    /// The strip in the band `band`.
    pub fn of(band: Rect) -> Self {
        let view = band.shrink(SPACE);
        let n = VISIBLE as f32;
        Self {
            well: band,
            view,
            width: (view.width() - (n - 1.0) * SPACE) / n,
        }
    }

    /// From a key to the next.
    fn pitch(&self) -> f32 {
        self.width + SPACE
    }

    /// The `index`th key with the rail scrolled `scroll` points.
    pub fn key(&self, index: usize, scroll: f32) -> Rect {
        let x = self.view.left() + index as f32 * self.pitch() - scroll;
        Rect::from_min_size(
            pos2(x, self.view.top()),
            vec2(self.width, self.view.height()),
        )
    }

    /// How far the rail scrolls with `count` keys.
    pub fn reach(&self, count: usize) -> f32 {
        (count as f32 * self.pitch() - SPACE - self.view.width()).max(0.0)
    }

    /// The scroll from `scroll` that shows the `index`th key whole.
    pub fn reveal(&self, index: usize, scroll: f32) -> f32 {
        let key = self.key(index, scroll);
        if key.left() < self.view.left() {
            scroll - (self.view.left() - key.left())
        } else if key.right() > self.view.right() {
            scroll + (key.right() - self.view.right())
        } else {
            scroll
        }
    }

    /// Where among `count` keys the one lifted from `from` lands, moved
    /// `dx` points along the rail: past every key whose middle it
    /// crossed.
    pub fn place(&self, from: usize, dx: f32, count: usize) -> usize {
        let to = from as f32 + (dx / self.pitch()).round();
        to.clamp(0.0, count.saturating_sub(1) as f32) as usize
    }

    /// How far the `index`th key stands aside while the one lifted from
    /// `from` is over `to`.
    pub fn aside(&self, index: usize, from: usize, to: usize) -> f32 {
        if from < index && index <= to {
            -self.pitch()
        } else if to <= index && index < from {
            self.pitch()
        } else {
            0.0
        }
    }
}

/// What a finger on the strip asks for when it lets go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// Select the track.
    Select(BlockId),
    /// Mute the track or let it play: at the next bar, or at once.
    Mute {
        /// The track.
        track: BlockId,
        /// At once.
        now: bool,
    },
    /// Move the track to `to` among the tracks.
    Move {
        /// The track.
        track: BlockId,
        /// Its place after the move.
        to: usize,
    },
}

/// What a press is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// It may still be a tap.
    Tap,
    /// It slid before it rested: it scrolls the rail.
    Scroll,
    /// It rested: its key follows it.
    Lifted,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    hold: u64,
    track: BlockId,
    /// Its key's place when it landed.
    from: usize,
    /// Where it landed.
    origin: Pos2,
    /// How far along the rail it landed: its place plus the scroll then.
    along: f32,
    /// Where it is, across.
    x: f32,
    landed: f64,
    state: State,
}

/// The lifted key, as drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lifted {
    /// Its track.
    pub track: BlockId,
    /// Its place when lifted.
    pub from: usize,
    /// Where it would land.
    pub to: usize,
    /// How far it has gone along the rail.
    pub dx: f32,
}

/// The strip's fingers and scroll: a performance, never saved.
#[derive(Debug, Default)]
pub struct Strip {
    presses: Vec<Press>,
    play: bool,
    /// The last tap: its track and when it let go.
    tapped: Option<(BlockId, f64)>,
    /// How far the rail is scrolled, in points.
    scroll: f32,
    /// The current track and its place when last shown whole.
    revealed: Option<(BlockId, usize)>,
    /// The rail as last drawn, and how many keys it held.
    shown: Option<(Rail, usize)>,
    /// When a lifted key last scrolled the rail.
    edged: Option<f64>,
}

impl Strip {
    /// Whether a track key plays its default note.
    pub fn playing(&self) -> bool {
        self.play
    }

    /// Changes mode and sets aside any select or reorder in progress.
    pub fn toggle_play(&mut self) {
        self.play = !self.play;
        self.presses.clear();
        self.tapped = None;
    }

    /// The kernel's `hold` landed on the key of `track`, the `from`th, at
    /// `at`, at `now_ms`.
    pub fn down(&mut self, hold: u64, track: BlockId, from: usize, at: Pos2, now_ms: f64) {
        self.presses.push(Press {
            hold,
            track,
            from,
            origin: at,
            along: at.x + self.scroll,
            x: at.x,
            landed: now_ms,
            state: State::Tap,
        });
    }

    /// `hold` moved to `at`. Returns whether the strip changed.
    pub fn moved(&mut self, hold: u64, at: Pos2) -> bool {
        let reach = self.reach();
        let Some(p) = self.presses.iter_mut().find(|p| p.hold == hold) else {
            return false;
        };
        if p.state == State::Tap && (at.x - p.origin.x).abs() > SLOP {
            p.state = State::Scroll;
        }
        let from = core::mem::replace(&mut p.x, at.x);
        match p.state {
            State::Scroll => {
                let before = self.scroll;
                self.scroll = (self.scroll + from - at.x).clamp(0.0, reach);
                self.scroll != before
            }
            State::Lifted => from != at.x,
            State::Tap => false,
        }
    }

    /// Brings the strip to `now_ms`: a press that rested lifts its key,
    /// one key at a time and only with another to pass; a lifted key near
    /// either end scrolls the rail. Returns whether the strip changed.
    pub fn tick(&mut self, now_ms: f64) -> bool {
        let count = self.shown.map_or(0, |(_, count)| count);
        let mut changed = false;
        if count > 1 && !self.presses.iter().any(|p| p.state == State::Lifted) {
            let rested = (self.presses.iter_mut())
                .find(|p| p.state == State::Tap && now_ms - p.landed >= HOLD_MS);
            if let Some(p) = rested {
                p.state = State::Lifted;
                changed = true;
            }
        }
        let lifted = self.presses.iter().find(|p| p.state == State::Lifted);
        let speed = lifted
            .zip(self.shown)
            .map_or(0.0, |(p, (rail, _))| edge_speed(rail, p.x));
        if speed == 0.0 {
            self.edged = None;
            return changed;
        }
        let since = self
            .edged
            .map_or(0.0, |then| (now_ms - then).clamp(0.0, LATE_MS));
        self.edged = Some(now_ms);
        let before = self.scroll;
        self.scroll = (self.scroll + speed * since as f32).clamp(0.0, self.reach());
        changed || self.scroll != before
    }

    /// `hold` let go at `now_ms`, Shift held or not: what it asks for.
    pub fn up(&mut self, hold: u64, now_ms: f64, shift: bool) -> Option<Ask> {
        let at = self.presses.iter().position(|p| p.hold == hold)?;
        let lifted = self.lifted_by(&self.presses[at]);
        let p = self.presses.remove(at);
        match p.state {
            State::Scroll => None,
            State::Lifted => lifted.filter(|l| l.to != l.from).map(|l| Ask::Move {
                track: l.track,
                to: l.to,
            }),
            State::Tap => match self.tapped.take() {
                Some((track, then)) if track == p.track && now_ms - then < DOUBLE_MS => {
                    Some(Ask::Mute { track, now: shift })
                }
                _ => {
                    self.tapped = Some((p.track, now_ms));
                    Some(Ask::Select(p.track))
                }
            },
        }
    }

    /// `hold` was called off: a lifted key goes back where it was.
    /// Returns whether it was a press here.
    pub fn cancel(&mut self, hold: u64) -> bool {
        let before = self.presses.len();
        self.presses.retain(|p| p.hold != hold);
        self.presses.len() != before
    }

    /// Whether `hold` is a press here.
    pub fn has(&self, hold: u64) -> bool {
        self.presses.iter().any(|p| p.hold == hold)
    }

    /// Whether no finger is on the strip.
    pub fn idle(&self) -> bool {
        self.presses.is_empty()
    }

    /// The lifted key, if one is.
    pub fn lifted(&self) -> Option<Lifted> {
        (self.presses.iter())
            .find(|p| p.state == State::Lifted)
            .and_then(|p| self.lifted_by(p))
    }

    /// Where `p`'s key would land on the rail as last drawn.
    fn lifted_by(&self, p: &Press) -> Option<Lifted> {
        let (rail, count) = self.shown?;
        let dx = p.x + self.scroll - p.along;
        Some(Lifted {
            track: p.track,
            from: p.from,
            to: rail.place(p.from, dx, count),
            dx,
        })
    }

    /// Slides the rail `by` points, within its reach as last laid; returns
    /// the scroll to draw with.
    pub fn slide(&mut self, by: f32) -> f32 {
        self.scroll = (self.scroll + by).clamp(0.0, self.reach());
        self.scroll
    }

    /// How far the rail scrolls as last drawn.
    fn reach(&self) -> f32 {
        self.shown.map_or(0.0, |(rail, count)| rail.reach(count))
    }

    /// Lays the strip on `rail` with `count` keys, `current` the current
    /// track and its place: a track newly current, or moved, scrolls into
    /// view, unless a key is lifted. Returns the scroll to draw with.
    pub fn fit(&mut self, rail: Rail, count: usize, current: Option<(BlockId, usize)>) -> f32 {
        self.shown = Some((rail, count));
        if let Some((_, index)) = current
            && current != self.revealed
            && self.lifted().is_none()
        {
            self.scroll = rail.reveal(index, self.scroll);
            self.revealed = current;
        }
        self.scroll = self.scroll.clamp(0.0, rail.reach(count));
        self.scroll
    }
}

/// How fast a lifted key at `x` scrolls the rail, in points a
/// millisecond: back near the start, on near the end.
fn edge_speed(rail: Rail, x: f32) -> f32 {
    let (start, end) = (rail.view.left() + EDGE, rail.view.right() - EDGE);
    let into = if x < start {
        x - start
    } else if x > end {
        x - end
    } else {
        0.0
    };
    (into * EDGE_RATE).clamp(-FAST, FAST)
}

/// The well's corners: the device's round one at the bottom right.
const WELL: CornerRadius = CornerRadius {
    nw: 10,
    ne: 10,
    sw: 10,
    se: 26,
};
/// A key's corners.
const KEY: CornerRadius = CornerRadius {
    nw: 8,
    ne: 8,
    sw: 8,
    se: 14,
};
/// Inside a key: across and at the top, then at the bottom.
const INSET: f32 = 9.0;
const INSET_BOTTOM: f32 = 8.0;
/// The track's light: a bar across the key's top this far in from its
/// sides and top, this tall, glowing this wide, wider on the current key.
const STRIPE_IN: f32 = 6.0;
const STRIPE: f32 = 8.0;
const STRIPE_CORNER: u8 = 4;
const GLOW: f32 = 8.0;
const GLOW_CURRENT: f32 = 12.0;
const GLOW_ALPHA: f32 = 0.6;
/// The kind icon's size, and its gap after the number.
const KIND: f32 = 12.0;
const KIND_GAP: f32 = 4.0;
/// A name takes two lines at most.
const NAME_ROWS: usize = 2;
/// A muted key's legend opacity: the key itself stays solid.
const OFF: f32 = 0.45;
/// The add place's outline.
const ADD_LINE: f32 = 1.5;
/// A lifted key's ring in its light, and the focus ring and its gap.
const RING: f32 = 2.0;
const FOCUS: f32 = 2.0;
const FOCUS_GAP: f32 = 2.0;
/// A lifted key's shadow, under its own.
const LIFT: Layer = Layer {
    inset: false,
    offset: [0.0, 10.0],
    blur: 22.0,
    spread: -8.0,
    colour: Rgba {
        r: 0,
        g: 0,
        b: 0,
        a: 0x88,
    },
};

/// A track's key as it stands this frame.
struct Face<'a> {
    track: &'a Track,
    index: usize,
    current: bool,
    off: bool,
    lifted: bool,
}

/// Draws the strip in `band`, the device drawn at `scale` pixels a point,
/// lays its keys out for fingers and keys, and collects what they ask for.
pub fn show(
    ui: &Ui,
    (band, scale): (Rect, f32),
    (session, tokens, icons): (&Session, &Tokens, &Icons),
    strip: &mut Strip,
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    paint::rounded_box(ui.painter(), band, WELL, c.recess, &tokens.shadows.well);
    let rail = Rail::of(band);
    let tracks = session.project().tracks();
    let selected = session.selection().track();
    let current = (tracks.iter())
        .position(|t| Some(t.seq) == selected)
        .map(|i| (tracks[i].seq, i));
    // The keys, and after them the key that adds a track.
    let keys = tracks.len() + 1;
    let mut scroll = strip.fit(rail, keys, current);
    let lifted = strip.lifted();
    // The wheel slides the rail, and at either end goes on; a lifted key
    // keeps it where its finger has it.
    if lifted.is_none() {
        let well = ui.interact(rail.view, Id::unique("track rail"), Sense::hover());
        let range = (scroll, rail.reach(keys));
        scroll = strip.slide(wheel::slide(ui, &well, range, scale));
    }
    let mutes = session.mutes();
    let shown = rail.view.expand(RING + FOCUS_GAP);
    let painter = ui.painter().with_clip_rect(shown.intersect(ui.clip_rect()));
    let mut on_top = None;
    for (index, track) in tracks.iter().enumerate() {
        let face = Face {
            track,
            index,
            current: Some(track.seq) == selected,
            off: mutes.silenced(track.seq),
            lifted: lifted.is_some_and(|l| l.track == track.seq),
        };
        let key = rail.key(index, scroll);
        let rect = match lifted {
            Some(l) if face.lifted => key.translate(vec2(l.dx, 0.0)),
            Some(l) => key.translate(vec2(rail.aside(index, l.from, l.to), 0.0)),
            None => key,
        };
        let focused = control(ui, rect, &face, (tracks, strip.play), asks);
        if face.lifted {
            on_top = Some((rect, face, focused));
            continue;
        }
        if rect.intersects(rail.view) {
            draw(&painter, rect, &face, focused, (tokens, icons));
            let owner = id(track.seq).value();
            asks.strip
                .push((owner, rect.intersect(rail.view), track.seq, index));
        }
    }
    let add = rail.key(tracks.len(), scroll);
    if lifted.is_none() && add.intersects(rail.view) {
        adder(ui, (add, rail.view), &painter, (tokens, icons), asks);
    }
    if let Some((rect, face, focused)) = on_top {
        draw(&painter, rect, &face, focused, (tokens, icons));
    }
}

/// The key after the tracks: a press opens the machine picker.
fn adder(
    ui: &Ui,
    (rect, view): (Rect, Rect),
    painter: &Painter,
    look: (&Tokens, &Icons),
    asks: &mut Asks,
) {
    let (tokens, icons) = look;
    let c = &tokens.colours;
    // No key: the key's outline in the add line, and a plus.
    let line = Stroke::new(ADD_LINE, colour(c.add_line));
    painter.rect_stroke(rect, KEY, line, StrokeKind::Inside);
    let side = rect.width().min(rect.height()) * 0.4;
    let glyph = Rect::from_center_size(rect.center(), vec2(side, side));
    icons.plus.paint(painter, glyph, colour(c.add_line));
    let r = ui.interact(
        rect.intersect(view),
        Id::unique("add track"),
        Sense::click(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, Text::AddTrack.name()));
    if r.has_focus() {
        let ring = Stroke::new(FOCUS, colour(c.focus));
        painter.rect_stroke(rect.expand(FOCUS_GAP), KEY, ring, StrokeKind::Outside);
    }
    if crate::view::pressed(ui, &r) {
        asks.actions.push(Action::Pick);
    }
}

/// The key of the track whose sequencer is `seq`.
pub(crate) fn id(seq: BlockId) -> Id {
    Id::unique(("track key", seq))
}

/// The key as a control for keys and assistive tools, read as a button
/// named by its track. Arrows move focus. In Select they also select the
/// track. Enter or Space selects or plays it according to the tab.
fn control(
    ui: &Ui,
    rect: Rect,
    face: &Face<'_>,
    (tracks, play): (&[Track], bool),
    asks: &mut Asks,
) -> bool {
    let seq = face.track.seq;
    let r = ui.interact(rect, id(seq), Sense::focusable_noninteractive());
    let r = if play {
        r
    } else {
        view::tip(r, Text::TrackKey)
    };
    let name = &face.track.name;
    r.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::Button, true, name);
        info.selected = (!play).then_some(face.current);
        info
    });
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if face.off {
            node.set_description(Text::Muted.name());
        }
        node.add_action(accesskit::Action::Click);
    });
    let clicks = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    let focused = r.has_focus();
    let (step, presses) = if focused {
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        ui.input_mut(|i| {
            let mut n = |key| i64::try_from(keys::take(i, Modifiers::NONE, key)).unwrap_or(0);
            let step = n(Key::ArrowRight) - n(Key::ArrowLeft);
            (step, keys::presses(i))
        })
    } else {
        (0, 0)
    };
    if clicks + presses > 0 {
        asks.actions.push(if play {
            Action::TapTrack(seq)
        } else {
            Action::Select(Select::Track(seq))
        });
    }
    let beside = usize::try_from(face.index as i64 + step).ok();
    if let Some(next) = beside.and_then(|i| tracks.get(i)).filter(|_| step != 0) {
        if !play {
            asks.actions.push(Action::Select(Select::Track(next.seq)));
        }
        ui.memory_mut(|m| m.request_focus(id(next.seq)));
    }
    focused
}

/// Moves the track whose sequencer is `track` to `to`, one undo step.
pub fn move_to(track: BlockId, to: usize) -> Action {
    Action::Edit(Command::Topology(TopologyEdit::MoveTrack {
        track,
        index: to,
    }))
}

/// Paints a key: its well-lit face, the level light, the number and kind,
/// the name.
fn draw(painter: &Painter, rect: Rect, face: &Face<'_>, focused: bool, look: (&Tokens, &Icons)) {
    let (tokens, icons) = look;
    let (c, s) = (&tokens.colours, &tokens.styles);
    let [_, led] = light(face.track, c);
    // The pads' own material, alike on every key: the current one is
    // pressed in, the others stand raised. A muted key keeps its body and
    // shadow; its light goes out and its legend fades.
    let fade = if face.off { OFF } else { 1.0 };
    let (fill, ink) = (c.pad, colour(c.pad_ink).gamma_multiply(fade));
    let raised = &tokens.shadows.raise;
    let stands = if face.current {
        &tokens.shadows.press
    } else {
        raised
    };
    let (slot, rect) = (rect, paint::face_in(rect, stands, raised));
    let mut shadow = stands.to_vec();
    if face.lifted {
        shadow.insert(0, LIFT);
    }
    paint::rounded_box(painter, rect, KEY, fill, &shadow);
    if face.lifted {
        let ring = Stroke::new(RING, colour(led));
        painter.rect_stroke(rect, KEY, ring, StrokeKind::Outside);
    }
    if focused {
        let wider = |r: u8| r + FOCUS_GAP as u8;
        let around = CornerRadius {
            nw: wider(KEY.nw),
            ne: wider(KEY.ne),
            sw: wider(KEY.sw),
            se: wider(KEY.se),
        };
        let ring = Stroke::new(FOCUS, colour(c.focus));
        painter.rect_stroke(slot.expand(FOCUS_GAP), around, ring, StrokeKind::Outside);
    }
    let inner = Rect::from_min_max(
        rect.min + vec2(INSET, INSET),
        rect.max - vec2(INSET, INSET_BOTTOM),
    );
    let stripe = Rect::from_min_max(
        rect.min + vec2(STRIPE_IN, STRIPE_IN),
        pos2(rect.right() - STRIPE_IN, rect.top() + STRIPE_IN + STRIPE),
    );
    let (lamp, glow) = match (face.off, face.current) {
        (true, _) => (c.grey_300, None),
        (false, current) => (led, Some(if current { GLOW_CURRENT } else { GLOW })),
    };
    let halo = glow.map(|blur| Layer {
        inset: false,
        offset: [0.0, 0.0],
        blur,
        spread: 0.0,
        colour: Rgba {
            a: (GLOW_ALPHA * 255.0) as u8,
            ..led
        },
    });
    let corners = CornerRadius::same(STRIPE_CORNER);
    paint::rounded_box(painter, stripe, corners, lamp, halo.as_slice());
    // The name sits on the bottom; the number and kind halfway between the
    // light and where a name of two lines would start, so every key's
    // number lines up.
    let label = &s.label_11;
    let line = label.size * label.leading;
    let job = LayoutJob {
        wrap: TextWrapping {
            max_width: inner.width(),
            max_rows: NAME_ROWS,
            break_anywhere: false,
            overflow_character: None,
        },
        ..LayoutJob::single_section(
            face.track.name.to_uppercase(),
            TextFormat {
                font_id: FontId::new(label.size, FontFamily::Proportional),
                extra_letter_spacing: label.tracking * label.size,
                line_height: Some(line),
                color: ink,
                ..TextFormat::default()
            },
        )
    };
    let name = painter.layout_job(job);
    let at = pos2(inner.left(), inner.bottom() - name.size().y);
    painter.galley(at, name, ink);
    let middle = (stripe.bottom() + inner.bottom() - NAME_ROWS as f32 * line) / 2.0;
    let font = FontId::new(s.value_11.size, FontFamily::Monospace);
    let number = painter.layout_no_wrap(format!("{:02}", face.index + 1), font, ink);
    let at = pos2(inner.left(), middle - number.size().y / 2.0);
    let right = at.x + number.size().x;
    painter.galley(at, number, ink);
    let icon = match face.track.kind {
        TrackKind::Drum { .. } => &icons.drum,
        TrackKind::Melodic { .. } => &icons.melodic,
    };
    let kind = Rect::from_center_size(
        pos2(right + KIND_GAP + KIND / 2.0, middle),
        vec2(KIND, KIND),
    );
    icon.paint(painter, kind, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chassis's strip band: 840 by 92.
    fn rail() -> Rail {
        Rail::of(Rect::from_min_size(pos2(26.0, 900.0), vec2(840.0, 92.0)))
    }

    fn at(x: f32) -> Pos2 {
        pos2(x, 950.0)
    }

    /// A strip shown with `count` keys.
    fn strip(count: usize) -> Strip {
        let mut strip = Strip::default();
        strip.fit(rail(), count, None);
        strip
    }

    #[test]
    fn the_wheel_slides_the_rail_within_its_reach() {
        let mut strip = strip(20);
        let reach = rail().reach(20);
        assert!(reach > 50.0, "{reach}");
        assert_eq!(strip.slide(50.0), 50.0);
        assert_eq!(strip.slide(reach), reach, "no further than its end");
        assert_eq!(strip.slide(-2.0 * reach), 0.0, "nor back past its start");
    }

    #[test]
    fn ten_keys_fill_the_rail_inset_by_their_gap() {
        let rail = rail();
        assert_eq!(rail.view, rail.well.shrink(SPACE));
        let first = rail.key(0, 0.0);
        let tenth = rail.key(VISIBLE - 1, 0.0);
        assert_eq!(first.left(), rail.view.left());
        assert!((tenth.right() - rail.view.right()).abs() < 1e-3);
        assert!((rail.key(1, 0.0).left() - first.right() - SPACE).abs() < 1e-4);
        assert_eq!(first.height(), 92.0 - 2.0 * SPACE);
        // Ten keys never scroll; sixteen scroll six keys' worth.
        assert_eq!(rail.reach(VISIBLE), 0.0);
        assert!((rail.reach(16) - 6.0 * rail.pitch()).abs() < 1e-3);
    }

    #[test]
    fn a_key_is_revealed_whole_from_either_side() {
        let rail = rail();
        let pitch = rail.pitch();
        assert_eq!(rail.reveal(3, 0.0), 0.0, "shown already");
        let later = rail.reveal(12, 0.0);
        assert!((rail.key(12, later).right() - rail.view.right()).abs() < 1e-3);
        let back = rail.reveal(1, 4.0 * pitch);
        assert!((rail.key(1, back).left() - rail.view.left()).abs() < 1e-3);
    }

    #[test]
    fn a_lifted_key_lands_past_the_middles_it_crossed() {
        let rail = rail();
        let pitch = rail.pitch();
        assert_eq!(rail.place(2, 0.49 * pitch, 8), 2);
        assert_eq!(rail.place(2, 0.51 * pitch, 8), 3);
        assert_eq!(rail.place(2, -1.6 * pitch, 8), 0);
        assert_eq!(rail.place(2, -9.0 * pitch, 8), 0, "not before the first");
        assert_eq!(rail.place(2, 9.0 * pitch, 8), 7, "nor past the last");
        // Lifted from 2 over 4: 3 and 4 step back; held over 0, 0 and 1
        // step on.
        let aside: Vec<f32> = (0..6).map(|i| rail.aside(i, 2, 4)).collect();
        assert_eq!(aside, [0.0, 0.0, 0.0, -pitch, -pitch, 0.0]);
        let aside: Vec<f32> = (0..4).map(|i| rail.aside(i, 2, 0)).collect();
        assert_eq!(aside, [pitch, pitch, 0.0, 0.0]);
    }

    #[test]
    fn a_tap_selects_and_a_second_soon_after_mutes() {
        let mut s = strip(4);
        let (a, b) = (10, 11);
        s.down(1, a, 0, at(60.0), 0.0);
        assert_eq!(s.up(1, 90.0, false), Some(Ask::Select(a)));
        s.down(2, a, 0, at(60.0), 200.0);
        assert_eq!(
            s.up(2, 90.0 + DOUBLE_MS - 1.0, true),
            Some(Ask::Mute {
                track: a,
                now: true
            })
        );
        // A third tap starts over; a tap too late, or on another key, is
        // a tap.
        s.down(3, a, 0, at(60.0), 500.0);
        assert_eq!(s.up(3, 550.0, false), Some(Ask::Select(a)));
        s.down(4, a, 0, at(60.0), 900.0);
        assert_eq!(s.up(4, 550.0 + DOUBLE_MS, false), Some(Ask::Select(a)));
        s.down(5, b, 1, at(150.0), 950.0);
        assert_eq!(s.up(5, 1000.0, false), Some(Ask::Select(b)));
        assert!(s.idle());
    }

    #[test]
    fn a_resting_press_lifts_its_key_and_moves_the_track() {
        let mut s = strip(8);
        let pitch = rail().pitch();
        let a = 10;
        s.down(1, a, 2, at(300.0), 0.0);
        assert!(!s.tick(HOLD_MS - 1.0), "not yet");
        assert_eq!(s.lifted(), None);
        assert!(s.tick(HOLD_MS));
        assert_eq!(s.lifted().map(|l| l.to), Some(2));
        // A second resting finger waits: one key lifts at a time.
        s.down(2, 11, 5, at(600.0), 0.0);
        assert!(!s.tick(HOLD_MS + 10.0));
        assert!(s.moved(1, at(300.0 + 2.2 * pitch)));
        let lifted = s.lifted().expect("lifted");
        assert_eq!((lifted.from, lifted.to), (2, 4));
        assert!((lifted.dx - 2.2 * pitch).abs() < 1e-3);
        assert_eq!(s.up(1, 900.0, false), Some(Ask::Move { track: a, to: 4 }));
        // Back where it was, it asks nothing.
        s.cancel(2);
        s.down(3, a, 4, at(300.0), 1000.0);
        s.tick(1000.0 + HOLD_MS);
        s.moved(3, at(300.0 + 0.3 * pitch));
        assert_eq!(s.up(3, 1500.0, false), None);
    }

    #[test]
    fn a_lone_key_never_lifts() {
        let mut s = strip(1);
        s.down(1, 10, 0, at(60.0), 0.0);
        assert!(!s.tick(HOLD_MS * 2.0));
        assert_eq!(s.up(1, HOLD_MS * 2.0, false), Some(Ask::Select(10)));
    }

    #[test]
    fn a_slide_before_the_rest_scrolls_instead() {
        let mut s = strip(16);
        let reach = rail().reach(16);
        s.down(1, 10, 3, at(400.0), 0.0);
        assert!(!s.moved(1, at(400.0 - SLOP)), "within the slop");
        // The slop is spent: the rail follows from where the slide began,
        // without a jump.
        assert!(s.moved(1, at(400.0 - SLOP - 1.0)));
        assert!((s.scroll - 1.0).abs() < 1e-4, "{}", s.scroll);
        assert!(!s.tick(HOLD_MS), "a scroll never lifts");
        s.moved(1, at(-2000.0));
        assert_eq!(s.scroll, reach, "no further than the last key");
        s.moved(1, at(2000.0));
        assert_eq!(s.scroll, 0.0, "nor back past the first");
        assert_eq!(s.up(1, 900.0, false), None);
        // Up and down is no slide.
        s.down(2, 10, 3, at(400.0), 1000.0);
        s.moved(2, pos2(400.0, 990.0));
        assert_eq!(s.up(2, 1100.0, false), Some(Ask::Select(10)));
    }

    #[test]
    fn a_lifted_key_near_an_end_scrolls_the_rail_under_it() {
        let mut s = strip(16);
        let rail = rail();
        s.down(1, 10, 8, at(700.0), 0.0);
        s.tick(HOLD_MS);
        // At the very end, held a tenth of a second in steps.
        let end = rail.view.right();
        s.moved(1, at(end));
        let mut now = HOLD_MS;
        for _ in 0..10 {
            now += 10.0;
            s.tick(now);
        }
        let speed = EDGE * EDGE_RATE;
        assert!((s.scroll - speed * 90.0).abs() < 1e-2, "{}", s.scroll);
        // The key went with the rail: it lands further on.
        let lifted = s.lifted().expect("lifted");
        assert!(lifted.dx > end - 700.0 + 70.0);
        // A late frame moves it no more than one step's worth.
        let before = s.scroll;
        s.tick(now + 1000.0);
        assert!((s.scroll - before - speed * LATE_MS as f32).abs() < 1e-2);
        // Away from the ends it rests.
        s.moved(1, at(rail.view.center().x));
        let before = s.scroll;
        s.tick(now + 1100.0);
        s.tick(now + 1200.0);
        assert_eq!(s.scroll, before);
        // Scrolled to the start and held there, it stops at the first key.
        s.moved(1, at(rail.view.left()));
        for i in 0..100 {
            s.tick(now + 1300.0 + 40.0 * f64::from(i));
        }
        assert_eq!(s.scroll, 0.0);
    }

    #[test]
    fn a_new_current_track_scrolls_into_view_but_not_under_a_lifted_key() {
        let rail = rail();
        let mut s = strip(16);
        let (a, b) = (10, 11);
        let scroll = s.fit(rail, 16, Some((a, 14)));
        assert!((rail.key(14, scroll).right() - rail.view.right()).abs() < 1e-3);
        // Scrolled away by hand, it stays: the same track, the same place.
        s.scroll = 0.0;
        assert_eq!(s.fit(rail, 16, Some((a, 14))), 0.0);
        // Moved, it shows again.
        let scroll = s.fit(rail, 16, Some((a, 13)));
        assert!((rail.key(13, scroll).right() - rail.view.right()).abs() < 1e-3);
        s.down(1, b, 2, at(300.0), 0.0);
        s.tick(HOLD_MS);
        let before = s.scroll;
        assert_eq!(s.fit(rail, 16, Some((b, 0))), before);
        // Fewer tracks pull the scroll back.
        assert_eq!(s.fit(rail, 4, None), 0.0);
    }

    #[test]
    fn a_called_off_press_asks_nothing() {
        let mut s = strip(4);
        s.down(1, 10, 1, at(200.0), 0.0);
        s.tick(HOLD_MS);
        assert!(s.lifted().is_some());
        assert!(s.cancel(1));
        assert!(!s.cancel(1));
        assert_eq!(s.lifted(), None);
        assert!(s.idle());
        assert_eq!(s.up(1, 900.0, false), None);
    }

    #[test]
    fn a_muted_key_keeps_its_body_and_fades_its_legend() {
        let project = confu_song::Project::legacy_factory();
        let track = &project.tracks()[0];
        let tokens = Tokens::built_in("studio").expect("a built-in theme");
        let icons = Icons::built_in().expect("the built-in icons read");
        let c = &tokens.colours;
        let paint = |off| {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let face = Face {
                    track,
                    index: 0,
                    current: false,
                    off,
                    lifted: false,
                };
                let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 72.0));
                draw(ui.painter(), rect, &face, false, (&tokens, &icons));
            });
            output.textures_delta.clear();
            let shapes = output.shapes.into_iter().map(|s| s.shape);
            let body = shapes
                .clone()
                .any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == colour(c.pad)));
            let inks: Vec<u8> = (shapes.filter_map(|s| match s {
                egui::Shape::Text(t) => Some(t.galley.job.sections[0].format.color.a()),
                _ => None,
            }))
            .collect();
            (body, inks)
        };
        let (body, inks) = paint(false);
        assert!(body && inks.iter().all(|&a| a == 255), "{inks:?}");
        let (body, inks) = paint(true);
        assert!(body, "the key stays solid");
        assert!(
            !inks.is_empty() && inks.iter().all(|&a| a < 255),
            "{inks:?}"
        );
    }
}
