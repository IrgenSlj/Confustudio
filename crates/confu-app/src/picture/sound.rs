//! The pictures of the instrument's sound: its filter, over the sound
//! itself on PERFORM, a note's loudness, a drum's voice and an
//! oscillator's wave, each drawn by the instrument's own code. The points
//! on them move what the sliders beside them move; while a step is held,
//! they lock it.

use std::sync::Arc;

use confu_sdk::ModuleDescriptor;
use confu_song::{BlockId, Project, Track, TrackKind, descriptor};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::Role;
use egui::{Align2, Color32, Id, Pos2, Rect, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::hand::{self, Point, way};
use super::{
    GAP, HZ, LINE, POINTS, RATE, RULE, SPLIT, Scene, TYPE, across, axis, bands, heard, mono,
    spectrum, under,
};
use crate::action::Action;
use crate::asks::{Asks, pressed};
use crate::banks::{self, Page};
use crate::control::{Locks, Param, Target};
use crate::curved::Curves as Curved;
use crate::node::node;
use crate::seq::Focus;

/// The filter's loudest and quietest, in decibels, how far under the
/// picture's top it passes sound whole, and how far under it a peak ends.
const FILTER_DB: f32 = 48.0;
const PASSES: f32 = 102.0;
const PEAK: f32 = 66.0;
/// The bar of the envelope's reach stands this far under the top, and a
/// drag of this many points up turns the resonance from end to end.
const SWEEP: f32 = 42.0;
const RISE: f32 = 120.0;
/// The filter's own envelope at the top left: its width and height.
const SMALL: [f32; 2] = [96.0, 24.0];
/// A note's parts across the picture, as shares of it: a time's whole
/// travel and how long the key stays down after the decay; and the room
/// the attack, the decay and the release have at their shortest.
const TIME: f32 = 0.17;
const DOWN: f32 = 0.2;
const LEAST: [f32; 3] = [14.0, 48.0, 48.0];
/// How far under the top a note's peak stands, and a wave's.
const CREST: f32 = 28.0;
const WAVE: [f32; 2] = [80.0, 46.0];
/// The second oscillator's furthest detune, as a share of the picture.
const APART: f32 = 0.2;
/// A drum's decay stands at least this far from the picture's ends.
const ENDS: f32 = 48.0;

/// What a page of the instrument's sound shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The filter, at rest and at its envelope's peak; over the sound, or
    /// filled with its bands.
    Filter { live: bool },
    /// The loudness of a note, held then let go.
    Envelope,
    /// The loudness of one drum voice.
    Voice(i32),
    /// The oscillators' wave.
    Source,
}

impl View {
    /// What `page` of `track` shows, if its instrument can draw it.
    pub fn of(project: &Project, track: &Track, page: Page) -> Option<Self> {
        let module = project.topology().voice(track.target)?.instrument.module;
        let synth = module == "confu.synth";
        if let TrackKind::Drum { note } = track.kind {
            let own = matches!(module, "confu.drums" | "confu.kit")
                && matches!(page, Page::Sound | Page::Amp);
            return own.then_some(Self::Voice(note as i32));
        }
        let draws = synth || matches!(module, "confu.poly" | "confu.mono" | "confu.acid");
        match page {
            _ if !draws => None,
            Page::Main => Some(Self::Filter { live: true }),
            Page::Filter => Some(Self::Filter { live: false }),
            Page::Amp => Some(Self::Envelope),
            Page::Sound => synth.then_some(Self::Source),
            Page::Mix | Page::Step | Page::Tune => None,
        }
    }

    /// What its points do, in a line.
    pub fn hint(self) -> Text {
        match self {
            Self::Filter { .. } => Text::HintFilter,
            Self::Envelope => Text::HintEnvelope,
            Self::Voice(_) => Text::HintVoice,
            Self::Source => Text::HintSource,
        }
    }
}

/// The instrument whose sound shows.
struct Voice<'a> {
    project: &'a Project,
    track: &'a Track,
    module: &'static ModuleDescriptor,
    held: Option<Locks>,
    /// What the curves do to it now.
    curved: Curved,
}

