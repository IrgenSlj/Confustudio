//! Host module implementation.

use super::*;

impl Module for Mixer {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.sample_rate = ctx.sample_rate;
        for s in &mut self.strips {
            for g in s.gains.iter_mut().chain(&mut s.sends) {
                g.set_time(SMOOTH_MS, ctx.sample_rate);
            }
        }
        for utility in &mut self.utilities {
            utility.prepare(ctx.sample_rate);
        }
        for eq in &mut self.eqs {
            for s in &mut eq.settings {
                s.set_time(SMOOTH_MS, ctx.sample_rate);
            }
            // Force a recompute at the new rate.
            eq.computed = [f32::NAN; 8];
            eq.update(ctx.sample_rate);
        }
    }

    /// Offset 0: the mono-origin flags, one value per channel from
    /// channel 1 (non-zero marks it); channels past the data are plain
    /// stereo, so a short write clears the rest.
    fn write_data(&mut self, offset: usize, data: &[f32]) -> bool {
        if offset != 0 || data.len() > CHANNELS {
            return false;
        }
        self.origin = data
            .iter()
            .enumerate()
            .filter(|&(_, &v)| v != 0.0)
            .fold(0, |bits, (ch, _)| bits | 1 << ch);
        true
    }

    fn reset(&mut self, params: &[f32]) {
        let solo = any_solo(params);
        for (ch, s) in self.strips.iter_mut().enumerate() {
            let (gains, sends) = targets(params, ch, solo);
            for (g, t) in s.gains.iter_mut().zip(gains) {
                g.reset(t);
            }
            for (g, t) in s.sends.iter_mut().zip(sends) {
                g.reset(t);
            }
            s.route = route(params, ch);
            s.next = s.route;
            s.switching = None;
        }
        for (ch, utility) in self.utilities.iter_mut().enumerate() {
            let trim = math::db_to_gain(params[ch * PER_CHANNEL + TRIM]);
            utility.aim(params, ch, trim);
            utility.land();
        }
        for (ch, eq) in self.eqs.iter_mut().enumerate() {
            for (s, t) in eq.settings.iter_mut().zip(ChannelEq::targets(params, ch)) {
                s.reset(t);
            }
            eq.bands = [[Band::ZERO; 4]; 2];
            eq.computed = [f32::NAN; 8];
            eq.update(self.sample_rate);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        let n = ctx.frames;
        let solo = any_solo(ctx.params);
        let connected = ctx.connected_inputs;
        let outputs = &mut *ctx.outputs;
        if outputs.len() < 2 {
            return;
        }
        for out in outputs.iter_mut() {
            out[..n].fill(0.0);
        }
        let rate = self.sample_rate;
        let origin = self.origin;
        let prefader = self.prefader;
        self.meters = [[0.0; 3]; CHANNELS];
        let inv_n = 1.0 / n.max(1) as f32;
        let strips = self.strips.iter_mut().zip(&mut self.eqs);
        for (ch, ((strip, eq), utility)) in strips.zip(&mut self.utilities).enumerate() {
            let meter = &mut self.meters[ch];
            let aim = &mut self.aims[ch];
            aim.follow(ctx.params, ch, solo);
            for (g, t) in strip.gains.iter_mut().zip(aim.gains) {
                g.set_target(t);
            }
            for (g, t) in strip.sends.iter_mut().zip(aim.sends) {
                g.set_target(t);
            }
            for (s, t) in eq
                .settings
                .iter_mut()
                .zip(ChannelEq::targets(ctx.params, ch))
            {
                s.set_target(t);
            }
            utility.aim(ctx.params, ch, aim.trim);
            strip.next = route(ctx.params, ch);
            let stereo = CHANNELS + 2 * ch;
            if connected & ((1 << ch) | (3 << stereo)) == 0 {
                // Nothing plugged in: silent, so only the settings move, and
                // they land exactly where a later connection expects them.
                for g in strip.gains.iter_mut().chain(&mut strip.sends) {
                    g.reset(g.target());
                }
                for s in &mut eq.settings {
                    s.reset(s.target());
                }
                utility.land();
                strip.route = strip.next;
                strip.switching = None;
                continue;
            }
            let [mut pre, mut post] = match &mut self.taps {
                Some(taps) => taps.write([PRE + ch, ch]),
                None => [None, None],
            };
            let mono = connected & (3 << stereo) == 0;
            let mut start = 0;
            while start < n {
                let mut end = (start + EQ_CHUNK).min(n);
                if strip.switching.is_none() && strip.next != strip.route {
                    strip.switching = Some(0);
                }
                match strip.switching {
                    // Faded out: move to the new route, then fade back in.
                    Some(SWITCH) => strip.route = strip.next,
                    // Never cross the midpoint inside one chunk.
                    Some(pos) if pos < SWITCH => end = end.min(start + SWITCH - pos),
                    _ => {}
                }
                let span = end - start;
                // Settings advance per sample but are applied per chunk.
                for s in eq.settings.iter_mut().filter(|s| !s.settled()) {
                    for _ in 0..span {
                        s.tick();
                    }
                }
                eq.update(rate);
                // A host may give fewer outputs (no buses): stay on the main sum.
                let count = outputs.len();
                let base = match strip.route {
                    bus if STRIDE * (bus + 1) > count => 0,
                    bus => STRIDE * bus,
                };
                let (dest, rights) = outputs.split_at_mut(RIGHT.min(count));
                let dest = &mut dest[base..(base + STRIDE).min(count)];
                let mut rights = rights.iter_mut().skip(SENDS * base / STRIDE);
                // Each stage runs over the whole chunk before the next.
                let mut sound = [[0.0; EQ_CHUNK]; 2];
                let ports = if mono { ch..ch + 1 } else { stereo..stereo + 2 };
                for (side, port) in sound.iter_mut().zip(ports.clone()) {
                    side[..span].copy_from_slice(&ctx.inputs[port][start..end]);
                }
                if !utility.is_off() {
                    utility.process(rate, &mut sound, span, mono);
                }
                for (side, sound) in sound.iter_mut().enumerate().take(ports.len()) {
                    eq.process(side, &mut sound[..span]);
                }
                if mono {
                    sound[1] = sound[0];
                }
                if prefader {
                    for (&l, &r) in sound[0][..span].iter().zip(&sound[1]) {
                        meter.measure(l, r);
                    }
                }
                if let Some(pre) = &mut pre {
                    for (tap, sound) in pre.iter_mut().zip(&sound) {
                        tap[start..end].copy_from_slice(&sound[..span]);
                    }
                }
                let mut gains = [[0.0; EQ_CHUNK]; 8];
                for (smoother, gain) in strip.gains.iter_mut().zip(&mut gains) {
                    smoother.fill(&mut gain[..span]);
                }
                let [ml, mr, sl, sr, fl, fr, pl, pr] = &gains;
                let folded = !mono && origin & (1 << ch) != 0;
                let sides = if mono || folded { [ml, mr] } else { [sl, sr] };
                if folded {
                    // Fold the far side in; centre (both 0) leaves the sides
                    // untouched, bit for bit.
                    let [left, right] = &mut sound;
                    let far = fl.iter().zip(fr);
                    for ((left, right), (&fl, &fr)) in left.iter_mut().zip(right).zip(far) {
                        if fl != 0.0 {
                            *left += fl * (*right - *left);
                        }
                        if fr != 0.0 {
                            *right += fr * (*left - *right);
                        }
                    }
                }
                let switching = strip.switching;
                if let Some(pos) = switching {
                    for side in &mut sound {
                        for (i, x) in side.iter_mut().enumerate() {
                            *x *= Strip::fade(pos + i);
                        }
                    }
                }
                // What the sends take, before the fader: it is in their gains.
                let send = sound;
                for (sound, gain) in sound.iter_mut().zip(sides) {
                    for (x, gain) in sound.iter_mut().zip(gain) {
                        *x *= gain;
                    }
                }
                for (out, sound) in dest.iter_mut().zip(&sound) {
                    for (out, x) in out[start..end].iter_mut().zip(sound) {
                        *out += x;
                    }
                }
                if !prefader {
                    for (&l, &r) in sound[0][..span].iter().zip(&sound[1]) {
                        meter.measure(l, r);
                    }
                }
                if let Some(post) = &mut post {
                    for (tap, sound) in post.iter_mut().zip(&sound) {
                        tap[start..end].copy_from_slice(&sound[..span]);
                    }
                }
                // Sends at rest cost nothing: only a live gain is run.
                for (k, g) in strip.sends.iter_mut().enumerate() {
                    let right = rights.next();
                    if g.value() == 0.0 && g.target() == 0.0 {
                        continue;
                    }
                    let mut gain = [0.0; EQ_CHUNK];
                    g.fill(&mut gain[..span]);
                    let sides = send.iter().zip([pl, pr]);
                    for (out, (send, pan)) in
                        dest.get_mut(2 + k).into_iter().chain(right).zip(sides)
                    {
                        let sent = send.iter().zip(pan).zip(&gain);
                        for (out, ((x, pan), gain)) in out[start..end].iter_mut().zip(sent) {
                            *out += x * pan * gain;
                        }
                    }
                }
                if let Some(pos) = switching {
                    let pos = pos + span;
                    strip.switching = (pos < 2 * SWITCH).then_some(pos);
                }
                start = end;
            }
            meter[2] *= inv_n;
        }
    }

    fn taps(&mut self) -> Option<&mut Option<Box<Taps>>> {
        Some(&mut self.taps)
    }

    fn meter_before_fader(&mut self, on: bool) {
        self.prefader = on;
    }

    fn channel_meter(&self, channel: usize) -> Option<[f32; 3]> {
        self.meters.get(channel).copied()
    }

    fn at_rest(&self) -> bool {
        self.meters.iter().flatten().all(|&m| m == 0.0)
            && self.strips.iter().all(|s| {
                s.switching.is_none()
                    && s.next == s.route
                    && s.gains.iter().chain(&s.sends).all(OnePole::settled)
            })
            && self.utilities.iter().all(Utility::is_settled)
            && self.eqs.iter().all(|e| {
                e.settings.iter().all(OnePole::settled)
                    && e.computed == e.settings.map(|s| s.value())
                    && e.bands.iter().flatten().all(Band::is_silent)
            })
    }
}

/// Accumulates one stereo sample into `[peak_l, peak_r, energy]`.
pub(crate) trait Measure {
    fn measure(&mut self, l: f32, r: f32);
}

impl Measure for [f32; 3] {
    #[inline(always)]
    fn measure(&mut self, l: f32, r: f32) {
        self[0] = self[0].max(l.abs());
        self[1] = self[1].max(r.abs());
        self[2] += (l * l + r * r) * 0.5;
    }
}
