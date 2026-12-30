//! The strict reader.

use super::bits::Reader;
use super::{
    DEPTHS, Error, LEFT_SIDE, MID_SIDE, RATES, SIDE_RIGHT, SIGNATURE, STREAMINFO, crc8, crc16,
};
use alloc::vec::Vec;

/// What a stream says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    /// Frames per second.
    pub rate: u32,
    /// 1 or 2.
    pub channels: u8,
    /// Bits a sample.
    pub bits: u8,
    /// Samples of one channel; nothing when the writer did not know.
    pub frames: Option<u64>,
    /// The longest block.
    block: u32,
}

/// A whole recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    /// Frames per second.
    pub rate: u32,
    /// Bits a sample.
    pub bits: u8,
    /// One list of samples a channel.
    pub channels: Vec<Vec<f32>>,
}

/// Reads a whole stream of at most `limit` samples a channel.
pub fn read(bytes: &[u8], limit: usize) -> Result<Audio, Error> {
    let mut decoder = Decoder::new(bytes)?;
    let info = decoder.info;
    let frames = match info.frames {
        Some(n) => usize::try_from(n).map_err(|_| Error::TooLong)?,
        None => 0,
    };
    if frames > limit {
        return Err(Error::TooLong);
    }
    let mut channels: Vec<Vec<f32>> = Vec::new();
    for _ in 0..info.channels {
        let mut pcm = Vec::new();
        pcm.try_reserve_exact(frames).map_err(|_| Error::TooLong)?;
        channels.push(pcm);
    }
    while decoder.next(&mut channels)? {
        if channels[0].len() > limit {
            return Err(Error::TooLong);
        }
    }
    Ok(Audio {
        rate: info.rate,
        bits: info.bits,
        channels,
    })
}

/// Bytes of the shortest start of a stream: its signature and what it says
/// about itself.
pub const START: usize = SIGNATURE.len() + 4 + STREAMINFO;
/// Bytes of the longest header of a frame.
pub const HEADER: usize = 16;

/// Where frames start in `bytes`, a stretch of the stream that begins with
/// `start`, and how many samples each has. The first is the one with sample
/// `next`, and each goes on from the one before it. One is found by its whole
/// header, so stretches overlap by [`HEADER`].
pub fn frames(start: &[u8], bytes: &[u8], mut next: u64) -> Result<Vec<(u32, u32)>, Error> {
    let info = Decoder::new(start)?.info;
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(ahead) = bytes[at..].iter().position(|&b| b == 0xFF) {
        at += ahead;
        let head = &bytes[at..bytes.len().min(at + HEADER)];
        if let Ok(head) = Head::read(&info, &mut Reader::new(head), head)
            && head.place(&info) == next
        {
            found.push((at as u32, head.len));
            next += u64::from(head.len);
        }
        at += 1;
    }
    Ok(found)
}

/// The `count` samples from `from` on, of a stream's start and those of its
/// frames that hold them.
pub fn part(bytes: &[u8], from: u64, count: usize) -> Result<Audio, Error> {
    let mut decoder = Decoder::new(bytes)?;
    decoder.begun = false;
    let mut channels: Vec<Vec<f32>> = (0..decoder.info.channels).map(|_| Vec::new()).collect();
    let mut skip = 0;
    loop {
        let more = decoder.next(&mut channels)?;
        let len = channels[0].len();
        if skip == 0 && len > 0 {
            let first = decoder.done - len as u64;
            skip = from.checked_sub(first).ok_or(Error::Damaged)? as usize;
        }
        if len >= skip.saturating_add(count) {
            break;
        }
        if !more {
            return Err(Error::Truncated);
        }
    }
    for pcm in &mut channels {
        pcm.drain(..skip);
        pcm.truncate(count);
    }
    Ok(Audio {
        rate: decoder.info.rate,
        bits: decoder.info.bits,
        channels,
    })
}

/// Reads a stream block by block.
pub struct Decoder<'a> {
    bytes: &'a [u8],
    /// Where the next frame starts.
    at: usize,
    info: Info,
    /// Samples of one channel read so far.
    done: u64,
    /// Whether blocks vary in length, once a frame has said.
    varies: Option<bool>,
    /// Whether it is known where the recording stands; else the next frame
    /// says.
    begun: bool,
    planes: [Vec<i32>; 2],
}

