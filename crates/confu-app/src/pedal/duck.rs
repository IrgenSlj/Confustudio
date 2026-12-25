//! The ducker's screen: the curve that turns the sound down, a dot riding
//! it in time, three handles that reshape it, and what sets it off.

use confu_modules::ducker::{self, DESCRIPTOR, Shape};
use confu_song::{Block, BlockId, Command, KeySource, Project, TopologyEdit, descriptor, slot_of};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Rgba;
use egui::accesskit::Role;
use egui::{
    Align2, Color32, Id, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use super::font;
use super::screen::{self, COLUMNS, Handle, Way};
use crate::action::Action;
use crate::asks::Asks;
use crate::control::{Param, Target};
use crate::mode::Cx;
use crate::wheel;

/// The screen: its left, top, width and height.
const SCREEN: [f32; 4] = [10.5, 245.5, 261.5, 117.0];
/// The trigger's row at its foot, and the gap over it.
const ROW: f32 = 28.0;
const GAP: f32 = 4.0;
/// Room round the curve, so its handles stay on the glass.
const PAD: f32 = 7.0;
const TYPE: f32 = 12.0;
/// The dot, and how far an arrow key moves a handle, plain and with Shift.
const DOT: f32 = 3.5;
const STEP: [f64; 2] = [0.02, 0.1];

/// Draws the screen of `block`, a ducker with its top left at `at`.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    light: Rgba,
    asks: &mut Asks,
) {
    let glass = Rect::from_min_size(
        at + vec2(SCREEN[0], SCREEN[1]) * u,
        vec2(SCREEN[2], SCREEN[3]) * u,
    );
    let project = cx.session.project();
    let of = |id| Some(Param::of(project, block.id, id)?.within(cx.scene));
    let settings: Option<Vec<f32>> = (DESCRIPTOR.params.iter())
        .map(|p| of(p.id).map(|p| asks.curves.value(&p, project) as f32))
        .collect();
    let (Some(settings), true) = (settings, glass.intersects(clip)) else {
        return;
    };
    let painter = ui.painter_at(clip);
    let inside = screen::glass(&painter, glass, u, cx.tokens);
    let graph = Rect::from_min_max(
        inside.min,
        pos2(inside.right(), inside.bottom() - (ROW + GAP) * u),
    );
    let foot = Rect::from_min_max(pos2(inside.left(), inside.bottom() - ROW * u), inside.max);

    let song = project.song(cx.session.selection().song());
    let shape = Shape::heard(&settings, song.map_or(120.0, |song| song.tempo));
    let plot = graph.shrink(PAD * u);
    let place = |phase: f32, gain: f32| {
        pos2(
            plot.left() + phase * plot.width(),
            plot.top() + (1.0 - gain) * plot.height(),
        )
    };
    // The corners too, so a hard edge is not cut off between two columns.
    let mut phases: Vec<f32> = (0..=COLUMNS).map(|n| n as f32 / COLUMNS as f32).collect();
    phases.extend([shape.attack, shape.hold, shape.release]);
    confu_json::few::sort_by(&mut phases, f32::total_cmp);
    let points = (phases.iter())
        .map(|&at| place(at, if at < 1.0 { shape.gain(at) } else { 1.0 }))
        .collect();
    let label = Text::CurveOf.with(name);
    let salt = format!("duck {}", block.id);
    let mut group = crate::sliders::node(ui, graph.intersect(clip), &salt, (Role::Group, &label));
    screen::curve(&painter, points, (plot.bottom(), plot.top()), light, u);
    handles(
        &mut group,
        (u, clip, plot),
        (cx, block, name),
        (&shape, light),
        asks,
    );

    // What it does to the sound now: a dot on the curve in time with the
    // song, or a level when a track's notes set it off.
    let slot = slot_of(project, block.id).and_then(|slot| u16::try_from(slot).ok());
    let gain = match (cx.engine, slot) {
        (Some(status), Some(slot)) if !block.bypass => status.gains.of(slot),
        _ => 1.0,
    };
    let level = group.interact(
        graph.intersect(clip),
        Id::unique(("duck level", block.id)),
        Sense::hover(),
    );
    ui.ctx().accesskit_node_builder(level.id, |node| {
        node.set_role(Role::Meter);
        node.set_label(Text::LevelOf.with(name));
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(1.0);
        node.set_numeric_value(f64::from(gain));
        node.set_value(format!("{:.0}%", gain * 100.0));
    });
    let notes = of("source").is_some_and(|source| asks.curves.value(&source, project) >= 0.5);
    let playing = (cx.engine).filter(|s| s.flags & confu_engine::status::PLAYING != 0);
    if let Some(status) = playing.filter(|_| !block.bypass) {
        if notes {
            let ends = [place(0.0, gain), place(1.0, gain)];
            painter.line_segment(ends, Stroke::new(1.5 * u, Color32::WHITE));
        } else {
            let phase = (status.ticks / ducker::period(&settings)).rem_euclid(1.0) as f32;
            painter.circle_filled(place(phase, shape.gain(phase)), DOT * u, Color32::WHITE);
        }
    }
    trigger(ui, (foot, u, clip), (cx, block, name), (notes, light), asks);
}

