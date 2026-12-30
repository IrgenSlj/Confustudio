//! The screensaver: after a while with no hands on the device, the Band
//! takes the whole screen, the keys at its left too: a member a track, those
//! the track keys show, and a tip turns under them.
//! Playing, each member hops on its own hits, opens its mouth while its
//! note sounds, nods on the beat and glances along the bar; resting
//! members doze. Stopped, one member at a time blinks, looks, stretches,
//! hops, yawns or waves, and now and then two neighbours play a gag.
//! At a party, thrown by a hold of the master's key, the whole Band jumps
//! on every beat, the tempo's while the music is stopped, and only the key
//! or a tap on the glass ends it.
//! Reduced motion holds everyone still and lights a bar a hit. Any input
//! wakes the screen; a tap on a member wakes it on that member's track.

use core::ops::Range;

use confu_engine::status::{self, Led, Status};
use confu_sdk::PPQ;
use confu_session::Session;
use confu_song::{BlockId, PatternId, slot_of};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::epaint::{CornerRadius, StrokeKind, TextureHandle};
use egui::{
    Align2, Color32, ColorImage, FontFamily, FontId, Id, Painter, Pos2, Rect, Sense, Shape, Stroke,
    TextureOptions, TextureWrapMode, Ui, WidgetInfo, pos2, vec2,
};

use crate::action::Action;
use crate::band::{self, DIM, EMBER, Frame, Mouth, Pose, SAND, WARM};
use crate::seq::light;
use crate::view::SCREEN_CORNER;

/// The Band's widget: it takes the keyboard.
pub fn id() -> Id {
    Id::unique("screensaver")
}
/// Milliseconds with no input before the Band takes the glass: twice as
/// long while the music plays.
pub const STOPPED_MS: f64 = 60_000.0;
pub const PLAYING_MS: f64 = 120_000.0;
/// The most members on the stage at once.
const MOST: usize = 8;
/// Each tip shows this long.
const TIP_MS: f64 = 8_000.0;
/// Every slot this long, stopped, the next member acts.
const ACT_S: f64 = 3.2;
/// A section banner's life, and how long it fades at the end.
const BANNER_MS: f64 = 3_200.0;
const BANNER_FADE_MS: f64 = 400.0;
/// How long a leap lasts at a party.
const JUMP_MS: f32 = 300.0;
/// The ember ring a waking tap sends out.
const RIPPLE_MS: f64 = 420.0;
/// The most hits a sequencer plays between two reports.
const MOST_HITS: u16 = 255;
/// The glass behind the Band.
const BACK: Color32 = Color32::from_rgb(0x10, 0x0b, 0x09);
/// A bubble's and a banner's face.
const CARD: Color32 = Color32::from_rgb(0x1c, 0x17, 0x14);
/// A lightning strike.
const BOLT: Color32 = Color32::from_rgb(0xff, 0xf3, 0xa0);
const TIPS_STOPPED: [Text; 4] = [Text::TipPad, Text::TipShape, Text::TipTempo, Text::TipScene];
const TIPS_PLAYING: [Text; 4] = [
    Text::TipShare,
    Text::TipFill,
    Text::TipCrossfader,
    Text::TipMute,
];

/// What two neighbours act out, now and then.
#[derive(Clone, Copy, PartialEq)]
enum Gag {
    /// They turn to each other and take turns talking.
    Chat,
    /// Lightning strikes the left one.
    Zap,
    /// The left one leapfrogs over its neighbour.
    Leap,
    /// The right one bumps the left over.
    Shove,
}
const GAGS: [Gag; 4] = [Gag::Chat, Gag::Zap, Gag::Leap, Gag::Shove];

/// What a stopped member does in its slot.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Blink,
    Look,
    Stretch,
    Hop,
    Yawn,
    Wave,
}
const ACTS: [Act; 7] = [
    Act::Blink,
    Act::Look,
    Act::Stretch,
    Act::Hop,
    Act::Yawn,
    Act::Wave,
    Act::Look,
];