impl<'a> Decoder<'a> {
    /// Reads the start of a stream; comments, pictures and the like are
    /// passed over.
    pub fn new(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.get(..4) != Some(SIGNATURE) {
            return Err(Error::NotFlac);
        }
        let mut at = 4;
        let mut info = None;
        loop {
            let head = bytes.get(at..at + 4).ok_or(Error::Truncated)?;
            let len = u32::from_be_bytes([0, head[1], head[2], head[3]]) as usize;
            let body = bytes.get(at + 4..at + 4 + len).ok_or(Error::Truncated)?;
            match (head[0] & 0x7F, &info) {
                (0, None) if len == STREAMINFO => info = Some(streaminfo(body)?),
                (0, _) | (127, _) | (_, None) => return Err(Error::Damaged),
                _ => {}
            }
            at += 4 + len;
            if head[0] >> 7 == 1 {
                break;
            }
        }
        Ok(Self {
            bytes,
            at,
            info: info.ok_or(Error::Damaged)?,
            done: 0,
            varies: None,
            begun: true,
            planes: [Vec::new(), Vec::new()],
        })
    }

    /// What the stream says about itself.
    pub const fn info(&self) -> Info {
        self.info
    }

    /// Appends the next block to `channels`, one list a channel, and says
    /// whether there was one.
    pub fn next(&mut self, channels: &mut [Vec<f32>]) -> Result<bool, Error> {
        if channels.len() != usize::from(self.info.channels) {
            return Err(Error::Shape);
        }
        if self.at == self.bytes.len() {
            return match self.info.frames {
                Some(n) if n != self.done => Err(Error::Truncated),
                _ => Ok(false),
            };
        }
        let len = self.frame()?;
        if self.info.frames.is_some_and(|n| self.done > n) {
            return Err(Error::Damaged);
        }
        let step = 1.0 / (1u32 << (self.info.bits - 1)) as f32;
        for (out, plane) in channels.iter_mut().zip(&self.planes) {
            out.try_reserve(len).map_err(|_| Error::TooLong)?;
            out.extend(plane.iter().map(|&v| v as f32 * step));
        }
        Ok(true)
    }

    /// One frame into the planes; returns its length.
    fn frame(&mut self) -> Result<usize, Error> {
        let bytes = &self.bytes[self.at..];
        let mut r = Reader::new(bytes);
        let (len, form) = self.header(&mut r, bytes)?;
        let depth = u32::from(self.info.bits);
        for (i, plane) in self.planes.iter_mut().enumerate() {
            if i < usize::from(self.info.channels) {
                // The difference of two channels needs one more bit.
                let side = matches!((form, i), (LEFT_SIDE | MID_SIDE, 1) | (SIDE_RIGHT, 0));
                plane.clear();
                plane.resize(len, 0);
                subframe(&mut r, plane, depth + u32::from(side))?;
            }
        }
        let end = r.align()?;
        let sum = bytes.get(end..end + 2).ok_or(Error::Truncated)?;
        if crc16(&bytes[..end]) != u16::from_be_bytes([sum[0], sum[1]]) {
            return Err(Error::Damaged);
        }
        let [a, b] = &mut self.planes;
        if form >= LEFT_SIDE {
            for (a, b) in a.iter_mut().zip(b) {
                (*a, *b) = match form {
                    LEFT_SIDE => (*a, *a - *b),
                    SIDE_RIGHT => (*a + *b, *b),
                    _ => {
                        let twice = (*a << 1) | (*b & 1);
                        ((twice + *b) >> 1, (twice - *b) >> 1)
                    }
                };
                if !fits(i64::from(*a), depth) || !fits(i64::from(*b), depth) {
                    return Err(Error::Damaged);
                }
            }
        }
        self.at += end + 2;
        self.done += len as u64;
        Ok(len)
    }

