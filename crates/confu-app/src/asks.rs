//! What a part of the screen asks for while it draws, and how a control of
//! any kind is pressed, held, turned and read to a screen reader.

use core::time::Duration;

use confu_engine::status::Show;
use confu_song::BlockId;
use confu_widgets::strings::Text;
use egui::accesskit::{self, ActionData};
use egui::{
    Event, EventFilter, Id, Key, PointerButton, Pos2, Rect, Response, TouchPhase, Ui, Vec2,
};

use crate::action::Action;
use crate::control::{Control, Dial, Sideways, Target};
use crate::curved::Curves;
use crate::wheel;

/// A preset key held this long sets every track's length, and the gear
/// held this long opens the stats.
pub(crate) const HOLD_S: f64 = 0.5;

/// Two bench taps closer than this fit the device.
pub(crate) const DOUBLE_TAP_MS: f64 = 300.0;

/// What the views ask for, and the controls they drew for the next
/// touches.
#[derive(Default)]
pub struct Asks {
    /// What they ask of the session.
    pub actions: Vec<Action>,
    /// Points a pixel of the page takes.
    pub point: f32,
    /// How far a finger turns a knob through on a phone, in points; none
    /// elsewhere, where each knob has its own.
    pub turn: Option<f32>,
    /// The owners of the controls fingers hold.
    pub held: Vec<u64>,
    /// The controls curves have a say in now.
    pub curves: Curves,
    /// The controls fingers can land on.
    pub controls: Vec<Control>,
    /// What controls lie on over the device, a panel or its scrolled part,
    /// by layer and in points: it keeps fingers off what is under it. One
    /// that a finger slides comes with its ID, for [`pull::of`].
    pub over: Vec<(egui::LayerId, Rect, Option<egui::Id>)>,
    /// The dials: a finger that goes sideways on one is none of its own.
    pub dials: Vec<u64>,
    /// The pads fingers can land on: each one's owner, where it lies in
    /// points, and its step, or its place when the pads are keys.
    pub pads: Vec<(u64, Rect, usize)>,
    /// Whether the pads are keys.
    pub keys: bool,
    /// The track keys fingers can land on: each one's owner, where it
    /// shows in points, its track and its place.
    pub strip: Vec<(u64, Rect, crate::action::StripKey)>,
    /// Other zones where every finger is its own: each one's owner, and
    /// where it lies in points.
    pub zones: Vec<(u64, Rect)>,
    /// Where a finger takes the bench's joystick, over all else.
    pub glide: Option<Rect>,
    /// The wheel no view took, in the page's pixels.
    pub wheel: Vec2,
    /// The block whose spectrum shows: the engine measures only that one.
    pub watch: Option<BlockId>,
    /// The module the screen's picture is of, and what it shows of it.
    pub look: Option<(BlockId, Show)>,
    /// The plain tone to tune by sounds.
    pub tone: bool,
    /// The recording that shows and nothing is known of, by its digest.
    pub study: Option<String>,
    /// A sampler shows, so what the library has is wanted.
    pub library: bool,
    /// The loudness shows, so the engine is to measure it.
    pub loudness: bool,
}

impl Asks {
    /// Whether the knob `r` reads its value in the place of its name: under
    /// a pointer, in a finger's hold or in the keyboard's focus.
    pub(crate) fn reads(&self, r: &Response) -> bool {
        r.hovered()
            || r.has_focus()
            || r.is_pointer_button_down_on()
            || self.held.contains(&r.id.value())
    }
}

/// Steps a page key moves a slider.
const PAGE: i32 = 10;