/// The screensaver's state: whether it shows, when the last input came,
/// and what the engine last played.
#[derive(Default)]
pub struct Saver {
    /// When it took the glass, while it shows.
    shown: Option<f64>,
    /// When the last input came.
    last: f64,
    /// It takes the keyboard when it next draws.
    focus: bool,
    /// It shows for a party.
    party: bool,
    /// Where it lay in the last frame, in points.
    rect: Option<Rect>,
    /// Each track's sequencer, its hit count and when its last hit came.
    hits: Vec<(BlockId, u16, f64)>,
    /// The beat from the song's start, and when it began.
    beat: (u64, f64),
    /// The gear the song follows.
    led: Option<Led>,
    /// The pattern the selected track plays, and a change's banner.
    section: Option<u8>,
    banner: Option<(String, f64)>,
    /// Where a tap woke the screen, and when.
    ripple: Option<(Pos2, f64)>,
    /// The glass's faint dot grid.
    grid: Option<TextureHandle>,
}

/// Which of `tracks` tracks have a member on the stage, `first` the first
/// the track keys show: as many as there is room for from there on, and
/// from before it near the last.
fn cast(tracks: usize, first: usize) -> Range<usize> {
    let first = first.min(tracks.saturating_sub(MOST));
    first..tracks.min(first + MOST)
}

/// The beats into the song at `ticks`.
fn beats(ticks: f64) -> u64 {
    (ticks.max(0.0) / PPQ) as u64
}

impl Saver {
    /// Whether the Band has the glass.
    pub fn shows(&self) -> bool {
        self.shown.is_some()
    }

    /// Input came at `now`: the wait starts over.
    pub fn stir(&mut self, now: f64) {
        self.last = now;
    }

    /// Whether `at`, in points, falls on the Band: a press there wakes it
    /// as a tap, on its release.
    pub fn covers(&self, at: Pos2) -> bool {
        self.shows() && self.rect.is_some_and(|r| r.contains(at))
    }

    /// Milliseconds from `now` until the Band takes the glass, `playing`
    /// or not, if nothing comes first.
    pub fn due(&self, now: f64, playing: bool) -> Option<f64> {
        let wait = if playing { PLAYING_MS } else { STOPPED_MS };
        (!self.shows()).then(|| (self.last + wait - now).max(0.0))
    }

    /// The Band takes the glass at `now`, and the keyboard with it when
    /// `focus`.
    pub fn show(&mut self, now: f64, focus: bool) {
        self.shown = Some(now);
        self.party = false;
        self.focus = focus;
        self.banner = None;
        self.ripple = None;
    }

    /// The Band's party begins at `now`, or ends: whether it is on.
    pub fn party(&mut self, now: f64) -> bool {
        let on = !(self.shows() && self.party);
        if on {
            self.show(now, false);
            self.party = true;
        } else {
            self.wake(None, now);
        }
        on
    }

    /// Input beside the Band at `now` wakes the screen, but ends no party.
    /// Returns whether the Band had the glass.
    pub fn stirred(&mut self, now: f64) -> bool {
        !self.party && self.wake(None, now)
    }

    /// The beat to dance to at `now`, and when it began: the song's while
    /// it plays, else one at `tempo` since the Band came.
    fn dance(&self, now: f64, playing: bool, tempo: f64) -> (u64, f64) {
        let Some(from) = self.shown.filter(|_| !playing) else {
            return self.beat;
        };
        let long = 60_000.0 / tempo.max(1.0);
        let beat = ((now - from).max(0.0) / long).floor();
        (beat as u64, from + beat * long)
    }

    /// Wakes the screen, a ring going out from `at` if a tap woke it.
    /// Returns whether the Band had the glass.
    pub fn wake(&mut self, at: Option<Pos2>, now: f64) -> bool {
        self.last = now;
        self.ripple = at.map(|at| (at, now));
        self.party = false;
        self.shown.take().is_some()
    }

