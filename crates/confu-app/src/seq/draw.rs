//! The sequencer tray, pad faces and their keyboard controls.

use super::*;

/// Draws the sequencer in `middle`.
pub(super) fn show(ui: &mut Ui, middle: Rect, cx: &Cx, state: &mut State, asks: &mut Asks) {
    let (session, tokens, modes) = (cx.session, cx.tokens, cx.modes);
    let playing = cx.playing();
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
    black::column(painter, grid.tray, tokens);
    let focus = Focus::of(session);
    let lit = focus.as_ref().map(|f| (f, light(f.track, tokens)[1]));
    let kit = Kit::of(session, modes);
    let pages = session.selection().pages(session.project());
    let locks = focus.as_ref().map(|f| Lock::of(session.project(), f.track));
    let playing_bar = playing.map(|step| pages.page(step));
    let shown = bar::Shown {
        focus: lit,
        held: state.held.zip(locks),
        playing: playing_bar,
        notes: kit.is_none() && focus.as_ref().is_some_and(|f| modes.keys(f.track)),
    };
    bar::show(ui, &grid, cx, shown, asks);
    let Some(focus) = focus else {
        return;
    };
    let bar = session.selection().bar();
    let picks = session.selection().picks();
    state.faces.fit(grid.pads[0].size());
    let light = light(focus.track, tokens);
    let on = (kit.as_ref(), kit::ready(session));
    functions::show(ui, &grid, (&focus, bar), on, modes, tokens, asks);
    if let Some(held) = cx.scene {
        scenes(ui, &grid, (cx, held), light, state, asks);
        return;
    }
    asks.keys = kit.is_some() || modes.keys(focus.track);
    if let Some(kit) = kit {
        for (i, &rect) in grid.pads.iter().enumerate() {
            let Some(pad) = kit.pad(i) else {
                draw(ui, rect, &Pad::blank(i), light, tokens, &mut state.faces);
                continue;
            };
            let key = Note {
                index: i,
                name: pad.name.clone(),
                chord: false,
                scale: Some(true),
                root: false,
                struck: cx.sounding.struck(i),
            };
            let light = pad_light(pad.track, pad.note, tokens);
            play_control(ui, rect, &key, asks);
            draw_key(ui, rect, &key, light, tokens, &mut state.faces);
            asks.pads.push((id(i).value(), rect, i));
        }
        return;
    }
    if asks.keys {
        let scale = modes.lit(focus.scale);
        for (i, &rect) in grid.pads.iter().enumerate() {
            let semis = modes.key(focus.track, focus.scale, i);
            let on = scale.map(|s| play::on_scale(focus.track, s, semis));
            let key = Note {
                index: i,
                name: play::name(focus.track, semis).unwrap_or_default(),
                chord: modes.chords,
                scale: on,
                root: play::is_key(focus.track, focus.scale, semis),
                struck: cx.sounding.struck(i),
            };
            play_control(ui, rect, &key, asks);
            draw_key(ui, rect, &key, light, tokens, &mut state.faces);
            asks.pads.push((id(i).value(), rect, i));
        }
        return;
    }
    let shown = pages.steps(bar);
    // The pads of this page within the length, for the step cursor.
    let within = focus.length().min(shown.end).saturating_sub(shown.start);
    for (i, &rect) in grid.pads.iter().enumerate() {
        let step = shown.start + i;
        let on = focus.lit(step, modes);
        let paged = shown.contains(&step);
        let pad = Pad {
            index: i,
            step,
            paged,
            within: paged && step < focus.length(),
            beat: pages.beat(step).filter(|_| paged),
            on,
            rule: on.map_or((Form::Dot, None), |on| {
                rule(session.project(), focus.track, on)
            }),
            picked: picks.contains(step),
            pressed: state.pads.pressed(step),
            now: playing == Some(step),
        };
        control(ui, rect, &pad, (&focus, modes, within), asks);
        draw(ui, rect, &pad, light, tokens, &mut state.faces);
        if pad.within {
            asks.pads.push((id(i).value(), rect, step));
        }
    }
}

