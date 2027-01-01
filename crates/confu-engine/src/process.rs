//! Real-time rendering of the engine’s outputs.

use core::ops::Range;

use confu_sdk::CONTROL_GRID;

use super::*;

impl Engine {
    /// Renders stereo audio. `left` and `right` must have equal lengths.
    /// Realtime-safe: never allocates.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.render_outputs(None, [left, right], None, None);
    }

    /// [`Engine::process_with_cue`] while the host's input brings `input`, as
    /// long as the program, to the module the patch names for it.
    pub fn process_live(
        &mut self,
        input: [&[f32]; 2],
        program: [&mut [f32]; 2],
        cue: [&mut [f32]; 2],
    ) -> bool {
        let has_cue = self.cue.is_some();
        self.render_outputs(Some(input), program, has_cue.then_some(cue), None);
        has_cue
    }

    /// Renders program and monitor cue from the same clock, without
    /// copying the capture bus. Returns false and leaves the cue buffers
    /// untouched when the graph has no cue bus.
    pub fn process_with_cue(&mut self, program: [&mut [f32]; 2], cue: [&mut [f32]; 2]) -> bool {
        let has_cue = self.cue.is_some();
        self.render_outputs(None, program, has_cue.then_some(cue), None);
        has_cue
    }

    /// Renders program, headphones and capture from the same engine frames.
    /// All six slices must have matching lengths. A patch without cue
    /// produces silence there, and capture defaults to stereo program.
    pub fn process_buses(
        &mut self,
        program: [&mut [f32]; 2],
        cue: [&mut [f32]; 2],
        record: [&mut [f32]; 2],
    ) {
        self.render_outputs(None, program, Some(cue), Some(record));
    }

    fn render_outputs(
        &mut self,
        input: Option<[&[f32]; 2]>,
        [left, right]: [&mut [f32]; 2],
        mut cue: Option<[&mut [f32]; 2]>,
        mut record: Option<[&mut [f32]; 2]>,
    ) {
        let _scope = heap_guard::Scope::enter("Engine::process");
        let frames = left.len();
        assert_eq!(frames, right.len(), "channel lengths differ");
        for bus in [&cue, &record].into_iter().flatten() {
            assert!(
                bus.iter().all(|side| side.len() == frames),
                "channel lengths differ"
            );
        }
        for side in input.iter().flatten() {
            assert_eq!(side.len(), frames, "channel lengths differ");
        }
        let mut done = 0;
        while done < left.len() {
            if self.metronome.finish(self.frame) {
                self.play();
            }
            let mut n = (left.len() - done).min(self.max_block);
            if let Some(left) = self.metronome.frames_left(self.frame) {
                // Split the block so playback starts on its exact frame.
                n = n.min(usize::try_from(left).unwrap_or(usize::MAX).max(1));
            }
            self.process_block(
                n,
                input.map(|sides| sides.map(|side| &side[done..done + n])),
            );
            let transport = self.transport;
            self.metronome
                .render(self.frame - n as u64, n, done, &transport, &self.meter);
            let end = done + n;
            self.copy_bus(self.output, &mut left[done..end], &mut right[done..end]);
            if let Some([l, r]) = cue.as_mut() {
                self.copy_bus(self.cue, &mut l[done..end], &mut r[done..end]);
            }
            if let Some([l, r]) = record.as_mut() {
                self.copy_bus(
                    self.record.or(self.output),
                    &mut l[done..end],
                    &mut r[done..end],
                );
            }
            if let Some(watch) = &mut self.watch {
                watch.program(&left[done..end], &right[done..end]);
            }
            done = end;
        }
    }

    fn copy_bus(&self, port: Option<PatchOutput>, left: &mut [f32], right: &mut [f32]) {
        if let Some((o, slot)) = port.and_then(|o| self.slot(o.slot).map(|slot| (o, slot))) {
            left.copy_from_slice(&slot.outputs[o.left][..left.len()]);
            right.copy_from_slice(&slot.outputs[o.right][..right.len()]);
        } else {
            left.fill(0.0);
            right.fill(0.0);
        }
    }

    fn process_block(&mut self, n: usize, input: Option<[&[f32]; 2]>) {
        let midi_start = self.midi.len();
        let steady = self.start_block(n);
        self.take_due(n);
        self.repeat_notes(n);
        for k in 0..self.order.len() {
            let i = self.order[k];
            // Move the slot out so the others stay readable. Moving a `Slot`
            // copies a few pointers; nothing is allocated.
            if let Some(mut slot) = self.slots[i].take() {
                let input = self.input.filter(|to| to.slot == i).zip(input);
                self.run_slot(i, &mut slot, n, steady, input);
                self.slots[i] = Some(slot);
            }
        }
        // Each module's messages are in order; merge the block's by frame,
        // keeping slot order at equal frames.
        self.midi.sort_from(midi_start);
        if let Some(listeners) = &mut self.listeners {
            listeners.advance(n);
        }
        self.place_heard();
        self.frame += n as u64;
        self.block = n;
    }

    /// Sets the transport and the clock sent out for the next `n` frames.
    /// Whether the transport is steady: it goes on as the last block left it.
    fn start_block(&mut self, n: usize) -> bool {
        self.midi.late = self.latency as u64;
        self.midi.pay(self.frame);
        self.transport.frame = self.frame;
        self.transport.restarted = core::mem::take(&mut self.pending_restart);
        let transport = self.transport;
        // Before the modules' own: a start leads the notes on its frame.
        let Self { clock, midi, .. } = self;
        clock.render(&transport, n, |at, ports, bytes| {
            midi.send(at, ports, bytes);
        });
        let steady = steady(&self.last_transport, &transport);
        self.last_transport = transport;
        steady
    }

    /// Hands the slots the changes and live notes due in this block.
    fn take_due(&mut self, n: usize) {
        let transport = self.transport;
        // Musical order breaks ties when different ticks hit the same
        // sample, including after a seek. A full event queue keeps changes
        // that could not be delivered for the next block.
        let frame = self.frame;
        let when = |s: &Scheduled| {
            if transport.playing {
                transport.frame_of(s.tick)
            } else {
                frame
            }
        };
        let due = self
            .scheduled
            .partition_point(|s| when(s) < frame + n as u64);
        for _ in self.scheduled.extract_if(..due, |s| {
            let event = Event::new(
                when(s).saturating_sub(frame) as u32,
                EventKind::Set {
                    param: s.param,
                    value: s.value,
                },
            );
            self.slots[s.slot]
                .as_mut()
                .is_none_or(|slot| slot.host_events.push(event))
        }) {}

        // Live notes due in this block, which note repeat follows.
        let slots = &mut self.slots;
        self.live
            .take(frame, frame + n as u64, |slot, offset, kind| {
                if let Some(s) = slots.get_mut(slot).and_then(Option::as_mut) {
                    s.repeat.note(&transport, frame, offset, &kind);
                    s.host_events.push(Event {
                        offset,
                        kind,
                        flags: Flags::LIVE,
                    });
                }
            });
    }

    /// Note repeat's notes join the host's of this block. The ear hears
    /// both, so recording writes what was heard.
    fn repeat_notes(&mut self, n: usize) {
        let transport = self.transport;
        let frame = self.frame;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(slot) = slot else { continue };
            let hears = self.ear.hears(index);
            let before = slot.host_events.as_slice().len();
            if hears {
                let pressed = slot.host_events.as_slice().iter();
                for event in pressed.filter(|e| e.flags.has(Flags::LIVE)) {
                    let at = frame + u64::from(event.offset);
                    self.ear.event(&transport, at, &event.kind, None);
                }
            }
            if !slot
                .repeat
                .render(&transport, frame, n, &mut slot.host_events)
            {
                self.dropped_events += 1;
            }
            if hears {
                let grid = Some(slot.repeat.interval());
                for event in slot.host_events.as_slice().iter().skip(before) {
                    let at = frame + u64::from(event.offset);
                    self.ear.event(&transport, at, &event.kind, grid);
                }
            }
        }
    }

    /// Renders `n` frames of `slot`, which stands in `self.slots[i]` and hears
    /// `input` from the host.
    fn run_slot(
        &mut self,
        i: usize,
        slot: &mut Slot,
        n: usize,
        steady: bool,
        input: Option<(PatchInput, [&[f32]; 2])>,
    ) {
        let transport = self.transport;
        // MIDI sent between blocks (a reset) plays at the block's start,
        // whether or not the module runs.
        self.midi.take(slot.module.as_mut(), self.frame);

        let mut quiet = slot.gather(i, &self.slots, n);
        if let Some((to, sides)) = input {
            quiet &= slot.hear([to.left, to.right], sides);
        }
        let quiet = !slot.mend_inputs(&self.slots, n) && quiet;
        self.gather_events(i, slot, n);
        slot.events_out.clear();
        if let Some(b) = slot.bypass.as_mut() {
            b.before(&mut slot.inputs, n);
        }
        if slot.step != Some(self.step) {
            slot.step = Some(self.step);
            slot.apply_step(self.step);
        }
        let run = slot.bypass.as_ref().is_none_or(Bypass::runs) && !slot.guard.holding();
        let quiet = quiet && self.events_in.as_slice().is_empty();
        if run && self.sleeping && quiet && steady && slot.may_sleep(&self.slots, &transport, n) {
            return self.skip_slot(i, slot, n);
        }

        let listening = self.listeners.is_some();
        if listening && let Some(Some(taps)) = slot.module.taps() {
            taps.begin(n);
        }
        self.run_pieces(slot, n, run);
        slot.events_out.sort();
        if slot.finish(n, run, listening, transport.frame) {
            self.trips = self.trips.wrapping_add(1);
        }
        slot.activity = if quiet {
            Activity::Tail
        } else {
            Activity::Active
        };
        if let Some(watch) = &mut self.watch {
            watch.hear(i, &slot.outputs, n);
        }
        if let Some(listeners) = &mut self.listeners {
            let taps = slot.module.taps().and_then(|t| t.as_deref());
            listeners.hear(i, &slot.outputs, taps, n);
        }
        // A piece's events are a subset of `events_in`, and their queue
        // is as large, so only these can overflow.
        self.dropped_events += u64::from(
            slot.host_events.take_dropped()
                + self.events_in.take_dropped()
                + slot.events_out.take_dropped(),
        );
    }

    /// Fills `events_in` with what `slot` hears in this block: the host's
    /// notes, then every event source, sorted.
    fn gather_events(&mut self, i: usize, slot: &mut Slot, n: usize) {
        let events_in = &mut self.events_in;
        events_in.clear();
        for e in slot.host_events.as_slice() {
            events_in.push(*e);
        }
        slot.host_events.clear();
        for &src in &slot.event_sources {
            let queue = if src == i {
                &slot.events_out
            } else if let Some(s) = self.slots[src].as_ref() {
                &s.events_out
            } else {
                continue;
            };
            for e in queue.as_slice() {
                let e = Event {
                    offset: e.offset.min(n as u32 - 1),
                    ..*e
                };
                slot.later.push(e, events_in);
            }
        }
        // What the host plays there still waits: that slot runs later.
        for &of in &slot.hears {
            let played = self
                .slots
                .get(of)
                .and_then(Option::as_ref)
                .map(|s| s.host_events.as_slice());
            for e in played.unwrap_or_default() {
                if matches!(e.kind, EventKind::NoteOn { .. }) {
                    events_in.push(*e);
                }
            }
        }
        self.dropped_events += u64::from(slot.later.due(n, events_in));
        events_in.sort();
        events_in.retain(|e| slot.fine.hear(&mut e.kind));
    }

    /// Skips a slot at rest: its outputs hold what processing would have
    /// written.
    fn skip_slot(&mut self, i: usize, slot: &mut Slot, n: usize) {
        slot.sleep(&self.transport, n);
        if let Some(watch) = &mut self.watch {
            watch.hear(i, &slot.outputs, n);
        }
        if let Some(listeners) = &mut self.listeners {
            let taps = slot.module.taps().and_then(Option::as_deref_mut);
            let taps = taps.map(|taps| {
                taps.begin(n);
                taps.advance(n);
                &*taps
            });
            listeners.hear(i, &slot.outputs, taps, n);
        }
    }

    /// Reads the sorted events in order. Each piece runs with the params in
    /// force from its first sample.
    fn run_pieces(&mut self, slot: &mut Slot, n: usize, run: bool) {
        let transport = self.transport;
        let listening = self.listeners.is_some();
        let mut events = self.events_in.as_slice();
        let mut param_events = events.iter().filter(|e| e.kind.is_param()).peekable();
        let mut start = 0;
        let mut settings_changed = true;
        loop {
            while let Some(e) = param_events.next_if(|e| e.offset as usize == start) {
                settings_changed = true;
                slot.turn(e.kind);
            }
            let end = param_events.peek().map_or(n, |e| e.offset as usize);
            let changed = core::mem::take(&mut settings_changed);
            let end = slot.settle(&self.slots, &transport, start..end, changed);
            let piece_len = events
                .iter()
                .position(|e| e.offset as usize >= end)
                .unwrap_or(events.len());
            let (piece_events, remaining) = events.split_at(piece_len);
            events = remaining;
            if run {
                self.module_events.clear();
                for e in piece_events.iter().filter(|e| !e.kind.is_param()) {
                    self.module_events.push(Event {
                        offset: e.offset - start as u32,
                        ..*e
                    });
                }
                let piece = Transport {
                    frame: transport.frame + start as u64,
                    restarted: transport.restarted && start == 0,
                    ..transport
                };
                slot.play(start..end, self.module_events.as_slice(), &piece);
                self.midi.take(slot.module.as_mut(), piece.frame);
            }
            if listening && let Some(Some(taps)) = slot.module.taps() {
                taps.advance(end - start);
            }
            if end >= n {
                break;
            }
            start = end;
        }
    }
}