impl Voice<'_> {
    /// The value `param` shows.
    fn value(&self, param: &Param) -> f32 {
        self.curved.value(param, self.project) as f32
    }

    /// Where on its travel `param` shows.
    fn along(&self, param: &Param) -> f32 {
        self.curved.along(param, self.project) as f32
    }

    /// Its param called one of `ids`.
    fn param(&self, ids: &[&str]) -> Option<Param> {
        let found = (ids.iter()).find_map(|id| Param::of(self.project, self.track.target, id));
        found.map(|p| Param {
            lock: self.held,
            ..p
        })
    }

    /// That param's travel, 0 without one.
    fn travel(&self, ids: &[&str]) -> f32 {
        self.param(ids).map_or(0.0, |p| self.along(&p))
    }

    fn values(&self) -> Vec<f32> {
        (self.module.params.iter())
            .map(|p| {
                let param = Param {
                    block: self.track.target,
                    descriptor: p,
                    lock: self.held,
                };
                self.value(&param)
            })
            .collect()
    }
}

/// Curves already worked out: from 0 at the foot to 1 at the top, or in
/// decibels, and what its width spans.
struct Curves {
    of: (BlockId, View, Vec<f32>),
    main: Vec<f32>,
    ghost: Vec<f32>,
}

/// The curves of `view`, worked out again only when a value changes.
fn kept(
    ui: &Ui,
    of: (BlockId, View, Vec<f32>),
    make: impl FnOnce(&[f32]) -> [Vec<f32>; 2],
) -> Arc<Curves> {
    let id = Id::unique("sound preview");
    let kept = ui.data(|d| d.get_temp::<Arc<Curves>>(id));
    kept.filter(|c| c.of == of).unwrap_or_else(|| {
        let [main, ghost] = make(&of.2);
        let curves = Arc::new(Curves { of, main, ghost });
        ui.data_mut(|d| d.insert_temp(id, curves.clone()));
        curves
    })
}

/// Shows `view` in `rect`, locking `held`, a step or a scene, if one is held.
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    scene: &Scene,
    (focus, track, view, held): (&Focus, &Track, View, Option<Locks>),
    ink: Color32,
    asks: &mut Asks,
) {
    let project = scene.session.project();
    let module = (project.topology().voice(focus.track.target)).map(|v| v.instrument.module);
    let Some(module) = module.and_then(descriptor) else {
        return;
    };
    let voice = Voice {
        project,
        track,
        module,
        held,
        curved: asks.curves.clone(),
    };
    let plot = rect
        .shrink2(vec2(GAP, 0.0))
        .with_max_y(rect.bottom() - LINE);
    let on = (scene, focus, &voice);
    match view {
        View::Filter { live } => filter(ui, plot, on, live, ink, asks),
        View::Envelope => envelope(ui, plot, on, ink, asks),
        View::Voice(note) => drum(ui, plot, on, note, ink, asks),
        View::Source => source(ui, plot, on, ink, asks),
    }
}

type On<'a> = (&'a Scene<'a>, &'a Focus<'a>, &'a Voice<'a>);

/// How many octaves the filter's envelope opens it at the most, and where
/// the envelope stands while the cutoff is where its knob says.
fn sweep(module: &str, voice: &Voice) -> (f32, f32) {
    use confu_modules::{acid, mono, poly};
    match module {
        "confu.poly" if voice.travel(&["env_polarity"]) >= 0.5 => (-poly::ENV_SPAN, 0.0),
        "confu.poly" => (poly::ENV_SPAN, 0.0),
        "confu.mono" => (mono::CONTOUR_SPAN, 0.0),
        "confu.acid" => (
            acid::ENV_SPAN - acid::ENV_DROP,
            acid::ENV_DROP / acid::ENV_SPAN,
        ),
        // The synth's amount is itself in octaves.
        _ => {
            let amount = voice.param(&["env_amount"]);
            (amount.map_or(0.0, |p| p.descriptor.max), 0.0)
        }
    }
}