/// The pads while a scene is held: the sixteen scenes, those that hold a
/// lock lit, the `held` one ringed as a playing step is. A press puts that one on the end held.
fn scenes(
    ui: &Ui,
    grid: &Grid,
    (cx, held): (&Cx, usize),
    light: [Rgba; 2],
    state: &mut State,
    asks: &mut Asks,
) {
    let full = Step::on_note(SCENE_LIGHT, 0);
    let all = cx.session.project().scenes().iter();
    for (i, (&rect, scene)) in grid.pads.iter().zip(all).enumerate() {
        let r = ui.interact(rect, id(i), Sense::focusable_noninteractive());
        let label = Text::SceneIs.with(i + 1);
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, i == held, &label));
        (ui.ctx()).accesskit_node_builder(r.id, |n| n.add_action(accesskit::Action::Click));
        if presses(ui, &r, i, PAGE).0 > 0 {
            asks.actions.push(Action::Assign(i));
        }
        let pad = Pad {
            index: i,
            step: i,
            paged: true,
            within: true,
            beat: None,
            on: (!scene.params.is_empty()).then_some(&full),
            rule: (Form::Dot, None),
            picked: false,
            pressed: None,
            now: i == held,
        };
        draw(ui, rect, &pad, light, cx.tokens, &mut state.faces);
        asks.pads.push((r.id.value(), rect, i));
    }
}

/// One pad as it stands this frame.
struct Pad<'a> {
    /// Its place on the page, from the top left.
    index: usize,
    /// Its step in the sequence.
    step: usize,
    /// In the bar shown: a bar shorter than the pads leaves some blank.
    paged: bool,
    /// Within the track's length: it plays and takes fingers.
    within: bool,
    /// The bar and the beat that start on it, from 1.
    beat: Option<(usize, usize)>,
    on: Option<&'a Step>,
    /// What its light looks like, and its step's rule in words.
    rule: (Form, Option<String>),
    picked: bool,
    /// A finger is on it, and whether it holds it.
    pressed: Option<bool>,
    /// The playhead is on it.
    now: bool,
}

impl Pad<'_> {
    /// The `index`th pad with nothing to play.
    fn blank(index: usize) -> Self {
        Self {
            index,
            step: index,
            paged: false,
            within: false,
            beat: None,
            on: None,
            rule: (Form::Dot, None),
            picked: false,
            pressed: None,
            now: false,
        }
    }
}

/// The `index`th pad's id: by place, so the cursor stays put as the page
/// turns.
pub(crate) fn id(index: usize) -> Id {
    Id::unique(("pad", index))
}

