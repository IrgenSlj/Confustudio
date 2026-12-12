//! The sequencer's face (S1): the focused track's bar on the pads in the
//! middle's well, each lit in the track's colour as bright as its step
//! plays, and the function keys' column beside them.
//!
//! The pads take fingers through the kernel (see [`crate::pads`]); egui
//! gives them focus only. The focused pad is the step cursor: the arrows
//! move it, Enter or Space switches its step, and an assistive click does
//! the same.

use confu_session::Session;
use confu_song::{Command, PatternId, Sequence, Step, StepEdit, Track, TrackKind};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Colours, Layer, Rgba, Tokens};
use egui::accesskit;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{
    Color32, ColorImage, Context, EventFilter, FontFamily, FontId, Id, Key, Modifiers, Rect, Sense,
    Stroke, TextureHandle, TextureId, TextureOptions, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::app::Action;
use crate::bar;
use crate::pads::{COLUMNS, Grid, PAGE, Pads};
use crate::view::Asks;

/// A pad's corners: round most at the lower right, as the device is.
const CORNERS: CornerRadius = CornerRadius {
    nw: 8,
    ne: 8,
    sw: 8,
    se: 20,
};
/// The middle's well and the function keys' tray.
const WELL_CORNER: u8 = 8;
const TRAY_CORNER: u8 = 7;
/// The tray's rim around the keys.
const RIM: f32 = 5.0;

/// The pads' faces are drawn at this many points a texel and filtered.
const TEXEL: f32 = 2.0;
/// Faces kept before the cache starts over: a few tracks' worth.
const FACES: usize = 32;

/// The sheen: a soft highlight from the upper left, to transparent at
/// [`SHEEN_END`] of its reach.
const SHEEN_AT: [f32; 2] = [0.3, 0.14];
const SHEEN_REACH: [f32; 2] = [0.9, 0.7];
const SHEEN_END: f32 = 0.7;
/// The light behind a lit pad: from the LED's colour whitened by
/// [`GLOW_WHITE`] at [`GLOW_AT`] to the cap at [`GLOW_END`] of the way to
/// the farthest corner, rimmed inside by the LED's colour at
/// [`GLOW_RIM`] (full on an accent) blurred over [`GLOW_BLUR`].
const GLOW_AT: [f32; 2] = [0.5, 0.58];
const GLOW_WHITE: f32 = 0.15;
const GLOW_END: f32 = 0.78;
const GLOW_RIM: f32 = 0.7;
const GLOW_BLUR: f32 = 18.0;
/// A lit pad's light shows at `GLOW_LEAST + GLOW_VELOCITY · velocity`.
const GLOW_LEAST: f32 = 0.22;
const GLOW_VELOCITY: f32 = 0.78;
/// An accent's ring.
const ACCENT_RING: f32 = 3.0;

/// The cursor's and the pick's outlines, and their distance from the pad.
const OUTLINE: f32 = 3.0;
const OUTLINE_GAP: f32 = 2.0;
const PICKED: Rgba = Rgba::hex(0x12_12_14_ff);

/// A pad past the track's length, faded and grey.
const OUT_OPACITY: f32 = 0.38;
/// The step number's opacity, and the face text's insets from the pad's
/// top left and bottom right.
const NUMBER_OPACITY: f32 = 0.7;
const NUMBER_INSET: Vec2 = vec2(10.0, 8.0);
const BEAT_INSET: Vec2 = vec2(12.0, 8.0);
/// Steps a beat: every fourth pad starts one.
const BEAT: usize = 4;
/// A pressed pad sinks, a held one shrinks.
const SINK: f32 = 1.0;
const HELD: f32 = 0.97;

/// The pad's own shadows: its lower edge, its lift off the well, and the
/// cast shadow under it. A beat's pad adds a line along its top.
const PAD_SHADOW: [Layer; 3] = [
    layer(false, [0.0, 6.0], 10.0, -6.0, 0x00_00_00_66),
    layer(false, [0.0, 2.0], 0.0, 0.0, 0x00_00_00_26),
    layer(true, [0.0, -3.0], 0.0, 0.0, 0x00_00_00_1c),
];
const BEAT_LINE: f32 = 0.3;
const OUT_SHADOW: [Layer; 1] = [layer(true, [0.0, -2.0], 0.0, 0.0, 0x00_00_00_14)];
/// The function keys' tray: darker than the well, ribbed, sunk.
const TRAY_SHADE: f32 = 0.55;
const TRAY_SHADOW: [Layer; 1] = [layer(true, [0.0, 1.0], 3.0, 0.0, 0x00_00_00_4d)];
const RIB: Rgba = Rgba::hex(0xff_ff_ff_08);
const RIB_EVERY: f32 = 3.0;

pub(crate) const fn layer(
    inset: bool,
    offset: [f32; 2],
    blur: f32,
    spread: f32,
    rgba: u32,
) -> Layer {
    Layer {
        inset,
        offset,
        blur,
        spread,
        colour: Rgba::hex(rgba),
    }
}

/// The track and pattern the pads show, and the sequence there.
pub struct Focus<'a> {
    /// The focused track.
    pub track: &'a Track,
    /// The pattern in focus.
    pub pattern: PatternId,
    /// The track's sequence in it, if it has one yet.
    sequence: Option<&'a Sequence>,
}