impl Slot {
    /// Whether the module, quiet in a steady transport, may skip the block.
    fn may_sleep(&mut self, slots: &[Option<Slot>], transport: &Transport, n: usize) -> bool {
        self.seam.rests()
            && self.pushes.is_empty()
            && self.bypass.as_ref().is_none_or(Bypass::transparent)
            && self.module.at_rest()
            && self.hears_its_params(slots, transport, n)
    }

    /// Takes one event's change of a param.
    fn turn(&mut self, kind: EventKind) {
        match kind {
            EventKind::Lock { param, value } => {
                if let Some(l) = self.locks.get_mut(usize::from(param)) {
                    *l = Some(value);
                }
            }
            EventKind::Unlock { param } => {
                if let Some(l) = self.locks.get_mut(usize::from(param)) {
                    *l = None;
                }
            }
            EventKind::Set { param, value } => {
                let i = usize::from(param);
                if let (Some(p), Some(own), Some(d)) = (
                    self.params.get_mut(i),
                    self.beneath.get_mut(i),
                    self.module.descriptor().params.get(i),
                ) {
                    *own.as_mut().unwrap_or(p) = d.clamp(value);
                }
            }
            _ => {}
        }
    }

    /// Works out the params the module hears from the start of `piece`, all
    /// of them if any `changed`, and returns the frame up to which they stand.
    fn settle(
        &mut self,
        slots: &[Option<Slot>],
        transport: &Transport,
        piece: Range<usize>,
        changed: bool,
    ) -> usize {
        let Self {
            module,
            params,
            beneath,
            hands,
            locks,
            effective,
            modulation,
            pushes,
            stale_modulation,
            fresh,
            heard,
            ..
        } = self;
        let descriptor = module.descriptor();
        let still = |k: usize| match locks[k] {
            Some(v) if beneath[k].is_none() => descriptor.params[k].clamp(v),
            _ => params[k],
        };
        // Between two events only what is modulated moves.
        if changed {
            for (k, e) in effective.iter_mut().enumerate() {
                *e = still(k);
            }
            pushes.apply(descriptor, modulation, effective);
        }
        // Evaluate on the absolute 32-sample grid only, never at
        // a block's edge, so any block size renders the same.
        let frame = transport.frame + piece.start as u64;
        if frame.is_multiple_of(CONTROL_GRID) || *stale_modulation {
            let tick = transport.position(frame);
            for live in modulation.iter_mut() {
                live.now = live.sampled(slots, tick, piece.start);
            }
            *stale_modulation = false;
        }
        for live in modulation.iter_mut() {
            let k = live.spec.param;
            let waits = hands[k] || locks[k].is_some() || beneath[k].is_some();
            effective[k] = live.apply(descriptor, still(k), waits, pushes.of(k));
            live.shown = effective[k];
        }
        // It starts where its curves are, with no way to go there.
        let moved = |live: &Live| effective[live.spec.param] != heard[live.spec.param];
        if core::mem::take(fresh) && modulation.iter().any(moved) {
            module.reset(effective);
        }
        if modulation.is_empty() {
            return piece.end;
        }
        let to_grid = (CONTROL_GRID - frame % CONTROL_GRID) as usize;
        piece.end.min(piece.start + to_grid)
    }

