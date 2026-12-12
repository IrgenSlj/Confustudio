//! The host–engine handshake (F5).
//!
//! A host makes its engine with the device's sample rate and block size
//! ([`Engine::new`](crate::Engine::new)); the engine answers with a
//! [`Hello`]: what it applies and what it was made for. Before the first
//! block the host runs [`check`], or its mirror in another language, and
//! refuses an engine that would play its records wrongly. In a browser that
//! is a stale cached engine beside a newer page: the host reloads instead of
//! sending records the engine skips.
//!
//! The encoding is little-endian and only ever grows at the end, so every
//! host reads every engine's hello:
//!
//! | offset | field                                         |
//! | ------ | --------------------------------------------- |
//! | 0      | `u16` length of the hello in bytes (28 now)   |
//! | 2      | `u16` protocol: records 1 to this are applied |
//! | 4      | `u16` × 3 engine version: major, minor, patch |
//! | 10     | `u16` flags: bit 0 built with WASM SIMD128    |
//! | 12     | `f32` sample rate                             |
//! | 16     | `u32` largest block rendered in one piece     |
//! | 20     | `u32` memory in 64 KiB pages (0 when native)  |
//! | 24     | `u16` audio output channels                   |
//! | 26     | `u16` audio input channels                    |
//!
//! Channels come in port order, a stereo port as two: the program pair
//! first, then cue and record, then inputs 1 to 32 (docs/PLATFORM.md,
//! "Audio and MIDI I/O"). A host wires only the channels the hello names,
//! so an engine that gains ports keeps working with an older host.
//!
//! `tests/protocol/hello.hex` pins it for the other decoders.

use crate::protocol;

/// Bytes in this version of the hello.
pub const LEN: usize = 28;

/// Flag: the engine was built with WASM SIMD128 (B13).
pub const WASM_SIMD: u16 = 1;

/// What an engine tells its host at boot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hello {
    /// Records `1..=protocol` are applied ([`protocol::VERSION`]).
    pub protocol: u16,
    /// The engine's version: major, minor, patch.
    pub engine: [u16; 3],
    /// [`WASM_SIMD`] or 0.
    pub flags: u16,
    /// The rate the engine renders at.
    pub sample_rate: f32,
    /// The longest block rendered in one piece; `process` splits longer
    /// ones, and a host that renders into the engine's own buffers asks
    /// for at most this.
    pub max_block: u32,
    /// Linear memory in 64 KiB pages; 0 on native targets.
    pub memory_pages: u32,
    /// Audio channels the engine renders, in port order.
    pub outputs: u16,
    /// Audio channels the engine takes in, in port order.
    pub inputs: u16,
}

const fn number(s: &str) -> u16 {
    let b = s.as_bytes();
    let mut n: u16 = 0;
    let mut i = 0;
    while i < b.len() {
        n = n * 10 + (b[i] - b'0') as u16;
        i += 1;
    }
    n
}

/// This build's version.
pub const ENGINE: [u16; 3] = [
    number(env!("CARGO_PKG_VERSION_MAJOR")),
    number(env!("CARGO_PKG_VERSION_MINOR")),
    number(env!("CARGO_PKG_VERSION_PATCH")),
];

/// This build's flags.
pub const FLAGS: u16 = if cfg!(all(target_arch = "wasm32", target_feature = "simd128")) {
    WASM_SIMD
} else {
    0
};