impl<'a> Focus<'a> {
    /// What the pads show in `session`, if a track is focused.
    pub fn of(session: &'a Session) -> Option<Self> {
        let selection = session.selection();
        let id = selection.track()?;
        let project = session.project();
        let track = project.tracks().iter().find(|t| t.seq == id)?;
        let pattern = selection.pattern();
        Some(Self {
            track,
            pattern,
            sequence: project.sequence(id, pattern),
        })
    }

    /// Steps the track plays before it loops.
    pub fn length(&self) -> usize {
        self.sequence
            .map_or(Sequence::default().length, |s| s.length) as usize
    }

    /// The step at `step`, if it is on.
    pub fn step(&self, step: usize) -> Option<&'a Step> {
        self.sequence?.steps.get(step)?.as_ref()
    }

    /// Switches `step` off if it is on, else on with the track's plain step.
    pub fn toggle(&self, step: usize) -> Command {
        Command::SetStep {
            track: self.track.seq,
            pattern: self.pattern,
            step,
            value: match self.step(step) {
                Some(_) => None,
                None => Some(self.track.default_step()),
            },
        }
    }

    /// Gives `step` the track's plain step.
    pub fn reset(&self, step: usize) -> Command {
        Command::EditStep {
            track: self.track.seq,
            pattern: self.pattern,
            step,
            edit: StepEdit::Reset,
        }
    }

    /// The whole sequence with `step` lit at `velocity`, or cleared when
    /// `erase`: one value of a slide, which replaces the sequence so the
    /// slide is one gesture however many pads it crosses.
    pub fn paint(&self, step: usize, erase: bool, velocity: f64) -> Command {
        let mut steps = self.sequence.map(|s| s.steps.clone()).unwrap_or_default();
        if let Some(at) = steps.get_mut(step) {
            *at = (!erase).then(|| Step {
                velocity,
                ..self.track.default_step()
            });
        }
        Command::SetSteps {
            track: self.track.seq,
            pattern: self.pattern,
            steps,
        }
    }
}

/// A track's light: the cap its lit pads glow through, and its LED.
pub fn light(track: &Track, c: &Colours) -> [Rgba; 2] {
    let hex = |s: &str| {
        let rgb = s.strip_prefix('#').filter(|h| h.len() == 6)?;
        Some(Rgba::hex(u32::from_str_radix(rgb, 16).ok()? << 8 | 0xff))
    };
    match track.colour.as_deref() {
        Some("green") => [c.green, c.green_led],
        Some("marine") => [c.marine, c.marine_led],
        Some("orange") => [c.orange, c.orange_led],
        Some("ember") => [c.orange_deep, c.led_red],
        Some("ice") => [c.grey_600, c.ice_led],
        Some("amber") => [c.grey_800, c.led],
        Some(other) if let Some(rgba) = hex(other) => [rgba; 2],
        _ => match track.kind {
            TrackKind::Drum { .. } => [c.track_drums, c.track_drums_led],
            // A track rooted more than an octave and a half down plays bass.
            TrackKind::Melodic { root, .. } if root < -1.5 => [c.track_bass, c.track_bass_led],
            TrackKind::Melodic { .. } => [c.track_lead, c.track_lead_led],
        },
    }
}

/// The pads' painted faces at their size: the sheen every pad wears, and
/// each light's glow.
#[derive(Default)]
pub struct Faces {
    size: Vec2,
    sheen: Option<(Rgba, TextureHandle)>,
    glows: Vec<(([Rgba; 2], bool), TextureHandle)>,
}

impl Faces {
    /// Starts over when the pads change size.
    fn fit(&mut self, size: Vec2) {
        if size != self.size {
            *self = Self {
                size,
                ..Self::default()
            };
        }
    }

