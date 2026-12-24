//! The writer.

use super::bits::Writer;
use super::{DEPTHS, Error, LEFT_SIDE, MID_SIDE, RATES, SIDE_RIGHT, SIGNATURE, crc8, crc16};
use alloc::{vec, vec::Vec};
use confu_dsp::math;

/// Samples of one channel in a block; the last one may be shorter.
pub const BLOCK: usize = 4096;
/// The code of that length in a frame header.
const BLOCK_CODE: u32 = 12;
/// The most samples linear prediction looks back.
const ORDER: usize = 8;
/// Bits of a prediction weight, its sign included.
const PRECISION: u32 = 14;
/// A block is cut into at most this power of two of Rice partitions.
const PARTS: u32 = 6;

/// The depth, 16 or 24, that holds every sample exactly; nothing when even
/// 24 bits would change one, as after a lossy decoder, a new rate, or above
/// full scale.
pub fn depth(channels: &[&[f32]]) -> Option<u8> {
    [16, 24].into_iter().find(|&bits| {
        (channels.iter())
            .flat_map(|c| c.iter())
            .all(|&x| step(x, bits).is_some())
    })
}

/// The nearest 24-bit step, held at full scale: the one rounding, for the
/// door where a recording comes in. Its error is at most −144 dBFS.
pub fn at_24_bits(x: f32) -> f32 {
    const FULL: f64 = 8_388_608.0;
    if x.is_nan() {
        return 0.0;
    }
    let step = math::floor(f64::from(x) * FULL + 0.5).clamp(-FULL, FULL - 1.0);
    step as i32 as f32 / FULL as f32
}

/// `x` as a whole step of `bits`, if it is one. Minus zero is none: it would
/// come back as zero.
fn step(x: f32, bits: u8) -> Option<i32> {
    let full = (1u32 << (bits - 1)) as f32;
    let scaled = x * full;
    let whole = scaled as i32;
    (scaled >= -full && scaled < full && (whole as f32).to_bits() == scaled.to_bits())
        .then_some(whole)
}

/// A whole stream; `bits` is what [`depth`] found.
pub fn write(rate: u32, bits: u8, channels: &[&[f32]]) -> Result<Vec<u8>, Error> {
    let mut encoder = Encoder::new(rate, channels.len(), bits)?;
    encoder.push(channels)?;
    encoder.finish()
}

/// Writes a stream piece by piece.
pub struct Encoder {
    rate: u32,
    bits: u8,
    /// Samples that do not fill a block yet, a list a channel.
    waiting: Vec<Vec<i32>>,
    out: Vec<u8>,
    /// Samples of one channel written so far.
    done: u64,
    /// Frames written so far.
    count: u32,
    /// Bytes of the shortest and the longest frame.
    sizes: (u32, u32),
}

impl Encoder {
    /// A stream of 1 or 2 channels at 16 or 24 bits.
    pub fn new(rate: u32, channels: usize, bits: u8) -> Result<Self, Error> {
        if !matches!(channels, 1 | 2) || !matches!(bits, 16 | 24) || rate == 0 || rate >> 20 != 0 {
            return Err(Error::Shape);
        }
        let mut encoder = Self {
            rate,
            bits,
            waiting: vec![Vec::with_capacity(BLOCK); channels],
            out: Vec::new(),
            done: 0,
            count: 0,
            sizes: (u32::MAX, 0),
        };
        encoder.out = encoder.start();
        Ok(encoder)
    }

    /// Appends samples, one slice a channel, of any equal length. After an
    /// error the encoder is of no more use.
    pub fn push(&mut self, channels: &[&[f32]]) -> Result<(), Error> {
        if channels.len() != self.waiting.len()
            || channels.iter().any(|c| c.len() != channels[0].len())
        {
            return Err(Error::Shape);
        }
        let mut from = 0;
        while from < channels[0].len() {
            let to = channels[0].len().min(from + BLOCK - self.waiting[0].len());
            for (waiting, channel) in self.waiting.iter_mut().zip(channels) {
                for &x in &channel[from..to] {
                    waiting.push(step(x, self.bits).ok_or(Error::Depth)?);
                }
            }
            if self.waiting[0].len() == BLOCK {
                self.frame()?;
            }
            from = to;
        }
        Ok(())
    }

    /// The whole stream.
    pub fn finish(mut self) -> Result<Vec<u8>, Error> {
        if !self.waiting[0].is_empty() {
            self.frame()?;
        }
        if self.done == 0 {
            return Err(Error::Shape);
        }
        let start = self.start();
        self.out[..start.len()].copy_from_slice(&start);
        Ok(self.out)
    }

