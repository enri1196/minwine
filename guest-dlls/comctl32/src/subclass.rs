//! The window subclassing helpers (D434): SetWindowSubclass,
//! GetWindowSubclass, RemoveWindowSubclass and DefSubclassProc, ordinals
//! 410 to 413.
//!
//! As Windows documents them: a window's subclass callbacks are keyed by
//! (callback, id), each with its reference data; the newest is called
//! first, and DefSubclassProc calls the next one, the last calling the
//! window's original procedure. The helpers work only on windows of the
//! calling thread.
//!
//! A subclassed window has a header, a heap block named by its window
//! property `CC32SubclassInfo`, and comctl32's master procedure as its
//! window procedure (set with SetWindowLongPtrW, so the window is Unicode
//! while it is subclassed). The header stays at one address while the
//! window has it; its entries are a separate block that grows.
//!
//! Each message the master procedure gets opens a frame on its stack: the
//! index below which DefSubclassProc looks for the next callback. A
//! callback removed while frames are open leaves a hole that is closed
//! when the last frame ends; one added during a message is not called for
//! that message. When the last callback goes and no frame is open, the
//! original procedure is put back, unless another procedure has been set
//! over the master one since (then the master procedure stays and passes
//! messages on). After WM_NCDESTROY every callback left is dropped and the
//! header freed.

use crate::imports::{self as im, HeapBlock};
use core::sync::atomic::AtomicU64;
use guest_common::ptr;

/// The headers' lock (an SRWLOCK): GetWindowSubclass may read from any
/// thread while the owner changes the chain. Never held across a call.
static LOCK: AtomicU64 = AtomicU64::new(0);

fn locked<R>(f: impl FnOnce() -> R) -> R {
    let l = LOCK.as_ptr() as u64;
    im::RtlAcquireSRWLockExclusive(l);
    let r = f();
    im::RtlReleaseSRWLockExclusive(l);
    r
}

const GWLP_WNDPROC: i32 = -4;
const WM_NCDESTROY: u32 = 0x82;

/// `CC32SubclassInfo`, the property's name.
const PROP: [u16; 17] = [
    b'C' as u16,
    b'C' as u16,
    b'3' as u16,
    b'2' as u16,
    b'S' as u16,
    b'u' as u16,
    b'b' as u16,
    b'c' as u16,
    b'l' as u16,
    b'a' as u16,
    b's' as u16,
    b's' as u16,
    b'I' as u16,
    b'n' as u16,
    b'f' as u16,
    b'o' as u16,
    0,
];

const MAGIC: u64 = u64::from_le_bytes(*b"MWSUBCLS");

// The header's fields.
const H_MAGIC: u64 = 0;
/// The thread that owns the window (u32).
const H_THREAD: u64 = 8;
/// Entries in use, holes included (u32).
const H_COUNT: u64 = 12;
/// Entries the block holds (u32).
const H_CAPACITY: u64 = 16;
/// Open frames (u32).
const H_FRAMES: u64 = 20;
/// Holes waiting for the last frame to end (u32).
const H_HOLES: u64 = 24;
/// WM_NCDESTROY has been seen (u32).
const H_DEAD: u64 = 28;
/// The original window procedure.
const H_ORIGINAL: u64 = 32;
/// The innermost open frame's address (0: none).
const H_FRAME: u64 = 40;
/// The entries: callback, id, reference data; a callback of 0 is a hole.
const H_ENTRIES: u64 = 48;
const HEADER_SIZE: u64 = 56;
const ENTRY: u64 = 24;

fn prop() -> u64 {
    PROP.as_ptr() as u64
}

fn header(hwnd: u64) -> u64 {
    let h = im::GetPropW(hwnd, prop());
    if h != 0 && ptr::read_u64(h + H_MAGIC) == MAGIC { h } else { 0 }
}

fn count(h: u64) -> u64 {
    u64::from(ptr::read_u32(h + H_COUNT))
}

fn entry(h: u64, i: u64) -> u64 {
    ptr::read_u64(h + H_ENTRIES) + ENTRY * i
}

/// The live entry of (callback, id).
fn find(h: u64, proc: u64, id: u64) -> Option<u64> {
    (0..count(h)).map(|i| entry(h, i)).find(|&e| ptr::read_u64(e) == proc && ptr::read_u64(e + 8) == id)
}

fn master_addr() -> u64 {
    let f = master as extern "system" fn(u64, u32, u64, u64) -> u64;
    f as usize as u64
}