    /// What the engine reported at `now`: each track's hits, the beat and
    /// the section the selected track plays.
    pub fn heard(&mut self, session: &Session, status: &Status, now: f64) {
        let project = session.project();
        let mut next = Vec::with_capacity(project.tracks().len());
        for track in project.tracks() {
            let slot = slot_of(project, track.seq).and_then(|s| u16::try_from(s).ok());
            let Some(head) = slot.and_then(|s| status.playheads.of(s)) else {
                continue;
            };
            let before = self.hits.iter().find(|h| h.0 == track.seq);
            let at = match before {
                Some(&(_, count, _))
                    if (1..=MOST_HITS).contains(&head.hits.wrapping_sub(count)) =>
                {
                    now
                }
                Some(&(_, _, at)) => at,
                None => f64::NEG_INFINITY,
            };
            next.push((track.seq, head.hits, at));
        }
        self.hits = next;
        self.led = Some(status.led);
        let beat = beats(status.ticks);
        if beat != self.beat.0 {
            self.beat = (beat, now);
        }
        let playing = status.flags & status::PLAYING != 0;
        let head = (session.selection().track())
            .filter(|_| playing)
            .and_then(|seq| slot_of(project, seq))
            .and_then(|slot| status.playheads.of(u16::try_from(slot).ok()?));
        let section = head.map(|h| h.pattern);
        if let (Some(was), Some(is)) = (self.section, section)
            && was != is
            && self.shows()
        {
            let name = |p: u8| {
                project
                    .pattern(PatternId(u32::from(p)))
                    .map(|p| p.name.clone())
            };
            if let (Some(was), Some(is)) = (name(was), name(is)) {
                self.banner = Some((format!("{was} → {is}"), now));
            }
        }
        if section.is_some() {
            self.section = section;
        }
    }

    /// When the last hit of `seq` came.
    pub fn hit(&self, seq: BlockId) -> f64 {
        (self.hits.iter().find(|h| h.0 == seq)).map_or(f64::NEG_INFINITY, |h| h.2)
    }

    /// The ember ring a tap sent out as it woke the screen, over whatever
    /// the glass shows now; `calm` sends none.
    pub fn ripple(&mut self, ui: &Ui, now: f64, calm: bool) {
        let Some((at, from)) = self.ripple.filter(|_| !calm) else {
            return;
        };
        let t = ((now - from) / RIPPLE_MS) as f32;
        if t >= 1.0 {
            self.ripple = None;
            return;
        }
        let eased = 1.0 - (1.0 - t).powi(3);
        let radius = 12.0 * (0.4 + 13.6 * eased);
        let ink = colour(EMBER).gamma_multiply(0.9 * (1.0 - eased));
        let width = 2.0 - 1.7 * eased;
        ui.painter()
            .circle_stroke(at, radius, Stroke::new(width, ink));
        ui.ctx().request_repaint();
    }
}

/// The Band over the screen at `rect` at `now`, `playing` or not, `first`
/// the first track whose key shows; `calm` holds it still.
/// A tap wakes the screen, on a member's track if it lands on one.
pub fn show(
    ui: &mut Ui,
    (rect, first): (Rect, usize),
    (session, tokens): (&Session, &Tokens),
    (saver, now, calm): (&mut Saver, f64, bool),
    playing: bool,
    actions: &mut Vec<Action>,
) {
    let Some(from) = saver.shown else { return };
    saver.rect = Some(rect);
    let id = id();
    let r = ui.interact(rect, id, Sense::click());
    let tips = if playing { TIPS_PLAYING } else { TIPS_STOPPED };
    let tip = if saver.party {
        Text::PartyTip
    } else {
        tips[((now - from).max(0.0) / TIP_MS) as usize % tips.len()]
    };
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, Text::WakeScreen.name()));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_description(tip.name()));
    if std::mem::take(&mut saver.focus) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(SCREEN_CORNER), BACK);
    let grid = saver.grid.get_or_insert_with(|| {
        let mut dots = ColorImage::filled([5, 5], Color32::TRANSPARENT);
        dots[(2, 2)] = colour(EMBER).gamma_multiply(0.1);
        let options = TextureOptions {
            wrap_mode: TextureWrapMode::Repeat,
            ..TextureOptions::NEAREST
        };
        ui.ctx().load_texture("screensaver grid", dots, options)
    });
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(rect.width() / 5.0, rect.height() / 5.0));
    painter.image(grid.id(), rect, uv, Color32::WHITE);
    // The tip along the bottom, the Band above it.
    let inner = Rect::from_min_max(rect.min + vec2(18.0, 14.0), rect.max - vec2(18.0, 22.0));
    let tip_font = FontId::new(18.0, FontFamily::Proportional);
    let mark_font = FontId::new(11.0, FontFamily::Monospace);
    let words = painter.layout_no_wrap(tip.name().to_owned(), tip_font, colour(WARM));
    let mark = painter.layout_no_wrap(Text::Tip.name().to_uppercase(), mark_font, colour(EMBER));
    let wide = mark.size().x + 8.0 + words.size().x;
    let y = inner.bottom() - words.size().y;
    let x = inner.center().x - wide / 2.0;
    let mark_y = y + (words.size().y - mark.size().y) / 2.0;
    painter.galley(pos2(x, mark_y), mark, colour(EMBER));
    painter.galley(pos2(x + wide - words.size().x, y), words, colour(WARM));
    let stage = Rect::from_min_max(inner.min, pos2(inner.right(), y - 8.0));
    let cast = cast(session.project().tracks().len(), first);
    let band = Band::of(stage, cast.len());
    let seconds = (now - from) / 1000.0;
    paint(
        &painter,
        (&band, cast.clone()),
        (session, tokens),
        saver,
        (now, seconds, playing, calm),
    );
    if r.clicked() {
        let pointer = r.interact_pointer_pos();
        let track = pointer
            .and_then(|at| band.member_at(at))
            .and_then(|i| session.project().tracks().get(cast.start + i))
            .map(|t| t.seq);
        actions.push(Action::Wake { track, at: pointer });
    }
    if calm {
        // Still, it changes only with a tip or a hit.
        let next = TIP_MS - (now - from).max(0.0) % TIP_MS;
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(next / 1000.0));
    } else {
        ui.ctx().request_repaint();
    }
}

