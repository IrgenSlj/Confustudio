//! Voice allocation, note events, modulation and per-sample synthesis.

use super::*;

impl Poly {
    /// A silent polysynth at default params.
    pub fn new() -> Self {
        let mut alloc = Voices::new(48_000.0);
        alloc.set_round_robin(true);
        let mut s = Self {
            params: PARAMS.map(|p| p.default),
            smoothers: SMOOTHED
                .map(|i| Smoother::new(PARAMS[i].smoothing, PARAMS[i].default, 48_000.0)),
            sample_rate: 48_000.0,
            control: 0,
            voices: [Voice::new(); VOICES],
            filters: [OtaFour::default(); VOICES / 4],
            alloc,
            stack: Keys::EMPTY,
            bends: Bends::NONE,
            noise: WhiteNoise::new(0x706f_6c79),
            phases: Rng::new(0x7068_6173),
            down: Halfband::new(),
            hpf: Svf::default(),
            dc: DcBlocker::default(),
            chorus: Chorus::new(48_000.0),
            quiet: u32::MAX,
            lfo_phase: 0.0,
            lfo_fade: 1.0,
            lfo: 0.0,
            arp: Arp::IDLE,
            last_pitch: None,
            frame: 0,
        };
        s.apply_params();
        s
    }

    pub(super) fn gate_mode(&self) -> bool {
        self.params[AMP_MODE] >= 0.5
    }

    fn mode(&self) -> usize {
        index(self.params[VOICE_MODE], 2)
    }

    pub(super) fn apply_params(&mut self) {
        let p = self.params;
        let sr = self.sample_rate;
        for v in &mut self.voices {
            v.env.set(p[ATTACK], p[DECAY], p[SUSTAIN], p[RELEASE], sr);
            v.gate.set(1.0, 1.0, 1.0, 5.0, sr);
        }
        match index(p[HPF], 3) {
            0 => self.hpf.set(BOOST_HZ, core::f32::consts::FRAC_1_SQRT_2, sr),
            2 => self
                .hpf
                .set(HPF_HZ[0], core::f32::consts::FRAC_1_SQRT_2, sr),
            3 => self
                .hpf
                .set(HPF_HZ[1], core::f32::consts::FRAC_1_SQRT_2, sr),
            _ => {}
        }
        self.chorus.set_mode(ChorusMode::from_index(p[CHORUS]));
    }

    /// Whether the filters run at twice the rate. At 48 kHz their loops fold
    /// back 66 dB down on a bright saw; at 32 kHz it would be 42.
    pub(super) fn doubled(&self) -> bool {
        oversample::low(self.sample_rate)
    }

    fn any_active(&self) -> bool {
        let gate = self.gate_mode();
        self.voices.iter().any(|v| v.active(gate))
    }

    /// Starts voice `i` on `pitch`, gliding from the last note played.
    fn start(&mut self, i: usize, pitch: f32, velocity: f32, offset: f32) {
        let gate = self.gate_mode();
        let phase = self.phases.next_unit();
        let v = &mut self.voices[i];
        if !v.active(gate) {
            // A fresh voice: a free-running oscillator's phase (seeded per
            // note), the three waves locked as one counter divides them.
            v.saw.reset(phase);
            v.pulse.reset(phase);
            v.sub.reset(0.5 * phase);
            v.up.reset();
            self.filters[i / 4].reset(i % 4);
            v.bent = None;
            v.sounding = if self.params[GLIDE] > 0.0 {
                self.last_pitch.unwrap_or(pitch)
            } else {
                pitch
            };
        }
        v.pitch = pitch;
        v.offset = offset;
        v.velocity = velocity;
        v.gate_on();
        self.last_pitch = Some(pitch);
        self.control = 0;
    }

    /// The first key after silence restarts the LFO's fade-in.
    fn wake_lfo(&mut self) {
        if !self.any_active() {
            self.lfo_fade = if self.params[LFO_DELAY] > 0.0 {
                0.0
            } else {
                1.0
            };
        }
    }

    /// A note reaches the voices (from a key, or from the arpeggio).
    fn play(&mut self, pitch: f32, velocity: f32) {
        self.wake_lfo();
        match self.mode() {
            0 => {
                let (voices, gate) = (&self.voices, self.gate_mode());
                match self.alloc.note_on(
                    pitch,
                    velocity,
                    |i| voices[i].active(gate),
                    |i| voices[i].amp(gate).value(),
                ) {
                    Start::Fresh(i) | Start::Retrigger(i) => self.start(i, pitch, velocity, 0.0),
                    Start::Stealing(_) => {}
                }
            }
            mode => {
                let first = self.stack.len == 0;
                self.stack.push(pitch, velocity);
                let unison = mode == 1;
                let detune = self.params[DETUNE] * DETUNE_CENTS / 1_200.0;
                let count = if unison { UNISON } else { 1 };
                for (i, spread) in UNISON_SPREAD.iter().enumerate().take(count) {
                    let offset = if unison { spread * detune } else { 0.0 };
                    if first {
                        self.start(i, pitch, velocity, offset);
                    } else {
                        // Legato: a new key moves the pitch, no retrigger.
                        let v = &mut self.voices[i];
                        v.pitch = pitch;
                        v.velocity = velocity;
                    }
                }
                self.last_pitch = Some(pitch);
            }
        }
    }