/// Paints a pad: its cap with the sheen, the glow of its step, the cursor
/// or the pick around it, and its number.
fn draw(ui: &Ui, rect: Rect, pad: &Pad<'_>, light: [Rgba; 2], tokens: &Tokens, faces: &mut Faces) {
    let c = &tokens.colours;
    let mut painter = ui.painter().clone();
    let stands: &[Layer] = if pad.within { &PAD_SHADOW } else { &OUT_SHADOW };
    let density = ui.ctx().pixels_per_point();
    let mut rect = crate::pads::on_pixels(paint::face_in(rect, stands, stands), density);
    match pad.pressed {
        Some(true) => rect = Rect::from_center_size(rect.center(), rect.size() * HELD),
        Some(false) => rect = rect.translate(vec2(0.0, SINK)),
        None => {}
    }
    let sheen = faces.sheen(ui.ctx(), c.sheen);
    if !pad.within {
        out(&mut painter, rect, sheen, tokens);
    } else {
        let mut shadow = PAD_SHADOW.to_vec();
        if pad.beat.is_some() {
            let line = mix(c.pad_ink, Rgba { a: 0, ..c.pad_ink }, 1.0 - BEAT_LINE);
            shadow.push(Layer {
                inset: true,
                offset: [0.0, 3.0],
                blur: 0.0,
                spread: 0.0,
                colour: line,
            });
        }
        paint::faced_box(&painter, rect, CORNERS, (c.pad, Some(sheen)), &shadow);
    }
    // What the number is printed on.
    let mut ground = c.pad;
    if let Some(step) = pad.on.filter(|_| pad.within) {
        let glow = faces.glow(ui.ctx(), light[0], pad.rule.0);
        let shown = GLOW_LEAST + GLOW_VELOCITY * step.velocity as f32;
        shine(&painter, rect, glow, shown);
        ground = mix(ground, light::cap(light[0]), shown);
        if step.accent {
            let ring = Stroke::new(ACCENT_RING, colour(light[1]).gamma_multiply(shown));
            painter.rect_stroke(rect, CORNERS, ring, StrokeKind::Inside);
        }
    }
    if pad.now && pad.within {
        if pad.on.is_none() {
            let glow = faces.glow(ui.ctx(), light[0], Form::Dot);
            shine(&painter, rect, glow, NOW_GLOW);
        }
        ring(&painter, rect, 0.0, NOW_MILK, c.milk_50);
        ring(&painter, rect, NOW_MILK, NOW_LED, light[1]);
    }
    // The printed dots, white over a lit pad.
    let lit = pad.on.is_some() && pad.within;
    dots(&painter, rect, lit, tokens);
    let ring = if ui.memory(|m| m.has_focus(id(pad.index))) {
        Some(c.focus)
    } else {
        pad.picked.then_some(PICKED)
    };
    if let Some(ink) = ring {
        outline(&painter, rect, ink);
    }
    let ink = colour(if lit {
        lit_ink(ground, tokens)
    } else {
        c.pad_ink
    });
    let font = FontId::new(tokens.styles.value_11.size, FontFamily::Monospace);
    if !pad.paged {
        return;
    }
    painter.text(
        rect.min + NUMBER_INSET,
        egui::Align2::LEFT_TOP,
        format!("{:02}", pad.step + 1),
        font.clone(),
        ink.gamma_multiply(NUMBER_OPACITY),
    );
    if let Some(beat) = beat(pad) {
        painter.text(
            rect.max - BEAT_INSET,
            egui::Align2::RIGHT_BOTTOM,
            beat,
            font,
            ink,
        );
    }
}

/// The cap of a pad with nothing to play, faded and grey. What `painter`
/// adds to it is as faint.
fn out(painter: &mut egui::Painter, rect: Rect, sheen: TextureId, tokens: &Tokens) {
    painter.multiply_opacity(OUT_OPACITY);
    let face = (grey(tokens.colours.pad), Some(sheen));
    paint::faced_box(painter, rect, CORNERS, face, &OUT_SHADOW);
}

/// Lays the light `glow` over the pad, `shown` strong.
fn shine(painter: &egui::Painter, rect: Rect, glow: TextureId, shown: f32) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let face = egui::epaint::RectShape::filled(rect, CORNERS, Color32::WHITE.gamma_multiply(shown));
    painter.add(face.with_texture(glow, uv));
}

/// The dots printed on a pad, white over a `lit` one.
fn dots(painter: &egui::Painter, rect: Rect, lit: bool, tokens: &Tokens) {
    let c = &tokens.colours;
    let print = Dotted {
        pitch: tokens.sizes.pad_dot_pitch,
        size: tokens.sizes.pad_dot_size,
    };
    let ink = if lit { c.pad_dot_lit } else { c.pad_dot };
    print.paint(painter, (rect, CORNERS), ink, rect.min);
}

/// A pad that carries something other than a step.
#[derive(Clone, Copy, Default)]
pub(crate) struct Cap {
    /// It does something.
    pub live: bool,
    /// The colour of its light and how strong that is, from 0 to 1, and how
    /// far across the pad it has come.
    pub light: Option<(Rgba, f32)>,
    pub across: f32,
    pub pressed: bool,
}