    fn sheen(&mut self, ctx: &Context, sheen: Rgba) -> TextureId {
        if self.sheen.as_ref().is_none_or(|s| s.0 != sheen) {
            let image = sheen_image(self.size, sheen);
            self.sheen = Some((
                sheen,
                ctx.load_texture("pad sheen", image, TextureOptions::LINEAR),
            ));
        }
        self.sheen
            .as_ref()
            .map_or(TextureId::default(), |s| s.1.id())
    }

    fn glow(&mut self, ctx: &Context, light: [Rgba; 2], accent: bool) -> TextureId {
        let key = (light, accent);
        if let Some((_, handle)) = self.glows.iter().find(|g| g.0 == key) {
            return handle.id();
        }
        if self.glows.len() >= FACES {
            self.glows.clear();
        }
        let image = glow_image(self.size, light, accent);
        let handle = ctx.load_texture("pad glow", image, TextureOptions::LINEAR);
        let id = handle.id();
        self.glows.push((key, handle));
        id
    }
}

/// A face of `size` points, `texel` giving each texel's colour from its
/// centre in points.
fn face(size: Vec2, texel: impl Fn(Vec2) -> Color32) -> ColorImage {
    let w = (size.x / TEXEL).ceil().max(1.0) as usize;
    let h = (size.y / TEXEL).ceil().max(1.0) as usize;
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let at = vec2(
                (x as f32 + 0.5) * size.x / w as f32,
                (y as f32 + 0.5) * size.y / h as f32,
            );
            pixels.push(texel(at));
        }
    }
    ColorImage::new([w, h], pixels)
}

/// The sheen: `sheen` at its centre fading to nothing.
fn sheen_image(size: Vec2, sheen: Rgba) -> ColorImage {
    let centre = vec2(SHEEN_AT[0] * size.x, SHEEN_AT[1] * size.y);
    let reach = vec2(SHEEN_REACH[0] * size.x, SHEEN_REACH[1] * size.y);
    face(size, |at| {
        let d = (at - centre) / reach;
        let left = (1.0 - d.length() / SHEEN_END).max(0.0);
        let alpha = (f32::from(sheen.a) * left).round() as u8;
        Color32::from_rgba_unmultiplied(sheen.r, sheen.g, sheen.b, alpha)
    })
}

/// A lit pad's glow in `light`, its rim full on an accent. Opaque: the
/// pad's opacity says how hard it plays.
fn glow_image(size: Vec2, [cap, led]: [Rgba; 2], accent: bool) -> ColorImage {
    let centre = vec2(GLOW_AT[0] * size.x, GLOW_AT[1] * size.y);
    let far = vec2(
        centre.x.max(size.x - centre.x),
        centre.y.max(size.y - centre.y),
    )
    .length();
    let hot = mix(led, Rgba::hex(0xff_ff_ff_ff), GLOW_WHITE);
    let rim = if accent { 1.0 } else { GLOW_RIM };
    let pad = Rect::from_min_size(pos2(0.0, 0.0), size);
    face(size, |at| {
        let t = ((at - centre).length() / far / GLOW_END).min(1.0);
        let ground = mix(hot, cap, t);
        let edge = paint::inset_cover(paint::depth(pad, CORNERS, at.to_pos2()), GLOW_BLUR);
        let c = mix(ground, led, rim * edge);
        Color32::from_rgb(c.r, c.g, c.b)
    })
}

/// `a` mixed toward `b` by `t`, in the sheets' colour space.
pub(crate) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: channel(a.a, b.a),
    }
}

/// `c` without its hue, as a greyscale filter leaves it.
fn grey(c: Rgba) -> Rgba {
    let luma = 0.2126 * f32::from(c.r) + 0.7152 * f32::from(c.g) + 0.0722 * f32::from(c.b);
    let l = luma.round() as u8;
    Rgba {
        r: l,
        g: l,
        b: l,
        a: c.a,
    }
}

/// What the sequencer draws with besides the song.
pub struct Seq<'a> {
    /// The fingers on the pads.
    pub pads: &'a Pads,
    /// The pads' faces.
    pub faces: &'a mut Faces,
}