    /// A frame's header: its length and stereo form.
    fn header(&mut self, r: &mut Reader<'_>, bytes: &[u8]) -> Result<(usize, u32), Error> {
        let head = Head::read(&self.info, r, bytes)?;
        if !self.begun {
            (self.done, self.begun) = (head.place(&self.info), true);
        }
        // Blocks of one length count frames, others count samples. Either
        // way a lost, doubled or swapped frame shows.
        let same = *self.varies.get_or_insert(head.varies) == head.varies;
        if !same || head.place(&self.info) != self.done {
            return Err(Error::Damaged);
        }
        Ok((head.len as usize, head.form))
    }
}

/// What a frame says of itself.
struct Head {
    /// Whether blocks vary in length: `number` is then that of its first
    /// sample, else its own.
    varies: bool,
    number: u64,
    /// Samples of one channel.
    len: u32,
    /// Its stereo form.
    form: u32,
}

impl Head {
    /// Reads the header at the start of `bytes`, where `r` stands; refuses one
    /// that does not belong to the stream of `info`.
    fn read(info: &Info, r: &mut Reader<'_>, bytes: &[u8]) -> Result<Self, Error> {
        if r.bits(15)? != 0x7FFC {
            return Err(Error::Damaged);
        }
        let varies = r.bits(1)? == 1;
        let (len, rate, form, depth) = (r.bits(4)?, r.bits(4)?, r.bits(4)?, r.bits(3)?);
        if r.bits(1)? != 0 {
            return Err(Error::Unsupported);
        }
        let number = number(r)?;
        let len = match len {
            0 => return Err(Error::Unsupported),
            1 => 192,
            2..=5 => 144 << len,
            6 => r.bits(8)? + 1,
            7 => r.bits(16)? + 1,
            _ => 1 << len,
        };
        let rate = match rate {
            0 => info.rate,
            12 => r.bits(8)? * 1_000,
            13 => r.bits(16)?,
            14 => r.bits(16)? * 10,
            15 => return Err(Error::Damaged),
            _ => RATES[rate as usize - 1],
        };
        let end = r.align()?;
        if u32::from(crc8(&bytes[..end])) != r.bits(8)? {
            return Err(Error::Damaged);
        }
        let depth = match depth {
            0 => info.bits,
            _ => DEPTHS[depth as usize],
        };
        let channels = match form {
            0..=7 => form + 1,
            LEFT_SIDE..=MID_SIDE => 2,
            _ => return Err(Error::Unsupported),
        };
        let same = rate == info.rate && depth == info.bits && channels == u32::from(info.channels);
        if !same || len > info.block {
            return Err(Error::Damaged);
        }
        Ok(Self {
            varies,
            number,
            len,
            form,
        })
    }

    /// The first sample's place in the recording.
    fn place(&self, info: &Info) -> u64 {
        let each = if self.varies {
            1
        } else {
            u64::from(info.block)
        };
        self.number * each
    }
}

fn streaminfo(body: &[u8]) -> Result<Info, Error> {
    let mut r = Reader::new(body);
    let (least, block) = (r.bits(16)?, r.bits(16)?);
    r.bits(24)?;
    r.bits(24)?;
    let rate = r.bits(20)?;
    let (channels, bits) = (r.bits(3)? + 1, r.bits(5)? + 1);
    let frames = (u64::from(r.bits(4)?) << 32) | u64::from(r.bits(32)?);
    if least < 16 || block < least || rate == 0 || bits < 4 {
        return Err(Error::Damaged);
    }
    if channels > 2 || bits > 24 {
        return Err(Error::Unsupported);
    }
    Ok(Info {
        rate,
        channels: channels as u8,
        bits: bits as u8,
        frames: (frames > 0).then_some(frames),
        block,
    })
}

/// A frame's number, coded as UTF-8 codes characters, up to seven bytes.
fn number(r: &mut Reader<'_>) -> Result<u64, Error> {
    let first = r.bits(8)? as u8;
    let more = match first.leading_ones() {
        0 => return Ok(u64::from(first)),
        n @ 2..=7 => n - 1,
        _ => return Err(Error::Damaged),
    };
    let mut value = u64::from(first & (0x7F >> (more + 1)));
    for _ in 0..more {
        let next = r.bits(8)?;
        if next >> 6 != 2 {
            return Err(Error::Damaged);
        }
        value = (value << 6) | u64::from(next & 0x3F);
    }
    Ok(value)
}

