//! The engine's WASM interface for the AudioWorklet.
//!
//! Plain `extern "C"` exports and no `wasm-bindgen`: its JS glue needs
//! `TextDecoder`, which the AudioWorklet global scope does not reliably
//! provide. CI asserts that the built module has zero imports.
//!
//! Lifecycle, from the worklet:
//!
//! ```text
//! const e = confu_create(sampleRate, 128);
//! const out = new Float32Array(memory.buffer, confu_output_ptr(e), 128);
//! // each render quantum:
//! confu_process(e, 128);   // `out` now holds the block
//! ```
//!
//! Memory never grows after `confu_create`, so the view stays valid. (M2
//! replaces the default allocator with a fixed arena to guarantee this.)

use confu_engine::Engine;

/// Largest block a host may request.
pub const MAX_BLOCK_LIMIT: usize = 4096;

/// An engine plus the output buffer the worklet reads from.
pub struct WebEngine {
    engine: Engine,
    output: Vec<f32>,
}

/// Creates an engine. `max_block` is clamped to `1..=4096`.
#[unsafe(no_mangle)]
pub extern "C" fn confu_create(sample_rate: f32, max_block: u32) -> *mut WebEngine {
    let max_block = (max_block as usize).clamp(1, MAX_BLOCK_LIMIT);
    Box::into_raw(Box::new(WebEngine {
        engine: Engine::new(sample_rate, max_block),
        output: vec![0.0; max_block],
    }))
}

/// Address of the output buffer inside WASM memory.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_output_ptr(engine: *mut WebEngine) -> *mut f32 {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    match unsafe { engine.as_mut() } {
        Some(e) => e.output.as_mut_ptr(),
        None => std::ptr::null_mut(),
    }
}

/// Renders `frames` (clamped to the output buffer) and returns how many were
/// written.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_process(engine: *mut WebEngine, frames: u32) -> u32 {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 0;
    };
    let n = (frames as usize).min(e.output.len());
    e.engine.process(&mut e.output[..n]);
    n as u32
}

/// Sets a param by index. Returns 1 on success, 0 for an unknown index.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_set_param(engine: *mut WebEngine, index: u32, value: f32) -> u32 {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    match unsafe { engine.as_mut() } {
        Some(e) => u32::from(e.engine.set_param(index as usize, value)),
        None => 0,
    }
}

/// Clears engine state and jumps to the current params without smoothing.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_reset(engine: *mut WebEngine) {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    if let Some(e) = unsafe { engine.as_mut() } {
        e.engine.reset();
    }
}

/// Destroys an engine. Null is ignored.
///
/// # Safety
/// `engine` must come from [`confu_create`] and must not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_destroy(engine: *mut WebEngine) {
    if !engine.is_null() {
        // SAFETY: the caller guarantees `engine` came from `Box::into_raw`
        // in `confu_create` and is not used again.
        drop(unsafe { Box::from_raw(engine) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_render_through_the_c_interface() {
        let e = confu_create(48_000.0, 128);
        // SAFETY: `e` is live until `confu_destroy` below.
        unsafe {
            assert_eq!(confu_process(e, 128), 128);
            let out = std::slice::from_raw_parts(confu_output_ptr(e), 128);
            assert!(out.iter().any(|s| *s != 0.0));
            assert_eq!(confu_set_param(e, 0, 440.0), 1);
            assert_eq!(confu_set_param(e, 99, 1.0), 0);
            assert_eq!(confu_process(e, 10_000), 128, "clamped to the buffer");
            confu_destroy(e);
        }
    }

    #[test]
    fn null_handles_are_harmless() {
        let null = std::ptr::null_mut();
        // SAFETY: every export checks for null before dereferencing.
        unsafe {
            assert_eq!(confu_process(null, 128), 0);
            assert!(confu_output_ptr(null).is_null());
            assert_eq!(confu_set_param(null, 0, 1.0), 0);
            confu_reset(null);
            confu_destroy(null);
        }
    }
}
