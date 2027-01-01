//! Where memory comes from. A question over a whole repository needs large tables for a moment. Those come from the
//! system, which takes them back the moment they are freed. Everything small comes from an allocator that is quicker,
//! but keeps freed memory with the thread that freed it.

use std::alloc::{GlobalAlloc, Layout, System};

use mimalloc::MiMalloc;

pub struct Memory;

/// From this size on a block is worth a call to the system.
const LARGE: usize = 128 << 10;

fn is_large(size: usize) -> bool {
    size >= LARGE
}

// SAFETY: every call is handed on unchanged to one of two allocators. Which one follows from the size alone, and a
// block's size is given again when it is freed or resized, so it always goes back to where it came from.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { if is_large(layout.size()) { System.alloc(layout) } else { MiMalloc.alloc(layout) } }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { if is_large(layout.size()) { System.alloc_zeroed(layout) } else { MiMalloc.alloc_zeroed(layout) } }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        unsafe { if is_large(layout.size()) { System.dealloc(block, layout) } else { MiMalloc.dealloc(block, layout) } }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        unsafe {
            match (is_large(layout.size()), is_large(size)) {
                (true, true) => System.realloc(block, layout, size),
                (false, false) => MiMalloc.realloc(block, layout, size),
                _ => {
                    let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
                    if !new.is_null() {
                        std::ptr::copy_nonoverlapping(block, new, layout.size().min(size));
                        self.dealloc(block, layout);
                    }
                    new
                }
            }
        }
    }
}

/// Called before anything else. The C library of most Linux systems raises the size from which it asks the system for a
/// block by itself, with every large one that is freed. From then on, freed tables would stay with the program.
#[allow(unsafe_code)]
pub fn settle() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: the call sets a number of the allocator; no other thread runs yet.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, LARGE as libc::c_int);
    }
}

/// The most memory this program has had at once, as the system counted it.
#[allow(unsafe_code)]
pub fn peak() -> u64 {
    // What the allocator asks for on Linux can't fall below the peak of the program that started this one
    #[cfg(target_os = "linux")]
    if let Some(kilobytes) =
        std::fs::read_to_string("/proc/self/status").ok().and_then(|about| about.lines().find_map(|l| l.strip_prefix("VmHWM:"))?.trim().trim_end_matches(" kB").parse::<u64>().ok())
    {
        return kilobytes << 10;
    }
    let (nothing, mut peak) = (std::ptr::null_mut(), 0);
    // SAFETY: the call writes to the one place it is given; it leaves out what has none.
    unsafe { libmimalloc_sys::mi_process_info(nothing, nothing, nothing, nothing, &mut peak, nothing, nothing, nothing) };
    peak as u64
}

/// Hands back what the small blocks left behind. Freed memory stays with its thread until that is told to return it.
#[allow(unsafe_code)]
pub fn hand_back() {
    // SAFETY: the call only asks the allocator to tidy up; it takes no pointers and may be made at any time.
    let tidy = || unsafe { libmimalloc_sys::mi_collect(true) };
    rayon::broadcast(|_| tidy());
    tidy();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: as above, for what C libraries and blocks the system couldn't map have left.
    unsafe {
        libc::malloc_trim(0);
    }
}