    /// Runs the module over `piece` of the block with its own `events`.
    fn play(&mut self, piece: Range<usize>, events: &[Event], transport: &Transport) {
        self.events_out.mark();
        let (n_in, n_out) = (self.inputs.len(), self.outputs.len());
        let mut in_refs: [&[f32]; MAX_PORTS] = [&[]; MAX_PORTS];
        for (r, b) in in_refs.iter_mut().zip(self.inputs.iter()) {
            *r = &b[piece.clone()];
        }
        let mut out_refs: [&mut [f32]; MAX_PORTS] =
            core::array::from_fn(|_| <&mut [f32]>::default());
        for (r, b) in out_refs.iter_mut().zip(self.outputs.iter_mut()) {
            *r = &mut b[piece.clone()];
        }
        self.module.process(&mut ProcessContext {
            frames: piece.len(),
            params: &self.effective,
            events,
            events_out: &mut self.events_out,
            transport,
            connected_inputs: self.connected_inputs,
            inputs: &in_refs[..n_in],
            outputs: &mut out_refs[..n_out],
        });
        self.events_out.shift_marked(piece.start as u32);
        // After each piece: a module's meters cover its last.
        for (c, channel) in self.channels.iter_mut().enumerate() {
            if let Some([l, r, _]) = self.module.channel_meter(c) {
                channel.peak = channel.peak.max(l).max(r);
            }
        }
    }

