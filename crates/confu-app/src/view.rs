//! The views. They read the session each frame and return actions; they
//! never write the song. The device sits on the bench at the stage's
//! scale; plain controls inside it until its faces land: a transport bar
//! with the wordmark, and one strip per track.

use confu_sdk::{Curve, FADER_OFF_DB, Unit};
use confu_session::{Input, Session, State};
use confu_song::{Command, Cue, Project, Slot, TEMPO_RANGE, Track};
use confu_surface::Policy;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use egui::accesskit::{self, ActionData};
use egui::{
    EventFilter, Key, PointerButton, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};

use crate::app::Action;
use crate::control::{Control, Param};

/// The wordmark's faces, CONFU's and studio's: the brand face, cut down to
/// their letters.
pub const WORDMARK: [&str; 2] = ["wordmark-bold", "wordmark"];

/// How far the Zoom in key moves in.
const ZOOM_IN: f32 = 1.5;

/// How far one arrow key or assistive step moves a fader: a hundredth of
/// its travel, half a dB near unity.
const STEP: f64 = 0.01;

/// What the views ask for, and the controls they drew for the next
/// touches.
#[derive(Default)]
pub struct Asks {
    /// What they ask of the session.
    pub actions: Vec<Action>,
    /// The controls fingers can land on.
    pub controls: Vec<Control>,
    /// Keys drawn over the device, in points: fingers there are theirs,
    /// whatever lies under them.
    pub over: Vec<Rect>,
}

/// Where the device sits on the bench, and which bench keys show.
#[derive(Clone, Copy, Debug)]
pub struct Bench {
    /// The device, in points.
    pub device: Rect,
    /// Pixels a point: the bench keys keep their size in pixels.
    pub scale: f32,
    /// Fit shows: the device is zoomed in.
    pub fit: bool,
    /// Zoom in shows: a narrow window, short of the closest zoom.
    pub zoom_in: bool,
}

/// Draws the bench, the device on it and every view inside, and collects
/// what they ask for. `greeting` is what the device says now, if
/// anything, and whether it is lit.
pub fn show(
    ui: &mut Ui,
    session: &Session,
    tokens: &Tokens,
    bench: Bench,
    greeting: Option<(Text, bool)>,
    asks: &mut Asks,
) {
    let (c, s) = (&tokens.colours, &tokens.sizes);
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(colour(c.surface)))
        .show(ui, |ui| {
            let device = bench.device;
            ui.painter()
                .rect_filled(device, round(s.radius_edge), colour(c.body));
            let inside = egui::UiBuilder::new()
                .max_rect(device.shrink(s.space_6))
                .layout(egui::Layout::top_down(egui::Align::Min));
            ui.scope_builder(inside, |ui| {
                ui.set_clip_rect(device.intersect(ui.clip_rect()));
                ui.horizontal(|ui| {
                    wordmark(ui, tokens, &mut asks.actions);
                    if let Some((text, lit)) = greeting {
                        say(ui, tokens, text, lit);
                    }
                });
                transport(ui, session, &mut asks.actions);
                ui.separator();
                let project = session.project();
                for track in project.tracks() {
                    strip(ui, project, track, tokens, asks);
                }
            });
        });
    bench_keys(ui, tokens, bench, asks);
}

/// Fit and Zoom in, at the bench's corner below the device, at their own
/// size in pixels whatever the zoom.
fn bench_keys(ui: &Ui, tokens: &Tokens, bench: Bench, asks: &mut Asks) {
    let keys = [
        (bench.zoom_in, Text::ZoomIn, Action::Zoom(ZOOM_IN)),
        (bench.fit, Text::Fit, Action::Fit),
    ];
    if !keys.iter().any(|k| k.0) {
        return;
    }
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let point = 1.0 / bench.scale;
    let label = &tokens.styles.label_11;
    egui::Area::new(egui::Id::unique("bench keys"))
        .order(egui::Order::Foreground)
        .anchor(
            egui::Align2::RIGHT_BOTTOM,
            vec2(-s.space_4, -s.space_3) * point,
        )
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing = vec2(s.space_2, 0.0) * point;
            ui.spacing_mut().button_padding = vec2(s.space_4, 0.0) * point;
            ui.horizontal(|ui| {
                for (_, text, action) in keys.into_iter().filter(|k| k.0) {
                    let word = egui::RichText::new(text.name().to_uppercase())
                        .size(label.size * point)
                        .extra_letter_spacing(label.tracking * label.size * point)
                        .color(colour(c.milk_50));
                    let key = egui::Button::new(word)
                        .fill(colour(c.ink_900))
                        .stroke(Stroke::NONE)
                        .corner_radius(round(s.radius_round))
                        .min_size(Vec2::splat(s.touch_min * point));
                    let r = tip(ui.add(key), text);
                    // Painted in capitals, read as written.
                    ui.ctx()
                        .accesskit_node_builder(r.id, |node| node.set_label(text.name()));
                    asks.over.push(r.rect);
                    if pressed(ui, &r) {
                        asks.actions.push(action);
                    }
                }
            });
        });
}