/// Linear memory pages now: the engine's memory is sized before the first
/// block and never grows in `process` (F4), so a host compares this with
/// the hello to see growth.
#[must_use]
pub fn memory_pages() -> u32 {
    #[cfg(target_arch = "wasm32")]
    {
        u32::try_from(core::arch::wasm32::memory_size(0)).unwrap_or(u32::MAX)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

impl Hello {
    /// The little-endian encoding.
    #[must_use]
    pub fn encode(&self) -> [u8; LEN] {
        let mut b = [0; LEN];
        b[0..2].copy_from_slice(&(LEN as u16).to_le_bytes());
        b[2..4].copy_from_slice(&self.protocol.to_le_bytes());
        for (i, v) in self.engine.iter().enumerate() {
            b[4 + 2 * i..6 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        b[10..12].copy_from_slice(&self.flags.to_le_bytes());
        b[12..16].copy_from_slice(&self.sample_rate.to_le_bytes());
        b[16..20].copy_from_slice(&self.max_block.to_le_bytes());
        b[20..24].copy_from_slice(&self.memory_pages.to_le_bytes());
        b[24..26].copy_from_slice(&self.outputs.to_le_bytes());
        b[26..28].copy_from_slice(&self.inputs.to_le_bytes());
        b
    }

    /// Reads a hello of this version or a later, longer one; `None` when
    /// `bytes` holds less than its own length says or less than [`LEN`].
    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let u32_at = |at: usize| {
            u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        if bytes.len() < LEN {
            return None;
        }
        let len = usize::from(u16_at(0));
        if len < LEN || len > bytes.len() {
            return None;
        }
        Some(Self {
            protocol: u16_at(2),
            engine: [u16_at(4), u16_at(6), u16_at(8)],
            flags: u16_at(10),
            sample_rate: f32::from_bits(u32_at(12)),
            max_block: u32_at(16),
            memory_pages: u32_at(20),
            outputs: u16_at(24),
            inputs: u16_at(26),
        })
    }
}

/// What the host needs from its engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Host {
    /// The highest record the host sends ([`protocol::VERSION`] of the
    /// build the host's encoder mirrors).
    pub protocol: u16,
    /// The device's rate.
    pub sample_rate: f32,
}

/// Why a host refuses an engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mismatch {
    /// The engine would skip records the host sends: it is older than the
    /// host. In a browser, a stale cache; reload.
    Protocol {
        /// Records the engine applies.
        engine: u16,
        /// Records the host sends.
        host: u16,
    },
    /// The engine renders at another rate than the device plays.
    SampleRate {
        /// The engine's rate.
        engine: f32,
        /// The device's rate.
        host: f32,
    },
}

/// Whether `host` can run the engine that said `hello`. A newer engine is
/// fine: records are only ever added, so it applies every record an older
/// host sends.
pub fn check(hello: &Hello, host: &Host) -> Result<(), Mismatch> {
    if hello.protocol < host.protocol {
        return Err(Mismatch::Protocol {
            engine: hello.protocol,
            host: host.protocol,
        });
    }
    if hello.sample_rate.to_bits() != host.sample_rate.to_bits() {
        return Err(Mismatch::SampleRate {
            engine: hello.sample_rate,
            host: host.sample_rate,
        });
    }
    Ok(())
}

impl Host {
    /// A host built with this engine's protocol.
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        Self {
            protocol: protocol::VERSION,
            sample_rate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Hello {
        Hello {
            protocol: 15,
            engine: [1, 2, 3],
            flags: WASM_SIMD,
            sample_rate: 48_000.0,
            max_block: 128,
            memory_pages: 300,
            outputs: 2,
            inputs: 0,
        }
    }

    #[test]
    fn pattern_f5_hello_matches_the_shared_fixture() {
        let hex: String = fixture()
            .encode()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/protocol/hello.hex"
        );
        let stored = std::fs::read_to_string(path).expect("tests/protocol/hello.hex");
        assert_eq!(hex, stored.trim());
    }

    #[test]
    fn pattern_f5_a_later_longer_hello_still_reads() {
        let hello = fixture();
        let mut longer = hello.encode().to_vec();
        longer.extend_from_slice(&[7, 7, 7, 7]);
        longer[0..2].copy_from_slice(&32u16.to_le_bytes());
        assert_eq!(Hello::decode(&longer), Some(hello));
        // What it says it holds must be there, and at least this version.
        assert_eq!(Hello::decode(&longer[..30]), None);
        let mut short = hello.encode();
        short[0..2].copy_from_slice(&24u16.to_le_bytes());
        assert_eq!(Hello::decode(&short), None);
        assert_eq!(Hello::decode(&hello.encode()[..LEN - 1]), None);
    }

    #[test]
    fn pattern_f5_the_host_refuses_what_would_play_wrongly() {
        let hello = fixture();
        let host = Host {
            protocol: 15,
            sample_rate: 48_000.0,
        };
        assert_eq!(check(&hello, &host), Ok(()));
        // A newer engine is fine.
        let newer = Hello {
            protocol: 16,
            ..hello
        };
        assert_eq!(check(&newer, &host), Ok(()));

        let host16 = Host {
            protocol: 16,
            ..host
        };
        assert_eq!(
            check(&hello, &host16),
            Err(Mismatch::Protocol {
                engine: 15,
                host: 16
            })
        );
        let at_44 = Host {
            sample_rate: 44_100.0,
            ..host
        };
        assert_eq!(
            check(&hello, &at_44),
            Err(Mismatch::SampleRate {
                engine: 48_000.0,
                host: 44_100.0
            })
        );
    }

    #[test]
    fn pattern_f5_an_engine_says_what_it_was_made_for() {
        static NONE: Empty = Empty;
        let engine = crate::Engine::new(&NONE, 44_100.0, 256);
        let hello = engine.hello();
        assert_eq!(hello.protocol, protocol::VERSION);
        assert_eq!(hello.engine, ENGINE);
        assert_eq!(
            ENGINE.map(|v| v.to_string()).join("."),
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(hello.sample_rate, 44_100.0);
        assert_eq!(hello.max_block, 256);
        assert_eq!(hello.flags, FLAGS);
        assert_eq!((hello.outputs, hello.inputs), (2, 0), "the program pair");
        assert_eq!(
            check(&hello, &Host::new(44_100.0)),
            Ok(()),
            "a host built beside its engine runs it"
        );
    }

    struct Empty;

    impl confu_sdk::ModuleFactory for Empty {
        fn descriptors(&self) -> &'static [&'static confu_sdk::ModuleDescriptor] {
            &[]
        }

        fn create(&self, _: &str) -> Option<Box<dyn confu_sdk::Module>> {
            None
        }
    }
}