    pub(super) fn stop(&mut self, pitch: f32) {
        match self.mode() {
            0 => {
                let voices = &mut self.voices;
                self.alloc.note_off(pitch, |i| voices[i].gate_off());
            }
            mode => {
                if !self.stack.remove(pitch) {
                    return;
                }
                let count = if mode == 1 { UNISON } else { 1 };
                match self.stack.last() {
                    Some((back, _)) => {
                        for v in &mut self.voices[..count] {
                            v.pitch = back;
                        }
                    }
                    None => {
                        for v in &mut self.voices[..count] {
                            v.gate_off();
                        }
                    }
                }
            }
        }
    }

    pub(super) fn release_everything(&mut self) {
        let voices = &mut self.voices;
        self.alloc.all_off(|i| voices[i].gate_off());
        for v in &mut self.voices {
            v.gate_off();
        }
        self.stack = Keys::EMPTY;
        self.arp = Arp::IDLE;
    }

    pub(super) fn arp_on(&self) -> bool {
        self.params[ARP] >= 0.5
    }

    pub(super) fn key_on(&mut self, pitch: f32, velocity: f32) {
        if !self.arp_on() {
            self.play(pitch, velocity);
            return;
        }
        let a = &mut self.arp;
        if a.held.len == 0 {
            // A fresh chord replaces a latched one.
            a.pattern = Keys::EMPTY;
        }
        if a.pattern.len == 0 {
            a.start = None;
            a.free = 0;
        }
        a.held.push(pitch, velocity);
        a.pattern.push(pitch, velocity);
    }

    pub(super) fn key_off(&mut self, pitch: f32) {
        if !self.arp_on() {
            self.stop(pitch);
            return;
        }
        let hold = self.params[ARP_HOLD] >= 0.5;
        let a = &mut self.arp;
        a.held.remove(pitch);
        if !hold {
            a.pattern.remove(pitch);
        }
    }

    /// The arpeggio's note for step `n` of its pattern.
    pub(super) fn arp_note(&self, n: i64) -> (f32, f32) {
        let keys = &self.arp.pattern;
        let mut sorted = [(0.0f32, 0.0f32); KEYS];
        for (slot, i) in sorted.iter_mut().zip(0..keys.len) {
            *slot = (keys.pitch[i], keys.velocity[i]);
        }
        let sorted = &mut sorted[..keys.len];
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let octaves = index(self.params[ARP_RANGE], 3) as i64 + 1;
        let count = keys.len as i64 * octaves;
        let at = |i: i64| {
            let (pitch, velocity) = sorted[(i % keys.len as i64) as usize];
            (pitch + (i / keys.len as i64) as f32, velocity)
        };
        let n = n.max(0);
        match index(self.params[ARP], 4) {
            2 => at(count - 1 - n % count),
            3 if count > 1 => {
                let cycle = 2 * count - 2;
                let i = n % cycle;
                at(if i < count { i } else { cycle - i })
            }
            4 => at(((roll(n) * count as f32) as i64).min(count - 1)),
            _ => at(n % count),
        }
    }

    /// One sample of the arpeggio at engine frame `frame`.
    fn arp_tick(&mut self, transport: &Transport, frame: u64) {
        let rate = index(self.params[ARP_RATE], 5);
        let beats = ARP_BEATS[rate];
        if let Some(note) = self.arp.note
            && frame >= self.arp.off
        {
            self.arp.note = None;
            self.stop(note);
        }
        let k = if transport.playing {
            libm::floor(transport.tick_at(frame).max(0.0) / (beats * PPQ)) as i64
        } else {
            let step = beats * 60.0 / transport.tempo.max(1.0) * f64::from(self.sample_rate);
            let k = libm::floor(self.arp.free as f64 / step) as i64;
            self.arp.free += 1;
            k
        };
        if self.arp.last == Some(k) {
            return;
        }
        self.arp.last = Some(k);
        if self.arp.pattern.len == 0 {
            return;
        }
        let start = *self.arp.start.get_or_insert(k);
        let (pitch, velocity) = self.arp_note(k - start);
        if let Some(note) = self.arp.note.take() {
            self.stop(note);
        }
        self.play(pitch, velocity);
        self.arp.note = Some(pitch);
        self.arp.off = if transport.playing {
            transport.frame_of((k as f64 + ARP_GATE) * beats * PPQ)
        } else {
            let step = beats * 60.0 / transport.tempo.max(1.0) * f64::from(self.sample_rate);
            frame + (ARP_GATE * step) as u64
        }
        .max(frame + 1);
    }

