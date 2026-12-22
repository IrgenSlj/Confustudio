//! Real-time rendering of the engine’s outputs.

use confu_sdk::CONTROL_GRID;

use super::*;

impl Engine {
    /// Renders stereo audio. `left` and `right` must have equal lengths.
    /// Realtime-safe: never allocates.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.render_outputs([left, right], None, None);
    }

    /// Renders program and monitor cue from the same clock, without
    /// copying the capture bus. Returns false and leaves the cue buffers
    /// untouched when the graph has no cue bus.
    pub fn process_with_cue(&mut self, program: [&mut [f32]; 2], cue: [&mut [f32]; 2]) -> bool {
        let has_cue = self.cue.is_some();
        self.render_outputs(program, has_cue.then_some(cue), None);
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
        self.render_outputs(program, Some(cue), Some(record));
    }

    fn render_outputs(
        &mut self,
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
            self.process_block(n);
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

    fn process_block(&mut self, n: usize) {
        let midi_start = self.midi.len();
        self.midi.pay(self.frame);
        self.transport.frame = self.frame;
        self.transport.restarted = core::mem::take(&mut self.pending_restart);
        let transport = self.transport;
        let steady = steady(&self.last_transport, &transport);
        self.last_transport = transport;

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

        // Note repeat retriggers join the host notes of this block; their
        // starts are logged, so recording writes what was heard.
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(slot) = slot else { continue };
            let before = slot.host_events.as_slice().len();
            if !slot
                .repeat
                .render(&transport, frame, n, &mut slot.host_events)
            {
                self.dropped_events += 1;
            }
            for event in &slot.host_events.as_slice()[before..] {
                if let EventKind::NoteOn {
                    pitch, velocity, ..
                } = event.kind
                {
                    self.repeat_log[(self.repeat_logged % REPEAT_LOG as u64) as usize] =
                        RepeatHit {
                            slot: index as u32,
                            frame: frame + u64::from(event.offset),
                            pitch,
                            velocity,
                        };
                    self.repeat_logged += 1;
                }
            }
        }

        for k in 0..self.order.len() {
            let i = self.order[k];
            // Move the slot out so the others stay readable. Moving a `Slot`
            // copies a few pointers; nothing is allocated.
            let Some(mut slot) = self.slots[i].take() else {
                continue;
            };
            // MIDI sent between blocks (a reset) plays at the block's start,
            // whether or not the module runs.
            self.midi.take(slot.module.as_mut(), self.frame);

            // Inputs: sum each port's sources, each through its delay. A
            // source that has not run yet this block (a cycle) still holds
            // the previous block. A sum of silent sources is +0.0 throughout.
            let mut quiet = true;
            for (port, sources) in slot.sources.iter_mut().enumerate() {
                let sum = &mut slot.inputs[port][..n];
                sum.fill(0.0);
                for c in sources {
                    let (buf, silent) = if c.slot == i {
                        (&slot.outputs[c.port], slot.silent)
                    } else if let Some(s) = self.slots[c.slot].as_ref() {
                        (&s.outputs[c.port], s.silent)
                    } else {
                        continue;
                    };
                    let silent = silent >> c.port & 1 == 1;
                    if c.delay.len() == 0 {
                        for (a, b) in sum.iter_mut().zip(&buf[..n]) {
                            *a += b;
                        }
                    } else {
                        quiet &= c.delay.holds_silence();
                        c.delay.add(&buf[..n], silent, sum);
                    }
                    quiet &= silent;
                }
            }

            // Events: host notes, then every event source, sorted.
            let events_in = &mut self.events_in;
            let module_events = &mut self.module_events;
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
            slot.events_out.clear();
            if let Some(b) = slot.bypass.as_mut() {
                b.before(&mut slot.inputs, n);
            }
            if slot.step != Some(self.step) {
                slot.step = Some(self.step);
                slot.apply_step(self.step);
            }
            let run = slot.bypass.as_ref().is_none_or(Bypass::runs) && !slot.guard.holding();
            let quiet = quiet && events_in.as_slice().is_empty();
            let sleep = run
                && self.sleeping
                && quiet
                && steady
                && slot.modulation.is_empty()
                && slot.bypass.as_ref().is_none_or(Bypass::transparent)
                && slot.hears_its_params()
                && slot.module.at_rest();
            let run = run && !sleep;
            if sleep {
                slot.module.skip(n);
                if !core::mem::replace(&mut slot.zeroed, true) {
                    slot.outputs.iter_mut().for_each(|o| o.fill(0.0));
                }
            }

            let Slot {
                module,
                params,
                locks,
                effective,
                outputs,
                inputs,
                connected_inputs,
                events_out,
                peak,
                channels,
                modulation,
                note_tick,
                stale_modulation,
                bypass,
                guard,
                heard,
                silent,
                zeroed,
                activity,
                ..
            } = &mut slot;
            let descriptor = module.descriptor();
            let mut events = events_in.as_slice();
            let mut param_events = events.iter().filter(|e| e.kind.is_param()).peekable();
            // Read the sorted events in order. Each piece runs with the
            // params in force from its first sample.
            let mut start = 0;
            let listening = self.listeners.is_some();
            if listening && let Some(Some(taps)) = module.taps() {
                taps.begin(n);
            }
            loop {
                while let Some(e) = param_events.next_if(|e| e.offset as usize == start) {
                    match e.kind {
                        EventKind::Lock { param, value } => {
                            if let Some(l) = locks.get_mut(usize::from(param)) {
                                *l = Some(value);
                            }
                        }
                        EventKind::Unlock { param } => {
                            if let Some(l) = locks.get_mut(usize::from(param)) {
                                *l = None;
                            }
                        }
                        EventKind::Set { param, value } => {
                            let i = usize::from(param);
                            if let (Some(p), Some(d)) =
                                (params.get_mut(i), descriptor.params.get(i))
                            {
                                *p = d.clamp(value);
                            }
                        }
                        _ => {}
                    }
                }
                let mut end = param_events.peek().map_or(n, |e| e.offset as usize);
                for (k, e) in effective.iter_mut().enumerate() {
                    *e = match locks[k] {
                        Some(v) => descriptor.params[k].clamp(v),
                        None => params[k],
                    };
                }
                if !modulation.is_empty() {
                    // Evaluate on the absolute 32-sample grid only, never at
                    // a block's edge, so any block size renders the same.
                    let frame = transport.frame + start as u64;
                    if frame.is_multiple_of(CONTROL_GRID) || *stale_modulation {
                        let tick = transport.position(frame);
                        // A note exactly at the evaluation resets phase
                        // immediately, before the module plays it.
                        if events
                            .iter()
                            .take_while(|e| e.offset as usize == start)
                            .any(|e| matches!(e.kind, EventKind::NoteOn { .. }))
                        {
                            *note_tick = tick;
                        }
                        // The sequencer feeding the slot ran first (it is
                        // an event source), so it knows this block's steps.
                        let bar = self.meter.bar_at(tick).start;
                        for live in modulation.iter_mut() {
                            let place = live
                                .spec
                                .seq
                                .and_then(|s| self.slots.get(s)?.as_ref())
                                .and_then(|s| s.module.loop_at(tick));
                            // A modulator ran before what it moves.
                            live.evaluate(tick, *note_tick, bar, place, |s| {
                                let slot = self.slots.get(s.slot).and_then(Option::as_ref);
                                slot.map_or(0.0, |from| from.outputs[s.port][start])
                            });
                        }
                        *stale_modulation = false;
                    }
                    let to_grid = (CONTROL_GRID - frame % CONTROL_GRID) as usize;
                    end = end.min(start + to_grid);
                    for live in modulation.iter_mut() {
                        let k = live.spec.param;
                        effective[k] = live.apply(descriptor, effective[k], locks[k].is_some());
                        live.shown = effective[k];
                    }
                }
                module_events.clear();
                let piece_len = events
                    .iter()
                    .position(|e| e.offset as usize >= end)
                    .unwrap_or(events.len());
                let (piece_events, remaining) = events.split_at(piece_len);
                events = remaining;
                let mut last_note = None;
                for e in piece_events {
                    if !e.kind.is_param() {
                        module_events.push(Event {
                            offset: e.offset - start as u32,
                            ..*e
                        });
                        if matches!(e.kind, EventKind::NoteOn { .. }) {
                            last_note = Some(e.offset);
                        }
                    }
                }
                // Remember an off-grid note for the next evaluation even
                // when this piece ends the host block.
                if let Some(offset) = last_note
                    && !modulation.is_empty()
                {
                    *note_tick = transport.position(transport.frame + u64::from(offset));
                }
                events_out.mark();
                let (n_in, n_out) = (inputs.len(), outputs.len());
                let mut in_refs: [&[f32]; MAX_PORTS] = [&[]; MAX_PORTS];
                for (r, b) in in_refs.iter_mut().zip(inputs.iter()) {
                    *r = &b[start..end];
                }
                let mut out_refs: [&mut [f32]; MAX_PORTS] =
                    core::array::from_fn(|_| <&mut [f32]>::default());
                for (r, b) in out_refs.iter_mut().zip(outputs.iter_mut()) {
                    *r = &mut b[start..end];
                }
                let piece = Transport {
                    frame: transport.frame + start as u64,
                    restarted: transport.restarted && start == 0,
                    ..transport
                };
                if run {
                    module.process(&mut ProcessContext {
                        frames: end - start,
                        params: effective,
                        events: module_events.as_slice(),
                        events_out,
                        transport: &piece,
                        connected_inputs: *connected_inputs,
                        inputs: &in_refs[..n_in],
                        outputs: &mut out_refs[..n_out],
                    });
                    self.midi.take(module.as_mut(), piece.frame);
                    // After each piece: a module's meters cover its last.
                    for (c, channel) in channels.iter_mut().enumerate() {
                        if let Some([l, r, _]) = module.channel_meter(c) {
                            channel.peak = channel.peak.max(l).max(r);
                        }
                    }
                }
                if listening && let Some(Some(taps)) = module.taps() {
                    taps.advance(end - start);
                }
                events_out.shift_marked(start as u32);
                if end >= n {
                    break;
                }
                start = end;
            }
            events_out.sort();
            if let Some(b) = bypass.as_mut() {
                b.after(inputs, outputs, n, transport.frame);
            }
            if guard.holding() {
                outputs.iter_mut().for_each(|o| o[..n].fill(0.0));
                guard.count_hold(n, transport.frame + n as u64);
            }
            let (mut level, bad, mut quiet_outputs) = if sleep {
                ([0.0; 2], false, u64::MAX)
            } else {
                guard::scan(outputs, n)
            };
            if run {
                heard.copy_from_slice(effective);
                *zeroed = false;
            }
            if bad {
                // Silent from the block's first sample, state cleared.
                let frame = transport.frame;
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
                (level, _, quiet_outputs) = guard::scan(outputs, n);
                self.trips = self.trips.wrapping_add(1);
            } else if run || sleep {
                guard.played(params, n);
            }
            *silent = quiet_outputs;
            *activity = match (sleep, quiet) {
                (true, _) => Activity::Asleep,
                (false, true) => Activity::Tail,
                (false, false) => Activity::Active,
            };
            for (p, l) in peak.iter_mut().zip(level) {
                *p = p.max(l);
            }
            if let Some(watch) = &mut self.watch {
                watch.hear(i, outputs, n);
            }
            if let Some(listeners) = &mut self.listeners {
                let taps = module.taps().and_then(|t| t.as_deref());
                listeners.hear(i, outputs, taps, n);
            }
            // A piece's events are a subset of `events_in`, and their queue
            // is as large, so only these can overflow.
            self.dropped_events += u64::from(
                slot.host_events.take_dropped()
                    + events_in.take_dropped()
                    + slot.events_out.take_dropped(),
            );
            self.slots[i] = Some(slot);
        }
        // Each module's messages are in order; merge the block's by frame,
        // keeping slot order at equal frames.
        self.midi.sort_from(midi_start);
        if let Some(listeners) = &mut self.listeners {
            listeners.advance(n);
        }
        self.frame += n as u64;
    }
}
