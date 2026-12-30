//! The pictures of the track's mixer channel: its EQ over its spectrum,
//! each band a point, and its pan over a lane a send.

use confu_song::Track;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::Role;
use egui::{Align2, Color32, Id, Rect, Sense, Shape, Stroke, Ui, WidgetInfo, pos2, vec2};

use super::hand::{self, Point, way};
use super::{
    EQ_DB, GAP, HZ, LINE, RATE, RULE, SPLIT, Scene, TYPE, across, bands, heard, mono, spectrum,
};
use crate::action::Action;
use crate::asks::Asks;
use crate::banks::{self, Slider};
use crate::control::{Param, Target};
use crate::sliders::node;
use confu_song::Slot;

/// The level's own line stands in this much at the right.
const LEVEL: f32 = 40.0;
/// Where the pan's line stands under the top, the first lane, a lane's
/// thickness and its name's room.
const PAN: f32 = 82.0;
const LANES: f32 = 154.0;
const LANE: f32 = 18.0;
const NAME: f32 = 104.0;
/// Under a send's name, where it leaves: this far apart, each way from the
/// lane, and the plate behind the word while it leaves before the fader.
const APART: f32 = 10.0;
const PLATE: f32 = 17.0;
/// The Q's bracket stands this far over the picture's foot.
const WIDTH: f32 = 26.0;

/// Channel `at`'s EQ over the spectrum of `block`; with its `level` at the
/// right, where no fader shows it.
pub fn eq(
    ui: &mut Ui,
    rect: Rect,
    scene: &Scene,
    (at, track, level): (usize, &Track, bool),
    asks: &mut Asks,
) {
    let project = scene.session.project();
    let c = &scene.tokens.colours;
    let right = if level { LEVEL } else { GAP };
    let plot = Rect::from_min_max(
        rect.min + vec2(GAP, GAP),
        pos2(rect.right() - right, rect.bottom() - LINE),
    );
    let ui = node(ui, rect, "spectrum", (Role::Image, Text::SpectrumEq.name()));
    let colours = bands(c);
    let block = super::ends(project, track).filter(|_| scene.playing() || !level);
    spectrum(&ui, plot, scene, block, (colours, 0.45), asks);
    let painter = ui.painter();
    let rule = Stroke::new(1.0, colour(c.milk_100).gamma_multiply(RULE));
    painter.hline(plot.x_range(), plot.center().y, rule);
    for hz in &SPLIT[1..3] {
        painter.vline(across(plot, *hz), plot.y_range(), rule);
    }
    let y = |db: f32| plot.center().y - (db / EQ_DB).clamp(-1.0, 1.0) * plot.height() / 2.0;
    let settings = crate::mixer::eq(project, at, scene.locking, &asks.curves);
    let curve: Vec<_> = (heard().zip(settings.response_curve(heard(), RATE)))
        .map(|(hz, db)| pos2(across(plot, hz), y(db)))
        .collect();
    painter.line(curve.clone(), Stroke::new(2.0, colour(c.milk_50)));

    let param = |what: &str| {
        let param = Param::of(project, Slot::MIXER, &format!("ch{}_{what}", at + 1))?;
        Some(param.within(scene.locking))
    };
    let octave = plot.width() / (HZ[1] / HZ[0]).log2();
    let mut points = Vec::new();
    let mut named: Vec<f32> = Vec::new();
    let of = [
        ("eq_low", "eq_low_freq"),
        ("eq_mid", "eq_mid_freq"),
        ("eq_high", "eq_high_freq"),
    ];
    for ((gain, freq), ink) in of.into_iter().zip(colours) {
        let (Some(gain), Some(freq)) = (param(gain), param(freq)) else {
            continue;
        };
        let (min, max) = (freq.descriptor.min, freq.descriptor.max);
        let hz = asks.curves.value(&freq, project);
        let stands = pos2(
            across(plot, hz as f32),
            y(asks.curves.value(&gain, project) as f32),
        );
        hand::drop(&ui, stands, plot.bottom(), ink);
        // Two bands near each other leave one name out.
        if named.iter().all(|x| (x - stands.x).abs() > 40.0) {
            let foot = pos2(stands.x, plot.bottom() + 2.0);
            let words = short(hz);
            painter.text(foot, Align2::CENTER_TOP, words, mono(TYPE - 1.0), ink);
            named.push(stands.x);
        }
        let range = gain.descriptor.max - gain.descriptor.min;
        points.push(Point {
            at: stands,
            ways: [
                way(Target::Param(freq), (max / min).log2() * octave),
                way(Target::Param(gain), -range / EQ_DB * plot.height() / 2.0),
            ],
            ink,
        });
    }
    if let (Some(q), Some(mid)) = (param("eq_mid_q"), points.get(1).map(|p| p.at.x)) {
        // Half the band between its shoulders, in octaves.
        let half = |q: f32| (0.5 / q).asinh() / core::f32::consts::LN_2 * octave;
        let wide = half(asks.curves.value(&q, project) as f32);
        let grey = colour(c.grey_400);
        let row = plot.bottom() - WIDTH;
        let words = format!("Q {:.1}", asks.curves.value(&q, project));
        hand::bracket(&ui, (mid - wide, mid + wide), row, &words, grey);
        points.push(Point {
            at: pos2(mid + wide, row),
            ways: [
                way(
                    Target::Param(q),
                    half(q.descriptor.max) - half(q.descriptor.min),
                ),
                None,
            ],
            ink: grey,
        });
    }
    if let Some(gain) = param("gain").filter(|_| level) {
        let led = colour(crate::seq::light(track, scene.tokens)[1]);
        let x = rect.right() - 12.0;
        let stands = plot.bottom() - asks.curves.along(&gain, project) as f32 * plot.height();
        painter.vline(
            x,
            plot.y_range(),
            Stroke::new(4.0, colour(c.screen_tile_shade)),
        );
        painter.vline(x, stands..=plot.bottom(), Stroke::new(4.0, led));
        points.push(Point {
            at: pos2(x, stands),
            ways: [None, way(Target::Param(gain), -plot.height())],
            ink: led,
        });
    }
    let line = |x: f32| super::sound::level(&curve, x);
    hand::show(&ui, (rect, "eq"), scene, &points, &line, asks);
}

