//! A bound on the memory of the one process that needs it: the painter ([`super::painter`]). Everything Rust allocates
//! goes through here, on every system alike; Glut itself sets no bound, and there it costs a look at one number.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

use super::painter::{TOO_MUCH, leave};

/// The most bytes held at once; none for a process without a bound.
static MOST: AtomicIsize = AtomicIsize::new(isize::MAX);
/// What is held since the bound was set: below none where something older was given back.
static HELD: AtomicIsize = AtomicIsize::new(0);

/// The system's allocator, which a painter leaves at its bound.
pub struct Bounded;

/// From now on this process ends with [`TOO_MUCH`] as soon as it holds more than `bytes` more than it does now.
pub fn hold_at_most(bytes: usize) {
    MOST.store(isize::try_from(bytes).unwrap_or(isize::MAX), Relaxed);
}

fn take(bytes: usize) {
    let most = MOST.load(Relaxed);
    if most == isize::MAX {
        return;
    }
    // No layout is larger than `isize::MAX`; added to what is held it may be.
    let bytes = bytes.cast_signed();
    if HELD.fetch_add(bytes, Relaxed).saturating_add(bytes) > most {
        // What ends the process may allocate itself.
        MOST.store(isize::MAX, Relaxed);
        leave(TOO_MUCH);
    }
}

fn give(bytes: usize) {
    if MOST.load(Relaxed) != isize::MAX {
        HELD.fetch_sub(bytes.cast_signed(), Relaxed);
    }
}

// SAFETY: every call goes on to the system's allocator with what it was given; beside it only numbers are counted,
// which allocates nothing.
unsafe impl GlobalAlloc for Bounded {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        take(layout.size());
        // SAFETY: as the caller promises.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        take(layout.size());
        // SAFETY: as the caller promises.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        take(size);
        give(layout.size());
        // SAFETY: as the caller promises.
        unsafe { System.realloc(at, layout, size) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        give(layout.size());
        // SAFETY: as the caller promises.
        unsafe { System.dealloc(at, layout) }
    }
}