const fn fits(value: i64, bits: u32) -> bool {
    let half = 1i64 << (bits - 1);
    -half <= value && value < half
}

/// One channel of a frame, `bits` a sample.
fn subframe(r: &mut Reader<'_>, out: &mut [i32], bits: u32) -> Result<(), Error> {
    if r.bits(1)? != 0 {
        return Err(Error::Damaged);
    }
    let kind = r.bits(6)?;
    // Low bits that are zero in the whole block are said once.
    let empty = match r.bits(1)? {
        0 => 0,
        _ => r.unary()?.saturating_add(1),
    };
    if empty >= bits {
        return Err(Error::Damaged);
    }
    let bits = bits - empty;
    match kind {
        0 => out.fill(r.signed(bits)?),
        1 => {
            for v in out.iter_mut() {
                *v = r.signed(bits)?;
            }
        }
        8..=12 => {
            let order = kind as usize - 8;
            warm_up(r, out, order, bits)?;
            residual(r, out, order)?;
            predict(out, FIXED[order], 0, bits)?;
        }
        32..=63 => {
            let order = kind as usize - 31;
            warm_up(r, out, order, bits)?;
            let precision = r.bits(4)? + 1;
            let shift = r.bits(5)?;
            if precision == 16 || shift > 15 {
                return Err(Error::Damaged);
            }
            let mut weights = [0; 32];
            for w in &mut weights[..order] {
                *w = r.signed(precision)?;
            }
            residual(r, out, order)?;
            predict(out, &weights[..order], shift, bits)?;
        }
        _ => return Err(Error::Unsupported),
    }
    if empty > 0 {
        for v in out.iter_mut() {
            *v <<= empty;
        }
    }
    Ok(())
}

/// The fixed predictors by order, the newest sample's weight first.
const FIXED: [&[i32]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];

fn warm_up(r: &mut Reader<'_>, out: &mut [i32], order: usize, bits: u32) -> Result<(), Error> {
    for v in out.get_mut(..order).ok_or(Error::Damaged)? {
        *v = r.signed(bits)?;
    }
    Ok(())
}

/// Turns what is left after prediction, in place, into samples.
fn predict(out: &mut [i32], weights: &[i32], shift: u32, bits: u32) -> Result<(), Error> {
    for i in weights.len()..out.len() {
        let (past, rest) = out.split_at_mut(i);
        let sum: i64 = (weights.iter().zip(past.iter().rev()))
            .map(|(&w, &v)| i64::from(w) * i64::from(v))
            .sum();
        let value = (sum >> shift) + i64::from(rest[0]);
        if !fits(value, bits) {
            return Err(Error::Damaged);
        }
        rest[0] = value as i32;
    }
    Ok(())
}

/// The Rice-coded differences of a block, behind its warm-up samples.
fn residual(r: &mut Reader<'_>, out: &mut [i32], order: usize) -> Result<(), Error> {
    let width = match r.bits(2)? {
        0 => 4,
        1 => 5,
        _ => return Err(Error::Unsupported),
    };
    let parts = 1usize << r.bits(4)?;
    let each = out.len() / parts;
    if !out.len().is_multiple_of(parts) || each < order {
        return Err(Error::Damaged);
    }
    for part in 0..parts {
        let start = if part == 0 { order } else { part * each };
        let rest = &mut out[start..(part + 1) * each];
        let low = r.bits(width)?;
        if low == (1 << width) - 1 {
            let raw = r.bits(5)?;
            for v in rest {
                *v = if raw == 0 { 0 } else { r.signed(raw)? };
            }
        } else {
            for v in rest {
                let folded = (u64::from(r.unary()?) << low) | u64::from(r.bits(low)?);
                let folded = u32::try_from(folded).map_err(|_| Error::Damaged)?;
                *v = (folded >> 1) as i32 ^ -((folded & 1) as i32);
            }
        }
    }
    Ok(())
}