    /// Lays footswitch, seam and guard over the block the module left, and
    /// meters it. Whether the guard tripped on a bad sample.
    fn finish(&mut self, n: usize, run: bool, listening: bool, frame: u64) -> bool {
        let Self {
            module,
            params,
            effective,
            outputs,
            inputs,
            peak,
            bypass,
            seam,
            guard,
            heard,
            silent,
            zeroed,
            ..
        } = self;
        if let Some(b) = bypass.as_mut() {
            b.after(inputs, outputs, n, frame);
        }
        if seam.sums {
            seam.mend(outputs, &[], n);
        }
        if guard.holding() {
            outputs.iter_mut().for_each(|o| o[..n].fill(0.0));
            guard.count_hold(n, frame + n as u64);
        }
        let (mut level, bad, mut quiet) = guard::scan(outputs, n);
        if run {
            heard.copy_from_slice(effective);
            *zeroed = false;
        }
        if bad {
            // Silent from the block's first sample, state cleared.
            match bypass.as_mut() {
                Some(b) => {
                    guard.trip(frame, false);
                    module.reset(effective);
                    b.trip(inputs, outputs, n);
                }
                None => {
                    params.copy_from_slice(guard.trip(frame, true));
                    module.reset(params);
                    heard.copy_from_slice(params);
                    outputs.iter_mut().for_each(|o| o[..n].fill(0.0));
                }
            }
            if listening && let Some(Some(taps)) = module.taps() {
                taps.begin(n);
            }
            (level, _, quiet) = guard::scan(outputs, n);
        } else if run {
            guard.played(params, n);
        }
        *silent = quiet;
        for (p, l) in peak.iter_mut().zip(level) {
            *p = p.max(l);
        }
        bad
    }
}
