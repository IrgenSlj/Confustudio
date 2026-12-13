//! What a load leaves in memory (F4): the graph an install replaced goes
//! on the next block, so two graphs at most share the memory a browser
//! gives the engine. Its own binary: the count is of every allocation.

#![allow(unsafe_code, reason = "a counting allocator and the C ABI")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use confu_web::{Web, confu_create, confu_destroy, confu_input, confu_load, confu_stage};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            LIVE.fetch_add(layout.size(), Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(p, layout) };
        LIVE.fetch_sub(layout.size(), Relaxed);
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const BEAT: &str = include_str!("../../../examples/beat.json");

/// Loads the beat afresh and builds it, without rendering: the engine
/// frees nothing in `process`.
fn load(web: *mut Web) {
    let len = u32::try_from(BEAT.len()).unwrap();
    // SAFETY: a live engine; the input has room for `len` bytes.
    unsafe {
        core::ptr::copy_nonoverlapping(BEAT.as_ptr(), confu_input(web, len), BEAT.len());
        assert_eq!(confu_load(web, len), 0);
        while confu_stage(web) == 1 {}
    }
}

#[test]
fn the_graph_a_load_replaced_is_freed_on_the_next_block() {
    let web = confu_create(48_000.0, 128);
    let empty = LIVE.load(Relaxed);
    load(web);
    let graph = LIVE.load(Relaxed) - empty;
    // Its delay lines alone hold seconds of audio.
    assert!(graph > 1 << 20, "{graph} bytes");

    load(web);
    let replaced = LIVE.load(Relaxed) - empty;
    assert!(
        replaced > graph * 3 / 2,
        "both in memory: {replaced} of {graph}"
    );
    // SAFETY: a live engine.
    assert_eq!(unsafe { confu_stage(web) }, 0);
    let after = LIVE.load(Relaxed) - empty;
    assert!(after <= graph + (graph >> 6), "{after} of {graph}");

    // SAFETY: from `confu_create`, not used again.
    unsafe { confu_destroy(web) };
}