/// The name, its two words two keys: CONFU brings the device home, studio
/// switches the look.
fn wordmark(ui: &mut Ui, tokens: &Tokens, actions: &mut Vec<Action>) {
    let ink = colour(tokens.colours.ink);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.spacing_mut().button_padding.x = 0.0;
        let words = [(Text::Confu, Action::Home), (Text::Studio, Action::Look)];
        for ((text, action), face) in words.into_iter().zip(WORDMARK) {
            let word = egui::RichText::new(text.name())
                .size(32.0)
                .family(egui::FontFamily::Name(face.into()))
                .color(ink);
            let r = tip(ui.add(egui::Button::new(word).frame(false)), text);
            if pressed(ui, &r) {
                actions.push(action);
            }
        }
    });
}

/// A message the device says: a status, read out once, while its paint
/// blinks.
fn say(ui: &mut Ui, tokens: &Tokens, text: Text, lit: bool) {
    let ink = colour(tokens.colours.accent_text);
    let ink = if lit { ink } else { egui::Color32::TRANSPARENT };
    let r = ui.label(egui::RichText::new(text.name()).color(ink));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(accesskit::Role::Status);
        node.set_live(accesskit::Live::Polite);
    });
}

fn transport(ui: &mut Ui, session: &Session, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let playing = !matches!(session.transport().state(), State::Stopped);
        let text = if playing { Text::Pause } else { Text::Play };
        let r = tip(ui.button(text.name()), text);
        if pressed(ui, &r) {
            actions.push(Action::Transport(Input::PlayPause));
        }
        let r = tip(ui.button(Text::Stop.name()), Text::Stop);
        if pressed(ui, &r) {
            actions.push(Action::Transport(Input::Stop));
        }
        let project = session.project();
        let song = Cue::first(project).song;
        if let Some(mut tempo) = project.song(song).map(|s| s.tempo) {
            let label = ui.label(Text::Tempo.name());
            let r = ui
                .add(
                    egui::DragValue::new(&mut tempo)
                        .range(TEMPO_RANGE.0..=TEMPO_RANGE.1)
                        .speed(0.5)
                        .fixed_decimals(1)
                        .suffix(" BPM"),
                )
                .labelled_by(label.id);
            let r = tip(r, Text::Tempo);
            actions.extend(edit(&r, || Command::SetTempo { song, tempo }));
        }
        if tip(ui.button(Text::Undo.name()), Text::Undo).clicked() {
            actions.push(Action::Undo);
        }
        if tip(ui.button(Text::Redo.name()), Text::Redo).clicked() {
            actions.push(Action::Redo);
        }
    });
}

/// A track's name, its channel fader and its mute.
fn strip(ui: &mut Ui, project: &Project, track: &Track, tokens: &Tokens, asks: &mut Asks) {
    let Some(channel) = project.topology().voice(track.target).map(|v| v.channel) else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(&track.name);
        if let Some(gain) = Param::of(project, Slot::MIXER, &format!("ch{}_gain", channel + 1)) {
            let label = Text::Level.with(&track.name);
            fader(ui, project, gain, label, tokens, asks);
        }
        if let Some(mute) = Param::of(project, Slot::MIXER, &format!("ch{}_mute", channel + 1)) {
            let mut muted = mute.value(project) >= 0.5;
            let r = ui
                .toggle_value(&mut muted, Text::Mute.name())
                .accessible_name(Text::MuteOf.with(&track.name));
            let r = tip(r, Text::Mute);
            if r.changed() {
                asks.actions
                    .push(Action::Edit(mute.set(if muted { 1.0 } else { 0.0 })));
            }
        }
    });
}