/// Where the members stand in a stage.
struct Band {
    stage: Rect,
    n: usize,
    /// Points between two members, and between their dots.
    span: f32,
    c: f32,
    ground: f32,
    /// The first member's x.
    x0: f32,
    /// The highest a member's head reaches.
    top: f32,
}

impl Band {
    fn of(stage: Rect, tracks: usize) -> Self {
        let n = tracks.max(1);
        let span = (118.0_f32).min((stage.width() - 60.0) / n as f32).max(1.0);
        let c = (span / 17.0).clamp(2.5, 6.0);
        let ground = stage.top() + stage.height() * 0.66;
        let x0 = stage.center().x - span * (n as f32 - 1.0) / 2.0;
        Self {
            stage,
            n,
            span,
            c,
            ground,
            x0,
            top: ground - 16.0 * c - 20.0,
        }
    }

    /// The member standing at `at`, if a tap there is near one.
    fn member_at(&self, at: Pos2) -> Option<usize> {
        let i = ((at.x - self.x0) / self.span).round();
        let near = i >= 0.0
            && (i as usize) < self.n
            && (at.x - (self.x0 + i * self.span)).abs() <= self.span / 2.0
            && (self.top..=self.ground + 48.0).contains(&at.y);
        near.then_some(i as usize)
    }
}

/// `f`'s rise and fall between `a` and `b` of a slot's `t`.
fn arc(t: f32, a: f32, b: f32) -> f32 {
    if t > a && t < b {
        ((t - a) / (b - a) * std::f32::consts::PI).sin()
    } else {
        0.0
    }
}

/// A member's leap at a party `since` milliseconds after the beat: sets
/// its pose, neighbours leaning apart by `side`, and returns its lift.
fn jump(pose: &mut Pose, since: f32, side: usize) -> f32 {
    let left = 1.0 - (since / JUMP_MS).clamp(0.0, 1.0);
    let side = if side.is_multiple_of(2) { -1.0 } else { 1.0 };
    pose.tilt = side * 0.15 * left;
    pose.look = side;
    pose.blink = false;
    pose.nod = false;
    pose.act = (left > 0.0).then_some(Frame::Hop);
    (left * std::f32::consts::PI).sin()
}

