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
//! const p = confu_buffer(e, bytes.length);       // write patch JSON at p
//! confu_load_patch(e, bytes.length);              // 0 = ok
//! // each render quantum:
//! //   write pending control records at confu_buffer(e, n), then
//! confu_apply(e, n);
//! confu_process(e, 128);
//! //   read 128 floats at confu_output_ptr(e, 0) and (e, 1)
//! ```
//!
//! Views on `memory.buffer` must be re-created whenever its byte length
//! changes: loading a patch allocates and may grow memory.

use confu_engine::{Engine, Patch, protocol};

mod display;

/// Largest block a host may request.
pub const MAX_BLOCK_LIMIT: usize = 4096;

/// Maximum oscilloscope points returned for one output tap.
pub const SCOPE_POINTS: usize = 32;

/// An engine plus the buffers the worklet reads and writes.
pub struct WebEngine {
    engine: Engine,
    left: Vec<f32>,
    right: Vec<f32>,
    /// Host → engine bytes: patch JSON or control records.
    input: Vec<u8>,
    /// The last load error, UTF-8.
    error: Vec<u8>,
    signal: [f32; 1 + SCOPE_POINTS],
    display: display::Display,
    display_due: bool,
    /// Count, then a module's telemetry values.
    readout: [f32; 1 + READOUT],
    /// Count, then `[param, value]` pairs of a slot's modulated params.
    modulated: [f32; 1 + 2 * MODULATED],
    last_frames: usize,
    sample_upload: Option<(confu_assets::Key, confu_assets::SampleBuilder)>,
    /// `[frames back, pattern, step, pitch, velocity]` per note repeat hit.
    hits: [f64; 5 * HITS],
}

/// Most note repeat hits returned per call.
const HITS: usize = 64;

/// Most telemetry values a module reports.
const READOUT: usize = 8;

/// Most modulated params reported per slot.
const MODULATED: usize = 8;

/// Creates an engine with no patch. `max_block` is clamped to `1..=4096`.
#[unsafe(no_mangle)]
pub extern "C" fn confu_create(sample_rate: f32, max_block: u32) -> *mut WebEngine {
    let max_block = (max_block as usize).clamp(1, MAX_BLOCK_LIMIT);
    Box::into_raw(Box::new(WebEngine {
        engine: Engine::new(sample_rate, max_block),
        left: vec![0.0; max_block],
        right: vec![0.0; max_block],
        input: Vec::with_capacity(64 * 1024),
        error: Vec::new(),
        signal: [0.0; 1 + SCOPE_POINTS],
        display: display::Display::new(sample_rate),
        display_due: false,
        readout: [0.0; 1 + READOUT],
        modulated: [0.0; 1 + 2 * MODULATED],
        last_frames: 0,
        sample_upload: None,
        hits: [0.0; 5 * HITS],
    }))
}

/// Resizes the input buffer to `len` bytes and returns its address. Grows
/// (allocates) only if `len` exceeds every earlier request.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_buffer(engine: *mut WebEngine, len: u32) -> *mut u8 {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    match unsafe { engine.as_mut() } {
        Some(e) => {
            e.input.resize(len as usize, 0);
            e.input.as_mut_ptr()
        }
        None => std::ptr::null_mut(),
    }
}

/// Loads the patch JSON in the first `len` bytes of the input buffer and
/// stops the transport. Returns 0 on success; otherwise the error message is
/// at [`confu_error_ptr`] for [`confu_error_len`] bytes. Allocates.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_load_patch(engine: *mut WebEngine, len: u32) -> u32 {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 1;
    };
    let result = read_json_patch(e, len);
    accept_patch(
        e,
        result.map(|patch| {
            let live = patch.carry.is_some();
            (patch, live)
        }),
        |engine, patch| engine.load(&patch),
    )
}

/// Converts patch JSON in the input buffer to an ephemeral prepared graph.
/// On success the same buffer holds the output and the return value is its
/// length. A return value of zero indicates a diagnostic in the error buffer.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_compile_patch(engine: *mut WebEngine, len: u32) -> u32 {
    // SAFETY: the caller guarantees the engine is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 0;
    };
    match read_json_patch(e, len).and_then(|patch| patch.to_prepared().map_err(str::to_owned)) {
        Ok(prepared) => {
            e.input = prepared;
            e.error.clear();
            e.input.len() as u32
        }
        Err(message) => {
            e.error = message.into_bytes();
            0
        }
    }
}

