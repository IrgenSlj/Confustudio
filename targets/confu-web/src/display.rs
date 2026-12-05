use confu_dsp::{
    display::{FLOOR_DB, SCOPE_COLUMNS, SPECTRUM_BANDS, Scope, Spectrum},
    math,
    oversample::Oversampler4x,
};

pub(super) const TAPS: usize = 32;
pub(super) const SCOPE: u32 = 1;
pub(super) const MASTER: u32 = 2;
pub(super) const REDUCTION: u32 = 4;
pub(super) const SPECTRUM: u32 = 8;
const ANALYSIS: u32 = SCOPE | SPECTRUM;
pub(super) const METRICS: usize = 5;
pub(super) const FRAME: usize = METRICS + 2 * SCOPE_COLUMNS + 2 * SPECTRUM_BANDS;

// Sliding mean of sample energies. History is reserved before rendering.
pub(super) struct Energy {
    data: Vec<f32>,
    cursor: usize,
    len: usize,
    sum: f64,
}

impl Energy {
    fn new(frames: usize) -> Self {
        Self {
            data: vec![0.0; frames.max(1)],
            cursor: 0,
            len: 0,
            sum: 0.0,
        }
    }

    fn clear(&mut self) {
        self.cursor = 0;
        self.len = 0;
        self.sum = 0.0;
    }

    fn push(&mut self, value: f32) {
        if self.len == self.data.len() {
            self.sum -= f64::from(self.data[self.cursor]);
        } else {
            self.len += 1;
        }
        self.sum += f64::from(value);
        self.data[self.cursor] = value;
        self.cursor += 1;
        if self.cursor == self.data.len() {
            self.cursor = 0;
        }
    }

    fn mean(&self) -> f32 {
        (self.sum.max(0.0) / self.len.max(1) as f64) as f32
    }
}

struct Held {
    value: f32,
    until: u64,
    at: u64,
}

impl Held {
    fn new() -> Self {
        Self {
            value: 0.0,
            until: 0,
            at: 0,
        }
    }

    fn advance(&mut self, frame: u64, value: f32, rate: f32) -> f32 {
        let decay_frames = frame.saturating_sub(self.at.max(self.until));
        self.value *= math::db_to_gain(-18.0 * decay_frames as f32 / rate);
        self.at = frame;
        if value >= self.value {
            self.value = value;
            self.until = frame + (rate * 0.6) as u64;
        }
        self.value
    }
}

struct MasterMeter {
    filters: [confu_dsp::loudness::KWeight; 2],
    true_peak: [Oversampler4x; 2],
    energy: Energy,
    held: Held,
    peak: f32,
}

impl MasterMeter {
    fn new(rate: f32) -> Self {
        Self {
            filters: [confu_dsp::loudness::KWeight::new(f64::from(rate)); 2],
            true_peak: [Oversampler4x::new(); 2],
            energy: Energy::new((rate * 3.0).round() as usize),
            held: Held::new(),
            peak: 0.0,
        }
    }

    fn clear(&mut self) {
        self.filters
            .iter_mut()
            .for_each(confu_dsp::loudness::KWeight::reset);
        self.true_peak.iter_mut().for_each(Oversampler4x::reset);
        self.energy.clear();
        self.held = Held::new();
        self.peak = 0.0;
    }

    fn push(&mut self, left: &[f32], right: &[f32]) {
        for (&l, &r) in left.iter().zip(right) {
            let weighted_l = self.filters[0].tick(l);
            let weighted_r = self.filters[1].tick(r);
            self.energy
                .push((weighted_l * weighted_l + weighted_r * weighted_r) as f32);
            for (detector, input) in self.true_peak.iter_mut().zip([l, r]) {
                self.peak = detector
                    .interpolated(input)
                    .into_iter()
                    .map(f32::abs)
                    .fold(self.peak, f32::max);
            }
        }
    }
}

pub(super) struct Tap {
    pub slot: usize,
    pub flags: u32,
    pub block: u32,
    pub active: bool,
    scope: Scope,
    rms: Energy,
    held: Held,
    peak: f32,
    reduction: f32,
    spectrum_peak: [f32; SPECTRUM_BANDS],
    spectrum_at: u64,
    spectrum_until: [u64; SPECTRUM_BANDS],
    cached: [f32; FRAME],
}