/// One member of a gag's pair `t` through the slot: sets its pose and
/// returns its lift. `left` is the pair's left member.
fn gag_pose(gag: Gag, left: bool, t: f32, pose: &mut Pose, c: f32) -> f32 {
    let side = if left { 1.0 } else { -1.0 };
    match gag {
        Gag::Chat => {
            let on = t < 0.85;
            pose.look = if on { side } else { 0.0 };
            let talker = ((t * 8.0) as u32).is_multiple_of(2) == left;
            if on && talker && (t * 24.0).fract() < 0.6 {
                pose.mouth = Mouth::Open;
            }
            pose.tilt = if on { 0.08 * side } else { 0.0 };
            if on {
                pose.act = Some(Frame::Chat);
            }
            0.0
        }
        Gag::Zap if !left => {
            pose.look = if t > 0.2 && t < 0.7 { -1.0 } else { 0.0 };
            if t > 0.25 && t < 0.6 {
                pose.mouth = Mouth::Round;
            }
            0.0
        }
        // Struck: a jolt up, a frizzled stretch, a dizzy wobble, a blink.
        Gag::Zap => {
            if t > 0.16 && t < 0.5 {
                pose.act = Some(Frame::Zapped);
            }
            pose.tilt = if t > 0.4 && t < 0.8 {
                (t * 40.0).sin() * 0.18
            } else {
                0.0
            };
            pose.blink = t > 0.8;
            arc(t, 0.16, 0.34) * 6.0 * c
        }
        Gag::Leap if left => {
            pose.tilt = arc(t, 0.15, 0.55) * 0.5;
            pose.look = 1.0;
            if t > 0.15 && t < 0.55 {
                pose.act = Some(Frame::Hop);
            }
            arc(t, 0.15, 0.55) * 11.0 * c
        }
        // The one leapt over ducks and shuts its eyes.
        Gag::Leap => {
            if t > 0.2 && t < 0.5 {
                pose.act = Some(Frame::Duck);
            }
            0.0
        }
        Gag::Shove if left => {
            pose.tilt = -arc(t, 0.3, 0.75) * 0.45;
            if t > 0.3 && t < 0.6 {
                pose.mouth = Mouth::Round;
            }
            arc(t, 0.3, 0.45) * 2.0 * c
        }
        Gag::Shove => {
            pose.tilt = -arc(t, 0.15, 0.35) * 0.3;
            pose.look = -1.0;
            if t > 0.4 && t < 0.7 {
                pose.mouth = Mouth::Open;
            }
            0.0
        }
    }
}