/// Paints a pad's `cap` in the slot `rect`: where its face lies, and the ink
/// that reads on it.
pub(crate) fn cap(
    ui: &Ui,
    rect: Rect,
    cap: Cap,
    faces: &mut Faces,
    tokens: &Tokens,
) -> (Rect, Rgba) {
    let c = &tokens.colours;
    let mut painter = ui.painter().clone();
    let stands: &[Layer] = if cap.live { &PAD_SHADOW } else { &OUT_SHADOW };
    let density = ui.ctx().pixels_per_point();
    let mut rect = crate::pads::on_pixels(paint::face_in(rect, stands, stands), density);
    if cap.pressed {
        rect = rect.translate(vec2(0.0, SINK));
    }
    let sheen = faces.sheen(ui.ctx(), c.sheen);
    if !cap.live {
        out(&mut painter, rect, sheen, tokens);
        dots(&painter, rect, false, tokens);
        return (rect, c.ink);
    }
    paint::faced_box(&painter, rect, CORNERS, (c.pad, Some(sheen)), &PAD_SHADOW);
    let mut ground = c.pad;
    if let Some((light, strong)) = cap.light {
        let shown = GLOW_LEAST + GLOW_VELOCITY * strong;
        let lit = rect.with_max_x(rect.left() + cap.across * rect.width());
        let glow = faces.glow(ui.ctx(), light, Form::Dot);
        shine(&ui.painter_at(lit), rect, glow, shown);
        if cap.across > 0.5 {
            ground = mix(ground, light::cap(light), shown);
        }
    }
    dots(&painter, rect, ground != c.pad, tokens);
    (rect, lit_ink(ground, tokens))
}

/// Where a beat starts on `pad`, as its bar and beat from 1: `1.2`.
fn beat(pad: &Pad<'_>) -> Option<String> {
    pad.beat.map(|(bar, beat)| format!("{bar}.{beat}"))
}

/// The pad as a control for keys and assistive tools: focusable within
/// the length and read as a toggle. Focused, it is the step cursor: the
/// arrows move the focus among the pads, left and right on past the page
/// shown, and Enter or Space switches it.
fn control(
    ui: &Ui,
    rect: Rect,
    pad: &Pad<'_>,
    (focus, modes, shown): (&Focus<'_>, &Modes, usize),
    asks: &mut Asks,
) {
    let sense = if pad.within {
        Sense::focusable_noninteractive()
    } else {
        // Nothing to press, but no bare space either.
        Sense::CLICK
    };
    let r = ui.interact(rect, id(pad.index), sense);
    if !pad.paged {
        return;
    }
    let label = Text::Pad.with(pad.step + 1);
    let on = pad.on.is_some();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, pad.within, on, &label));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if !pad.within {
            node.set_description(Text::PastLength.name());
            return;
        }
        let beat = beat(pad).map(|beat| Text::PadBeat.with(beat));
        let velocity = (pad.on).map(|step| Text::PadVelocity.with((step.velocity * 100.0).round()));
        let rule = pad.rule.1.clone();
        let said: Vec<String> = beat.into_iter().chain(velocity).chain(rule).collect();
        if !said.is_empty() {
            node.set_description(said.join(", "));
        }
        // Read when asked, never announced at every step.
        if pad.now {
            node.set_aria_current(accesskit::AriaCurrent::Step);
        }
        node.add_action(accesskit::Action::Click);
    });
    if !pad.within {
        return;
    }
    let (toggles, past) = presses(ui, &r, pad.index, shown);
    if past != 0 {
        asks.actions.push(Action::Cursor(past));
    }
    // Each press switches it again: an even count leaves it.
    if toggles % 2 == 1 {
        asks.actions
            .push(Action::Edit(focus.toggle(pad.step, modes)));
    }
}

/// The presses on the `index`th pad `r` this frame: assistive clicks, and
/// focused, Enter or Space. Focused, the arrows move the focus among the
/// first `shown` pads; with them, how far left or right they went past
/// those, and 0 if they did not.
fn presses(ui: &Ui, r: &Response, index: usize, shown: usize) -> (usize, isize) {
    let clicks = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    if !r.has_focus() {
        return (clicks, 0);
    }
    let filter = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
    // Taken, so the pad the focus moves to this frame does not move it
    // again.
    let (across, rows, presses) = ui.input_mut(|i| {
        let mut n = |key| keys::take(i, Modifiers::NONE, key);
        let (right, left, down, up) = (
            n(Key::ArrowRight),
            n(Key::ArrowLeft),
            n(Key::ArrowDown),
            n(Key::ArrowUp),
        );
        let presses = keys::presses(i);
        let signed = |a: usize, b: usize| a as isize - b as isize;
        (signed(right, left), signed(down, up), presses)
    });
    let presses = clicks + presses;
    let moved = across + COLUMNS as isize * rows;
    match index.checked_add_signed(moved).filter(|&to| to < shown) {
        Some(to) if moved != 0 => ui.memory_mut(|m| m.request_focus(id(to))),
        None if rows == 0 => return (presses, across),
        _ => {}
    }
    (presses, 0)
}