/// The filter: its curve, dashed where its envelope takes it, with a bar
/// as long as that; over the track's spectrum, or filled by its bands with
/// the envelope's decay beside it.
fn filter(
    ui: &mut Ui,
    plot: Rect,
    (scene, focus, voice): On,
    live: bool,
    ink: Color32,
    asks: &mut Asks,
) {
    use confu_modules::{acid, mono, poly, synth};
    let c = &scene.tokens.colours;
    let label = (Role::Image, Text::FilterPreview.name());
    let ui = node(ui, plot.with_max_y(plot.bottom() + LINE), "preview", label);
    let painter = ui.painter();
    let module = voice.module.id;
    let (octaves, rest) = sweep(module, voice);
    let view = View::Filter { live };
    let curves = kept(&ui, (voice.track.target, view, voice.values()), |values| {
        let response = match module {
            "confu.poly" => poly::filter_response_db,
            "confu.mono" => mono::filter_response_db,
            "confu.acid" => acid::filter_response_db,
            _ => synth::filter_response_db,
        };
        [rest, 1.0].map(|env| heard().map(|hz| response(values, env, hz, RATE)).collect())
    });
    let passes = plot.top() + PASSES;
    let scale = (plot.bottom() - passes) / FILTER_DB;
    let y = |db: f32| (passes - db * scale).clamp(plot.top() + PEAK, plot.bottom());
    let line = |curve: &[f32]| -> Vec<Pos2> {
        (heard().zip(curve))
            .map(|(hz, &db)| pos2(across(plot, hz), y(db)))
            .collect()
    };
    let (main, ghost) = (line(&curves.main), line(&curves.ghost));
    let colours = bands(c);
    if live {
        let playing = scene
            .engine
            .is_some_and(|s| s.flags & super::status::PLAYING != 0);
        let block = super::ends(voice.project, focus.track).filter(|_| playing);
        spectrum(
            &ui,
            plot.with_min_y(passes + GAP),
            scene,
            block,
            (colours, 1.0),
            asks,
        );
    } else {
        for (ends, ink) in SPLIT.windows(2).zip(colours) {
            let band = across(plot, ends[0])..=across(plot, ends[1]);
            let inks = [0.75, 0.4].map(|a| ink.gamma_multiply(a));
            let part = painter.with_clip_rect(Rect::from_x_y_ranges(band, plot.y_range()));
            part.add(under(&main, plot.bottom(), inks));
        }
    }
    axis(painter, plot.with_min_y(plot.top() + SWEEP), c);
    let at = |points: &[Pos2], x: f32| level(points, x);

    let mut points = Vec::new();
    let cut = voice.param(&["cutoff"]);
    let hz = cut.map_or(HZ[0], |p| voice.value(&p));
    let corner = pos2(across(plot, hz), at(&main, across(plot, hz)));
    let per_octave = plot.width() / (HZ[1] / HZ[0]).log2();
    if let Some(cut) = cut {
        let (min, max) = (cut.descriptor.min, cut.descriptor.max);
        let res = voice.param(&["resonance", "emphasis"]);
        points.push(Point {
            at: corner,
            ways: [
                way(Target::Param(cut), (max / min).log2() * per_octave),
                res.and_then(|p| way(Target::Param(p), -RISE)),
            ],
            ink: colour(c.milk_50),
        });
    }
    let faint = Stroke::new(1.5, ink);
    if let Some(amount) = voice.param(&["env_amount", "contour", "env_mod"]) {
        let reach = octaves * per_octave;
        let to = corner.x + reach * voice.along(&amount);
        let to = to.clamp(plot.left(), plot.right());
        let bar = plot.top() + SWEEP;
        let past = |p: &Pos2| (p.x - corner.x) * reach.signum() >= 0.0;
        let ghost: Vec<Pos2> = ghost.into_iter().filter(past).collect();
        painter.extend(Shape::dashed_line(&ghost, faint, 4.0, 4.0));
        painter.hline(
            corner.x.min(to)..=corner.x.max(to),
            bar,
            Stroke::new(3.0, ink),
        );
        painter.vline(corner.x, bar - 6.0..=bar + 6.0, Stroke::new(2.0, ink));
        points.push(Point {
            at: pos2(to, bar),
            ways: [way(Target::Param(amount), reach), None],
            ink,
        });
    }
    let decay = voice.param(&["filter_decay", "f_decay", "decay"]);
    if let Some(decay) = decay.filter(|_| !live && module != "confu.poly") {
        let foot = plot.top() + SMALL[1];
        let top = plot.top();
        let to = plot.left() + 24.0 + voice.along(&decay) * (SMALL[0] - 24.0);
        let fall = |n: usize| {
            let t = n as f32 / 24.0;
            let x = plot.left() + 4.0 + t * (SMALL[0] - 4.0);
            let gone = (x - plot.left() - 4.0) / (to - plot.left() - 4.0);
            pos2(x, foot - (foot - top) * (-3.0 * gone).exp())
        };
        let shape: Vec<Pos2> = core::iter::once(pos2(plot.left(), foot))
            .chain((0..=24).map(fall))
            .collect();
        painter.add(under(&shape, foot, [ink.gamma_multiply(0.3); 2]));
        let y = level(&shape, to);
        painter.line(shape, faint);
        let words = pos2(plot.left() + SMALL[0] + 8.0, foot - 7.0);
        painter.text(
            words,
            Align2::LEFT_CENTER,
            Text::SlDecay.name().to_uppercase(),
            mono(TYPE - 1.0),
            ink,
        );
        points.push(Point {
            at: pos2(to, y),
            ways: [way(Target::Param(decay), SMALL[0] - 24.0), None],
            ink,
        });
    }
    painter.line(main.clone(), Stroke::new(2.0, colour(c.milk_50)));
    let line = |x| at(&main, x);
    hand::show(&ui, (plot, "filter"), scene, &points, &line, asks);
}