/// The beat lights, the stage's edge, the members, their names and a
/// section's banner.
fn paint(
    painter: &Painter,
    (band, cast): (&Band, Range<usize>),
    (session, tokens): (&Session, &Tokens),
    saver: &mut Saver,
    (now, seconds, playing, calm): (f64, f64, bool, bool),
) {
    let Band {
        stage,
        n,
        span,
        c,
        ground,
        x0,
        ..
    } = *band;
    let party = saver.party;
    let (beat_count, beat_at) = if party {
        saver.dance(now, playing, crate::app::tempo(session, saver.led))
    } else {
        saver.beat
    };
    let beat = (beat_count % 4) as usize;
    // Four beat lights, beat one larger, with an ember ring as each lands.
    let ring = ((now - beat_at) / 300.0) as f32;
    for i in 0..4 {
        let on = (playing || party) && beat == i;
        let radius = if i == 0 { 7.0 } else { 5.0 };
        let at = pos2(
            stage.center().x - 54.0 + i as f32 * 36.0,
            stage.top() + 26.0,
        );
        let ink = colour(WARM).gamma_multiply(if on { 1.0 } else { 0.12 });
        painter.circle_filled(at, radius, ink);
        if on && !calm && ring < 1.0 {
            let ember = colour(EMBER).gamma_multiply(0.5 * (1.0 - ring));
            painter.circle_stroke(at, radius + 10.0 * ring, Stroke::new(2.0, ember));
        }
    }
    // The stage's edge: the floor's red dashes.
    let edge = colour(tokens.colours.band_floor);
    let mut x = stage.left() + 2.0;
    while x < stage.right() - 2.0 {
        painter.rect_filled(
            Rect::from_min_size(pos2(x, ground + 4.0), vec2(4.0, 2.0)),
            CornerRadius::ZERO,
            edge,
        );
        x += 8.0;
    }
    // Stopped, every slot the next member acts; every third slot two
    // neighbours play a gag instead, and now and then while playing.
    let slot = (seconds / ACT_S) as usize;
    let actor = slot % n;
    let act = ACTS[(slot / n) % ACTS.len()];
    let progress = ((seconds % ACT_S) / 1.4) as f32;
    let gag_slot = !calm && !party && n > 1 && slot % (if playing { 7 } else { 3 }) == 2;
    let gag = gag_slot.then(|| GAGS[(slot / 3) % GAGS.len()]);
    let pair = (slot / 3) % (n - 1).max(1);
    let gag_t = ((seconds % ACT_S) / ACT_S) as f32;
    if gag == Some(Gag::Zap) && gag_t < 0.18 {
        bolt(
            painter,
            x0 + pair as f32 * span,
            ground - 16.0 * c - 8.0,
            gag_t / 0.18,
            stage.top(),
        );
    }
    let nod = ((now - beat_at) / 140.0) as f32;
    let project = session.project();
    let mutes = session.mutes();
    let names = FontId::new(11.0, FontFamily::Monospace);
    for (i, track) in project.tracks()[cast].iter().enumerate() {
        let member = band::member_of(track);
        let muted = mutes.silenced(track.seq);
        let led = light(track, tokens)[1];
        let mut pose = Pose {
            muted,
            ..Pose::default()
        };
        let x = x0 + i as f32 * span;
        let mut lift = 0.0;
        if playing {
            let age = (now - saver.hit(track.seq)) / 1000.0;
            let k = if muted { 0.0 } else { band::hit_energy(age) };
            pose.k = k;
            if !muted && age < 0.22 {
                pose.mouth = Mouth::Open;
            }
            if !calm && !muted {
                lift += k * 16.0;
                if nod < 1.0 {
                    lift -= 2.0 * (1.0 - nod);
                    pose.nod = true;
                }
            }
            if calm {
                // A bar under each member lights with its hits.
                pose.still = true;
                let alpha = if muted { 0.1 } else { 0.15 + 0.85 * k };
                let bar = Rect::from_min_size(pos2(x - 12.0, ground + 14.0), vec2(24.0, 5.0));
                painter.rect_filled(bar, CornerRadius::ZERO, colour(led).gamma_multiply(alpha));
            }
            if !muted {
                pose.look = [-1.0, -0.4, 0.4, 1.0][beat];
            }
        } else {
            pose.still = calm;
            pose.blink = band::idle_blink(i, seconds);
            if i == actor && progress < 1.0 {
                let up = (progress * std::f32::consts::PI).sin();
                match act {
                    Act::Blink => pose.blink = progress > 0.4 && progress < 0.6,
                    Act::Look => pose.look = if progress < 0.5 { -1.0 } else { 1.0 },
                    Act::Stretch if !calm && up > 0.3 => pose.act = Some(Frame::Stretch),
                    Act::Hop if !calm => {
                        lift += up * 14.0;
                        pose.act = Some(Frame::Hop);
                    }
                    Act::Yawn => pose.mouth = Mouth::Round,
                    Act::Wave if !calm => pose.act = Some(Frame::Wave),
                    _ => {}
                }
            } else {
                // The others look toward the middle.
                pose.look = (i as f32 - (n as f32 - 1.0) / 2.0) / -((n as f32 - 1.0).max(1.0));
            }
        }
        if party && !calm && !muted {
            lift += jump(&mut pose, (now - beat_at) as f32, i + beat) * 9.0 * c;
        }
        let in_gag = gag.filter(|_| (i == pair || i == pair + 1) && !muted);
        if let Some(gag) = in_gag {
            lift += gag_pose(gag, i == pair, gag_t, &mut pose, c);
            if gag == Gag::Chat && pose.mouth != Mouth::Shut {
                bubble(painter, pos2(x, ground - 16.0 * c - lift - 14.0), i == pair);
            }
        }
        pose.lift = lift;
        let inks = [tokens.colours.milk_50, tokens.colours.grey_400, led];
        band::draw(painter, (member, x, ground, c), inks, &pose, calm);
        let (name_ink, rest_ink) = (colour(led), colour(DIM).gamma_multiply(0.7));
        let name: String = track.name.to_uppercase().chars().take(6).collect();
        let name_ink = if muted {
            colour(DIM).gamma_multiply(0.6)
        } else {
            name_ink
        };
        painter.text(
            pos2(x, ground + 30.0),
            Align2::CENTER_BOTTOM,
            name,
            names.clone(),
            name_ink,
        );
        if muted {
            let resting = Text::Resting.name().to_uppercase();
            painter.text(
                pos2(x, ground + 44.0),
                Align2::CENTER_BOTTOM,
                resting,
                names.clone(),
                rest_ink,
            );
        }
    }
    // A section's banner slides in, holds and fades.
    let Some((text, at)) = saver.banner.clone().filter(|_| playing) else {
        return;
    };
    let age = now - at;
    if age > BANNER_MS {
        saver.banner = None;
        return;
    }
    let slide = if calm {
        1.0
    } else {
        (age / 500.0).min(1.0) as f32
    };
    let eased = 1.0 - (1.0 - slide).powi(3);
    let fade = if age > BANNER_MS - BANNER_FADE_MS {
        ((BANNER_MS - age) / BANNER_FADE_MS) as f32
    } else {
        1.0
    };
    let font = FontId::new(18.0, FontFamily::Monospace);
    let galley = painter.layout_no_wrap(text, font, colour(WARM).gamma_multiply(fade));
    let w = galley.size().x + 40.0;
    let left = stage.center().x - w / 2.0 + (1.0 - eased) * stage.width() * 0.6;
    let card = Rect::from_min_size(pos2(left, stage.top() + 44.0), vec2(w, 32.0));
    let edge = Stroke::new(2.0, colour(EMBER).gamma_multiply(fade));
    painter.rect(
        card,
        CornerRadius::ZERO,
        CARD.gamma_multiply(fade),
        edge,
        StrokeKind::Inside,
    );
    let at = card.center() - galley.size() / 2.0;
    painter.galley(at, galley, colour(WARM));
}