    pub(super) fn event(&mut self, e: &Event) {
        self.bends.hear(&e.kind);
        match e.kind {
            EventKind::NoteOn {
                pitch, velocity, ..
            } if velocity > 0.0 => {
                self.key_on(pitch, velocity);
            }
            EventKind::NoteOn { pitch, .. } | EventKind::NoteOff { pitch, .. } => {
                self.key_off(pitch)
            }
            EventKind::AllNotesOff => self.release_everything(),
            // Params are applied by the host.
            _ => {}
        }
    }

    /// Samples the chorus rings on once the voices end.
    pub(super) fn tail(&self) -> u32 {
        (TAIL_MS * 0.001 * self.sample_rate) as u32
    }

    /// What runs on without a voice moves on to `frame`: whether the voices
    /// update there, and the noise.
    #[inline]
    pub(super) fn run_on(&mut self, transport: &Transport, frame: u64) -> (bool, f32) {
        let update = self.control == 0;
        self.control = (self.control + 1) % CONTROL_RATE;
        if update {
            self.lfo = self.lfo_tick(transport, frame, CONTROL_RATE);
        }
        (update, self.noise.tick())
    }

    /// Advances the LFO by `samples` and returns it, `-1..=1`. Synced, its
    /// phase is read from the anchored clock while playing.
    fn lfo_tick(&mut self, transport: &Transport, frame: u64, samples: u32) -> f32 {
        let p = &self.params;
        let division = index(p[LFO_SYNC], 7);
        if division > 0 && transport.playing {
            let cycles = transport.tick_at(frame).max(0.0) / (LFO_BEATS[division] * PPQ);
            self.lfo_phase = cycles - libm::floor(cycles);
        } else {
            let hz = if division > 0 {
                transport.tempo / 60.0 / LFO_BEATS[division]
            } else {
                f64::from(p[LFO_RATE])
            };
            let next = self.lfo_phase + hz * f64::from(samples) / f64::from(self.sample_rate);
            self.lfo_phase = next - libm::floor(next);
        }
        if self.lfo_fade < 1.0 {
            let ms = p[LFO_DELAY].max(1.0);
            self.lfo_fade =
                (self.lfo_fade + samples as f32 * 1_000.0 / (ms * self.sample_rate)).min(1.0);
        }
        self.lfo_fade * (1.0 - 4.0 * (self.lfo_phase as f32 - 0.5).abs())
    }