/// How high `points`, left to right, stand at `x`.
pub fn level(points: &[Pos2], x: f32) -> f32 {
    let after = points.partition_point(|p| p.x < x);
    match (
        after.checked_sub(1).and_then(|i| points.get(i)),
        points.get(after),
    ) {
        (Some(a), Some(b)) => a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x).max(f32::EPSILON),
        (Some(p), None) | (None, Some(p)) => p.y,
        (None, None) => 0.0,
    }
}

/// A note's loudness. Each time stretches its own part, so the finger
/// stays on its point; the instrument's envelope draws each part's shape.
fn envelope(ui: &mut Ui, plot: Rect, (scene, _, voice): On, ink: Color32, asks: &mut Asks) {
    use confu_modules::{acid, mono, poly, synth};
    let c = &scene.tokens.colours;
    let [attack, decay, release]: [&[&str]; 3] =
        [&["attack", "a_attack"], &["decay", "a_decay"], &["release"]];
    let shaped = voice.param(attack).is_some();
    let wide = plot.width();
    let long = |ids, least: f32| least + voice.travel(ids) * TIME * wide;
    let a = long(attack, LEAST[0]);
    let d = a + long(decay, LEAST[1]);
    let hold = d + DOWN * wide;
    let r = hold + long(release, LEAST[2]);
    let mut values = voice.values();
    let ms = |ids: &[&str]| voice.param(ids).map_or(0.0, |p| voice.value(&p));
    let seconds = if shaped {
        for (ids, to) in [(attack, a), (decay, d - a), (release, r - hold)] {
            let at = ids.iter().find_map(|id| voice.module.param_index(id));
            if let Some(at) = at {
                values[at] = to;
            }
        }
        (ms(attack) + ms(decay) + ms(release)) / 1000.0
    } else {
        0.0
    };
    let name = Text::EnvelopePreview.with(span(seconds));
    let ui = node(
        ui,
        plot.with_max_y(plot.bottom() + LINE),
        "preview",
        (Role::Image, &name),
    );
    let painter = ui.painter();
    let module = voice.module.id;
    let curves = kept(
        &ui,
        (voice.track.target, View::Envelope, values),
        |values| {
            let curve = match module {
                "confu.poly" => poly::amp_curve,
                "confu.mono" => mono::amp_curve,
                "confu.acid" => acid::amp_curve,
                _ => synth::amp_curve,
            };
            let mut main = vec![0.0; 2 * POINTS];
            curve(values, hold, wide / 1000.0, &mut main);
            [main, Vec::new()]
        },
    );
    let top = plot.top() + CREST;
    let main = shape(plot.with_min_y(top), &curves.main);
    painter.add(under(
        &main,
        plot.bottom(),
        [0.8, 0.4].map(|a| ink.gamma_multiply(a)),
    ));
    let grey = colour(c.grey_400);
    painter.hline(
        plot.x_range(),
        plot.bottom(),
        Stroke::new(1.0, grey.gamma_multiply(0.6)),
    );
    let warm = colour(c.band_high);
    painter.line(main.clone(), Stroke::new(2.0, warm));
    let y = |x: f32| level(&main, x);
    let mut points = Vec::new();
    if shaped {
        let words = |x: f32, to, words: &str| {
            let at = pos2(plot.left() + x, plot.bottom() + 4.0);
            painter.text(at, to, words, mono(TYPE - 1.0), grey);
        };
        let sustain = d + DOWN * wide / 2.0;
        words(wide, Align2::RIGHT_TOP, &span(seconds));
        let travel = TIME * wide;
        let mut point = |ids: &[&str], letter: &str, x: f32, across: bool| {
            let Some(target) = voice.param(ids).map(Target::Param) else {
                return;
            };
            let up = -(plot.bottom() - top);
            let ways = if across {
                [way(target, travel), None]
            } else {
                [None, way(target, up)]
            };
            words(x, Align2::CENTER_TOP, letter);
            let x = plot.left() + x;
            points.push(Point {
                at: pos2(x, y(x)),
                ways,
                ink: warm,
            });
        };
        point(attack, "A", a, true);
        point(decay, "D", d, true);
        point(&["sustain", "a_sustain"], "S", sustain, false);
        point(release, "R", r, true);
    }
    hand::show(&ui, (plot, "envelope"), scene, &points, &y, asks);
}