    /// The signature and the stream's description, as far as it is known.
    fn start(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.bytes.extend_from_slice(SIGNATURE);
        // The last metadata block, STREAMINFO, 34 bytes.
        w.bits(0x8000_0022, 32);
        w.bits(BLOCK as u32, 16);
        w.bits(BLOCK as u32, 16);
        w.bits(self.sizes.0, 24);
        w.bits(self.sizes.1, 24);
        w.bits(self.rate, 20);
        w.bits(self.waiting.len() as u32 - 1, 3);
        w.bits(u32::from(self.bits) - 1, 5);
        w.bits((self.done >> 32) as u32, 4);
        w.bits(self.done as u32, 32);
        w.bytes.resize(w.bytes.len() + 16, 0);
        w.bytes
    }

    /// Writes what waits as one frame.
    fn frame(&mut self) -> Result<(), Error> {
        let depth = u32::from(self.bits);
        let len = self.waiting[0].len();
        // 36 bits of samples fit the description, 31 bits of frames their number.
        if self.count >> 24 != 0 {
            return Err(Error::TooLong);
        }
        let (mid, side): (Vec<i32>, Vec<i32>);
        let (form, plans) = match &self.waiting[..] {
            [left, right] => {
                (mid, side) = (left.iter().zip(right))
                    .map(|(l, r)| ((l + r) >> 1, l - r))
                    .unzip();
                let (l, r) = (Plan::new(left, depth), Plan::new(right, depth));
                let (m, s) = (Plan::new(&mid, depth), Plan::new(&side, depth + 1));
                let sizes = [
                    (1, l.size + r.size),
                    (LEFT_SIDE, l.size + s.size),
                    (SIDE_RIGHT, s.size + r.size),
                    (MID_SIDE, m.size + s.size),
                ];
                let form = sizes.into_iter().min_by_key(|&(_, size)| size).unwrap().0;
                let plans = match form {
                    1 => vec![l, r],
                    LEFT_SIDE => vec![l, s],
                    SIDE_RIGHT => vec![s, r],
                    _ => vec![m, s],
                };
                (form, plans)
            }
            mono => (0, vec![Plan::new(&mono[0], depth)]),
        };

        let mut w = Writer::default();
        w.bits(0x7FFC << 1, 16);
        w.bits(if len == BLOCK { BLOCK_CODE } else { 7 }, 4);
        // A rate without a code is found in the stream's description.
        let rate = RATES.iter().position(|&r| r == self.rate);
        w.bits(rate.map_or(0, |i| i as u32 + 1), 4);
        w.bits(form, 4);
        let code = DEPTHS.iter().position(|&d| d == self.bits);
        w.bits(code.unwrap_or(0) as u32, 3);
        w.bits(0, 1);
        number(&mut w, self.count);
        if len != BLOCK {
            w.bits(len as u32 - 1, 16);
        }
        w.bits(u32::from(crc8(&w.bytes)), 8);
        for plan in &plans {
            plan.emit(&mut w);
        }
        w.align();
        w.bits(u32::from(crc16(&w.bytes)), 16);

        let size = w.bytes.len() as u32;
        self.sizes = (self.sizes.0.min(size), self.sizes.1.max(size));
        self.out.extend_from_slice(&w.bytes);
        self.done += len as u64;
        self.count += 1;
        for waiting in &mut self.waiting {
            waiting.clear();
        }
        Ok(())
    }
}

/// A frame's number, coded as UTF-8 codes characters.
fn number(w: &mut Writer, n: u32) {
    if n < 0x80 {
        return w.bits(n, 8);
    }
    // Each further byte holds six bits, the first what is left.
    let mut more = 1;
    while n >> (6 * more + 6 - more) != 0 {
        more += 1;
    }
    w.bits((0xFF00 >> (more + 1)) & 0xFF | (n >> (6 * more)), 8);
    for i in (0..more).rev() {
        w.bits(0x80 | ((n >> (6 * i)) & 0x3F), 8);
    }
}

/// How one channel of a block is written.
struct Plan<'a> {
    samples: &'a [i32],
    depth: u32,
    kind: Kind,
    /// Bits it takes, near enough to compare.
    size: u64,
}

enum Kind {
    Constant,
    Verbatim,
    Fixed(Rice),
    Linear(Weights, Rice),
}