impl Tap {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            slot: 0,
            flags: 0,
            block: 0,
            active: false,
            scope: Scope::new(),
            rms: Energy::new((rate * 0.3).round() as usize),
            held: Held::new(),
            peak: 0.0,
            reduction: 0.0,
            spectrum_peak: [FLOOR_DB; SPECTRUM_BANDS],
            spectrum_at: 0,
            spectrum_until: [0; SPECTRUM_BANDS],
            cached: [0.0; FRAME],
        }
    }

    pub(super) fn clear(&mut self) {
        self.scope.clear();
        self.rms.clear();
        self.held = Held::new();
        self.peak = 0.0;
        self.reduction = 0.0;
        self.spectrum_peak.fill(FLOOR_DB);
        self.spectrum_until.fill(0);
        self.spectrum_at = 0;
        self.cached[..METRICS + 2 * SCOPE_COLUMNS].fill(0.0);
        self.cached[METRICS + 2 * SCOPE_COLUMNS..].fill(FLOOR_DB);
    }

    pub(super) fn push(&mut self, left: &[f32], right: Option<&[f32]>, gain: f32) {
        if self.flags & REDUCTION != 0 {
            self.reduction = self
                .reduction
                .max(-math::gain_to_db(gain.clamp(0.0001, 1.0)));
        }
        if self.flags & ANALYSIS != 0 {
            self.scope.push(left);
        }
        for (i, &l) in left.iter().enumerate() {
            let energy = if let Some(right) = right {
                let r = right[i];
                self.peak = self.peak.max(r.abs());
                (l * l + r * r) * 0.5
            } else {
                l * l
            };
            self.peak = self.peak.max(l.abs());
            self.rms.push(energy);
        }
    }

    fn publish(&mut self, rate: f32, frame: u64, hz: f32, master: &mut MasterMeter) {
        let peak = core::mem::take(&mut self.peak);
        let reduction = core::mem::take(&mut self.reduction);
        let (metrics, graphics) = self.cached.split_at_mut(METRICS);
        metrics[0] = math::sqrt(self.rms.mean());
        metrics[1] = self.held.advance(frame, peak, rate);
        metrics[2] = 0.0;
        metrics[3] = -70.0;
        metrics[4] = reduction;
        if self.flags & MASTER != 0 {
            metrics[2] = master
                .held
                .advance(frame, core::mem::take(&mut master.peak), rate);
            metrics[3] = (-0.691 + 10.0 * math::log10(master.energy.mean().max(1e-8))).max(-70.0);
        }
        if self.flags & SCOPE != 0 {
            self.scope.columns(
                rate,
                hz,
                (&mut graphics[..SCOPE_COLUMNS * 2])
                    .try_into()
                    .expect("scope layout"),
            );
        }
    }

    fn analyze(
        &mut self,
        rate: f32,
        frame: u64,
        spectrum: &mut Spectrum,
        tilt: &[f32; SPECTRUM_BANDS],
    ) {
        let frequency = &mut self.cached[METRICS + SCOPE_COLUMNS * 2..];
        let (bands, hold) = frequency.split_at_mut(SPECTRUM_BANDS);
        spectrum.bands(&self.scope, bands.try_into().expect("band layout"));
        for i in 0..SPECTRUM_BANDS {
            if bands[i] > FLOOR_DB {
                bands[i] = (bands[i] + tilt[i]).max(FLOOR_DB);
            }
            let decay_frames = frame.saturating_sub(self.spectrum_at.max(self.spectrum_until[i]));
            let previous = self.spectrum_peak[i] - 18.0 * decay_frames as f32 / rate;
            if bands[i] >= previous {
                self.spectrum_until[i] = frame + (rate * 0.6) as u64;
            }
            hold[i] = bands[i].max(previous);
            self.spectrum_peak[i] = hold[i];
        }
        self.spectrum_at = frame;
    }
}

pub(super) struct Display {
    pub taps: Vec<Tap>,
    rate: f32,
    frame: u64,
    next: u64,
    step: u64,
    spectrum: Spectrum,
    tilt: [f32; SPECTRUM_BANDS],
    analyzers: u64,
    master: MasterMeter,
}

