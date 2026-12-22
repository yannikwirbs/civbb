//! The audio callback's rule (ADR 0158): rendering allocates and frees nothing, not when sources come or go either. A
//! counting global allocator, process-wide, so it has a file of its own; counts are per thread.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use civbb_audio::mixer::{Spec, mixer};

/// The system allocator, counting the current thread's calls.
struct Counting;

thread_local! {
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: forwards every call unchanged to the system allocator; the count is a const-initialised thread local, which
// never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = CALLS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: the caller upholds `alloc`'s contract, passed on as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = CALLS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: the caller upholds `dealloc`'s contract, passed on as is.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn rendering_allocates_and_frees_nothing() {
    let (mut control, mut mixer) = mixer();
    let mut out = [0.0; 960];
    for round in 0..50 {
        let sources: Vec<_> = (0..20)
            .map(|i| {
                let spec = Spec {
                    stereo: i % 2 == 0,
                    normalise: i % 3 == 0,
                    capacity: 960,
                };
                let mut s = control.add(spec, 0.5).expect("the last round's sources ended");
                s.push(&[0.3; 960]);
                s
            })
            .collect();
        let mut counted = 0;
        let mut step = || {
            let before = CALLS.get();
            mixer.render(&mut out);
            counted += CALLS.get() - before;
        };
        step();
        drop(sources);
        step();
        step();
        assert_eq!(counted, 0, "round {round}");
        assert_eq!(mixer.sources(), 0);
    }
}
