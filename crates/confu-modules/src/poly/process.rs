//! Host module implementation.

use super::*;

impl Module for Poly {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        osc::LATENCY
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.alloc.set_sample_rate(ctx.sample_rate);
        self.dc.set(10.0, ctx.sample_rate);
        self.chorus.set_sample_rate(ctx.sample_rate);
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.params[i], ctx.sample_rate));
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        self.params.copy_from_slice(params);
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.reset(params[i]);
        }
        self.voices = [Voice::new(); VOICES];
        self.alloc.reset();
        self.stack = Keys::EMPTY;
        self.noise = WhiteNoise::new(0x706f_6c79);
        self.phases = Rng::new(0x7068_6173);
        self.hpf.reset();
        self.dc.reset();
        self.chorus.reset();
        self.quiet = u32::MAX;
        self.lfo_phase = 0.0;
        self.lfo_fade = 1.0;
        self.lfo = 0.0;
        self.arp = Arp::IDLE;
        self.last_pitch = None;
        self.control = 0;
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        self.loudest().map_or(0.0, |v| v.hz)
    }

    fn voices(&self) -> (usize, usize) {
        let gate_mode = self.gate_mode();
        (
            self.alloc.sounding(|i| self.voices[i].active(gate_mode)),
            VOICES,
        )
    }

    fn limit_voices(&mut self, limit: usize) {
        let (voices, gate) = (&self.voices, self.gate_mode());
        self.alloc.set_limit(
            limit,
            |i| voices[i].active(gate),
            |i| voices[i].amp(gate).value(),
        );
    }

    /// [`TELEMETRY`] values: the loudest voice's cutoff in Hz and its
    /// amplifier level. Nothing while silent.
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some(v) = self.loudest() else { return 0 };
        let values = [v.cutoff_hz, v.amp(self.gate_mode()).value()];
        let n = values.len().min(out.len());
        out[..n].copy_from_slice(&values[..n]);
        n
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.params[..] != ctx.params[..] {
            // A new voice mode or arpeggio state starts from silence, so no
            // note is left held by a path that no longer exists.
            let mode_changed = index(self.params[VOICE_MODE], 2)
                != index(ctx.params[VOICE_MODE], 2)
                || (self.params[ARP] >= 0.5) != (ctx.params[ARP] >= 0.5);
            if mode_changed {
                self.release_everything();
            }
            self.params.copy_from_slice(ctx.params);
            self.apply_params();
        }
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.set_target(ctx.params[i]);
        }
        let transport = *ctx.transport;
        if transport.restarted {
            self.lfo_phase = 0.0;
            if let Some(note) = self.arp.note.take() {
                self.stop(note);
            }
            self.arp.last = None;
            self.arp.start = None;
        }
        let events = ctx.events;
        let [left, right] = &mut ctx.outputs[..] else {
            return;
        };
        segments(ctx.frames, events, |seg| match seg {
            Segment::Render { start, end } => {
                self.frame = transport.frame + start as u64;
                self.render(&mut left[start..end], &mut right[start..end], &transport);
            }
            Segment::Event(e) => self.event(e),
        });
    }

    fn at_rest(&self) -> bool {
        let gate = self.gate_mode();
        self.quiet > self.tail()
            && !self.arp_on()
            && (0..VOICES).all(|i| !self.voices[i].active(gate) && !self.alloc.stealing(i))
            && self.smoothers.iter().all(Smoother::settled)
    }

    fn skip(&mut self, transport: &Transport, frames: usize) {
        for frame in transport.frame..transport.frame + frames as u64 {
            self.run_on(transport, frame);
        }
        self.quiet = self.quiet.saturating_add(frames as u32);
    }
}
