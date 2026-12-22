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
            utility.aim(params, ch);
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
            let (gains, sends) = targets(ctx.params, ch, solo);
            for (g, t) in strip.gains.iter_mut().zip(gains) {
                g.set_target(t);
            }
            for (g, t) in strip.sends.iter_mut().zip(sends) {
                g.set_target(t);
            }
            for (s, t) in eq
                .settings
                .iter_mut()
                .zip(ChannelEq::targets(ctx.params, ch))
            {
                s.set_target(t);
            }
            utility.aim(ctx.params, ch);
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
                // Settings advance per sample but are applied per chunk.
                for s in &mut eq.settings {
                    for _ in start..end {
                        s.tick();
                    }
                }
                eq.update(rate);
                let flat = eq.is_flat();
                // A host may give fewer outputs (no buses): stay on the main sum.
                let count = outputs.len();
                let base = match strip.route {
                    bus if STRIDE * (bus + 1) > count => 0,
                    bus => STRIDE * bus,
                };
                let dest = &mut outputs[base..(base + STRIDE).min(count)];
                let switching = strip.switching;
                let fade = |i: usize| Strip::fade(switching.unwrap_or(0) + i - start);
                // The post-fade, pre-send signal of this chunk.
                let mut send = [0.0f32; EQ_CHUNK];
                let [dl, dr, ..] = dest else {
                    unreachable!("two main outputs")
                };
                let input = if mono { [ch; 2] } else { [stereo, stereo + 1] };
                let mut sound = input.map(|port| &ctx.inputs[port][start..end]);
                let mut treated = [[0.0; EQ_CHUNK]; 2];
                if !utility.is_off() {
                    for (treated, sound) in treated.iter_mut().zip(sound) {
                        treated[..end - start].copy_from_slice(sound);
                    }
                    utility.process(rate, &mut treated, end - start, mono);
                    sound = treated.each_ref().map(|side| &side[..end - start]);
                }
                if mono {
                    for ((i, &x), s) in (start..end).zip(sound[0]).zip(&mut send) {
                        let mut x = if flat { x } else { eq.tick(0, x) };
                        if prefader {
                            meter.measure(x, x);
                        }
                        if let Some([l, r]) = &mut pre {
                            (l[i], r[i]) = (x, x);
                        }
                        let [gl, gr, ..] = strip.gains.each_mut().map(OnePole::tick);
                        if switching.is_some() {
                            x *= fade(i);
                        }
                        let (l, r) = (x * gl, x * gr);
                        dl[i] += l;
                        dr[i] += r;
                        if !prefader {
                            meter.measure(l, r);
                        }
                        if let Some([tl, tr]) = &mut post {
                            (tl[i], tr[i]) = (l, r);
                        }
                        *s = x;
                    }
                } else {
                    let folded = origin & (1 << ch) != 0;
                    let sound = sound[0].iter().zip(sound[1]);
                    for ((i, (&left, &right)), s) in (start..end).zip(sound).zip(&mut send) {
                        let (mut left, mut right) = (left, right);
                        if !flat {
                            left = eq.tick(0, left);
                            right = eq.tick(1, right);
                        }
                        if prefader {
                            meter.measure(left, right);
                        }
                        if let Some([l, r]) = &mut pre {
                            (l[i], r[i]) = (left, right);
                        }
                        let [ml, mr, sl, sr, fl, fr] = strip.gains.each_mut().map(OnePole::tick);
                        let (gl, gr) = if folded {
                            // Fold the far side in; centre (both 0) leaves
                            // the sides untouched, bit for bit.
                            if fl != 0.0 {
                                left += fl * (right - left);
                            }
                            if fr != 0.0 {
                                right += fr * (left - right);
                            }
                            (ml, mr)
                        } else {
                            (sl, sr)
                        };
                        if switching.is_some() {
                            let f = fade(i);
                            left *= f;
                            right *= f;
                        }
                        let (l, r) = (left * gl, right * gr);
                        dl[i] += l;
                        dr[i] += r;
                        if !prefader {
                            meter.measure(l, r);
                        }
                        if let Some([tl, tr]) = &mut post {
                            (tl[i], tr[i]) = (l, r);
                        }
                        *s = (left + right) * 0.5;
                    }
                }
                // Sends at rest cost nothing: only a live gain is run.
                for (k, g) in strip.sends.iter_mut().enumerate() {
                    if g.value() == 0.0 && g.target() == 0.0 {
                        continue;
                    }
                    match dest.get_mut(2 + k) {
                        Some(d) => {
                            for (i, &x) in (start..end).zip(&send) {
                                d[i] += x * g.tick();
                            }
                        }
                        None => {
                            for _ in start..end {
                                g.tick();
                            }
                        }
                    }
                }
                if let Some(pos) = switching {
                    let pos = pos + end - start;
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
