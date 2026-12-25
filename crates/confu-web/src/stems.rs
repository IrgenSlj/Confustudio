//! What an export hears beside the mix (B4): the engine's taps, for the
//! render worker. The audio worklet never asks for them.

use confu_sdk::TapPoint;

use crate::Web;

/// Listens at the places in the first `len` bytes of the input, each a slot
/// and a channel (−1 for the module's output) as `i32`s, with room for
/// `frames` until [`confu_untapped`].
///
/// # Safety
/// `web` comes from [`crate::confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_tap(web: *mut Web, len: u32, frames: u32) {
    // SAFETY: the caller passes a live engine, used by one thread.
    let Some(web) = (unsafe { web.as_mut() }) else {
        return;
    };
    let bytes = web.input.get(..len as usize).unwrap_or_default();
    let number = |b: &[u8]| i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let point = |place: &[u8]| TapPoint {
        slot: number(place) as usize,
        channel: usize::try_from(number(&place[4..])).ok(),
    };
    let points: Vec<_> = bytes.chunks_exact(8).map(point).collect();
    web.engine.tap(&points, frames as usize);
}

/// What place `index` played since [`confu_untapped`], left (0) or right.
///
/// # Safety
/// `web` comes from [`crate::confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_tapped(web: *const Web, index: u32, side: u32) -> *const f32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    (unsafe { web.as_ref() })
        .and_then(|web| web.engine.tapped(index as usize))
        .map_or(core::ptr::null(), |t| {
            [t.left, t.right][side as usize & 1].as_ptr()
        })
}

/// Frames place `index` runs behind the sequencers.
///
/// # Safety
/// `web` comes from [`crate::confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_tap_late(web: *const Web, index: u32) -> u32 {
    // SAFETY: the caller passes a live engine, used by one thread.
    (unsafe { web.as_ref() })
        .and_then(|web| web.engine.tapped(index as usize))
        .map_or(0, |t| t.late as u32)
}

/// Makes room for the next frames.
///
/// # Safety
/// `web` comes from [`crate::confu_create`] and is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_untapped(web: *mut Web) {
    // SAFETY: the caller passes a live engine, used by one thread.
    if let Some(web) = unsafe { web.as_mut() } {
        web.engine.clear_taps();
    }
}
