//! The heap guard (B1): the audio thread never allocates or frees.
//!
//! [`Engine::process`](crate::Engine::process) and
//! [`protocol::apply`](crate::protocol::apply) run inside a [`Scope`]. With
//! the `heap-guard` feature, a test binary's global allocator calls [`note`]
//! on every allocation and free; a scope that saw any panics as it closes,
//! naming its entry point. Without the feature a scope is empty and free.

/// Marks a stretch of audio-thread work.
pub(crate) struct Scope {
    #[cfg(feature = "heap-guard")]
    outer: Option<&'static str>,
}

#[cfg(not(feature = "heap-guard"))]
impl Scope {
    #[inline(always)]
    pub(crate) fn enter(_name: &'static str) -> Self {
        Self {}
    }
}

#[cfg(feature = "heap-guard")]
mod armed {
    use super::Scope;
    use std::cell::Cell;

    thread_local! {
        static INSIDE: Cell<Option<&'static str>> = const { Cell::new(None) };
        static SEEN: Cell<usize> = const { Cell::new(0) };
    }

    /// Records one allocation or free on this thread. Call it from a global
    /// allocator: it never allocates.
    pub fn note() {
        // `try_with`: the allocator also runs during thread teardown.
        let _ = INSIDE.try_with(|inside| {
            if inside.get().is_some() {
                let _ = SEEN.try_with(|seen| seen.set(seen.get() + 1));
            }
        });
    }

    impl Scope {
        pub(crate) fn enter(name: &'static str) -> Self {
            let outer = INSIDE.with(|inside| inside.replace(Some(name)));
            if outer.is_none() {
                SEEN.with(|seen| seen.set(0));
            }
            Self { outer }
        }
    }

    impl Drop for Scope {
        fn drop(&mut self) {
            let name = INSIDE.with(|inside| inside.replace(self.outer));
            if self.outer.is_some() || std::thread::panicking() {
                return;
            }
            let seen = SEEN.with(|seen| seen.replace(0));
            assert!(
                seen == 0,
                "{} touched the heap {seen} times on the audio thread",
                name.unwrap_or("audio work")
            );
        }
    }
}

#[cfg(feature = "heap-guard")]
pub use armed::note;