/// A key as it stands this frame.
struct Note {
    /// Its place on the page, from the top left.
    index: usize,
    /// The note it plays, named, or a group's track.
    name: String,
    /// It plays a chord on that note.
    chord: bool,
    /// On the song's scale, if one guides the pads; its key note.
    scale: Option<bool>,
    root: bool,
    /// A finger or a key holds it.
    struck: bool,
}

/// A key as a control for keys and assistive tools: a button named for
/// what it plays. A press plays it for a tap's length.
fn play_control(ui: &Ui, rect: Rect, key: &Note, asks: &mut Asks) {
    let r = ui.interact(rect, id(key.index), Sense::focusable_noninteractive());
    let label = if key.chord {
        Text::PlayChord.with(&key.name)
    } else {
        Text::PlayNote.with(&key.name)
    };
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if key.scale == Some(false) {
            node.set_description(Text::OffScale.name());
        }
        node.add_action(accesskit::Action::Click);
    });
    if presses(ui, &r, key.index, PAGE).0 > 0 {
        asks.actions.push(Action::Tap(key.index));
    }
}

/// Paints a key: a pad's cap in the scale's light, glowing while struck,
/// and the note's name.
fn draw_key(ui: &Ui, rect: Rect, key: &Note, light: [Rgba; 2], tokens: &Tokens, faces: &mut Faces) {
    let c = &tokens.colours;
    let painter = ui.painter();
    let density = ui.ctx().pixels_per_point();
    let rect = crate::pads::on_pixels(paint::face_in(rect, &PAD_SHADOW, &PAD_SHADOW), density);
    let rect = if key.struck {
        rect.translate(vec2(0.0, SINK))
    } else {
        rect
    };
    let cap = if key.scale == Some(true) {
        mix(c.pad, light[1], SCALE_LIGHT[usize::from(key.root)])
    } else {
        c.pad
    };
    let sheen = faces.sheen(ui.ctx(), c.sheen);
    paint::faced_box(painter, rect, CORNERS, (cap, Some(sheen)), &PAD_SHADOW);
    if key.struck {
        let glow = faces.glow(ui.ctx(), light[0], Form::Dot);
        shine(painter, rect, glow, 1.0);
    }
    let ink = colour(if key.struck {
        lit_ink(light::cap(light[0]), tokens)
    } else {
        c.pad_ink
    });
    let font = FontId::new(KEY_NAME, FontFamily::Monospace);
    let mut job = LayoutJob::simple_singleline(key.name.clone(), font, ink);
    job.wrap = TextWrapping::truncate_at_width(rect.width() - 2.0 * NAME_INSET.x);
    let name = painter.layout_job(job);
    let at = rect.left_bottom() + vec2(NAME_INSET.x, -NAME_INSET.y - name.size().y);
    painter.galley(at, name, ink);
    if ui.memory(|m| m.has_focus(id(key.index))) {
        outline(painter, rect, c.focus);
    }
}

/// A ring just outside a pad: the cursor, or the pick.
fn outline(painter: &egui::Painter, rect: Rect, ink: Rgba) {
    ring(painter, rect, OUTLINE_GAP, OUTLINE, ink);
}

/// A ring `width` wide around a pad, `gap` from it, rounded with it.
pub(crate) fn ring(painter: &egui::Painter, rect: Rect, gap: f32, width: f32, ink: Rgba) {
    let wider = |r: u8| r + gap as u8;
    let around = CornerRadius {
        nw: wider(CORNERS.nw),
        ne: wider(CORNERS.ne),
        sw: wider(CORNERS.sw),
        se: wider(CORNERS.se),
    };
    let stroke = Stroke::new(width, colour(ink));
    painter.rect_stroke(rect.expand(gap), around, stroke, StrokeKind::Outside);
}