/// A frequency in as few letters as read.
fn short(hz: f64) -> String {
    if hz < 1000.0 {
        format!("{hz:.0}")
    } else {
        format!("{:.1}K", hz / 1000.0).replace(".0K", "K")
    }
}

/// The track's pan, and a lane a send as far as its level, from its
/// `first`.
pub fn sends(
    ui: &mut Ui,
    rect: Rect,
    scene: &Scene,
    (track, first): (&Track, usize),
    asks: &mut Asks,
) {
    let project = scene.session.project();
    let c = &scene.tokens.colours;
    let ink = colour(crate::seq::light(track, scene.tokens)[1]);
    let (_, mut sends, mut pan) = banks::mix(project, track);
    for slider in sends.iter_mut().chain(&mut pan) {
        slider.target = slider.target.within(scene.locking);
    }
    let plot = rect.shrink2(vec2(GAP, 0.0));
    let ui = node(ui, rect, "sends", (Role::Image, Text::SendsPreview.name()));
    let painter = ui.painter();
    let (grey, dark) = (colour(c.grey_400), colour(c.screen_tile_shade));
    let row = plot.top() + PAN;
    let mut points = Vec::new();
    let mut keys = Vec::new();
    if let Some(pan) = pan.and_then(|s| s.target.param().copied()) {
        painter.hline(plot.x_range(), row, Stroke::new(3.0, dark));
        let x = plot.left() + asks.curves.along(&pan, project) as f32 * plot.width();
        let centre = plot.center().x;
        painter.vline(centre, row - 9.0..=row + 9.0, Stroke::new(2.0, grey));
        painter.hline(centre.min(x)..=centre.max(x), row, Stroke::new(3.0, ink));
        let ends = [
            (plot.left(), Align2::LEFT_CENTER, "L"),
            (centre, Align2::CENTER_CENTER, "C"),
            (plot.right(), Align2::RIGHT_CENTER, "R"),
        ];
        for (x, to, words) in ends {
            painter.text(pos2(x, row + 19.0), to, words, mono(TYPE - 1.0), grey);
        }
        points.push(Point {
            at: pos2(x, row),
            ways: [way(Target::Param(pan), plot.width()), None],
            ink,
        });
    }
    // As many lanes as a finger has room for, from the ones beside.
    let reach = scene.tokens.sizes.touch_min;
    let room = plot.bottom() + GAP - (plot.top() + LANES - reach / 2.0);
    let fits = ((room / reach) as usize).max(1);
    let first = first.min(sends.len().saturating_sub(fits));
    let shown: Vec<&Slider> = sends.iter().skip(first).take(fits).collect();
    let far = plot.width() - NAME;
    for (n, send) in shown.into_iter().enumerate() {
        let y = plot.top() + LANES + n as f32 * reach.max(50.0_f32.min(room / fits as f32));
        let lane = Rect::from_min_max(
            pos2(plot.left(), y - LANE / 2.0),
            pos2(plot.left() + far, y + LANE / 2.0),
        );
        painter.rect_filled(lane, 0.0, dark);
        let x = lane.left() + asks.curves.shown(&send.target, project).1 as f32 * far;
        let faint: Color32 = grey.gamma_multiply(0.5);
        painter.extend(Shape::dotted_line(
            &[pos2(x, y), pos2(lane.right(), y)],
            faint,
            5.0,
            1.0,
        ));
        let ends = [ink.gamma_multiply(0.45), ink];
        painter.add(super::ramp(lane.with_max_x(x), ends));
        let words = send.label.to_uppercase();
        let at = pos2(plot.right(), y);
        let font = mono(TYPE);
        let words =
            confu_widgets::paint::fitted(painter, words, (font, colour(c.band_high)), NAME - 16.0);
        let early = (send.target.param())
            .and_then(|p| Param::of(project, p.block, &format!("{}_pre", p.descriptor.id)))
            .map(|p| p.within(scene.locking));
        let rise = if early.is_some() { APART } else { 0.0 };
        let at = at - vec2(words.size().x, words.size().y / 2.0 + rise);
        painter.galley(at, words, ink);
        if let Some(early) = early {
            let half = reach / 2.0;
            let key = Rect::from_x_y_ranges(lane.right() + GAP..=plot.right(), y - half..=y + half);
            keys.push((key, early, &send.label));
        }
        points.push(Point {
            at: pos2(x, y),
            ways: [way(send.target, far), None],
            ink,
        });
    }
    hand::show(&ui, (rect, "sends"), scene, &points, &|_| row - 1.0, asks);
    for (key, early, name) in keys {
        let on = asks.curves.shown(&Target::Param(early), project).0 >= 0.5;
        let word = if on { Text::SendPre } else { Text::SendPost };
        let shade = if on { colour(c.screen) } else { grey };
        let words = painter.layout_no_wrap(word.name().to_owned(), mono(TYPE - 3.0), shade);
        let foot = pos2(key.right(), key.center().y + APART);
        let plate = Rect::from_min_max(
            foot - vec2(words.size().x + 8.0, PLATE / 2.0),
            foot + vec2(0.0, PLATE / 2.0),
        );
        if on {
            painter.rect_filled(plate, 2.0, ink);
        }
        let inset = if on { 4.0 } else { 0.0 };
        let at = foot - vec2(words.size().x + inset, words.size().y / 2.0);
        painter.galley(at, words, shade);
        let id = Id::unique(("send point", early.block, early.descriptor.id));
        let r = ui.interact(key, id, Sense::click());
        let says = Text::SendsBefore.with(name);
        r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, on, &says));
        asks.curves.say(&ui, &r, &Target::Param(early));
        if r.has_focus() {
            painter.rect_stroke(key, 2.0, Stroke::new(2.0, ink), egui::StrokeKind::Inside);
        }
        if r.clicked() {
            let to = if on { 0.0 } else { 1.0 };
            asks.actions.push(Action::Edit(early.press(project, to)));
        }
    }
}