/// Moves `param` as the keys, the wheel and assistive actions ask of the
/// upright slider `r`, from `travel`, and says its range and actions to a
/// screen reader. Where a swipe moves the rail, a sideways wheel is left
/// for it.
pub(crate) fn steer(
    ui: &Ui,
    r: &Response,
    param: Target,
    travel: f64,
    sideways: Sideways,
    asks: &mut Asks,
) {
    let (min, max) = param.range();
    let mut steps = 0;
    if r.has_focus() {
        // Its arrows step it, up and right one way, rather than move the
        // focus.
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        let arrows = |i: &egui::InputState| {
            let n = |key| i.num_presses(key);
            count(
                n(Key::ArrowUp) + n(Key::ArrowRight),
                n(Key::ArrowDown) + n(Key::ArrowLeft),
            )
        };
        steps += ui.input(arrows);
        // The page keys take ten steps.
        let pages = ui.input(|i| count(i.num_presses(Key::PageUp), i.num_presses(Key::PageDown)));
        steps += pages.saturating_mul(PAGE);
        // Home and End go to its ends; Delete takes its value away: a held
        // step's lock, or else back to the default.
        let (home, end, gone) = ui.input(|i| {
            let n = |key| i.num_presses(key) > 0;
            (
                n(Key::Home),
                n(Key::End),
                n(Key::Delete) || n(Key::Backspace),
            )
        });
        if gone {
            asks.actions.push(Action::Edit(param.unset()));
        } else if home || end {
            asks.actions
                .push(Action::Edit(param.to(if end { 1.0 } else { 0.0 })));
        }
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
    let step = param.key_step();
    let at = |steps: i32| (travel + f64::from(steps) * step).clamp(0.0, 1.0);
    let mut turn = |steps| {
        asks.actions.push(Action::Turn {
            id: r.id.value(),
            command: param.to(at(steps)),
        });
    };
    if steps != 0 {
        turn(steps);
    }
    let turned = match sideways {
        // A tempo is set by the beat, so the wheel takes a line for each.
        _ if matches!(param, Target::Song(Dial::Tempo(_))) => wheel::steps(ui, r),
        Sideways::Scrolls | Sideways::Slides => wheel::upright(ui, r),
        _ => wheel::turns(ui, r),
    };
    if turned != 0 {
        turn(turned);
    }
    if let Some(v) = set_to {
        asks.actions.push(Action::Edit(param.set(v)));
    }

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
    asks.curves.say(ui, r, &param);
}

/// Presses up less presses down.
pub(crate) fn count(up: usize, down: usize) -> i32 {
    i32::try_from(up).unwrap_or(i32::MAX) - i32::try_from(down).unwrap_or(i32::MAX)
}

/// Acts on the press, not the release, so a transport key sounds when the
/// finger lands; a tap pressed and let go within one frame, as a host
/// that gathers a frame's input may send it, acts then. Any finger presses
/// it, whatever the others hold. Keyboard and assistive clicks still count.
pub(crate) fn pressed(ui: &Ui, r: &Response) -> bool {
    let on = |at: Pos2| r.interact_rect.contains(at);
    let (landed, further) = ui.input(|i| {
        let landed = i.events.iter().any(|e| {
            matches!(e, Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. }
                if on(*pos))
        });
        // egui's pointer follows one finger; the others come as touches.
        let further = i.events.iter().find_map(|e| match e {
            Event::Touch {
                phase: TouchPhase::Start,
                pos,
                ..
            } if on(*pos) => Some(*pos),
            _ => None,
        });
        (landed, further.filter(|_| !landed))
    });
    (landed && (r.is_pointer_button_down_on() || r.clicked()))
        || further.is_some_and(|at| r.enabled() && on_top(ui, r, at))
        || assisted(r)
}

/// Whether a keyboard or an assistive tool clicked `r`: no finger did, nor
/// one that stays on it, which egui calls a click of its own.
pub(crate) fn assisted(r: &Response) -> bool {
    r.clicked() && !r.clicked_by(PointerButton::Primary) && !r.long_touched()
}

/// Whether `r` is the uppermost of what takes a press at `at`.
fn on_top(ui: &Ui, r: &Response, at: Pos2) -> bool {
    let ctx = ui.ctx();
    ctx.layer_id_at(at) == Some(r.layer_id)
        && ctx.viewport(|v| {
            let all = v.prev_pass.widgets.get_layer(r.layer_id);
            let takes =
                all.filter(|w| w.enabled && w.sense.senses_click() && w.interact_rect.contains(at));
            takes.last().is_some_and(|w| w.id == r.id)
        })
}

/// How a control that also takes a hold was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Tap,
    Hold,
}

/// What `r` was pressed for this frame. A hold counts while it is still
/// down, and its release adds nothing.
pub(crate) fn press(ui: &Ui, r: &Response) -> Option<Press> {
    let held: bool = ui.data(|d| d.get_temp(r.id)).unwrap_or(false);
    let down = r.is_pointer_button_down_on();
    if held && !down {
        ui.data_mut(|d| d.remove::<bool>(r.id));
    }
    if down && !held {
        let since = ui.input(|i| i.pointer.press_start_time().map(|t| i.time - t));
        let since = since.unwrap_or(0.0);
        if since >= HOLD_S {
            ui.data_mut(|d| d.insert_temp(r.id, true));
            return Some(Press::Hold);
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(HOLD_S - since));
    }
    (r.clicked() && !held).then_some(Press::Tap)
}

/// A band of the chassis laid out by `layout`, its paint kept inside.
pub(crate) fn band(ui: &mut Ui, rect: Rect, layout: egui::Layout, add: impl FnOnce(&mut Ui)) {
    let inside = egui::UiBuilder::new().max_rect(rect).layout(layout);
    ui.scope_builder(inside, |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        add(ui);
    });
}

/// `r` with the table's tip for `text` on hover.
pub(crate) fn tip(r: Response, text: Text) -> Response {
    match text.tip_parts() {
        Some((tip, _)) => r.on_hover_text(tip),
        None => r,
    }
}

/// Lets a finger that lands just beside the key `r` press it: a small one
/// that neither clears nor writes over anything.
pub(crate) fn near(ui: &Ui, r: &Response) {
    ui.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Id>>(Id::unique("near keys"))
            .push(r.id);
    });
}

/// The keys the last frame drew as [`near`], which the next starts anew.
pub(crate) fn near_keys(ctx: &egui::Context) -> Vec<Id> {
    let key = Id::unique("near keys");
    ctx.data_mut(|d| d.remove_temp(key)).unwrap_or_default()
}