/// Validates and loads the prepared graph in the input buffer. Same return
/// and transport behavior as [`confu_load_patch`].
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_load_prepared(engine: *mut WebEngine, len: u32) -> u32 {
    // SAFETY: the caller guarantees the engine is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 1;
    };
    let result = e
        .input
        .get(..len as usize)
        .ok_or("short prepared graph")
        .and_then(Patch::from_prepared)
        .map_err(str::to_owned);
    accept_patch(
        e,
        result.map(|prepared| {
            let live = prepared.is_live();
            (prepared, live)
        }),
        Engine::load_prepared,
    )
}

fn read_json_patch(e: &WebEngine, len: u32) -> Result<Patch, String> {
    let bytes = e.input.get(..len as usize).ok_or("short patch")?;
    std::str::from_utf8(bytes)
        .map_err(|_| "patch is not UTF-8".to_owned())
        .and_then(Patch::from_json)
}

fn accept_patch<T>(
    e: &mut WebEngine,
    result: Result<(T, bool), String>,
    load: impl FnOnce(&mut Engine, T),
) -> u32 {
    match result {
        Ok((patch, live)) => {
            load(&mut e.engine, patch);
            if !live {
                e.display.clear();
            }
            e.display_due = false;
            e.last_frames = 0;
            e.sample_upload = None;
            e.error.clear();
            0
        }
        Err(message) => {
            e.error = message.into_bytes();
            1
        }
    }
}

/// Sample upload: input is 32 digest bytes and a 16-byte canonical header.
/// Returns 0 to begin, 2 if already resident, and 1 on error.
///
/// # Safety
/// `engine` must be a live engine with exclusive access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_sample_begin(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees exclusive access.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 1;
    };
    e.sample_upload = None;
    let Some((key, header)) = e.input.split_first_chunk::<32>() else {
        return 1;
    };
    let Ok(meta) = confu_assets::Header::parse(header) else {
        return 1;
    };
    if e.engine.has_sample(key) {
        return 2;
    }
    if !e.engine.can_install_sample(meta.pcm_bytes()) {
        return 1;
    }
    let Ok(builder) = confu_assets::SampleBuilder::new(header) else {
        return 1;
    };
    e.sample_upload = Some((*key, builder));
    0
}

/// Append at most 32 KiB of canonical sample values from the input buffer.
///
/// # Safety
/// `engine` must be a live engine with exclusive access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_sample_append(engine: *mut WebEngine, len: u32) -> u32 {
    // SAFETY: the caller guarantees exclusive access.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 1;
    };
    let result = e
        .input
        .get(..len as usize)
        .filter(|b| b.len() <= 32768)
        .zip(e.sample_upload.as_mut())
        .is_some_and(|(bytes, (_, builder))| builder.append(bytes).is_ok());
    if !result {
        e.sample_upload = None;
    }
    u32::from(!result)
}

/// Publish the sample only when the full declared payload has been validated.
///
/// # Safety
/// `engine` must be a live engine with exclusive access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_sample_commit(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees exclusive access.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 1;
    };
    let success = e
        .sample_upload
        .take()
        .and_then(|(key, builder)| builder.finish().ok().map(|sample| (key, sample)))
        .is_some_and(|(key, sample)| e.engine.install_sample(key, sample));
    u32::from(!success)
}

/// Address of the last error message.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_error_ptr(engine: *mut WebEngine) -> *const u8 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(std::ptr::null(), |e| e.error.as_ptr())
}

/// Length of the last error message in bytes.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_error_len(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0, |e| e.error.len() as u32)
}

/// Applies the control records in the first `len` bytes of the input buffer
/// (see `confu_engine::protocol`). Returns how many were applied, or
/// `u32::MAX` if the batch was malformed. A rejected batch changes no state.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_apply(engine: *mut WebEngine, len: u32) -> u32 {
    // SAFETY: the caller guarantees the engine is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return u32::MAX;
    };
    let Some(bytes) = e.input.get(..len as usize) else {
        return u32::MAX;
    };
    if protocol::decode(bytes).any(|record| record.is_err()) {
        return u32::MAX;
    }
    protocol::apply(&mut e.engine, bytes).map_or(u32::MAX, |count| count as u32)
}