    // One index addresses the voice, its allocation state and its spread.
    #[allow(clippy::needless_range_loop)]
    pub(super) fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &Transport) {
        let sr = self.sample_rate;
        let doubled = self.doubled();
        let fast = if doubled { 2.0 * sr } else { sr };
        let p = self.params;
        let gate_mode = self.gate_mode();
        let arp = self.arp_on();
        let range = RANGES[index(p[RANGE], 2)];
        let (pulse_on, saw_on) = (p[PULSE] >= 0.5, p[SAW] >= 0.5);
        let pwm = index(p[PWM_SOURCE], 2);
        let polarity = if p[ENV_POLARITY] >= 0.5 { -1.0 } else { 1.0 };
        let env_amount = polarity * p[ENV_AMOUNT] * ENV_SPAN;
        let key_track = p[KEY_TRACK];
        let bend_range = BEND_RANGES[index(p[BEND_RANGE], 6)];
        let hpf = index(p[HPF], 3);
        let follow = bends::follow(sr, CONTROL_RATE);
        let glide = if p[GLIDE] > 0.0 {
            coefficient(p[GLIDE] * 0.001 / 3.0, sr / CONTROL_RATE as f32)
        } else {
            1.0
        };
        let unison = self.mode() == 1;
        let tail = self.tail();
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let [
                pw,
                sub,
                noise_level,
                cutoff,
                resonance,
                filter_lfo,
                osc_lfo,
                amp_level,
                bend,
                level,
            ] = self.smoothers.each_mut().map(Smoother::tick);
            let frame = self.frame;
            self.frame += 1;
            if arp {
                self.arp_tick(transport, frame);
            }
            let (update, noise) = self.run_on(transport, frame);
            let makeup = 1.0 + 0.5 * resonance * OtaLadder::MAX_FEEDBACK;
            let mut pair = (0.0, 0.0);
            let mut sounding = false;
            // What each voice sends its filter, twice when doubled, and its
            // gain: the filters run four at a time.
            let mut heard = [[[0.0; 4]; 2]; VOICES / 4];
            let mut gains = [[0.0; 4]; VOICES / 4];
            let mut on = [[false; 4]; VOICES / 4];
            for i in 0..VOICES {
                if !self.voices[i].active(gate_mode) && !self.alloc.stealing(i) {
                    continue;
                }
                let fade = match self.alloc.fade(i) {
                    Fade::Gain(gain) => gain,
                    end => {
                        let v = &mut self.voices[i];
                        v.env.reset();
                        v.gate.reset();
                        if let Fade::Start(pitch, velocity) = end {
                            self.start(i, pitch, velocity, 0.0);
                        }
                        continue;
                    }
                };
                let lfo = self.lfo;
                let v = &mut self.voices[i];
                if !v.active(gate_mode) {
                    continue;
                }
                sounding = true;
                let env = v.env.tick();
                let amp = if gate_mode { v.gate.tick() } else { env };
                if update {
                    v.sounding += (v.pitch - v.sounding) * glide;
                    if (v.pitch - v.sounding).abs() < 1.0e-5 {
                        v.sounding = v.pitch;
                    }
                    let own = self.bends.follow(v.pitch, v.bent, follow);
                    v.bent = Some(own);
                    let bent = bend * bend_range / 12.0 + own;
                    let octaves = v.sounding + v.offset + lfo * osc_lfo * OSC_LFO_OCTAVES + bent;
                    v.hz = math::pitch_to_hz(octaves) * range;
                    v.saw.set_frequency(v.hz, sr);
                    v.pulse.set_frequency(v.hz, sr);
                    v.sub.set_frequency(0.5 * v.hz, sr);
                    let depth = match pwm {
                        0 => pw * (0.5 + 0.5 * lfo),
                        2 => pw * env,
                        _ => pw,
                    };
                    v.pulse.set_pulse_width(0.5 - PW_SPAN * depth);
                    let soft = 1.0 - v.velocity;
                    let swept = env * env_amount
                        + lfo * filter_lfo * FILTER_LFO_OCTAVES
                        + key_track * v.sounding
                        - p[VEL_CUTOFF] * VEL_CUTOFF_OCTAVES * soft
                        + bend * p[BEND_FILTER] * BEND_FILTER_OCTAVES;
                    v.cutoff_hz = (cutoff * SPREAD[i] * math::exp2(swept)).clamp(20.0, 0.45 * fast);
                    self.filters[i / 4].set(i % 4, v.cutoff_hz, resonance, fast);
                }
                let saw = v.saw.tick();
                let pulse = v.pulse.tick();
                let square = v.sub.tick();
                let mut x = sub * square + noise_level * noise;
                if saw_on {
                    x += saw;
                }
                if pulse_on {
                    x += pulse;
                }
                let (four, lane) = (i / 4, i % 4);
                on[four][lane] = true;
                gains[four][lane] =
                    amp * amp_level * (1.0 - p[VEL_AMP] * (1.0 - v.velocity)) * fade;
                if doubled {
                    let (a, b) = v.up.up(MIX * x);
                    (heard[four][0][lane], heard[four][1][lane]) = (a, b);
                } else {
                    heard[four][0][lane] = MIX * x;
                }
            }
            for (four, filters) in self.filters.iter_mut().enumerate() {
                let on = &on[four];
                if !on.contains(&true) {
                    continue;
                }
                let first = filters.tick(&heard[four][0], on);
                let second = if doubled {
                    filters.tick(&heard[four][1], on)
                } else {
                    [0.0; 4]
                };
                for lane in (0..4).filter(|&lane| on[lane]) {
                    let gain = gains[four][lane];
                    pair.0 += first[lane] * makeup * gain;
                    pair.1 += second[lane] * makeup * gain;
                }
            }
            let mut sum = if doubled {
                self.down.down(pair.0, pair.1)
            } else {
                pair.0
            };
            if unison {
                sum *= UNISON_GAIN;
            }
            if sounding {
                self.quiet = 0;
            } else {
                self.quiet = self.quiet.saturating_add(1);
                if self.quiet > tail {
                    // Silent past the chorus tail: exactly zero, and cheap.
                    *l = 0.0;
                    *r = 0.0;
                    continue;
                }
            }
            let shaped = match hpf {
                0 => sum + BOOST * self.hpf.tick(sum, SvfMode::Lowpass),
                1 => sum,
                _ => self.hpf.tick(sum, SvfMode::Highpass),
            };
            let y = self.dc.tick(OUTPUT * level * shaped);
            (*l, *r) = self.chorus.tick(y, sounding);
        }
    }
}
