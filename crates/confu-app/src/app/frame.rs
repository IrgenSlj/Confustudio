//! One frame from its input to its picture: what the input ends, whose each
//! key is, what follows the engine, the drawing, and when the next is due.

use egui::epaint::ClippedShape;
use egui::{ClippedPrimitive, FullOutput};

use super::*;
use crate::deck::Seen;
use crate::messages::CONSOLES;
use crate::prints;
use crate::set::Kind;
use crate::stage::Shows;

/// Whether the keyboard goes to a field being typed in, and what has it.
type Focused = (bool, Option<egui::Id>);

impl App {
    /// Runs one frame: lays out and draws the views from the session as it
    /// stands, then applies what they asked for and brings the engine to the
    /// result. `input.time` is the host's display clock in seconds; sizes
    /// and positions are the page's pixels.
    pub fn frame(&mut self, input: RawInput) -> Frame {
        let (mut frame, shapes) = self.drawn(input);
        frame.primitives = self.triangles(shapes, frame.pixels_per_point);
        frame
    }

    /// The triangles of a frame's `shapes`. They take a third of its time,
    /// so a test asks for them only where it looks at the picture.
    pub fn triangles(&self, shapes: Vec<ClippedShape>, per_point: f32) -> Vec<ClippedPrimitive> {
        self.ctx.tessellate(shapes, per_point)
    }