/// `curve`, from 0 at the foot of `plot` to 1 at its top.
fn shape(plot: Rect, curve: &[f32]) -> Vec<Pos2> {
    let step = plot.width() / curve.len().max(1) as f32;
    let at = |(n, up): (usize, &f32)| {
        pos2(
            plot.left() + (n + 1) as f32 * step,
            plot.bottom() - up.min(1.0) * plot.height(),
        )
    };
    core::iter::once(plot.left_bottom())
        .chain(curve.iter().enumerate().map(at))
        .collect()
}

/// A drum's loudness. The point goes sideways with its decay, which takes
/// the picture's time with it, and up with its punch, snap or tone, or the
/// first knob after them.
fn drum(ui: &mut Ui, plot: Rect, (scene, _, voice): On, note: i32, ink: Color32, asks: &mut Asks) {
    use confu_modules::{drums, kit};
    let c = &scene.tokens.colours;
    let all = banks::sliders(voice.project, voice.track, Page::Sound);
    let own = |ends: &[&str]| {
        let mut params = all.iter().filter_map(|s| s.target.param());
        let found = params.find(|p| ends.iter().any(|end| p.descriptor.id.ends_with(end)));
        found.map(|&p| Param {
            lock: voice.held,
            ..p
        })
    };
    let decay = own(&["_decay"]);
    let ours = voice.track.target_descriptor().id == kit::DESCRIPTOR.id;
    let tone = if ours {
        let third = all.get(2).and_then(|s| s.target.param());
        third.map(|&p| Param {
            lock: voice.held,
            ..p
        })
    } else {
        own(&["_punch", "_snap", "_tone"])
    };
    let travel = |p: Option<Param>| p.map_or(0.0, |p| voice.along(&p));
    let room = plot.width() - 2.0 * ENDS;
    let x = ENDS + travel(decay) * room;
    let values = voice.values();
    let rings = if ours {
        kit::seconds(&values, note as usize)
    } else {
        drums::voice_seconds(&values, note)
    };
    let seconds = rings / 1.2 * plot.width() / x;
    let name = Text::VoicePreview.with(span(seconds));
    let ui = node(
        ui,
        plot.with_max_y(plot.bottom() + LINE),
        "preview",
        (Role::Image, &name),
    );
    let painter = ui.painter();
    let curves = kept(
        &ui,
        (voice.track.target, View::Voice(note), values),
        |values| {
            let mut main = vec![0.0; POINTS];
            if ours {
                kit::curve(values, note as usize, seconds, &mut main);
            } else {
                drums::voice_curve(values, note, seconds, &mut main);
            }
            let most = main.iter().fold(1.0_f32, |m, x| m.max(*x));
            main.iter_mut().for_each(|x| *x /= most);
            [main, Vec::new()]
        },
    );
    let grey = colour(c.grey_400);
    let main = shape(plot.with_min_y(plot.top() + CREST), &curves.main);
    painter.add(under(
        &main,
        plot.bottom(),
        [0.8, 0.4].map(|a| ink.gamma_multiply(a)),
    ));
    painter.line(main.clone(), Stroke::new(2.0, ink));
    let foot = plot.right_bottom() + vec2(0.0, 4.0);
    painter.text(
        foot,
        Align2::RIGHT_TOP,
        span(seconds),
        mono(TYPE - 1.0),
        grey,
    );
    let x = plot.left() + x;
    let y = |x: f32| level(&main, x);
    // Clear of the curve's crest and of its foot.
    let (top, tall) = (
        plot.top() + CREST + ENDS,
        plot.height() - CREST - 2.0 * ENDS,
    );
    let up = tone.map_or(y(x).min(plot.bottom() - ENDS / 2.0), |p| {
        top + (1.0 - voice.along(&p)) * tall
    });
    hand::drop(&ui, pos2(x, up), plot.bottom(), ink);
    let point = Point {
        at: pos2(x, up),
        ways: [
            decay.and_then(|p| way(Target::Param(p), room)),
            tone.and_then(|p| way(Target::Param(p), -tall)),
        ],
        ink: colour(c.milk_50),
    };
    hand::show(&ui, (plot, "voice"), scene, &[point], &y, asks);
}

