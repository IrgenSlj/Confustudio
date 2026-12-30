//! MIDI on its way to the page, which has the devices (B6).

use crate::Web;
use confu_engine::MIDI_QUEUE;

/// Bytes of one message.
const MESSAGE: usize = 8;

/// The messages of a block as the worklet reads them.
pub(crate) struct Outgoing(Vec<u8>);

impl Outgoing {
    /// Reserves all that the engine holds. Allocates.
    pub(crate) fn new() -> Self {
        Self(Vec::with_capacity(4 + MESSAGE * MIDI_QUEUE))
    }
}

/// Takes the MIDI made up to the end of the last block: `u32` how many
/// messages, then for each `i32` frames from that end to the one it is heard
/// with, `u8` output port and its three bytes, little-endian, in order. Call
/// after every block. Does not allocate.
///
/// # Safety
/// `web` comes from [`crate::confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_midi(web: *mut Web) -> *const u8 {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return core::ptr::null();
    };
    let end = web.engine.frame();
    let bytes = &mut web.midi.0;
    bytes.clear();
    bytes.extend_from_slice(&[0; 4]);
    for e in web.engine.drain_midi().take(MIDI_QUEUE) {
        let after = e.frame.wrapping_sub(end) as i32;
        bytes.extend_from_slice(&after.to_le_bytes());
        let [status, one, two] = e.bytes;
        bytes.extend_from_slice(&[e.port, status, one, two]);
    }
    let count = (bytes.len() / MESSAGE) as u32;
    bytes[..4].copy_from_slice(&count.to_le_bytes());
    bytes.as_ptr()
}