/// Address of an output channel (0 left, 1 right) inside WASM memory.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_output_ptr(engine: *mut WebEngine, channel: u32) -> *mut f32 {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    match unsafe { engine.as_mut() } {
        Some(e) if channel == 0 => e.left.as_mut_ptr(),
        Some(e) => e.right.as_mut_ptr(),
        None => std::ptr::null_mut(),
    }
}

/// The metronome click for the last [`confu_process`] call, aligned with
/// its output. The host adds it to what the player hears only.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_click_ptr(engine: *mut WebEngine) -> *const f32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(std::ptr::null(), |e| e.engine.click_buffer().as_ptr())
}

/// `1` while a count-in runs.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_counting_in(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0, |e| u32::from(e.engine.counting_in()))
}

/// Silences everything at once: voices, tails, delay lines and held
/// repeats (the second press of Stop). The worklet fades the output first.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_reset(engine: *mut WebEngine) {
    // SAFETY: the caller guarantees `engine` is live.
    if let Some(e) = unsafe { engine.as_mut() } {
        e.engine.reset();
    }
}

/// Renders `frames` (clamped to the output buffers) and returns how many
/// were written.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_process(engine: *mut WebEngine, frames: u32) -> u32 {
    // SAFETY: the caller guarantees `engine` is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return 0;
    };
    let n = (frames as usize).min(e.left.len());
    e.engine.process(&mut e.left[..n], &mut e.right[..n]);
    e.last_frames = n;
    e.display_due = e.display.tick(&e.engine, &e.left[..n], &e.right[..n]);
    n as u32
}

/// The playhead in ticks (960 per quarter note).
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_position(engine: *mut WebEngine) -> f64 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0.0, |e| e.engine.position())
}

/// 1 while the transport plays.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_playing(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0, |e| u32::from(e.engine.playing()))
}

/// First bar offset in the last block, -1 between bars, or -2 when stopped.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_capture_clock(engine: *mut WebEngine) -> i32 {
    // SAFETY: the caller guarantees `engine` is live.
    let Some(e) = (unsafe { engine.as_ref() }).filter(|e| e.engine.playing()) else {
        return -2;
    };
    e.engine
        .last_bar_offset(e.last_frames)
        .map_or(-1, |offset| offset as i32)
}

/// Returns the recording destination as pattern * 256 + step, or -1
/// outside the sequencer's current rendered history. The latest rendered
/// sample is one frame back from the exclusive end of the last block.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_record_target(
    engine: *mut WebEngine,
    slot: u32,
    frames_back: u32,
) -> i32 {
    // SAFETY: the caller guarantees the engine is live.
    let Some(e) = (unsafe { engine.as_ref() }).filter(|e| e.last_frames > 0) else {
        return -1;
    };
    if frames_back == 0 {
        return -1;
    }
    e.engine
        .frame()
        .checked_sub(u64::from(frames_back))
        .and_then(|frame| e.engine.record_target(slot as usize, frame))
        .map_or(-1, |(pattern, step)| {
            i32::from(pattern) * 256 + i32::from(step)
        })
}

/// The notes `slot`'s note repeat played after the frame `since_back`
/// frames before the rendered end, placed on sequencer `seq`'s steps (see
/// `Engine::repeat_hits`). Fills the buffer at [`confu_hits_ptr`] with
/// `[frames back, pattern, step, pitch, velocity]` per hit, oldest first,
/// and returns the count.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_repeat_hits(
    engine: *mut WebEngine,
    slot: u32,
    seq: u32,
    since_back: f64,
) -> u32 {
    // SAFETY: the caller guarantees the engine is live.
    let Some(e) = (unsafe { engine.as_mut() }).filter(|e| e.last_frames > 0) else {
        return 0;
    };
    let end = e.engine.frame();
    let since = end.saturating_sub(since_back.max(0.0) as u64);
    let mut found = [confu_engine::RecordedHit::default(); HITS];
    let n = e
        .engine
        .repeat_hits(slot as usize, seq as usize, since, &mut found);
    for (out, hit) in e.hits.chunks_exact_mut(5).zip(&found[..n]) {
        out.copy_from_slice(&[
            (end - hit.hit.frame) as f64,
            f64::from(hit.pattern),
            f64::from(hit.step),
            f64::from(hit.hit.pitch),
            f64::from(hit.hit.velocity),
        ]);
    }
    n as u32
}