/// Where an oscillator's wave of shape `kind` stands at `phase`, −1 to 1.
fn wave(kind: usize, phase: f32, width: f32) -> f32 {
    let t = phase.rem_euclid(1.0);
    match kind {
        0 => 1.0 - 2.0 * t,
        1 if t < width => 1.0,
        1 => -1.0,
        2 => 1.0 - 4.0 * (t - 0.5).abs(),
        _ => (t * core::f32::consts::TAU).sin(),
    }
}

/// The synth's two oscillators: two turns of the wave, the second
/// oscillator's moved by its detune; keys turn the wave, and its edges are
/// its width and the detune.
fn source(ui: &mut Ui, plot: Rect, (scene, _, voice): On, ink: Color32, asks: &mut Asks) {
    let c = &scene.tokens.colours;
    let Some(form) = voice.param(&["waveform"]) else {
        return;
    };
    let kind = voice.value(&form).round() as usize;
    let reads = form.reads(voice.value(&form).into());
    let name = Text::WavePreview.with(&reads);
    let ui = node(
        ui,
        plot.with_max_y(plot.bottom() + LINE),
        "preview",
        (Role::Image, &name),
    );
    let painter = ui.painter();
    let [head, foot] = WAVE;
    let body = plot
        .with_min_y(plot.top() + head)
        .with_max_y(plot.bottom() - foot);
    let turn = plot.width() / 2.0;
    let pulse = kind == 1;
    let width = voice.param(&["pulse_width"]);
    let share = width.map_or(0.5, |p| voice.value(&p));
    // An edge is upright: two points at one place.
    let line = |moved: f32| -> Vec<Pos2> {
        let count = 4 * POINTS;
        let mut out: Vec<Pos2> = Vec::with_capacity(count + 8);
        for n in 0..=count {
            let x = plot.width() * n as f32 / count as f32;
            let up = wave(kind, (x - moved) / turn, share);
            let at = pos2(plot.left() + x, body.center().y - up * body.height() / 2.0);
            if let Some(last) = out
                .last()
                .copied()
                .filter(|p| (p.y - at.y).abs() > body.height() / 2.0)
            {
                out.push(pos2(at.x, last.y));
            }
            out.push(at);
        }
        out
    };
    let main = line(0.0);
    painter.add(under(
        &main,
        body.center().y,
        [ink.gamma_multiply(0.6), ink.gamma_multiply(0.3)],
    ));
    let rule = Stroke::new(1.0, ink.gamma_multiply(RULE));
    painter.hline(plot.x_range(), body.center().y, rule);
    let mut points = Vec::new();
    let warm = colour(c.band_high);
    if let Some(width) = width.filter(|_| pulse) {
        let (from, to) = (plot.left() + turn, plot.left() + turn * (1.0 + share));
        let d = width.descriptor;
        points.push(Point {
            at: pos2(to, body.top()),
            ways: [way(Target::Param(width), turn * (d.max - d.min)), None],
            ink: warm,
        });
        let words = format!(
            "{} {}",
            Text::SlPw.name().to_uppercase(),
            width.reads(voice.value(&width).into())
        );
        hand::bracket(
            &ui,
            (from, to),
            body.bottom() + 24.0,
            &words,
            colour(c.grey_400),
        );
    }
    if let Some(detune) = voice.param(&["detune"]) {
        let low = colour(c.band_low);
        let far = APART * plot.width();
        let moved = far * voice.along(&detune);
        painter.line(line(moved), Stroke::new(1.5, low));
        let words = Text::SecondOsc.with(detune.reads(voice.value(&detune).into()));
        let at = pos2(plot.right(), plot.top() + 24.0);
        painter.text(at, Align2::RIGHT_CENTER, words, mono(TYPE - 1.0), low);
        points.push(Point {
            at: pos2(plot.left() + turn + moved, body.bottom()),
            ways: [way(Target::Param(detune), far), None],
            ink: low,
        });
    }
    painter.line(main.clone(), Stroke::new(2.0, warm));
    turns(&ui, plot, (scene, &form, &reads), ink, asks);
    let y = |x: f32| level(&main, x);
    hand::show(
        &ui,
        (plot.with_min_y(body.top() - 30.0), "source"),
        scene,
        &points,
        &y,
        asks,
    );
}