/// Draws the sequencer in `middle`.
pub fn show(
    ui: &Ui,
    middle: Rect,
    session: &Session,
    tokens: &Tokens,
    seq: Seq<'_>,
    asks: &mut Asks,
) {
    let c = &tokens.colours;
    let grid = Grid::of(middle);
    let painter = ui.painter();
    paint::rounded_box(
        painter,
        middle,
        CornerRadius::same(WELL_CORNER),
        c.recess,
        &tokens.shadows.well,
    );
    tray(ui, grid.functions, c.recess);
    let focus = Focus::of(session);
    let lit = focus.as_ref().map(|f| (f, light(f.track, c)[1]));
    bar::show(ui, &grid, session, lit, tokens, asks);
    let Some(focus) = focus else {
        return;
    };
    let bar = session.selection().bar();
    let picks = session.selection().picks();
    seq.faces.fit(grid.pads[0].size());
    let light = light(focus.track, c);
    for (i, &rect) in grid.pads.iter().enumerate() {
        let step = bar * PAGE + i;
        let pad = Pad {
            index: i,
            step,
            within: step < focus.length(),
            on: focus.step(step),
            picked: picks.contains(step),
            pressed: seq.pads.pressed(step),
        };
        control(ui, rect, &pad, &focus, asks);
        draw(ui, rect, &pad, light, tokens, seq.faces);
        if pad.within {
            asks.pads.push((id(i).value(), rect, step));
        }
    }
}

/// The function keys' tray: a ribbed recess with a rim around it.
fn tray(ui: &Ui, rect: Rect, recess: Rgba) {
    let painter = ui.painter();
    let fill = mix(recess, Rgba::hex(0x00_00_00_ff), 1.0 - TRAY_SHADE);
    let rim = CornerRadius::same(TRAY_CORNER + RIM as u8);
    painter.rect_filled(rect.expand(RIM), rim, colour(fill));
    let corners = CornerRadius::same(TRAY_CORNER);
    paint::rounded_box(painter, rect, corners, fill, &TRAY_SHADOW);
    let ribs = painter.with_clip_rect(rect.shrink(f32::from(TRAY_CORNER) / 2.0));
    let mut y = rect.bottom();
    while y > rect.top() {
        let line = Rect::from_min_max(pos2(rect.left(), y - 1.0), pos2(rect.right(), y));
        ribs.rect_filled(line, 0.0, colour(RIB));
        y -= RIB_EVERY;
    }
}

/// One pad as it stands this frame.
struct Pad<'a> {
    /// Its place on the page, from the top left.
    index: usize,
    /// Its step in the sequence.
    step: usize,
    /// Within the track's length: it plays and takes fingers.
    within: bool,
    on: Option<&'a Step>,
    picked: bool,
    /// A finger is on it, and whether it holds it.
    pressed: Option<bool>,
}

/// The `index`th pad's id: by place, so the cursor stays put as the page
/// turns.
fn id(index: usize) -> Id {
    Id::unique(("pad", index))
}