/// The buffer [`confu_repeat_hits`] fills.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_hits_ptr(engine: *mut WebEngine) -> *const f64 {
    // SAFETY: the caller guarantees the engine is live.
    unsafe { engine.as_ref() }.map_or(core::ptr::null(), |e| e.hits.as_ptr())
}

/// Times the guard has silenced a slot (wrapping; see `Engine::trips`).
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_trips(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0, |e| e.engine.trips())
}

/// The params a fault on `slot` restores (see `Engine::clean_params`):
/// `confu_clean_count` f32 values at the returned address.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_clean_params(engine: *mut WebEngine, slot: u32) -> *const f32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(core::ptr::null(), |e| {
        e.engine.clean_params(slot as usize).as_ptr()
    })
}

/// Number of values `confu_clean_params` returns for `slot`.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_clean_count(engine: *mut WebEngine, slot: u32) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0, |e| e.engine.clean_params(slot as usize).len() as u32)
}

/// Slot positions in the loaded patch.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_slot_count(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0, |e| e.engine.slot_count() as u32)
}

/// 1 if the guard silenced `slot` since the last call, then clears it (see
/// `Engine::take_trip`).
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_take_trip(engine: *mut WebEngine, slot: u32) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_mut() }.map_or(0, |e| u32::from(e.engine.take_trip(slot as usize)))
}

/// Events lost to full per-block queues since the engine was created
/// (releases are kept; see `Engine::dropped_events`).
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_dropped_events(engine: *mut WebEngine) -> f64 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0.0, |e| e.engine.dropped_events() as f64)
}

/// 1 if `slot` emitted a note-on during the most recent render quantum.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_emitted_note_on(engine: *mut WebEngine, slot: u32) -> u32 {
    // SAFETY: the caller guarantees `engine` is live.
    unsafe { engine.as_ref() }.map_or(0, |e| {
        u32::from(e.last_frames > 0 && e.engine.emitted_note_on(slot as usize))
    })
}

/// Assign a display tap. Flags request waveform (1), final master output (2),
/// module gain reduction (4) and spectrum (8). A slot of `u32::MAX` clears the tap.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_display_tap(
    engine: *mut WebEngine,
    index: u32,
    block: u32,
    slot: u32,
    flags: u32,
) {
    // SAFETY: the caller guarantees the engine is live and uniquely accessed.
    if let Some(e) = unsafe { engine.as_mut() } {
        e.display
            .assign(index as usize, block, slot as usize, flags);
    }
}

/// 1 when the last quantum produced a fresh 30 Hz display frame.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_display_due(engine: *mut WebEngine) -> u32 {
    // SAFETY: the caller guarantees the engine is live.
    unsafe { engine.as_ref() }.map_or(0, |e| u32::from(e.display_due))
}

/// Read the latest frame for a display tap. Contains RMS, held peak, master
/// true peak, short-term LUFS and gain reduction, then interleaved scope extrema
/// and two sets of spectrum bands (current and held). Valid until the next render.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_display_frame(engine: *mut WebEngine, index: u32) -> *const f32 {
    // SAFETY: the caller guarantees the engine is live.
    unsafe { engine.as_ref() }.map_or(core::ptr::null(), |e| e.display.read(index as usize))
}

/// Writes RMS and up to [`SCOPE_POINTS`] evenly spaced waveform points
/// from the last quantum into a reusable buffer. The buffer may be read
/// until the next call. The scope reads the first output channel so
/// opposite-polarity stereo material remains visible.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_signal(
    engine: *mut WebEngine,
    slot: u32,
    points: u32,
) -> *const f32 {
    // SAFETY: the caller guarantees the engine is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return std::ptr::null();
    };
    let slot = slot as usize;
    let points = (points as usize).min(SCOPE_POINTS);
    e.signal[..=points].fill(0.0);
    if let Some(left) = e
        .engine
        .output_buffer(slot, 0)
        .filter(|_| e.last_frames > 0)
    {
        let n = e.last_frames;
        let energy = |buffer: &[f32]| buffer[..n].iter().map(|x| x * x).sum::<f32>();
        let mean = if let Some(right) = e.engine.output_buffer(slot, 1) {
            (energy(left) + energy(right)) / (2 * n) as f32
        } else {
            energy(left) / n as f32
        };
        e.signal[0] = mean.sqrt();
        for index in 0..points {
            e.signal[index + 1] = left[index * n / points];
        }
    }
    e.signal.as_ptr()
}