/// The wave's name between two keys that turn it, round and round.
fn turns(
    ui: &Ui,
    plot: Rect,
    (scene, form, reads): (&Scene, &Param, &str),
    ink: Color32,
    asks: &mut Asks,
) {
    let reach = scene.tokens.sizes.touch_min;
    let c = &scene.tokens.colours;
    let row = Rect::from_min_size(plot.min, vec2(0.0, reach));
    let word = 1.2 * reach;
    let middle = plot.left() + reach + word / 2.0;
    let words = pos2(middle, row.center().y);
    ui.painter().text(
        words,
        Align2::CENTER_CENTER,
        reads.to_uppercase(),
        mono(TYPE),
        colour(c.led),
    );
    let (min, max) = (form.descriptor.min, form.descriptor.max);
    let count = f64::from(max - min) + 1.0;
    for (by, text, left) in [
        (-1.0, Text::PreviousWave, plot.left()),
        (1.0, Text::NextWave, plot.left() + reach + word),
    ] {
        let rect = Rect::from_min_size(pos2(left, plot.top()), vec2(reach, reach));
        let r = ui.interact(rect, Id::unique(("wave key", text.name())), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, text.name()));
        let at = rect.center();
        let tip = pos2(at.x + 3.0 * by as f32, at.y);
        let arm = |y: f32| pos2(tip.x - 5.0 * by as f32, tip.y + y);
        ui.painter()
            .line(vec![arm(-6.0), tip, arm(6.0)], Stroke::new(2.5, ink));
        if r.has_focus() {
            let line = Stroke::new(1.5, colour(c.focus_led));
            ui.painter()
                .rect_stroke(rect.shrink(6.0), 2.0, line, egui::StrokeKind::Inside);
        }
        if pressed(ui, &r) {
            let from = form.value(scene.session.project()) - f64::from(min);
            let to = f64::from(min) + (from + by).rem_euclid(count);
            asks.actions.push(Action::Edit(form.set(to)));
        }
    }
}

/// A time in words.
fn span(seconds: f32) -> String {
    if seconds < 1.0 {
        format!("{:.0} ms", seconds * 1000.0)
    } else {
        format!("{seconds:.1} s")
    }
}