impl<'a> Plan<'a> {
    fn new(samples: &'a [i32], depth: u32) -> Self {
        let plan = |kind, size| Self {
            samples,
            depth,
            kind,
            size: 8 + size,
        };
        if samples.iter().all(|v| v == &samples[0]) {
            return plan(Kind::Constant, u64::from(depth));
        }
        let verbatim = samples.len() as u64 * u64::from(depth);
        let mut best = plan(Kind::Verbatim, verbatim);
        let rice = Rice::new(fixed(samples), samples.len());
        let size = rice.size + rice.order as u64 * u64::from(depth);
        if size < verbatim {
            best = plan(Kind::Fixed(rice), size);
        }
        if let Some((weights, rice)) = linear(samples) {
            let side = 9 + ORDER as u64 * u64::from(depth + PRECISION);
            if 8 + rice.size + side < best.size {
                let size = rice.size + side;
                best = plan(Kind::Linear(weights, rice), size);
            }
        }
        best
    }

    fn emit(&self, w: &mut Writer) {
        let raw = |w: &mut Writer, samples: &[i32]| {
            for &v in samples {
                w.bits(v as u32, self.depth);
            }
        };
        match &self.kind {
            Kind::Constant => {
                w.bits(0, 8);
                raw(w, &self.samples[..1]);
            }
            Kind::Verbatim => {
                w.bits(1 << 1, 8);
                raw(w, self.samples);
            }
            Kind::Fixed(rice) => {
                w.bits((8 + rice.order as u32) << 1, 8);
                raw(w, &self.samples[..rice.order]);
                rice.emit(w);
            }
            Kind::Linear(weights, rice) => {
                w.bits((31 + ORDER as u32) << 1, 8);
                raw(w, &self.samples[..ORDER]);
                w.bits(PRECISION - 1, 4);
                w.bits(weights.shift, 5);
                for &v in &weights.values {
                    w.bits(v as u32, PRECISION);
                }
                rice.emit(w);
            }
        }
    }
}

/// What the best fixed predictor leaves; its order is how many samples are
/// missing.
fn fixed(samples: &[i32]) -> Vec<i32> {
    // Each order is the difference of the one before it.
    let mut sums = [0u64; 5];
    let mut last = [0i32; 4];
    for (i, &v) in samples.iter().enumerate() {
        let mut left = v;
        for (order, sum) in sums.iter_mut().enumerate() {
            if i >= 4 {
                *sum += u64::from(left.unsigned_abs());
            }
            if let Some(last) = last.get_mut(order) {
                (left, *last) = (left - *last, left);
            }
        }
    }
    let order = (0..5).min_by_key(|&o| sums[o]).unwrap();
    let mut rest = samples.to_vec();
    for _ in 0..order.min(samples.len() - 1) {
        for i in 1..rest.len() {
            rest[i - 1] = rest[i] - rest[i - 1];
        }
        rest.pop();
    }
    rest
}

/// Weights of a linear predictor, in steps of 2^-`shift`.
struct Weights {
    values: [i32; ORDER],
    shift: u32,
}

/// A linear predictor made for this block, and what it leaves.
fn linear(samples: &[i32]) -> Option<(Weights, Rice)> {
    if samples.len() <= 4 * ORDER {
        return None;
    }
    let weights = quantized(&solved(&correlations(samples))?)?;
    let mut rest = Vec::with_capacity(samples.len());
    for window in samples.array_windows::<{ ORDER + 1 }>() {
        let sum: i64 = (0..ORDER)
            .map(|i| i64::from(weights.values[i]) * i64::from(window[ORDER - 1 - i]))
            .sum();
        let left = i64::from(window[ORDER]) - (sum >> weights.shift);
        rest.push(i32::try_from(left).ok()?);
    }
    Some((weights, Rice::new(rest, samples.len())))
}

/// How like itself the block is, 0 to `ORDER` samples later, its ends faded
/// by a parabola.
fn correlations(samples: &[i32]) -> [f64; ORDER + 1] {
    let middle = (samples.len() - 1) as f64 / 2.0;
    let faded: Vec<f64> = (samples.iter().enumerate())
        .map(|(i, &v)| {
            let x = (i as f64 - middle) / (middle + 1.0);
            f64::from(v) * (1.0 - x * x)
        })
        .collect();
    // All lags side by side, which the compiler turns into vectors.
    let mut sums = [0.0; ORDER + 1];
    let mut past = [0.0; ORDER + 1];
    for &x in &faded {
        past.copy_within(..ORDER, 1);
        past[0] = x;
        for (sum, before) in sums.iter_mut().zip(&past) {
            *sum += x * before;
        }
    }
    sums
}