/// Paints a pad: its cap with the sheen, the glow of its step, the cursor
/// or the pick around it, and its number.
fn draw(ui: &Ui, rect: Rect, pad: &Pad<'_>, light: [Rgba; 2], tokens: &Tokens, faces: &mut Faces) {
    let c = &tokens.colours;
    let mut painter = ui.painter().clone();
    let mut rect = rect;
    match pad.pressed {
        Some(true) => rect = Rect::from_center_size(rect.center(), rect.size() * HELD),
        Some(false) => rect = rect.translate(vec2(0.0, SINK)),
        None => {}
    }
    let sheen = faces.sheen(ui.ctx(), c.sheen);
    if !pad.within {
        painter.multiply_opacity(OUT_OPACITY);
        paint::faced_box(
            &painter,
            rect,
            CORNERS,
            (grey(c.raised), Some(sheen)),
            &OUT_SHADOW,
        );
    } else {
        let beat = pad.index.is_multiple_of(BEAT);
        let mut shadow = PAD_SHADOW.to_vec();
        if beat {
            let line = mix(c.ink, Rgba { a: 0, ..c.ink }, 1.0 - BEAT_LINE);
            shadow.push(Layer {
                inset: true,
                offset: [0.0, 3.0],
                blur: 0.0,
                spread: 0.0,
                colour: line,
            });
        }
        paint::faced_box(&painter, rect, CORNERS, (c.raised, Some(sheen)), &shadow);
    }
    if let Some(step) = pad.on.filter(|_| pad.within) {
        let glow = faces.glow(ui.ctx(), light, step.accent);
        let shown = GLOW_LEAST + GLOW_VELOCITY * step.velocity as f32;
        let tint = Color32::WHITE.gamma_multiply(shown);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.add(egui::epaint::RectShape::filled(rect, CORNERS, tint).with_texture(glow, uv));
        if step.accent {
            let ring = Stroke::new(ACCENT_RING, colour(light[1]).gamma_multiply(shown));
            painter.rect_stroke(rect, CORNERS, ring, StrokeKind::Inside);
        }
    }
    let outline = if ui.memory(|m| m.has_focus(id(pad.index))) {
        Some(c.focus)
    } else {
        pad.picked.then_some(PICKED)
    };
    if let Some(ink) = outline {
        let around = CornerRadius {
            nw: CORNERS.nw + OUTLINE_GAP as u8,
            ne: CORNERS.ne + OUTLINE_GAP as u8,
            sw: CORNERS.sw + OUTLINE_GAP as u8,
            se: CORNERS.se + OUTLINE_GAP as u8,
        };
        let stroke = Stroke::new(OUTLINE, colour(ink));
        painter.rect_stroke(
            rect.expand(OUTLINE_GAP),
            around,
            stroke,
            StrokeKind::Outside,
        );
    }
    let lit = pad.on.is_some() && pad.within;
    let ink = colour(if lit { c.milk_50 } else { c.ink });
    let font = FontId::new(tokens.styles.value_11.size, FontFamily::Monospace);
    painter.text(
        rect.min + NUMBER_INSET,
        egui::Align2::LEFT_TOP,
        format!("{:02}", pad.step + 1),
        font.clone(),
        ink.gamma_multiply(NUMBER_OPACITY),
    );
    if pad.index.is_multiple_of(BEAT) {
        let beat = format!("{}.{}", pad.step / PAGE + 1, pad.index / BEAT + 1);
        painter.text(
            rect.max - BEAT_INSET,
            egui::Align2::RIGHT_BOTTOM,
            beat,
            font,
            ink,
        );
    }
}

