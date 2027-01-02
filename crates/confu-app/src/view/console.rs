//! The consoles as they stand on the bench: each one's chassis and what lies
//! on it. PL-1 and MX-1 come from their boards, GB-1 from its own bands.

use super::*;

/// What the consoles are drawn from, and what they ask for.
pub(super) struct Consoles<'a> {
    pub session: &'a Session,
    pub icons: &'a Icons,
    pub voice: Voice<'a>,
    pub glass: Glass<'a>,
    pub middle: Middle<'a>,
    /// The track keys.
    pub keys: &'a mut Strip,
    pub asks: &'a mut Asks,
}

impl Consoles<'_> {
    /// The room, the console or consoles in it, and what they share: one
    /// voice, one gear and the switch between them.
    pub fn stand(&mut self, ui: &mut Ui, bench: Bench, looks: &Looks) {
        let tokens = &looks.all.tokens;
        // The room's printed grid, placed from the device's corner.
        let room = Dotted {
            pitch: tokens.sizes.room_dot_pitch,
            size: tokens.sizes.room_dot_size,
        };
        let all = (ui.max_rect(), CornerRadius::ZERO);
        room.paint(ui.painter(), all, tokens.colours.room_dot, bench.room.min);
        self.middle.views.faces.begin();
        if let Some(setup) = bench.setup {
            let draw = |ui: &mut Ui, bench: Bench, slot, look: &Look| {
                self.console(ui, bench, slot, look);
            };
            let picked = bench::draw_setup(ui, bench, setup, looks, draw);
            self.asks.actions.extend(picked);
        } else {
            let look = looks.of(&bench.set, bench.tab);
            self.console(ui, bench, bench.set.slot(), &look);
        }
        // Each console has its own voice. The one in hand speaks up front,
        // where that one is out of sight, and there is one gear.
        let screen = ui.clip_rect();
        let [speaks, turns] = bench.fronts(screen);
        say(
            ui,
            &Chassis::of(speaks),
            self.voice.messages.front(),
            &self.voice,
        );
        for (tab, device) in bench.consoles() {
            if device != speaks && screen.intersects(device) {
                let id = bench.set.id_at(tab);
                say(ui, &Chassis::of(device), id, &self.voice);
            }
        }
        gear(ui, turns, tokens, &mut self.asks.actions);
        // A whole setup shows them all already.
        let place = match bench.setup {
            None => Some(bench.device),
            Some(setup) if setup.is_pair() => Some(setup.consoles()[0].rect(bench.room)),
            Some(_) => None,
        };
        if let Some(device) = place {
            let state = (&bench.set, bench.setup.is_some());
            let actions = &mut self.asks.actions;
            crate::side::switch(ui, &bench.chassis(device), state, tokens, actions);
        }
        self.shared();
    }

    /// What the faces of every console ask for together.
    fn shared(&mut self) {
        let (faces, seen) = (&mut self.middle.views.faces, &self.middle.seen);
        faces.end();
        if faces.shares() {
            let share = (self.middle.views.perform).tap_share(self.middle.cx.share);
            self.asks.actions.push(share);
        }
        let faces = &mut self.middle.views.faces;
        let next = |&id: &usize| if faces.nexts(id) { seen.next(id) } else { None };
        (self.asks.actions).extend(seen.order.iter().flatten().filter_map(next));
    }

    /// The console `bench` has in hand, in its own `look`; `slot` is where a
    /// board-drawn one keeps its controls' states.
    fn console(&mut self, ui: &mut Ui, bench: Bench, slot: Option<usize>, look: &Look) {
        let tokens = &look.tokens;
        let cx = Cx {
            tokens,
            look: look.id,
            ..self.middle.cx
        };
        let chassis = bench.chassis(bench.device);
        if bench.product == Product::Gb1 {
            body(ui, &chassis, tokens.colours.body, tokens);
        } else {
            self.face(ui, bench, (&chassis, slot), look);
        }
        let head = chassis.head;
        let head = Rect::from_min_max(head.min + vec2(WORDMARK_INSET, 0.0), head.max);
        let row = egui::Layout::left_to_right(egui::Align::Center);
        let actions = &mut self.asks.actions;
        crate::relief::press(ui.painter(), tokens, chassis.device, bench.product);
        band(ui, head, row, |ui| wordmark(ui, actions));
        speaker(ui, &chassis, tokens, bench, &mut self.voice, actions);
        if bench.product != Product::Gb1 {
            self.instrument(ui, bench, &cx);
        }
        match (bench.product, slot) {
            (Product::Gb1, _) => self.groovebox(ui, bench, &chassis, &cx),
            (Product::Mx1(_), Some(slot)) => {
                // On a phone at the window's own size, for a finger.
                let larger = if bench.drawer_layout {
                    1.0 / bench.scale
                } else {
                    1.0
                };
                let at = (slot, ui.clip_rect(), larger);
                let faces = &mut self.middle.views.faces;
                faces.sources(ui, at, &bench.set, tokens, self.asks);
                self.pedals(ui, bench, slot, cx);
            }
            _ => {}
        }
    }

    /// The board-drawn face of a PL-1 or an MX-1 on its shell, and the
    /// player's screen.
    fn face(
        &mut self,
        ui: &mut Ui,
        bench: Bench,
        (chassis, slot): (&Chassis, Option<usize>),
        look: &Look,
    ) {
        let tokens = &look.tokens;
        shell(ui.painter(), chassis, tokens.colours.body, tokens);
        let (faces, asks) = (&mut self.middle.views.faces, &mut *self.asks);
        // Reuse the board at its layout and zoom, and move it here.
        let corner = bench.device.min.to_vec2();
        paint::moved(ui, TSTransform::from_translation(corner), |ui| {
            let (at, skin) = ((bench.zoom, bench.grown), bench.set.skin_at(bench.tab));
            let live = product::face(ui, look, at, (bench.product, skin));
            crate::faces::show(ui, tokens, (slot, corner), live, faces, asks);
        });
        if let (Product::Pl1, Some(slot)) = (bench.product, slot) {
            rule(ui.painter(), chassis);
            let at = (slot, bench.set.number_of(slot), larger(bench.scale));
            let (look, seen) = ((tokens, self.icons), &self.middle.seen);
            crate::deck::show(ui, chassis, look, at, seen, faces, asks);
        }
    }

    /// The side panels that stand beside the console of `bench`.
    pub(super) fn beside(&self, bench: Bench) -> Panels {
        let on_pads = self.middle.cx.settings.on_pads;
        let open = self.middle.views.panels;
        open.beside(bench.product, on_pads, bench.drawer_layout)
    }

    /// The instrument of the track in hand, beside a console that has none.
    fn instrument(&mut self, ui: &Ui, bench: Bench, cx: &Cx<'_>) {
        let beside = Panels {
            instrument: self.beside(bench).instrument && bench.setup.is_none(),
            ..Panels::default()
        };
        if beside.any() {
            let keys = (&self.icons.close, [egui::Id::NULL; 2]);
            let views = &mut *self.middle.views;
            crate::panel::show(ui, (views, cx), (bench, beside), keys, self.asks);
        }
    }

    /// The panel of the mixer's pedals, which a key on its face opens.
    fn pedals(&mut self, ui: &mut Ui, bench: Bench, slot: usize, cx: Cx<'_>) {
        let views = &mut *self.middle.views;
        let pedals = !views.panels.pedals;
        if views.faces.opens(!pedals) {
            let open = Panels {
                pedals,
                ..views.panels
            };
            self.asks.actions.push(Action::Panels(open));
        }
        if let Some((session, on)) = self.middle.pedals {
            views.pedals.insert(on);
            let cx = Cx {
                session,
                scene: None,
                ..cx
            };
            let keys = (&self.icons.close, [crate::faces::pedals_key(slot); 2]);
            let beside = Panels {
                pedals: views.panels.pedals,
                ..Panels::default()
            };
            crate::panel::show(ui, (views, &cx), (bench, beside), keys, self.asks);
        }
    }

    /// GB-1's bands from the transport down, its sides and its panels.
    fn groovebox(&mut self, ui: &mut Ui, bench: Bench, chassis: &Chassis, cx: &Cx<'_>) {
        let (session, tokens) = (self.session, cx.tokens);
        let open = self.middle.views.panels;
        let over = bay::Shows::of(open, self.middle.cx.settings);
        let beside = self.beside(bench);
        // The keys stay under the screensaver for assistive tools.
        let actions = &mut self.asks.actions;
        let instrument = transport(ui, chassis, (session, open), tokens, self.icons, actions);
        self.glass(ui, chassis, over, tokens);
        let (views, keys, asks) = (&mut *self.middle.views, &mut *self.keys, &mut *self.asks);
        views.perform.show(cx, ui, chassis.under, asks);
        let loops = crate::project::loops(session);
        if crate::side::looping(ui, chassis, loops, tokens) {
            crate::project::turn_loop(session, cx.engine, asks);
        }
        // The mixer's strips and the track keys move as one.
        let above = (over.is_none() && views.area == Area::Mixer).then_some(chassis.middle);
        crate::strip::lay(ui, (chassis.strip, bench.scale), session, keys, above);
        views.mixer.scroll = keys.scroll();
        views.mixer.open = keys.open;
        views.mixer.picked = !keys.picked.is_empty();
        views.mixer.folded.clone_from(&keys.folded);
        views.effects.folded.clone_from(&keys.folded);
        views.middle(cx, ui, (chassis.middle, over), asks);
        let shown = open.effects.then(|| views.effects.chain(session));
        keys.faults = cx.trips.chains(session.project(), shown.flatten());
        crate::strip::show(ui, (session, tokens, self.icons), keys, asks);
        crate::side::track_pads(ui, chassis, keys.playing(), tokens, &mut asks.actions);
        let area = over.is_none().then_some(views.area);
        let mut side = |ui: &mut Ui| {
            let shared = bench.setup.is_none() && bench.set.next_of_kind().is_some();
            let state = (area, open, cx.trips.rack(), shared);
            crate::side::show(ui, chassis, state, tokens, &mut asks.actions)
        };
        // Above a drawer's veil, so the tabs stay in reach.
        let fx = if bench.drawer_layout && open.any() {
            egui::Area::new(egui::Id::unique("side keys"))
                .order(egui::Order::Foreground)
                .fixed_pos(chassis.device.right_top())
                .constrain(false)
                .show(ui.ctx(), side)
                .inner
        } else {
            side(ui)
        };
        let keys = (&self.icons.close, [instrument, fx]);
        crate::panel::show(ui, (views, cx), (bench, beside), keys, asks);
    }
}