/// The predictor with the least error for these correlations
/// (Levinson–Durbin).
fn solved(correlations: &[f64; ORDER + 1]) -> Option<[f64; ORDER]> {
    let mut weights = [0.0; ORDER];
    let mut error = correlations[0];
    for i in 0..ORDER {
        if error <= 0.0 {
            return None;
        }
        let known: f64 = (0..i).map(|j| weights[j] * correlations[i - j]).sum();
        let reflection = (correlations[i + 1] - known) / error;
        let before = weights;
        for j in 0..i {
            weights[j] = before[j] - reflection * before[i - 1 - j];
        }
        weights[i] = reflection;
        error *= 1.0 - reflection * reflection;
    }
    Some(weights)
}

/// The weights as whole numbers; what rounding takes from one goes to the
/// next.
fn quantized(weights: &[f64; ORDER]) -> Option<Weights> {
    let top = f64::from((1 << (PRECISION - 1)) - 1);
    let most = weights.iter().fold(0.0, |most: f64, w| most.max(w.abs()));
    let shift = (0..=15u32)
        .rev()
        .find(|&s| most * f64::from(1 << s) <= top)?;
    let mut carry = 0.0;
    let values = weights.map(|w| {
        let exact = w * f64::from(1 << shift) + carry;
        let whole = math::floor(exact + 0.5).clamp(-top - 1.0, top);
        carry = exact - whole;
        whole as i32
    });
    Some(Weights { values, shift })
}

/// Differences in Rice partitions: small numbers take few bits.
struct Rice {
    /// Samples missing at the front of the block.
    order: usize,
    rest: Vec<i32>,
    /// Low bits written as they are, a number a partition.
    low: Vec<u32>,
    size: u64,
}

/// Folds the sign into the lowest bit: 0, −1, 1, −2 become 0, 1, 2, 3.
const fn folded(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

impl Rice {
    fn new(rest: Vec<i32>, len: usize) -> Self {
        let order = len - rest.len();
        let mut split = PARTS.min(len.trailing_zeros());
        while split > 0 && len >> split <= order {
            split -= 1;
        }
        let each = len >> split;
        let mut sums: Vec<u64> = (0..1usize << split)
            .map(|p| {
                let from = (p * each).saturating_sub(order);
                let part = &rest[from..(p + 1) * each - order];
                part.iter().map(|&v| u64::from(folded(v))).sum()
            })
            .collect();
        let mut best = (u64::MAX, Vec::new());
        // From the finest split to one partition, two becoming one each time.
        loop {
            let each = len / sums.len();
            let mut size = 0;
            let low: Vec<u32> = (sums.iter().enumerate())
                .map(|(p, &sum)| {
                    let n = (each - if p == 0 { order } else { 0 }) as u64;
                    let (low, bits) = cheapest(n, sum);
                    size += bits;
                    low
                })
                .collect();
            size += 6 + sums.len() as u64 * u64::from(width(&low));
            if size < best.0 {
                best = (size, low);
            }
            if sums.len() == 1 {
                break;
            }
            sums = sums.chunks(2).map(|pair| pair[0] + pair[1]).collect();
        }
        Self {
            order,
            rest,
            low: best.1,
            size: best.0,
        }
    }

    fn emit(&self, w: &mut Writer) {
        let width = width(&self.low);
        w.bits(width - 4, 2);
        w.bits(self.low.len().trailing_zeros(), 4);
        let each = (self.rest.len() + self.order) / self.low.len();
        let mut from = 0;
        for (p, &low) in self.low.iter().enumerate() {
            let to = (p + 1) * each - self.order;
            w.bits(low, width);
            for &v in &self.rest[from..to] {
                let v = folded(v);
                w.unary(v >> low);
                w.bits(v, low);
            }
            from = to;
        }
    }
}

/// Bits a partition's own number takes: 4 while all are below 15, else 5.
fn width(low: &[u32]) -> u32 {
    if low.iter().all(|&k| k < 15) { 4 } else { 5 }
}

/// How many low bits suit `n` numbers of this sum, and the bits they take
/// then, near enough.
fn cheapest(n: u64, sum: u64) -> (u32, u64) {
    let near = (sum / n.max(1)).checked_ilog2().unwrap_or(0);
    (near.saturating_sub(1)..=near + 1)
        .map(|k| (k.min(30), n * u64::from(k.min(30) + 1) + (sum >> k.min(30))))
        .min_by_key(|&(_, bits)| bits)
        .unwrap()
}