/// The three handles: the floor's depth and hold, the release's length and
/// curve in its middle, and its end.
fn handles(
    ui: &mut Ui,
    (u, clip, plot): (f32, Rect, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    (shape, light): (&Shape, Rgba),
    asks: &mut Asks,
) {
    let project = cx.session.project();
    let of = |id| Some(Param::of(project, block.id, id)?.within(cx.scene));
    let (Some(depth), Some(hold), Some(release), Some(bend), Some(mix)) = (
        of("depth"),
        of("hold"),
        of("release"),
        of("shape"),
        of("mix"),
    ) else {
        return;
    };
    let (wide, tall) = (f64::from(plot.width()), f64::from(plot.height()));
    // `by` is what its value gains over the whole plot, `span` points long.
    let way = |param: Param, (by, span): (f64, f64)| {
        let (min, max) = Target::Param(param).range();
        Way {
            target: Target::Param(param),
            per_point: by / span / (max - min),
            steps: STEP.map(|step| step / (max - min)),
        }
    };
    let place = |phase: f32, gain: f32| {
        pos2(
            plot.left() + phase * plot.width(),
            plot.top() + (1.0 - gain) * plot.height(),
        )
    };
    let curves = &asks.curves;
    let reads = |param: Param| param.reads(curves.value(&param, project));
    // As little as the mix or the depth leaves, a finger still moves it.
    let mixed = asks.curves.value(&mix, project).max(0.1);
    let deep = f64::from(1.0 - shape.floor).max(0.1);
    let middle = (shape.hold + shape.release) / 2.0;
    // From its slowest to its fastest, the curve's middle goes from a ninth
    // to eight ninths of the way back up.
    let mut bends = way(bend, (-2.0 / (7.0 / 9.0) / deep, tall));
    bends.steps = STEP;
    let handles = [
        (
            place(shape.hold, shape.floor),
            Text::DepthAndHoldOf,
            format!("{}, {}", reads(depth), reads(hold)),
            [
                Some(way(hold, (1.0, wide))),
                Some(way(depth, (1.0 / mixed, tall))),
            ],
            1,
        ),
        (
            place(middle, shape.gain(middle)),
            Text::ShapeOf,
            reads(bend),
            [Some(way(release, (2.0, wide))), Some(bends)],
            1,
        ),
        (
            place(shape.release, 1.0),
            Text::ReleaseOf,
            reads(release),
            [Some(way(release, (1.0, wide))), None],
            0,
        ),
    ];
    for (n, (at, says, reads, ways, leads)) in handles.into_iter().enumerate() {
        let label = says.with(name);
        let handle = Handle {
            id: Id::unique(("duck handle", block.id, n)),
            at,
            dot: screen::DOT,
            room: screen::reach(at, u),
            says: (&label, reads),
            ways,
            leads,
            turns: None,
            mark: ("", true),
            resets: true,
        };
        handle.show(ui, (u, clip), (cx.session, cx.tokens, colour(light)), asks);
    }
}

/// What sets the curve off, in the order a tap goes through them: the beat,
/// then each track's notes, each track's sound and each return's, but none
/// that would make a sound follow itself.
fn choices(project: &Project, duck: BlockId) -> Vec<Option<KeySource>> {
    let (topology, tracks) = (project.topology(), project.tracks());
    let keys = (tracks.iter().map(|t| KeySource::Notes(t.seq)))
        .chain(tracks.iter().map(|t| KeySource::Sound(t.seq)))
        .chain(topology.returns.iter().map(|r| KeySource::Return(r.send)))
        .filter(|&key| topology.may_key(tracks, duck, key));
    core::iter::once(None).chain(keys.map(Some)).collect()
}

/// A key's name: its track's, or its return's pedal's.
fn reads(project: &Project, key: KeySource) -> String {
    let track = |id| {
        let track = project.tracks().iter().find(|t| t.seq == id);
        track.map_or("", |t| &t.name)
    };
    match key {
        KeySource::Notes(id) => Text::NotesOf.with(track(id)),
        KeySource::Sound(id) => Text::SoundOf.with(track(id)),
        KeySource::Return(send) => {
            let pedal = project.topology().return_on(send);
            let pedal = pedal.and_then(|r| descriptor(r.effects.first()?.module));
            Text::SoundOf.with(pedal.map_or("", |d| d.name))
        }
    }
}

/// What sets the curve off. A tap, the arrows or the wheel go through the
/// [`choices`].
fn trigger(
    ui: &Ui,
    (rect, u, clip): (Rect, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    (keyed, light): (bool, Rgba),
    asks: &mut Asks,
) {
    let (project, tokens) = (cx.session.project(), cx.tokens);
    let shown = rect.intersect(clip);
    let Some(source) = Param::of(project, block.id, "source").filter(|_| shown.is_positive())
    else {
        return;
    };
    let words = match block.key.filter(|_| keyed) {
        Some(key) => reads(project, key),
        None => source.reads(f64::from(u8::from(keyed))),
    };

    let painter = ui.painter_at(shown);
    let corner = round(tokens.sizes.radius_sm * u);
    let edge = Stroke::new(2.0 * u, colour(light).gamma_multiply(0.55));
    painter.rect_stroke(rect, corner, edge, StrokeKind::Inside);
    let ink = colour(tokens.colours.screen_ink);
    let pad = 8.0 * u;
    let (left, right) = (rect.left() + pad, rect.right() - pad);
    let said = Text::Trigger.name();
    let y = rect.center().y;
    painter.text(
        pos2(left, y),
        Align2::LEFT_CENTER,
        said,
        font(TYPE * u),
        ink.gamma_multiply(0.7),
    );
    painter.text(
        pos2(right, y),
        Align2::RIGHT_CENTER,
        &words,
        font(TYPE * u),
        ink,
    );

    let r = ui.interact(
        shown,
        Id::unique(("duck trigger", block.id)),
        Sense::click(),
    );
    r.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, true, Text::TriggerOf.with(name));
        info.current_text_value = Some(words.clone());
        info
    });
    let mut by = i32::from(r.clicked()) + wheel::pages(ui, &r);
    if r.has_focus() {
        let stroke = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
        painter.rect_stroke(rect, corner, stroke, StrokeKind::Inside);
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        by += i32::from(down) - i32::from(up);
        let filter = egui::EventFilter {
            vertical_arrows: true,
            ..egui::EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    }
    if by != 0 {
        let choices = choices(project, block.id);
        let at = (choices.iter()).position(|key| *key == block.key && key.is_some() == keyed);
        let count = choices.len() as i32;
        let to = (at.map_or(-1, |at| at as i32) + by).rem_euclid(count) as usize;
        let key = choices[to];
        asks.actions.push(Action::Edit(Command::Batch(vec![
            Command::Topology(TopologyEdit::SetKey {
                block: block.id,
                key,
            }),
            source.set(f64::from(u8::from(key.is_some()))),
        ])));
    }
}
