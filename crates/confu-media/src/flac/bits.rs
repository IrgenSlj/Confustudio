//! Bits in and out, the highest first.

use super::Error;
use alloc::vec::Vec;

/// Reads bits from the start of a slice.
pub struct Reader<'a> {
    bytes: &'a [u8],
    /// The next byte to load.
    next: usize,
    /// Loaded bits, from the top; the rest is zero.
    cache: u64,
    held: u32,
}

impl<'a> Reader<'a> {
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            next: 0,
            cache: 0,
            held: 0,
        }
    }

    fn load(&mut self) {
        while self.held <= 56 {
            let Some(&b) = self.bytes.get(self.next) else {
                break;
            };
            self.cache |= u64::from(b) << (56 - self.held);
            self.held += 8;
            self.next += 1;
        }
    }

    /// The next `n` bits, at most 32.
    pub fn bits(&mut self, n: u32) -> Result<u32, Error> {
        if n == 0 {
            return Ok(0);
        }
        if self.held < n {
            self.load();
            if self.held < n {
                return Err(Error::Truncated);
            }
        }
        let value = (self.cache >> (64 - n)) as u32;
        self.cache <<= n;
        self.held -= n;
        Ok(value)
    }

    /// The next `n` bits as a two's complement number, 1 to 32 of them.
    pub fn signed(&mut self, n: u32) -> Result<i32, Error> {
        Ok((self.bits(n)? << (32 - n)) as i32 >> (32 - n))
    }

    /// Zeros up to the next one, which is taken too.
    pub fn unary(&mut self) -> Result<u32, Error> {
        let mut zeros = 0u32;
        loop {
            if self.held == 0 {
                self.load();
                if self.held == 0 {
                    return Err(Error::Truncated);
                }
            }
            let run = self.cache.leading_zeros();
            if run < self.held {
                self.cache = (self.cache << run) << 1;
                self.held -= run + 1;
                return Ok(zeros.saturating_add(run));
            }
            zeros = zeros.saturating_add(self.held);
            self.held = 0;
            self.cache = 0;
        }
    }

    /// Goes to the next whole byte over bits that must be zero, and says
    /// where that is.
    pub fn align(&mut self) -> Result<usize, Error> {
        if self.bits(self.held % 8)? != 0 {
            return Err(Error::Damaged);
        }
        Ok(self.next - self.held as usize / 8)
    }
}

/// Appends bits to bytes.
#[derive(Default)]
pub struct Writer {
    pub bytes: Vec<u8>,
    cache: u64,
    /// Bits not yet a whole byte, at most 7 between calls.
    held: u32,
}

impl Writer {
    /// The low `n` bits of `value`, at most 32.
    pub fn bits(&mut self, value: u32, n: u32) {
        self.cache = (self.cache << n) | (u64::from(value) & ((1 << n) - 1));
        self.held += n;
        while self.held >= 8 {
            self.held -= 8;
            self.bytes.push((self.cache >> self.held) as u8);
        }
    }

    /// `zeros` zeros, then a one.
    pub fn unary(&mut self, mut zeros: u32) {
        while zeros >= 32 {
            self.bits(0, 32);
            zeros -= 32;
        }
        self.bits(1, zeros + 1);
    }

    /// Fills the last byte with zeros.
    pub fn align(&mut self) {
        self.bits(0, (8 - self.held) % 8);
    }
}