/// A zig-zag strike from the stage's `top` down to `y` at `x`, `t` 0–1
/// through its flash.
fn bolt(painter: &Painter, x: f32, y: f32, t: f32, top: f32) {
    let fade = if t < 0.5 { 1.0 } else { 2.0 - 2.0 * t };
    let down = y - top;
    let points = vec![
        pos2(x + 8.0, top),
        pos2(x - 6.0, top + down * 0.4),
        pos2(x + 6.0, top + down * 0.55),
        pos2(x - 4.0, y),
    ];
    painter.add(Shape::line(
        points,
        Stroke::new(3.0, BOLT.gamma_multiply(fade)),
    ));
}

/// A speech bubble with three dots over a talking member at `at`.
fn bubble(painter: &Painter, at: Pos2, left: bool) {
    let x = at.x + if left { 10.0 } else { -34.0 };
    let card = Rect::from_min_size(pos2(x, at.y - 14.0), vec2(24.0, 14.0));
    painter.rect_filled(card, CornerRadius::same(5), colour(SAND));
    for d in 0..3 {
        let dot = Rect::from_min_size(pos2(x + 5.0 + d as f32 * 6.0, at.y - 8.0), vec2(3.0, 3.0));
        painter.rect_filled(dot, CornerRadius::ZERO, CARD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_waits_longer_while_playing_and_wakes_once() {
        let mut saver = Saver::default();
        saver.stir(1_000.0);
        assert_eq!(saver.due(1_000.0, false), Some(STOPPED_MS));
        assert_eq!(saver.due(1_000.0, true), Some(PLAYING_MS));
        saver.show(40_000.0, false);
        assert_eq!(saver.due(40_000.0, false), None);
        assert!(saver.wake(None, 41_000.0) && !saver.wake(None, 41_000.0));
        assert_eq!(saver.due(41_000.0, false), Some(STOPPED_MS));
    }

    #[test]
    fn the_stage_shows_the_tracks_whose_keys_do_and_at_most_eight() {
        assert_eq!(cast(7, 0), 0..7);
        assert_eq!(cast(7, 3), 0..7, "all there is room for");
        assert_eq!(cast(12, 0), 0..8);
        assert_eq!(cast(12, 2), 2..10);
        assert_eq!(cast(12, 9), 4..12, "eight still, at the end");
        assert_eq!(cast(0, 0), 0..0);
    }

    #[test]
    fn a_tap_finds_the_member_it_lands_on() {
        let band = Band::of(Rect::from_min_size(Pos2::ZERO, vec2(660.0, 200.0)), 6);
        let foot = band.ground - 4.0;
        assert_eq!(band.member_at(pos2(band.x0, foot)), Some(0));
        assert_eq!(
            band.member_at(pos2(band.x0 + 5.0 * band.span, foot)),
            Some(5)
        );
        assert_eq!(
            band.member_at(pos2(band.x0 + 2.4 * band.span, foot)),
            Some(2)
        );
        assert_eq!(band.member_at(pos2(band.x0, band.top - 1.0)), None);
        assert_eq!(band.member_at(pos2(band.x0 - band.span, foot)), None);
    }
}