impl Display {
    pub(super) fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() {
            rate.clamp(8_000.0, 384_000.0)
        } else {
            48_000.0
        };
        Self {
            taps: (0..TAPS).map(|_| Tap::new(rate)).collect(),
            rate,
            frame: 0,
            next: 1,
            step: (rate / 30.0).round() as u64,
            spectrum: Spectrum::new(rate),
            tilt: core::array::from_fn(|i| {
                let hz = 20.0 * math::pow(1000.0, (i as f32 + 0.5) / SPECTRUM_BANDS as f32);
                4.5 * math::log10(hz / 1000.0) / core::f32::consts::LOG10_2
            }),
            analyzers: 0,
            master: MasterMeter::new(rate),
        }
    }

    pub(super) fn clear(&mut self) {
        self.master.clear();
        for tap in &mut self.taps {
            tap.clear();
        }
        self.next = self.frame + 1;
    }

    pub(super) fn assign(&mut self, index: usize, block: u32, slot: usize, flags: u32) {
        let Some(tap) = self.taps.get_mut(index) else {
            return;
        };
        let active = slot != u32::MAX as usize;
        self.analyzers -= u64::from(tap.active && tap.flags & SPECTRUM != 0);
        self.analyzers += u64::from(active && flags & SPECTRUM != 0);
        if !active || !tap.active || tap.block != block || (tap.flags ^ flags) & ANALYSIS != 0 {
            tap.clear();
        }
        if tap.flags & MASTER != flags & MASTER || (flags & MASTER != 0 && tap.block != block) {
            self.master.clear();
        }
        tap.active = active;
        tap.block = block;
        tap.slot = slot;
        tap.flags = flags;
    }

    pub(super) fn tick(
        &mut self,
        engine: &confu_engine::Engine,
        left: &[f32],
        right: &[f32],
    ) -> bool {
        let n = left.len();
        if n == 0 {
            return false;
        }
        let previous = self.frame;
        self.frame += n as u64;
        let due = self.frame >= self.next;
        if due {
            while self.next <= self.frame {
                self.next += self.step;
            }
        }
        let mut analyzer = 0;
        for tap in self.taps.iter_mut().filter(|tap| tap.active) {
            let gain = engine.display_gain(tap.slot);
            if tap.flags & MASTER != 0 {
                self.master.push(left, right);
                tap.push(left, Some(right), gain);
            } else if let Some(output) = engine.output_buffer(tap.slot, 0) {
                let stereo = engine.output_buffer(tap.slot, 1).map(|r| &r[..n]);
                tap.push(&output[..n], stereo, gain);
            }
            if tap.flags & SPECTRUM != 0 {
                // Spread a complete analysis cycle across the render blocks.
                // All active spectra are still sampled once per display interval.
                let shift = self.step - self.step * analyzer / self.analyzers;
                analyzer += 1;
                if (previous + shift) / self.step != (self.frame + shift) / self.step {
                    tap.analyze(self.rate, self.frame, &mut self.spectrum, &self.tilt);
                }
            }
            if due {
                tap.publish(
                    self.rate,
                    self.frame,
                    engine.display_pitch(tap.slot),
                    &mut self.master,
                );
            }
        }
        due
    }

    pub(super) fn read(&self, index: usize) -> *const f32 {
        self.taps
            .get(index)
            .filter(|tap| tap.active)
            .map_or(core::ptr::null(), |tap| tap.cached.as_ptr())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
    };

    struct Counting;

    thread_local! {
        static COUNTING: Cell<bool> = const { Cell::new(false) };
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    fn record() {
        // `try_with` because the allocator can run during thread teardown.
        let _ = COUNTING.try_with(|on| {
            if on.get() {
                let _ = COUNT.try_with(|c| c.set(c.get() + 1));
            }
        });
    }

    // SAFETY: every method forwards to `System` unchanged; counting only touches
    // const-initialized thread-locals, which never allocate.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record();
            // SAFETY: caller upholds `GlobalAlloc::alloc`'s contract.
            unsafe { System.alloc(layout) }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record();
            // SAFETY: caller upholds `GlobalAlloc::alloc_zeroed`'s contract.
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            record();
            // SAFETY: caller upholds `GlobalAlloc::realloc`'s contract.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: caller upholds `GlobalAlloc::dealloc`'s contract.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    /// Runs `f` and returns how many allocations it made on this thread.
    fn allocations_in(f: impl FnOnce()) -> usize {
        COUNT.with(|c| c.set(0));
        COUNTING.with(|on| on.set(true));
        f();
        COUNTING.with(|on| on.set(false));
        COUNT.with(Cell::get)
    }

    #[test]
    fn display_frames_do_not_allocate() {
        let patch =
            confu_engine::Patch::from_json(include_str!("../../../examples/beat.json")).unwrap();
        let mut engine = confu_engine::Engine::with_patch(48_000.0, 128, &patch);
        engine.play();
        let mut display = Display::new(48_000.0);
        display.assign(0, 3, 3, SCOPE | SPECTRUM);
        display.assign(1, 7, 7, MASTER | REDUCTION);
        let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
        let mut frames = 0;
        assert_eq!(
            allocations_in(|| {
                for _ in 0..400 {
                    engine.process(&mut left, &mut right);
                    frames += usize::from(display.tick(&engine, &left, &right));
                }
            }),
            0
        );
        assert!(frames >= 30);
    }

    #[test]
    fn spectrum_work_is_staggered_and_waveforms_skip_fft() {
        let mut display = Display::new(48_000.0);
        let engine = confu_engine::Engine::new(48_000.0, 128);
        for index in 0..4 {
            display.assign(index, index as u32, index, SPECTRUM);
        }
        display.assign(4, 4, 4, SCOPE);
        let mut counts = [0; 5];
        for block in 1..=50 {
            display.tick(&engine, &[0.0; 128], &[0.0; 128]);
            let mut active = 0;
            for (tap, count) in display.taps.iter().zip(&mut counts) {
                if tap.spectrum_at == block * 128 {
                    *count += 1;
                    active += 1;
                }
            }
            assert!(active <= 1, "spectra analyzed in same block: {active}");
        }
        assert_eq!(counts, [4, 4, 4, 4, 0]);
    }

    #[test]
    fn master_measures_stereo_lufs_and_inter_sample_peaks() {
        let rate = 48_000.0;
        let mut meter = MasterMeter::new(rate);
        let mut time = 0;
        for _ in 0..(144_000 / 128 + 1) {
            let frame: [f32; 128] =
                core::array::from_fn(|i| 0.1 * math::sin(math::TAU * (time + i) as f32 / 48.0));
            meter.push(&frame, &frame);
            time += frame.len();
        }
        let lufs = -0.691 + 10.0 * math::log10(meter.energy.mean());
        assert!((lufs + 20.0).abs() < 0.1, "{lufs}");
        meter.clear();
        // An fs/4 sine at pi/4 peaks between every pair of samples.
        let signal: [f32; 256] = core::array::from_fn(|i| {
            math::sin(core::f32::consts::FRAC_PI_2 * i as f32 + core::f32::consts::FRAC_PI_4)
        });
        meter.push(&signal, &signal);
        assert!(meter.peak > 0.98 && meter.peak < 1.1, "{}", meter.peak);
    }

    #[test]
    fn exact_rms_window_and_peak_release() {
        let rate = 48_000.0;
        let mut tap = Tap::new(rate);
        let mut clock = 0;
        for chunk in [0.5; 14_400].chunks(127) {
            clock += chunk.len() as u64;
            tap.push(chunk, None, 1.0);
        }
        assert_eq!(math::sqrt(tap.rms.mean()), 0.5);
        assert_eq!(tap.held.advance(clock, tap.peak, rate), 0.5);
        tap.push(&[0.0; 7_200], None, 1.0);
        assert!((math::sqrt(tap.rms.mean()) - 0.5 * core::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        tap.push(&[0.0; 7_200], None, 1.0);
        assert_eq!(tap.rms.mean(), 0.0);
        assert_eq!(tap.held.advance(clock + 28_800, 0.0, rate), 0.5);
        assert!(
            (tap.held.advance(clock + 28_800 + 48_000, 0.0, rate) - 0.5 * math::db_to_gain(-18.0))
                .abs()
                < 1e-6
        );
    }
}