    /// [`Self::frame`] with its shapes not yet cut into triangles.
    pub fn drawn(&mut self, mut input: RawInput) -> (Frame, Vec<ClippedShape>) {
        let now_ms = input.time.unwrap_or(0.0) * 1000.0;
        self.hold(now_ms);
        if let Some(screen) = input.screen_rect {
            self.window = screen.size();
        }
        let one = self.stage.shows() == Shows::One;
        self.views.panels.pedals &= !one || matches!(self.set.product(), Product::Mx1(_));
        // The layout can change while both bench panels are open.
        if self.views.panels.instrument && (self.drawer_layout() || self.on_pads()) {
            self.views.panels.effects = false;
        }
        self.land(&mut input.events, input.time.unwrap_or_default());
        self.end_turn(&input.events, now_ms);
        self.stir(&input.events, now_ms);
        let glides = self.glides(now_ms);
        let bench = self.bench(now_ms);
        let scale = bench.scale;
        input.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.window / scale));
        let root = input.viewports.entry(ViewportId::ROOT).or_default();
        root.native_pixels_per_point = Some(root.native_pixels_per_point.unwrap_or(1.0) * scale);
        self.fit_grilles(bench, now_ms);
        let picked = self.renew(now_ms);
        let sounded = self.sound(now_ms);
        self.let_go(&input.events, now_ms);
        let mut asks = Asks {
            point: 1.0 / scale,
            turn: stage::phone(self.window).then(|| THUMB_TURN / scale),
            held: self.grips.iter().map(|g| g.control.owner).collect(),
            curves: self.curved(now_ms),
            ..Asks::default()
        };
        let typing = self.ctx.text_edit_focused();
        let focused = self.ctx.memory(|m| m.focused());
        let stirred = !input.events.is_empty();
        let events = &mut input.events;
        let keyed = self.type_keys(events, (typing, focused), &mut asks.actions, now_ms);
        self.escape(events, typing, &mut asks.actions);
        let (engine, wake) = self.hear(now_ms);
        self.follow_song(now_ms);
        self.pulls.show(&self.ctx, scale);
        self.caps.dress(&self.ctx, &self.settings.caps);
        prints::hang(&self.ctx, self.settings.artwork);
        let mut output = self.draw(input, bench, (engine, wake), &mut asks, now_ms);
        self.pulls.settle();
        // The wheel drew, taking the keyboard if it was asked to.
        if !self.saver.shows() {
            self.views.wheel.focus = false;
        }
        // Under a sheet the device waits: every finger goes to the sheet.
        if self.sheet.is_some() {
            asks.controls.clear();
            asks.pads.clear();
            asks.strip.clear();
            asks.zones.clear();
            asks.glide = None;
            asks.over.clear();
            asks.dials.clear();
            asks.wheel = Vec2::ZERO;
        }
        // The wheel no control took pans the device while it is zoomed in.
        let mut panned = false;
        if self.stage.zoom() > 1.0 && asks.wheel != Vec2::ZERO {
            let mut stage = self.stage;
            stage.pan_by(asks.wheel, self.window);
            panned = self.view(stage);
        }
        self.map(&mut asks, scale);
        // The tone goes with its key.
        self.views.wheel.tone = asks.tone;
        let acted = self.act(asks.actions, now_ms) || picked || sounded || panned || glides;
        let acted = self.trace(now_ms) || acted;
        let acted = self.yield_to(now_ms) || acted;
        if acted {
            self.ctx.request_repaint();
        }
        self.sync();
        self.settle();
        (self.recording).follow(&mut self.session, &self.link, &mut self.out);
        self.store(now_ms);
        self.link.watch(asks.watch, &mut self.out);
        self.link.look(asks.look, &mut self.out);
        self.link.tone(asks.tone, &mut self.out);
        self.study = asks.study;
        if asks.library && self.library.is_none() {
            self.ask_page(Ask::Library, now_ms);
        }
        self.link.measure(asks.loudness, &mut self.out);
        if stirred && self.keeps() {
            self.memory.stir(now_ms);
        }
        let studio = self.remember(now_ms);
        let again = self.again(&output, acted, now_ms);
        let (prints, gone) = prints::turn(&self.ctx);
        output.textures_delta.free.extend(gone);
        let frame = Frame {
            primitives: Vec::new(),
            textures: output.textures_delta,
            prints,
            platform: output.platform_output,
            pixels_per_point: output.pixels_per_point,
            again,
            theme: self.switched.take(),
            settings: self.kept.take(),
            studio,
            keyed,
            full: core::mem::take(&mut self.full),
        };
        (frame, output.shapes)
    }

    /// Moves the view as the joystick on the bench is pushed. Returns
    /// whether it goes on.
    fn glides(&mut self, now_ms: f64) -> bool {
        if self.stage.zoom() <= 1.0 {
            self.glide.stop();
            return false;
        }
        let Some(by) = self.glide.step(now_ms, self.still) else {
            return false;
        };
        let mut stage = self.stage;
        stage.pan_by(by, self.window);
        self.view(stage);
        true
    }

    /// Ends the wheel's turn once something else begins.
    fn end_turn(&mut self, events: &[Event], now_ms: f64) {
        // A press, a key or a rest ends the wheel's turn: what comes next
        // is its own undo step, on a control the turn no longer holds.
        let pressed = (events.iter()).any(|e| {
            matches!(
                e,
                Event::PointerButton { pressed: true, .. }
                    | Event::Touch {
                        phase: TouchPhase::Start,
                        ..
                    }
                    | Event::Key { pressed: true, .. }
                    | Event::AccessKitActionRequest(_)
                    | Event::Text(_)
                    | Event::WindowFocused(false)
            )
        });
        if pressed || (self.turning).is_some_and(|(_, _, at)| now_ms - at >= wheel::REST_MS) {
            self.rest();
        }
        self.settle_knobs(now_ms);
    }

    /// Input wakes the screen and starts the screensaver's wait over. A
    /// press on the Band wakes it as a tap, on its release; a key while it
    /// has the keyboard wakes it and hands the keyboard to the wheel, but
    /// Enter and Space press it.
    fn stir(&mut self, events: &[Event], now_ms: f64) {
        let focused = self.ctx.memory(|m| m.focused()) == Some(saver::id());
        for event in events {
            let on_band = match event {
                Event::PointerButton {
                    pressed: true, pos, ..
                }
                | Event::Touch {
                    phase: TouchPhase::Start,
                    pos,
                    ..
                } => self.saver.covers(*pos),
                Event::Key {
                    key: Key::Enter | Key::Space,
                    pressed: true,
                    ..
                }
                | Event::Text(_) => focused,
                Event::Key { pressed: true, .. }
                | Event::MouseWheel { .. }
                | Event::WindowFocused(_) => false,
                _ => continue,
            };
            self.saver.stir(now_ms);
            if !on_band && self.saver.stirred(now_ms) {
                self.views.wheel.focus = focused;
                self.ctx.request_repaint();
            }
        }
    }

    /// Gives every speaker on `bench` as many columns as its console's head
    /// has room for beside the wordmark, and the one in hand the word.
    fn fit_grilles(&mut self, bench: Bench, now_ms: f64) {
        let set = bench.set;
        let on = set.on();
        let mut shown = [false; CONSOLES];
        for (tab, device) in bench.consoles() {
            let id = set.id_at(tab);
            let panel = &mut self.panels[usize::from(id)];
            let grille = panel.grille();
            let cols = Chassis::of(device).grille_cols(grille.pitch);
            shown[usize::from(id)] = cols.is_some();
            if let Some(cols) = cols
                && cols != grille.cols
            {
                *panel = Panel::new(Grille { cols, ..grille });
                self.messages.fit(id, cols, now_ms);
            }
        }
        let kind = Kind::of(set.product_at(on));
        self.messages.face(set.id_at(on), kind, shown);
    }

    /// Renews every hold, and runs what the views, the strip and the party ask
    /// for by the clock. Returns whether anything changed.
    fn renew(&mut self, now_ms: f64) -> bool {
        // A resting finger still holds its control, and its pad.
        for grip in &self.grips {
            self.session.hold(Actor::User, grip.gesture, now_ms);
        }
        let strokes = self.strokes.iter().map(|s| s.1);
        for gesture in strokes.chain(self.locking.map(|l| l.1)) {
            self.session.hold(Actor::User, gesture, now_ms);
        }
        let mut held = Vec::new();
        (self.views).tick(&cx!(self, now_ms), now_ms, &mut held);
        self.run(held, now_ms) | self.strip.tick(now_ms) | self.party(now_ms)
    }

    /// Lets go of everything when the window loses the focus.
    fn let_go(&mut self, events: &[Event], now_ms: f64) {
        // Losing the focus takes the fingers away: each hold cancels.
        if (events.iter()).any(|e| matches!(e, Event::WindowFocused(false))) {
            let mut out = Vec::new();
            self.surface.cancel_all(&mut out);
            self.views.perform.release();
            self.session.cut_take();
            self.grip(out, now_ms);
        }
    }

    /// Gives each key to what it is for. Returns whether one was a command's.
    fn type_keys(
        &mut self,
        events: &mut Vec<Event>,
        (typing, focused): Focused,
        asked: &mut Vec<Action>,
        now_ms: f64,
    ) -> bool {
        // Keys go by what had the keyboard as the frame began: a field
        // being typed in takes every key, a focused control its own, and
        // one the kernel moves Delete too.
        let focus = match focused {
            _ if typing => Keyboard::Typing,
            None => Keyboard::Free,
            Some(id) if self.controls.iter().any(|c| c.owner == id.value()) => Keyboard::Value,
            Some(_) => Keyboard::Control,
        };
        // A key awaited on the key list is that command's.
        if let Some(Sheet::Settings(Page::Keyboard {
            listening: Some(command),
        })) = self.sheet
            && let Some(combo) = keys::listen(events)
        {
            asked.push(
                if combo == keys::Combo::of(Key::Escape, egui::Modifiers::NONE) {
                    Action::Sheet(Some(Sheet::Settings(Page::KEYBOARD)))
                } else {
                    Action::Bind(command, combo)
                },
            );
        }
        let takes = !typing && self.sheet.is_none() && self.set.product() == Product::Gb1;
        (self.views.perform).keys(&cx!(self, now_ms), events, (focused, takes), asked);
        let on = takes && self.views.area == Area::Roll;
        let cx = cx!(self, now_ms);
        (self.views.roll).typed(&cx, events, on, asked);
        let mut keyed = false;
        for command in self.settings.keys.commands(events, focus) {
            keyed = true;
            asked.extend(self.keyed(command));
        }
        keyed
    }

    /// Asks for what an Escape no one took does: one thing at a time.
    fn escape(&mut self, events: &[Event], typing: bool, asked: &mut Vec<Action>) {
        // Escape shuts the side panels, when no sheet is over them.
        let escape = |e: &Event| {
            matches!(
                e,
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                }
            )
        };
        let picking = self.views.instrument.hold_escape()
            || self.views.effects.hold_escape()
            || self.views.bay.hold_escape()
            || self.views.pedals.hold_escape();
        let mut escaped = events.iter().any(escape);
        escaped &= self.sheet.is_none() && !typing && !picking;
        let deleting = self.views.mixer.asked(&self.session).is_some();
        if escaped && deleting {
            asked.push(Action::Delete(Delete::Cancel));
        } else if escaped && !self.strip.picked.is_empty() {
            asked.push(Action::Unpick);
        } else if escaped && self.views.panels.any() {
            asked.push(Action::Panels(Panels::default()));
            // The focus goes back to the key of the panel it was in.
            self.views.refocus = (self.views.keys).map(|[instrument, fx]| {
                if self.views.panels.instrument {
                    instrument
                } else {
                    fx
                }
            });
        } else if escaped && !self.session.selection().picks().is_empty() {
            // Then it lets go of the held step and the picks.
            asked.push(Action::Select(Select::Unpick));
        }
    }

    /// Takes in what is heard and played. Returns the engine's status while it
    /// is fresh, and how long until the picture changes by itself.
    fn hear(&mut self, now_ms: f64) -> (Option<Status>, Option<f64>) {
        self.listen(now_ms);
        self.hear_taps(now_ms);
        let rolling =
            (self.engine).is_some_and(|(s, at)| now_ms - at < STALE_MS && s.flags & PLAYING != 0);
        let rest = self.rests(now_ms, rolling);
        (self.trips).follow(self.session.project(), now_ms, self.still);
        let fresh = self.engine.filter(|&(_, at)| now_ms - at < STALE_MS);
        (self.views.faces).hear(&self.views.mixer.meters, fresh.is_some());
        let engine = fresh.filter(|_| self.settings.status || self.views.mixer.meters.sounds());
        if self.sheet == Some(Sheet::Stats) {
            self.stats.frame(now_ms);
        }
        let next = (self.messages.wake(now_ms).into_iter())
            .chain(engine.map(|(_, at)| at + STALE_MS - now_ms))
            .chain(rest)
            .chain(self.trips.wake())
            .chain(self.aside.left(now_ms).filter(|ms| ms.is_finite()))
            .min_by(f64::total_cmp);
        (fresh.map(|(status, _)| status), next)
    }

    /// Keeps the console on the pattern the song plays, the pads on its bar
    /// that plays, and the held step on one that is lit.
    fn follow_song(&mut self, now_ms: f64) {
        // Nothing turns under a finger, nor while a name is typed.
        if let Some(engine) = cx!(self, now_ms).engine
            && !self.held()
            && !self.views.works()
        {
            let plays = crate::project::section_plays(&self.session, engine);
            if self.session.follow(plays) {
                self.views.seq.pinned = false;
            }
        }
        let playing = cx!(self, now_ms).playing();
        let pages = self.session.selection().pages(self.session.project());
        // The pads follow the playhead from bar to bar, but never turn
        // under a finger.
        match playing {
            Some(step)
                if !self.views.seq.pinned && self.views.seq.idle() && self.views.roll.idle() =>
            {
                self.session.select(Select::Bar(pages.page(step)));
            }
            None => self.views.seq.pinned = false,
            Some(_) => {}
        }
        let picks = self.session.selection().picks();
        let focus = Focus::of(&self.session);
        let lit = |step: usize| focus.as_ref().is_some_and(|f| f.step(step).is_some());
        self.views.seq.held = (self.views.seq.held)
            .filter(|&step| picks.contains(step) && lit(step))
            .or_else(|| picks.iter().find(|&step| lit(step)))
            .or_else(|| picks.iter().next());
    }

    /// Draws the bench and an open sheet, and collects what they ask for.
    fn draw(
        &mut self,
        input: RawInput,
        bench: Bench,
        (engine, wake): (Option<Status>, Option<f64>),
        asks: &mut Asks,
        now_ms: f64,
    ) -> FullOutput {
        // A discarded pass runs on input already taken, so it adds no
        // presses: every pass's actions are kept, and the last pass's
        // controls.
        let (places, beat) = (self.deck_places(now_ms), 60.0 / self.tempo());
        self.ctx.run_ui(input, |ui| {
            asks.controls.clear();
            asks.over.clear();
            asks.dials.clear();
            asks.pads.clear();
            asks.strip.clear();
            asks.zones.clear();
            asks.keys = false;
            asks.watch = None;
            asks.look = None;
            asks.tone = false;
            asks.study = None;
            asks.library = false;
            asks.loudness = false;
            // egui forgets a wait asked for between passes.
            if let Some(ms) = wake {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(ms / 1000.0));
            }
            let voice = Voice {
                panels: &mut self.panels,
                messages: &self.messages,
                now_ms,
                swell: (self.messages.in_hand()).swell(now_ms, &self.looks.all.tokens.motion),
            };
            let middle = Middle {
                views: &mut self.views,
                cx: cx!(self, now_ms),
                pedals: self.insert.shown(),
                seen: Seen {
                    takes: core::array::from_fn(|id| self.takes[id].as_ref().zip(places[id])),
                    library: self.library.as_deref().unwrap_or_default(),
                    listed: self.library.is_some(),
                    order: core::array::from_fn(|i| Some(self.set.players().nth(i)?.1)),
                    beat,
                },
            };
            view::show(
                ui,
                &self.session,
                &self.looks,
                &self.icons,
                bench,
                (
                    voice,
                    Glass {
                        engine,
                        settings: &self.settings,
                        notes: &self.notes,
                        saver: (&mut self.saver, now_ms, self.still),
                        touched: self.grips.last().map(|grip| &grip.control),
                        font: self.messages.in_hand().font(),
                    },
                    middle,
                    &mut self.strip,
                ),
                asks,
            );
            if let Some(open) = self.sheet {
                let pixel = (&self.looks.all.tokens, 1.0 / bench.scale);
                let device = sheet::Device {
                    settings: &self.settings,
                    midi: (&self.rig, self.notes.midi()),
                    outputs: &self.outputs,
                    caps: &self.caps,
                    stats: &self.stats,
                    library: self.library.as_deref().unwrap_or_default(),
                    arrives: self.arrivals.asks(),
                    engine,
                    project: self.session.project(),
                    set: &self.set,
                    looks: &self.looks,
                    console: Stage::FIT.device(self.window).size() / bench.scale,
                };
                sheet::show(ui, open, &device, pixel, &mut asks.actions);
            }
            asks.wheel += ui.input(wheel::left);
        })
    }

    /// How long until another frame is wanted, in milliseconds.
    fn again(&mut self, output: &FullOutput, acted: bool, now_ms: f64) -> Option<f64> {
        // A resting finger still holds its gesture: frames keep coming
        // while one is down, so its lease never runs out under it.
        let wait = (output.viewport_output.values())
            .map(|v| v.repaint_delay)
            .min()
            .unwrap_or(Duration::MAX);
        let resting = !self.pulls.idle()
            || !self.grips.is_empty()
            || !self.views.idle()
            || !self.strip.idle();
        // A key played from the keyboard lets go on time.
        let due = (self.sounding.due()).map(|t| (t - now_ms).max(0.0));
        let waits = (wait < Duration::MAX).then_some(wait.as_secs_f64() * 1000.0);
        // A turn ends on time, freeing its control.
        let turned = (self.turning).map(|(_, _, at)| (at + wheel::REST_MS - now_ms).max(0.0));
        let knobs = self.knobs.due(now_ms);
        // The mixer's parts are laid out in the first quiet frame after the
        // app's first picture, so no key waits for them.
        if !acted && !resting && self.ctx.cumulative_frame_nr() > 1 {
            let all = &self.looks.all;
            self.views.mixer.prepare(&self.ctx, (&all.tokens, all.id));
        }
        if acted || resting {
            Some(0.0)
        } else {
            // A latched scene keeps its gesture.
            let latched = self.locking.map(|_| RENEW_MS);
            let kept = self.memory.due().map(|t| (t - now_ms).max(0.0));
            [waits, due, turned, knobs, latched, kept]
                .into_iter()
                .flatten()
                .reduce(f64::min)
        }
    }
}
