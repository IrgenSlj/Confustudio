//! Realtime safety: `process` must never allocate.
//!
//! A counting global allocator records allocations made by the current thread
//! while counting is switched on. Other tests in this binary run on other
//! threads and are not counted.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use confu_engine::{DEFAULT_MAX_BLOCK, Engine};
use confu_sdk::PrepareContext;

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

fn record() {
    // `try_with` because the allocator can run during thread teardown.
    let _ = COUNTING.try_with(|on| {
        if on.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

// SAFETY: every method forwards to `System` unchanged; counting only touches
// const-initialized thread-locals, which never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        // SAFETY: caller upholds `GlobalAlloc::alloc`'s contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record();
        // SAFETY: caller upholds `GlobalAlloc::alloc_zeroed`'s contract.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record();
        // SAFETY: caller upholds `GlobalAlloc::realloc`'s contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: caller upholds `GlobalAlloc::dealloc`'s contract.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Runs `f` and returns how many allocations it made on this thread.
fn allocations_in(f: impl FnOnce()) -> usize {
    COUNT.with(|c| c.set(0));
    COUNTING.with(|on| on.set(true));
    f();
    COUNTING.with(|on| on.set(false));
    COUNT.with(Cell::get)
}

#[test]
fn the_counter_catches_allocations() {
    // Guards the guard: if counting silently broke, the tests below would
    // pass vacuously.
    let count = allocations_in(|| {
        std::hint::black_box(vec![0u8; 64]);
    });
    assert!(count >= 1);
}

#[test]
fn engine_process_never_allocates() {
    let mut engine = Engine::new(48_000.0, DEFAULT_MAX_BLOCK);
    let mut out = vec![0.0; 48_000];
    let count = allocations_in(|| {
        engine.process(&mut out);
        engine.set_param_by_id("freq", 880.0);
        engine.process(&mut out);
    });
    assert_eq!(count, 0, "Engine::process allocated {count} times");
}

#[test]
fn every_module_processes_without_allocating() {
    for descriptor in confu_modules::REGISTRY {
        let mut module = confu_modules::create(descriptor.id).unwrap();
        module.prepare(&PrepareContext {
            sample_rate: 48_000.0,
            max_block: DEFAULT_MAX_BLOCK,
        });
        let params: Vec<f32> = descriptor.params.iter().map(|p| p.default).collect();
        module.reset(&params);

        let mut outputs_storage: Vec<Vec<f32>> = descriptor
            .outputs
            .iter()
            .map(|_| vec![0.0; DEFAULT_MAX_BLOCK])
            .collect();
        let silence = vec![0.0; DEFAULT_MAX_BLOCK];
        let inputs: Vec<&[f32]> = descriptor.inputs.iter().map(|_| &silence[..]).collect();
        let mut outputs: Vec<&mut [f32]> = outputs_storage.iter_mut().map(|b| &mut b[..]).collect();

        let count = allocations_in(|| {
            for _ in 0..375 {
                let mut ctx = confu_sdk::ProcessContext {
                    frames: DEFAULT_MAX_BLOCK,
                    params: &params,
                    events: &[],
                    inputs: &inputs,
                    outputs: &mut outputs,
                };
                module.process(&mut ctx);
            }
        });
        assert_eq!(count, 0, "{} allocated {count} times", descriptor.id);
    }
}
