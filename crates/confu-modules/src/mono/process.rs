//! Host module implementation.

use super::*;

impl Module for Mono {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn latency_frames(&self) -> usize {
        osc::LATENCY + oversample::latency_2x(self.sample_rate)
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        self.oversampler.set_rate(ctx.sample_rate);
        self.dc.set(10.0, ctx.sample_rate);
        self.smoothers =
            SMOOTHED.map(|i| Smoother::new(PARAMS[i].smoothing, self.params[i], ctx.sample_rate));
        self.output_level =
            Smoother::new(PARAMS[LEVEL].smoothing, self.params[LEVEL], ctx.sample_rate);
        self.apply_params();
    }

    fn reset(&mut self, params: &[f32]) {
        self.params.copy_from_slice(params);
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.reset(params[i]);
        }
        self.output_level.reset(params[LEVEL]);
        for (v, seed) in self.vcos.iter_mut().zip(SEEDS) {
            v.reset(seed);
        }
        self.white = WhiteNoise::new(0x6e6f_6973);
        self.pink = PinkNoise::new(0x7069_6e6b);
        self.mixer.reset();
        self.ladder.reset();
        self.oversampler.reset();
        self.loop_hp.reset();
        self.dc.reset();
        self.filter_env.reset();
        self.amp_env.reset();
        self.held_len = 0;
        self.target = 0.0;
        self.pitch = 0.0;
        self.bends = Bends::NONE;
        self.bent = None;
        self.sounded = false;
        self.drift_clock = 0;
        self.last = 0.0;
        self.modulation = 0.0;
        self.control = 0;
        self.lfo_phase = 0.0;
        self.held_noise = 0.0;
        self.velocity = 1.0;
        self.apply_params();
    }

    fn display_pitch(&self) -> f32 {
        if self.amp_env.is_idle() {
            0.0
        } else {
            math::pitch_to_hz(self.pitch)
                * RANGES[libm::roundf(self.params[OSC1_RANGE]).clamp(0.0, 5.0) as usize]
        }
    }

    /// [`TELEMETRY`] values: the cutoff in Hz (contour, tracking and
    /// modulation included) and the loudness contour. Nothing while silent.
    fn telemetry(&self, out: &mut [f32]) -> usize {
        if self.amp_env.is_idle() {
            return 0;
        }
        let values = [self.cutoff_hz, self.amp_env.value()];
        let n = values.len().min(out.len());
        out[..n].copy_from_slice(&values[..n]);
        n
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        if self.params[..] != ctx.params[..] {
            self.params.copy_from_slice(ctx.params);
            self.apply_params();
        }
        for (s, &i) in self.smoothers.iter_mut().zip(&SMOOTHED) {
            s.set_target(ctx.params[i]);
        }
        self.output_level.set_target(ctx.params[LEVEL]);
        let transport = *ctx.transport;
        if transport.restarted {
            self.lfo_phase = 0.0;
        }
        self.frame = transport.frame;
        let events = ctx.events;
        let out = &mut *ctx.outputs[0];
        segments(ctx.frames, events, |seg| match seg {
            Segment::Render { start, end } => {
                self.frame = transport.frame + start as u64;
                self.render(&mut out[start..end], &transport);
            }
            Segment::Event(e) => self.event(e),
        });
    }

    fn at_rest(&self) -> bool {
        self.amp_env.is_idle()
            && self.last == 0.0
            && self.dc.is_silent()
            && self.output_level.settled()
            && self.smoothers.iter().all(Smoother::settled)
    }
}