/// The window is one the helpers may change: it exists and the calling
/// thread owns it (Windows' documentation: the helpers do not work across
/// threads).
fn own_window(hwnd: u64) -> bool {
    im::IsWindow(hwnd) != 0 && im::GetWindowThreadProcessId(hwnd, 0) == im::GetCurrentThreadId()
}

/// A new header with the master procedure installed; 0 when that fails.
fn attach(hwnd: u64) -> u64 {
    let Some(header) = HeapBlock::new_zeroed(HEADER_SIZE) else { return 0 };
    let h = header.addr();
    ptr::write_u64(h + H_MAGIC, MAGIC);
    ptr::write_u32(h + H_THREAD, im::GetCurrentThreadId());
    if im::SetPropW(hwnd, prop(), h) == 0 {
        return 0;
    }
    ptr::set_last_error(0);
    let original = im::SetWindowLongPtrW(hwnd, GWLP_WNDPROC, master_addr());
    if original == 0 && ptr::last_error() != 0 {
        im::RemovePropW(hwnd, prop());
        return 0;
    }
    ptr::write_u64(h + H_ORIGINAL, original);
    // The window property's until `detach`.
    header.into_raw()
}

/// Drop the header: the original procedure back when the master one is
/// still the window's; otherwise (`force` aside) the header stays, empty,
/// and the master procedure passes messages on.
fn detach(hwnd: u64, h: u64, force: bool) {
    if im::GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == master_addr() {
        im::SetWindowLongPtrW(hwnd, GWLP_WNDPROC, ptr::read_u64(h + H_ORIGINAL));
    } else if !force {
        return;
    }
    im::RemovePropW(hwnd, prop());
    ptr::write_u64(h + H_MAGIC, 0);
    drop(HeapBlock::from_raw(ptr::read_u64(h + H_ENTRIES)));
    drop(HeapBlock::from_raw(h));
}

/// Close the holes (no frame is open).
fn compact(h: u64) {
    let n = count(h);
    let mut kept = 0;
    for i in 0..n {
        let e = entry(h, i);
        if ptr::read_u64(e) != 0 {
            if kept != i {
                ptr::copy(entry(h, kept), e, ENTRY);
            }
            kept += 1;
        }
    }
    ptr::write_u32(h + H_COUNT, kept as u32);
    ptr::write_u32(h + H_HOLES, 0);
}

/// Room for one more entry.
fn reserve(h: u64) -> bool {
    let (n, cap) = (count(h), u64::from(ptr::read_u32(h + H_CAPACITY)));
    if n < cap {
        return true;
    }
    let new_cap = (cap * 2).max(4);
    let Some(entries) = HeapBlock::new_zeroed(new_cap * ENTRY) else { return false };
    if let Some(old) = HeapBlock::from_raw(ptr::read_u64(h + H_ENTRIES)) {
        ptr::copy(entries.addr(), old.addr(), n * ENTRY);
    }
    // The header's until `detach`.
    ptr::write_u64(h + H_ENTRIES, entries.into_raw());
    ptr::write_u32(h + H_CAPACITY, new_cap as u32);
    true
}

/// `BOOL SetWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass,
/// DWORD_PTR dwRefData)`: installs the callback on top, or gives an
/// installed one its new reference data where it is. A NULL callback, a
/// window that does not exist or another thread's window is FALSE.
pub extern "system" fn SetWindowSubclass(hwnd: u64, proc: u64, id: u64, data: u64) -> u32 {
    if proc == 0 || !own_window(hwnd) {
        return 0;
    }
    locked(|| {
        let mut h = header(hwnd);
        if h == 0 {
            h = attach(hwnd);
            if h == 0 {
                return 0;
            }
        }
        if let Some(e) = find(h, proc, id) {
            ptr::write_u64(e + 16, data);
            return 1;
        }
        if !reserve(h) {
            if count(h) == 0 && ptr::read_u32(h + H_FRAMES) == 0 {
                detach(hwnd, h, false);
            }
            return 0;
        }
        let e = entry(h, count(h));
        ptr::write_u64(e, proc);
        ptr::write_u64(e + 8, id);
        ptr::write_u64(e + 16, data);
        ptr::write_u32(h + H_COUNT, count(h) as u32 + 1);
        1
    })
}

