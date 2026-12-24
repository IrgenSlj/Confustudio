//! Shared by the render test binaries. Each one gets the heap-guarded
//! allocator, so any test that runs the engine fails if `Engine::process` or
//! `protocol::apply` allocates or frees (B1).

#![allow(dead_code, reason = "each test binary uses a part")]
#![allow(unsafe_code, reason = "a counting system allocator")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use confu_assets::Sample;
use confu_engine::{Engine, Patch};
use confu_sdk::{Module, ModuleDescriptor};

struct Guarded;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

fn record() {
    confu_engine::heap_guard::note();
    // `try_with` because the allocator can run during thread teardown.
    let _ = COUNTING.try_with(|on| {
        if on.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

// SAFETY: every method forwards to `System` unchanged; recording only touches
// const-initialized thread-locals, which never allocate.
unsafe impl GlobalAlloc for Guarded {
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
        record();
        // SAFETY: caller upholds `GlobalAlloc::dealloc`'s contract.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Guarded = Guarded;

/// Runs `f` and returns how many allocations and frees it made on this
/// thread.
pub fn heap_calls_in(f: impl FnOnce()) -> usize {
    COUNT.with(|c| c.set(0));
    COUNTING.with(|on| on.set(true));
    f();
    COUNTING.with(|on| on.set(false));
    COUNT.with(Cell::get)
}

/// Gives a module that plays recordings `sample`, over all the keys.
pub fn bind(module: &mut dyn Module, sample: Arc<Sample>) {
    if matches!(module.descriptor().id, "confu.sampler" | "confu.deck") {
        assert!(module.write_data(0, &[0.0; 16]));
        module.bind_sample(&[0; 32], sample);
    }
}

/// One instrument alone, named by its module, with a recording to play if it
/// plays any; none when it is no instrument with these ports.
pub fn alone(d: &ModuleDescriptor, block: usize) -> Option<Engine> {
    let ports: Vec<String> = d.outputs.iter().map(|p| format!("{:?}", p.id)).collect();
    let sampler = d.id == "confu.sampler";
    let data = if sampler {
        r#", "data": [[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]]"#
    } else {
        ""
    };
    let json = format!(
        r#"{{"modules": [{{"slot": 0, "type": "{}"{data}}}], "output": [0, {}]}}"#,
        d.id,
        ports.join(", ")
    );
    let patch = Patch::from_json(&json, &confu_modules::MODULES).ok()?;
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, block, &patch);
    if sampler {
        let mut second = b"CFP1".to_vec();
        for word in [48_000_u32, 1, 48_000] {
            second.extend(word.to_le_bytes());
        }
        second.extend([0.1_f32.to_le_bytes(); 48_000].concat());
        assert!(engine.install_sample([0; 32], Sample::from_canonical(&second).unwrap()));
    }
    Some(engine)
}

pub fn bind_test_sample(module: &mut dyn Module) {
    const FRAMES: u32 = 4096;
    let mut asset = b"CFP1".to_vec();
    for word in [44_100, 2, FRAMES] {
        asset.extend(word.to_le_bytes());
    }
    for cycles in [12.0, 20.0] {
        for frame in 0..FRAMES {
            let time = frame as f32 / (FRAMES - 1) as f32;
            let x = if frame + 1 == FRAMES {
                0.0
            } else {
                0.3 * (time * cycles * std::f32::consts::TAU).sin()
            };
            asset.extend(x.to_le_bytes());
        }
    }
    let sample = Sample::from_canonical(&asset).unwrap();
    bind(module, Arc::new(sample));
}

/// Runs `f` on every item, spread over the cores, and returns the answers in
/// the items' order. A test over a long list ends sooner for it.
pub fn on_every_core<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        while let Some((k, item)) = {
            let k = next.fetch_add(1, Ordering::Relaxed);
            items.get(k).map(|item| (k, item))
        } {
            done.push((k, f(item)));
        }
        done
    };
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..cores.min(items.len()))
            .map(|_| scope.spawn(work))
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    done.sort_by_key(|(k, _)| *k);
    done.into_iter().map(|(_, answer)| answer).collect()
}