/// The pad as a control for keys and assistive tools: focusable within
/// the length and read as a toggle. Focused, it is the step cursor: the
/// arrows move the focus among the pads, Enter or Space switches it.
fn control(ui: &Ui, rect: Rect, pad: &Pad<'_>, focus: &Focus<'_>, asks: &mut Asks) {
    let sense = if pad.within {
        Sense::focusable_noninteractive()
    } else {
        Sense::hover()
    };
    let r = ui.interact(rect, id(pad.index), sense);
    let label = Text::Pad.with(pad.step + 1);
    let on = pad.on.is_some();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, pad.within, on, &label));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if !pad.within {
            node.set_description(Text::PastLength.name());
            return;
        }
        if let Some(step) = pad.on {
            node.set_description(Text::PadVelocity.with((step.velocity * 100.0).round()));
        }
        node.add_action(accesskit::Action::Click);
    });
    if !pad.within {
        return;
    }
    let mut toggles = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    if r.has_focus() {
        let filter = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        // Taken, so the pad the focus moves to this frame does not move
        // it again.
        let (moved, presses) = ui.input_mut(|i| {
            let mut n = |key| i.count_and_consume_key(Modifiers::NONE, key);
            let (right, left, down, up) = (
                n(Key::ArrowRight),
                n(Key::ArrowLeft),
                n(Key::ArrowDown),
                n(Key::ArrowUp),
            );
            let presses = n(Key::Enter) + n(Key::Space);
            let signed =
                |a: usize, b: usize| i32::try_from(a).unwrap_or(0) - i32::try_from(b).unwrap_or(0);
            (
                signed(right, left) + COLUMNS as i32 * signed(down, up),
                presses,
            )
        });
        toggles += presses;
        // Among the pads of this page within the length.
        let shown = focus
            .length()
            .saturating_sub(pad.step - pad.index)
            .min(PAGE);
        if let Ok(to) = usize::try_from(pad.index as i32 + moved)
            && moved != 0
            && to < shown
        {
            ui.memory_mut(|m| m.request_focus(id(to)));
        }
    }
    // Each press switches it again: an even count leaves it.
    if toggles % 2 == 1 {
        asks.actions.push(Action::Edit(focus.toggle(pad.step)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_song::Project;
    use confu_widgets::tokens::STUDIO;

    fn session() -> Session {
        Session::new(Project::legacy_factory())
    }

    #[test]
    fn a_track_lights_in_its_colour_or_by_what_it_plays() {
        let tokens = Tokens::built_in(STUDIO).expect("tokens");
        let c = &tokens.colours;
        let mut track = session().project().tracks()[0].clone();
        track.colour = Some("marine".into());
        assert_eq!(light(&track, c), [c.marine, c.marine_led]);
        track.colour = Some("#102030".into());
        assert_eq!(light(&track, c), [Rgba::hex(0x10_20_30_ff); 2]);
        track.colour = Some("#10203".into());
        track.kind = TrackKind::Drum { note: 0 };
        assert_eq!(
            light(&track, c),
            [c.track_drums, c.track_drums_led],
            "a bad colour"
        );
        track.colour = None;
        let melodic = |root| TrackKind::Melodic {
            root,
            rows: Vec::new(),
            gate: 1.0,
        };
        track.kind = melodic(-2.0);
        assert_eq!(light(&track, c), [c.track_bass, c.track_bass_led]);
        track.kind = melodic(0.0);
        assert_eq!(light(&track, c), [c.track_lead, c.track_lead_led]);
    }

    #[test]
    fn the_pads_switch_reset_and_paint_the_focused_steps() {
        let session = session();
        let focus = Focus::of(&session).expect("a focused track");
        let lit = (0..PAGE)
            .find(|&n| focus.step(n).is_some())
            .expect("a lit step");
        let dark = (0..PAGE)
            .find(|&n| focus.step(n).is_none())
            .expect("a dark step");
        let value = |command| match command {
            Command::SetStep { value, .. } => value,
            other => panic!("{other:?}"),
        };
        assert_eq!(value(focus.toggle(lit)), None);
        assert_eq!(value(focus.toggle(dark)), Some(focus.track.default_step()));
        assert!(matches!(
            focus.reset(lit),
            Command::EditStep {
                edit: StepEdit::Reset,
                ..
            }
        ));
        let Command::SetSteps { steps, .. } = focus.paint(dark, false, 0.9) else {
            panic!("a whole sequence");
        };
        assert_eq!(steps[dark].as_ref().map(|s| s.velocity), Some(0.9));
        assert_eq!(
            steps[lit],
            *focus.step(lit).map(|_| &steps[lit]).expect("kept")
        );
        let Command::SetSteps { steps, .. } = focus.paint(lit, true, 0.9) else {
            panic!("a whole sequence");
        };
        assert!(steps[lit].is_none(), "erased");
    }

    #[test]
    fn colours_mix_and_grey_as_the_sheets_do() {
        let (black, white) = (Rgba::hex(0x00_00_00_ff), Rgba::hex(0xff_ff_ff_00));
        assert_eq!(mix(black, white, 0.0), black);
        assert_eq!(mix(black, white, 1.0), white);
        assert_eq!(mix(black, white, 0.5), Rgba::hex(0x80_80_80_80));
        let g = grey(Rgba::hex(0x00_ff_00_40));
        assert_eq!((g.r, g.g, g.b, g.a), (182, 182, 182, 0x40));
    }

    #[test]
    fn a_glow_is_hot_at_its_centre_and_leans_to_the_led_at_its_rim() {
        let size = vec2(80.0, 60.0);
        let (cap, led) = (Rgba::hex(0x20_40_20_ff), Rgba::hex(0x40_ff_40_ff));
        let image = glow_image(size, [cap, led], false);
        assert_eq!(image.resolution(), [40, 30], "a texel each two points");
        let at =
            |image: &ColorImage, x: usize, y: usize| image.pixels()[y * image.resolution()[0] + x];
        let centre = at(&image, 20, 17);
        let hot = mix(led, Rgba::hex(0xff_ff_ff_ff), GLOW_WHITE);
        assert!(centre.g().abs_diff(hot.g) <= 8, "{centre:?}");
        assert!(image.pixels().iter().all(|p| p.a() == 255), "opaque");
        // An accent's rim burns fuller.
        let accent = glow_image(size, [cap, led], true);
        let edge = (at(&image, 0, 15), at(&accent, 0, 15));
        assert!(edge.0.g() > cap.g && edge.1.g() > edge.0.g(), "{edge:?}");
    }

    #[test]
    fn the_sheen_fades_to_nothing() {
        let image = sheen_image(vec2(80.0, 60.0), Rgba::hex(0xff_ff_ff_60));
        let alpha = |x: usize, y: usize| image.pixels()[y * image.resolution()[0] + x].a();
        let centre = ((SHEEN_AT[0] * 40.0) as usize, (SHEEN_AT[1] * 30.0) as usize);
        assert!(alpha(centre.0, centre.1) > 0x50);
        assert_eq!(alpha(39, 29), 0, "the far corner");
    }
}