/// `BOOL GetWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass,
/// DWORD_PTR *pdwRefData)`: TRUE and the reference data when the callback
/// is installed; otherwise FALSE and 0 in `*pdwRefData`.
pub extern "system" fn GetWindowSubclass(hwnd: u64, proc: u64, id: u64, data_out: u64) -> u32 {
    let found = if proc != 0 && im::IsWindow(hwnd) != 0 {
        locked(|| {
            let h = header(hwnd);
            if h == 0 { None } else { find(h, proc, id).map(|e| ptr::read_u64(e + 16)) }
        })
    } else {
        None
    };
    if data_out != 0 {
        ptr::write_u64(data_out, found.unwrap_or(0));
    }
    u32::from(found.is_some())
}

/// `BOOL RemoveWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass)`:
/// TRUE when the callback was installed. During a message the callback
/// leaves a hole the frames skip; the last callback gone, the original
/// procedure comes back.
pub extern "system" fn RemoveWindowSubclass(hwnd: u64, proc: u64, id: u64) -> u32 {
    if proc == 0 || !own_window(hwnd) {
        return 0;
    }
    locked(|| {
        let h = header(hwnd);
        if h == 0 {
            return 0;
        }
        let Some(e) = find(h, proc, id) else { return 0 };
        ptr::write_u64(e, 0);
        ptr::write_u32(h + H_HOLES, ptr::read_u32(h + H_HOLES) + 1);
        if ptr::read_u32(h + H_FRAMES) == 0 {
            compact(h);
            if count(h) == 0 {
                detach(hwnd, h, false);
            }
        }
        1
    })
}

/// The next callback below the innermost frame's index, or the original
/// procedure; the frame's index is put back after the call, so a callback
/// that calls DefSubclassProc twice reaches the same next one twice.
fn call_next(h: u64, hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64 {
    let frame = ptr::read_u64(h + H_FRAME);
    let saved = ptr::read_u64(frame);
    let mut i = saved;
    while i > 0 {
        i -= 1;
        let e = entry(h, i);
        let proc = ptr::read_u64(e);
        if proc != 0 {
            let (id, data) = (ptr::read_u64(e + 8), ptr::read_u64(e + 16));
            ptr::write_u64(frame, i);
            let r = ptr::call6(proc, hwnd, u64::from(msg), wp, lp, id, data);
            ptr::write_u64(frame, saved);
            return r;
        }
    }
    ptr::write_u64(frame, 0);
    let r = im::CallWindowProcW(ptr::read_u64(h + H_ORIGINAL), hwnd, msg, wp, lp);
    ptr::write_u64(frame, saved);
    r
}

/// `LRESULT DefSubclassProc(HWND, UINT, WPARAM, LPARAM)`: the next
/// callback in the chain, or the original procedure. Called outside any
/// callback of a subclassed window it is the original procedure; for a
/// window that is not subclassed it is 0.
pub extern "system" fn DefSubclassProc(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64 {
    let h = header(hwnd);
    if h == 0 {
        return 0;
    }
    if ptr::read_u64(h + H_FRAME) == 0 {
        return im::CallWindowProcW(ptr::read_u64(h + H_ORIGINAL), hwnd, msg, wp, lp);
    }
    call_next(h, hwnd, msg, wp, lp)
}

/// The window procedure of a subclassed window: a frame from the top of
/// the chain; after the last frame, the holes closed, and after
/// WM_NCDESTROY the header dropped.
extern "system" fn master(hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64 {
    let h = header(hwnd);
    if h == 0 {
        return im::DefWindowProcW(hwnd, msg, wp, lp);
    }
    // The frame: the index to look below, the frame it hides.
    let mut frame = [count(h), ptr::read_u64(h + H_FRAME)];
    let at = ptr::addr_of(&mut frame);
    ptr::write_u64(h + H_FRAME, at);
    ptr::write_u32(h + H_FRAMES, ptr::read_u32(h + H_FRAMES) + 1);
    let r = call_next(h, hwnd, msg, wp, lp);
    ptr::write_u64(h + H_FRAME, ptr::read_u64(at + 8));
    let frames = ptr::read_u32(h + H_FRAMES) - 1;
    ptr::write_u32(h + H_FRAMES, frames);
    if msg == WM_NCDESTROY {
        ptr::write_u32(h + H_DEAD, 1);
    }
    if frames == 0 {
        locked(|| {
            if ptr::read_u32(h + H_DEAD) != 0 {
                detach(hwnd, h, true);
                return;
            }
            if ptr::read_u32(h + H_HOLES) != 0 {
                compact(h);
                if count(h) == 0 {
                    detach(hwnd, h, false);
                }
            }
        });
    }
    r
}