/// A module's display readout (a sequencer's pattern, step and lap): the
/// count, then the values, in a reusable buffer valid until the next call.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_telemetry(engine: *mut WebEngine, slot: u32) -> *const f32 {
    // SAFETY: the caller guarantees the engine is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return std::ptr::null();
    };
    let n = e.engine.telemetry(slot as usize, &mut e.readout[1..]);
    e.readout[0] = n as f32;
    e.readout.as_ptr()
}

/// The live values of a slot's automated params, for the knobs: the pair
/// count, then `param, value` pairs, valid until the next call.
///
/// # Safety
/// `engine` must come from [`confu_create`] and not have been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn confu_modulated(engine: *mut WebEngine, slot: u32) -> *const f32 {
    // SAFETY: the caller guarantees the engine is live and uniquely accessed.
    let Some(e) = (unsafe { engine.as_mut() }) else {
        return std::ptr::null();
    };
    let mut pairs = [[0.0; 2]; MODULATED];
    let n = e.engine.modulated(slot as usize, &mut pairs);
    e.modulated[0] = n as f32;
    for (k, pair) in pairs[..n].iter().enumerate() {
        e.modulated[1 + 2 * k..3 + 2 * k].copy_from_slice(pair);
    }
    e.modulated.as_ptr()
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

    const PATCH: &str = r#"{"modules":[{"slot":0,"type":"confu.osc"}],"output":[0,"out"]}"#;

    /// Copies bytes into the engine's input buffer.
    unsafe fn put(e: *mut WebEngine, bytes: &[u8]) -> u32 {
        // SAFETY: `confu_buffer` returns a buffer of at least `bytes.len()`.
        unsafe {
            let p = confu_buffer(e, bytes.len() as u32);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        }
        bytes.len() as u32
    }

    #[test]
    fn exports_load_a_patch_and_render() {
        let e = confu_create(48_000.0, 128);
        // SAFETY: `e` is live until `confu_destroy` below.
        unsafe {
            let n = put(e, PATCH.as_bytes());
            assert_eq!(confu_load_patch(e, n), 0);
            assert_eq!(confu_process(e, 128), 128);
            let left = std::slice::from_raw_parts(confu_output_ptr(e, 0), 128);
            assert!(left.iter().any(|s| *s != 0.0));

            let mut ops = protocol::Encoder::default();
            ops.set_param(0, 0, 440.0).play();
            let n = put(e, &ops.bytes);
            assert_eq!(confu_apply(e, n), 2);
            assert_eq!(confu_playing(e), 1);
            assert_eq!(confu_process(e, 10_000), 128, "clamped to the buffer");

            let n = put(e, b"{\"modules\": 3}");
            assert_eq!(confu_load_patch(e, n), 1);
            let msg = std::slice::from_raw_parts(confu_error_ptr(e), confu_error_len(e) as usize);
            assert!(std::str::from_utf8(msg).unwrap().contains("modules"));
            confu_destroy(e);
        }
    }

    #[test]
    fn malformed_prepared_graph_keeps_the_current_position_and_transport() {
        let engine = confu_create(48_000.0, 128);
        // SAFETY: all pointers come from this live instance.
        unsafe {
            let len = confu_compile_patch(engine, put(engine, PATCH.as_bytes()));
            assert!(len > 0);
            assert_eq!(confu_load_prepared(engine, len), 0);
            let mut play = protocol::Encoder::default();
            play.play();
            assert_eq!(confu_apply(engine, put(engine, &play.bytes)), 1);
            confu_process(engine, 128);
            let position = confu_position(engine);
            assert_eq!(confu_load_prepared(engine, put(engine, b"CFP1")), 1);
            assert_eq!(confu_position(engine), position);
            assert_eq!(confu_playing(engine), 1);
            confu_process(engine, 128);
            assert!(confu_position(engine) > position);
            confu_destroy(engine);
        }
    }

    #[test]
    fn prepared_live_swap_carries_a_sounding_piano_voice_and_its_release() {
        let initial = br#"{"modules":[{"slot":0,"type":"confu.piano","params":{"bridge_coupling":0.65}}],"output":[0,"l","r"]}"#;
        let moved = br#"{"modules":[{"slot":3,"type":"confu.piano"}],"output":[3,"l","r"],"carry":[[0,3]]}"#;
        let render = |prepared: bool| {
            let engine = confu_create(48_000.0, 128);
            let mut samples = Vec::new();
            // SAFETY: all pointers come from this live instance.
            unsafe {
                assert_eq!(confu_load_patch(engine, put(engine, initial)), 0);
                let mut note = protocol::Encoder::default();
                note.note(0, true, 0.0, 0.8);
                assert_eq!(confu_apply(engine, put(engine, &note.bytes)), 1);
                for block in 0..48 {
                    if block == 8 {
                        let len = put(engine, moved);
                        if prepared {
                            let len = confu_compile_patch(engine, len);
                            assert!(len > 0);
                            assert_eq!(confu_load_prepared(engine, len), 0);
                        } else {
                            assert_eq!(confu_load_patch(engine, len), 0);
                        }
                    }
                    if block == 16 {
                        let mut release = protocol::Encoder::default();
                        release.note(3, false, 0.0, 0.0);
                        assert_eq!(confu_apply(engine, put(engine, &release.bytes)), 1);
                    }
                    confu_process(engine, 128);
                    samples.extend_from_slice(std::slice::from_raw_parts(
                        confu_output_ptr(engine, 0),
                        128,
                    ));
                }
                confu_destroy(engine);
            }
            samples
        };
        let json = render(false);
        let prepared = render(true);
        assert!(
            prepared[8 * 128..16 * 128]
                .iter()
                .any(|sample| sample.abs() > 0.01)
        );
        assert_eq!(prepared, json);
    }

    #[test]
    fn note_on_telemetry_reports_the_rendered_lane_only() {
        let patch = br#"{"tempo":187.5,"modules":[
            {"slot":0,"type":"confu.seq","data":[[0,0,1,1,0,0.5,2,2]]},
            {"slot":1,"type":"confu.seq","data":[[0,0,1,1,0,0.5,1,2]]},
            {"slot":2,"type":"confu.seq","params":{"mute":1},"data":[[0,0,1,1,0,0.5,2,2]]}
        ]}"#;
        let e = confu_create(48_000.0, 128);
        // SAFETY: `e` is live until `confu_destroy` below.
        unsafe {
            assert_eq!(confu_load_patch(e, put(e, patch)), 0);
            assert_eq!(confu_emitted_note_on(e, 0), 0);
            let mut ops = protocol::Encoder::default();
            ops.play();
            assert_eq!(confu_apply(e, put(e, &ops.bytes)), 1);
            // Step 0 emits twice with ratchet 2. At this tempo, the second is 1920 frames later.
            for block in 0..=16 {
                confu_process(e, 128);
                assert_eq!(
                    confu_emitted_note_on(e, 0),
                    u32::from(block == 0 || block == 15)
                );
                assert_eq!(confu_emitted_note_on(e, 1), 0, "fill is off");
                assert_eq!(confu_emitted_note_on(e, 2), 0, "lane is muted");
            }
            assert_eq!(confu_load_patch(e, put(e, patch)), 0);
            assert_eq!(confu_emitted_note_on(e, 0), 0);
            confu_destroy(e);
        }
    }

    #[test]
    fn null_handles_are_harmless() {
        let null = std::ptr::null_mut();
        // SAFETY: every export checks for null before dereferencing.
        unsafe {
            assert_eq!(confu_process(null, 128), 0);
            assert!(confu_output_ptr(null, 0).is_null());
            assert!(confu_buffer(null, 4).is_null());
            assert_eq!(confu_load_patch(null, 0), 1);
            assert_eq!(confu_apply(null, 0), u32::MAX);
            assert_eq!(confu_playing(null), 0);
            assert_eq!(confu_emitted_note_on(null, 0), 0);
            confu_destroy(null);
        }
    }
}