/// A horizontal fader for `param` that fingers move through the gesture
/// kernel, each from where the fader stands, never jumping to the touch;
/// egui only gives it focus. Arrow keys and assistive actions step it.
fn fader(
    ui: &mut Ui,
    project: &Project,
    param: Param,
    label: String,
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let size = vec2(ui.spacing().slider_width, ui.spacing().interact_size.y);
    let (rect, r) = ui.allocate_exact_size(size, Sense::focusable_noninteractive());
    let value = param.value(project);
    let travel = param.travel(project);
    let d = param.descriptor;
    let (min, max) = (f64::from(d.min), f64::from(d.max));

    let mut steps = 0;
    if r.has_focus() {
        // Left and right step the fader rather than move the focus.
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        steps += ui.input(|i| {
            count(
                i.num_presses(Key::ArrowRight),
                i.num_presses(Key::ArrowLeft),
            )
        });
    }
    let set_to = ui.input(|i| {
        let asked = |action| i.num_accesskit_action_requests(r.id, action);
        steps += count(
            asked(accesskit::Action::Increment),
            asked(accesskit::Action::Decrement),
        );
        i.accesskit_action_requests(r.id, accesskit::Action::SetValue)
            .filter_map(|request| match request.data {
                Some(ActionData::NumericValue(v)) => Some(v),
                _ => None,
            })
            .last()
    });
    if steps != 0 {
        let to = (travel + f64::from(steps) * STEP).clamp(0.0, 1.0);
        asks.actions.push(Action::Edit(param.to(to)));
    }
    if let Some(v) = set_to {
        asks.actions
            .push(Action::Edit(param.set(v.clamp(min, max))));
    }

    r.widget_info(|| WidgetInfo::slider(true, value, &label));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_min_numeric_value(min);
        node.set_max_numeric_value(max);
        node.add_action(accesskit::Action::SetValue);
        if travel < 1.0 {
            node.add_action(accesskit::Action::Increment);
        }
        if travel > 0.0 {
            node.add_action(accesskit::Action::Decrement);
        }
    });

    // The thumb's centre runs between the ends, inset by its radius.
    let radius = rect.height() / 2.0;
    let length = rect.width() - 2.0 * radius;
    if ui.is_rect_visible(rect) {
        // A slot in the well, lit up to the thumb; the thumb is a key cap,
        // ringed in the focus colour while the keys move it.
        let (c, s) = (&tokens.colours, &tokens.sizes);
        let rail = Rect::from_min_max(
            pos2(rect.left() + radius, rect.center().y - s.stroke),
            pos2(rect.right() - radius, rect.center().y + s.stroke),
        );
        let x = rail.left() + travel as f32 * length;
        let painter = ui.painter();
        painter.rect_filled(rail, s.stroke, colour(c.well));
        let fill = Rect::from_min_max(rail.min, pos2(x, rail.max.y));
        painter.rect_filled(fill, s.stroke, colour(c.on));
        let ring = if r.has_focus() {
            Stroke::new(s.stroke_bold, colour(c.focus))
        } else {
            Stroke::new(s.stroke, colour(c.edge))
        };
        let thumb = Pos2::new(x, rect.center().y);
        painter.circle(thumb, radius * 0.75, colour(c.raised), ring);
    }
    ui.monospace(readout(param, value));
    asks.controls.push(Control {
        owner: r.id.value(),
        rect,
        policy: Policy::Newest,
        per_point: [1.0 / f64::from(length), 0.0],
        param,
    });
}

/// Presses up less presses down.
fn count(up: usize, down: usize) -> i32 {
    i32::try_from(up).unwrap_or(i32::MAX) - i32::try_from(down).unwrap_or(i32::MAX)
}

/// A value as a fixed-width figure, so the row never shifts under a finger.
fn readout(param: Param, value: f64) -> String {
    let d = param.descriptor;
    match d.unit {
        Unit::Db if d.curve == Curve::Fader && value <= f64::from(FADER_OFF_DB) => {
            format!("{:>8}", "off")
        }
        Unit::Db => format!("{value:>+5.1} dB"),
        Unit::Percent => format!("{:>5.0} %", value * 100.0),
        _ => format!("{value:>8.2}"),
    }
}

/// What a control's response asks: while pressed, its gesture, one undo
/// step however long the drag; otherwise an edit when its value changed
/// (a key, an assistive action).
fn edit(r: &Response, command: impl FnOnce() -> Command) -> Option<Action> {
    let command = r.changed().then(command);
    if r.is_pointer_button_down_on() {
        Some(Action::Gesture {
            id: r.id.value(),
            command,
        })
    } else {
        command.map(Action::Edit)
    }
}

/// Acts on the press, not the release, so a transport key sounds when the
/// finger lands. Keyboard and assistive clicks still count.
fn pressed(ui: &Ui, r: &Response) -> bool {
    (r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()))
        || (r.clicked() && !r.clicked_by(PointerButton::Primary))
}

/// `r` with the table's tip for `text` on hover.
fn tip(r: Response, text: Text) -> Response {
    match text.tip_parts() {
        Some((tip, _)) => r.on_hover_text(tip),
        None => r,
    }
}
