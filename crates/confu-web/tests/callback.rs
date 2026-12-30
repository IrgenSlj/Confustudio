//! The audio callback never allocates or frees (B1). A browser gives it
//! about 3 ms, and a call to the allocator has no time limit. Its own
//! binary, and it counts only on the thread and between the calls it marks,
//! so nothing beside it is counted.

#![allow(unsafe_code, reason = "a counting allocator and the C ABI")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use confu_engine::protocol::Encoder;
use confu_web::{
    Web, confu_apply, confu_callback, confu_create, confu_destroy, confu_input, confu_load,
    confu_midi, confu_output, confu_process, confu_stage, confu_status, confu_timed,
};

struct Counting;

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

fn record() {
    // `try_with`: the allocator also runs while a thread ends.
    let _ = INSIDE.try_with(|inside| {
        if inside.get() {
            let _ = CALLS.try_with(|calls| calls.set(calls.get() + 1));
        }
    });
}

// SAFETY: forwards to the system allocator unchanged; the count is in
// thread-locals that never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        // SAFETY: the caller's contract, passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record();
        // SAFETY: the caller's contract, passed on.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record();
        // SAFETY: the caller's contract, passed on.
        unsafe { System.realloc(p, layout, size) }
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        record();
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(p, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const RATE: f32 = 48_000.0;
const BLOCK: u32 = 128;
/// 1.6 seconds: the beat's every module sounds. Under Miri, which takes
/// seconds for each block, enough for one of every call and record.
const BLOCKS: usize = if cfg!(miri) { 24 } else { 600 };
const TURN: usize = BLOCKS / 3;
/// These blocks run late, so the engine asks the page to ease off.
const LATE: core::ops::Range<usize> = BLOCKS * 5 / 12..BLOCKS * 2 / 3;
const STOP: usize = BLOCKS * 5 / 6;
/// The worklet reports 30 times a second.
const STATUS_EVERY: usize = 12;
/// Sequencers, drums, two synths, the mixer, delay, reverb and master.
const BEAT: &str = include_str!("../../../examples/beat.json");

/// One callback in the worklet's order (`worklet.js`, `process`), and the
/// block's largest sample.
///
/// # Safety
/// `web` is a live engine with room for `edits` in its input.
unsafe fn callback(web: *mut Web, edits: &[u8], status: bool, seconds: f32) -> f32 {
    let len = edits.len() as u32;
    // SAFETY: the caller's contract; each output holds `BLOCK` samples.
    unsafe {
        if status {
            assert!(!confu_status(web).is_null());
        }
        assert_eq!(confu_stage(web), 0);
        if len > 0 {
            core::ptr::copy_nonoverlapping(edits.as_ptr(), confu_input(web, len), edits.len());
            assert_eq!(confu_apply(web, len), len);
        }
        assert_eq!(confu_process(web, BLOCK), BLOCK);
        confu_timed(web, seconds);
        assert!(!confu_midi(web).is_null());
        let peak = (0..2)
            .flat_map(|c| core::slice::from_raw_parts(confu_output(web, c), BLOCK as usize))
            .fold(0.0, |peak: f32, x| peak.max(x.abs()));
        confu_callback(web, BLOCK, seconds);
        peak
    }
}

#[test]
fn the_callback_never_allocates_or_frees() {
    let web = confu_create(RATE, BLOCK);
    let len = u32::try_from(BEAT.len()).unwrap();
    // SAFETY: a live engine; the input has room for `len` bytes.
    unsafe {
        core::ptr::copy_nonoverlapping(BEAT.as_ptr(), confu_input(web, len), BEAT.len());
        assert_eq!(confu_load(web, len), 0);
        while confu_stage(web) == 1 {}
        // Frees the graph the load replaced.
        assert_eq!(confu_stage(web), 0);
    }

    // Encoded before the count starts, as the page does.
    let play = Encoder::default().midi_clock(0, true).play().bytes.clone();
    let turn = Encoder::default()
        .set_param(8, 0, -6.0)
        .note(6, true, 0.0, 1.0)
        .bytes
        .clone();
    let stop = Encoder::default().stop().bytes.clone();

    let period = BLOCK as f32 / RATE;
    let mut loudest = 0.0_f32;
    INSIDE.set(true);
    for block in 0..BLOCKS {
        let edits: &[u8] = match block {
            0 => &play,
            TURN => &turn,
            STOP => &stop,
            _ => &[],
        };
        let seconds = period * if LATE.contains(&block) { 1.5 } else { 0.2 };
        // SAFETY: a live engine; its input held the patch, longer than any edit.
        let peak = unsafe { callback(web, edits, block % STATUS_EVERY == 0, seconds) };
        loudest = loudest.max(peak);
    }
    INSIDE.set(false);

    assert!(loudest > 0.1, "the beat plays: {loudest}");
    assert_eq!(CALLS.get(), 0, "calls to the allocator in the callback");

    // SAFETY: from `confu_create`, not used again.
    unsafe { confu_destroy(web) };
}
