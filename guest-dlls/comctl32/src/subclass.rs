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
use core::mem::size_of;
use core::sync::atomic::AtomicU64;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::{Ptr, SPtr};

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

nt_types::abi_struct! {
    // Before: `H_MAGIC` 0, `H_THREAD` 8, `H_COUNT` 12, `H_CAPACITY` 16,
    // `H_FRAMES` 20, `H_HOLES` 24, `H_DEAD` 28, `H_ORIGINAL` 32, `H_FRAME` 40,
    // `H_ENTRIES` 48 and `HEADER_SIZE` 56.
    #[layout(size = 56, no_padding)]
    /// A subclassed window's header: a zeroed process-heap block named by the
    /// window's `CC32SubclassInfo` property. A program can read the property,
    /// the block's address, but not its layout, which is comctl32's own.
    ///
    /// It is reached through `GuestPtr` projections, never a Rust reference,
    /// and each field is read again where it is used (D688 rule 1): the
    /// callbacks run between its uses and may change the chain (add or remove
    /// callbacks, send the window another message), and `frame` points into a
    /// stack frame of [`master`] while the chain recurses.
    #[repr(C)]
    struct Header {
        magic: u64 = 0,
        /// The thread that owns the window.
        thread: u32 = 8,
        /// Entries in use, holes included.
        count: u32 = 12,
        /// Entries the block holds.
        capacity: u32 = 16,
        /// Open frames.
        frames: u32 = 20,
        /// Holes waiting for the last frame to end.
        holes: u32 = 24,
        /// WM_NCDESTROY has been seen.
        dead: u32 = 28,
        /// The original window procedure.
        original: u64 = 32,
        /// The innermost open [`Frame`]'s address (0: none).
        frame: u64 = 40,
        /// The [`Entry`] block's address.
        entries: u64 = 48,
    }
}

nt_types::abi_struct! {
    // Before: the callback at 0, the id at 8, the data at 16 and `ENTRY` 24.
    #[layout(size = 24, no_padding)]
    /// One callback of the chain; a callback of 0 is a hole.
    #[repr(C)]
    struct Entry {
        proc: u64 = 0,
        id: u64 = 8,
        /// The reference data.
        data: u64 = 16,
    }
}

nt_types::abi_struct! {
    // Before: a `[u64; 2]`, the index at 0 and the hidden frame at 8.
    #[layout(size = 16, no_padding)]
    /// A message's frame, on [`master`]'s stack: the index below which
    /// DefSubclassProc looks for the next callback, and the frame it hides.
    #[repr(C)]
    struct Frame {
        index: u64 = 0,
        prev: u64 = 8,
    }
}

type Hdr = GuestPtr<Header>;

fn prop() -> u64 {
    PROP.as_ptr() as u64
}

/// The window's header; NULL when it has none.
fn header(hwnd: u64) -> Hdr {
    let h = Hdr::new(im::GetPropW(hwnd, prop()));
    if !h.is_null() && field!(h, Header.magic).read() == MAGIC { h } else { Hdr::null() }
}

fn count(h: Hdr) -> u64 {
    u64::from(field!(h, Header.count).read())
}

fn entry(h: Hdr, i: u64) -> GuestPtr<Entry> {
    GuestPtr::<Entry>::new(field!(h, Header.entries).read()).add(i as usize)
}

/// The live entry of (callback, id).
fn find(h: Hdr, proc: u64, id: u64) -> Option<GuestPtr<Entry>> {
    (0..count(h))
        .map(|i| entry(h, i))
        .find(|&e| field!(e, Entry.proc).read() == proc && field!(e, Entry.id).read() == id)
}

fn master_addr() -> u64 {
    let f = master as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    f as usize as u64
}

/// The window is one the helpers may change: it exists and the calling
/// thread owns it (Windows' documentation: the helpers do not work across
/// threads).
fn own_window(hwnd: u64) -> bool {
    im::IsWindow(hwnd) != 0 && im::GetWindowThreadProcessId(hwnd, 0) == im::GetCurrentThreadId()
}

/// A new header with the master procedure installed; NULL when that fails.
fn attach(hwnd: u64) -> Hdr {
    let Some(header) = HeapBlock::new_zeroed(size_of::<Header>() as u64) else { return Hdr::null() };
    let h = Hdr::new(header.addr());
    field!(h, Header.magic).write(MAGIC);
    field!(h, Header.thread).write(im::GetCurrentThreadId());
    if im::SetPropW(hwnd, prop(), h.addr()) == 0 {
        return Hdr::null();
    }
    ptr::set_last_error(0);
    let original = im::SetWindowLongPtrW(hwnd, GWLP_WNDPROC, master_addr());
    if original == 0 && ptr::last_error() != 0 {
        im::RemovePropW(hwnd, prop());
        return Hdr::null();
    }
    field!(h, Header.original).write(original);
    // The window property's until `detach`.
    Hdr::new(header.into_raw())
}

/// Drop the header: the original procedure back when the master one is
/// still the window's; otherwise (`force` aside) the header stays, empty,
/// and the master procedure passes messages on.
fn detach(hwnd: u64, h: Hdr, force: bool) {
    if im::GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == master_addr() {
        im::SetWindowLongPtrW(hwnd, GWLP_WNDPROC, field!(h, Header.original).read());
    } else if !force {
        return;
    }
    im::RemovePropW(hwnd, prop());
    field!(h, Header.magic).write(0);
    drop(HeapBlock::from_raw(field!(h, Header.entries).read()));
    drop(HeapBlock::from_raw(h.addr()));
}

/// Close the holes (no frame is open).
fn compact(h: Hdr) {
    let n = count(h);
    let mut kept = 0;
    for i in 0..n {
        let e = entry(h, i);
        if field!(e, Entry.proc).read() != 0 {
            if kept != i {
                ptr::copy(entry(h, kept).addr(), e.addr(), size_of::<Entry>() as u64);
            }
            kept += 1;
        }
    }
    field!(h, Header.count).write(kept as u32);
    field!(h, Header.holes).write(0);
}

/// Room for one more entry.
fn reserve(h: Hdr) -> bool {
    let (n, cap) = (count(h), u64::from(field!(h, Header.capacity).read()));
    if n < cap {
        return true;
    }
    let new_cap = (cap * 2).max(4);
    let size = size_of::<Entry>() as u64;
    let Some(entries) = HeapBlock::new_zeroed(new_cap * size) else { return false };
    if let Some(old) = HeapBlock::from_raw(field!(h, Header.entries).read()) {
        ptr::copy(entries.addr(), old.addr(), n * size);
    }
    // The header's until `detach`.
    field!(h, Header.entries).write(entries.into_raw());
    field!(h, Header.capacity).write(new_cap as u32);
    true
}

/// `BOOL SetWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass,
/// DWORD_PTR dwRefData)`: installs the callback on top, or gives an
/// installed one its new reference data where it is. A NULL callback, a
/// window that does not exist or another thread's window is FALSE.
pub extern "system" fn SetWindowSubclass(hwnd: SPtr, proc: Ptr, id: Ptr, data: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let proc = nt_types::wide(proc);
    let id = nt_types::wide(id);
    let data = nt_types::wide(data);
    if proc == 0 || !own_window(hwnd) {
        return 0;
    }
    locked(|| {
        let mut h = header(hwnd);
        if h.is_null() {
            h = attach(hwnd);
            if h.is_null() {
                return 0;
            }
        }
        if let Some(e) = find(h, proc, id) {
            field!(e, Entry.data).write(data);
            return 1;
        }
        if !reserve(h) {
            if count(h) == 0 && field!(h, Header.frames).read() == 0 {
                detach(hwnd, h, false);
            }
            return 0;
        }
        let e = entry(h, count(h));
        field!(e, Entry.proc).write(proc);
        field!(e, Entry.id).write(id);
        field!(e, Entry.data).write(data);
        field!(h, Header.count).write(count(h) as u32 + 1);
        1
    })
}

/// `BOOL GetWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass,
/// DWORD_PTR *pdwRefData)`: TRUE and the reference data when the callback
/// is installed; otherwise FALSE and 0 in `*pdwRefData`.
pub extern "system" fn GetWindowSubclass(hwnd: SPtr, proc: Ptr, id: Ptr, data_out: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let proc = nt_types::wide(proc);
    let id = nt_types::wide(id);
    let data_out = nt_types::wide(data_out);
    let found = if proc != 0 && im::IsWindow(hwnd) != 0 {
        locked(|| {
            let h = header(hwnd);
            if h.is_null() { None } else { find(h, proc, id).map(|e| field!(e, Entry.data).read()) }
        })
    } else {
        None
    };
    if data_out != 0 {
        ptr::write_ptr(data_out, found.unwrap_or(0));
    }
    u32::from(found.is_some())
}

/// `BOOL RemoveWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass)`:
/// TRUE when the callback was installed. During a message the callback
/// leaves a hole the frames skip; the last callback gone, the original
/// procedure comes back.
pub extern "system" fn RemoveWindowSubclass(hwnd: SPtr, proc: Ptr, id: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let proc = nt_types::wide(proc);
    let id = nt_types::wide(id);
    if proc == 0 || !own_window(hwnd) {
        return 0;
    }
    locked(|| {
        let h = header(hwnd);
        if h.is_null() {
            return 0;
        }
        let Some(e) = find(h, proc, id) else { return 0 };
        field!(e, Entry.proc).write(0);
        field!(h, Header.holes).write(field!(h, Header.holes).read() + 1);
        if field!(h, Header.frames).read() == 0 {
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
fn call_next(h: Hdr, hwnd: u64, msg: u32, wp: u64, lp: u64) -> u64 {
    // The frame is on the stack of the `master` call that opened it, which
    // outlives this call, wherever the header goes meanwhile.
    let index = field!(GuestPtr::<Frame>::new(field!(h, Header.frame).read()), Frame.index);
    let saved = index.read();
    let mut i = saved;
    while i > 0 {
        i -= 1;
        let e = entry(h, i);
        let proc = field!(e, Entry.proc).read();
        if proc != 0 {
            let (id, data) = (field!(e, Entry.id).read(), field!(e, Entry.data).read());
            index.write(i);
            let r = ptr::call6(proc, hwnd, u64::from(msg), wp, lp, id, data);
            index.write(saved);
            return r;
        }
    }
    index.write(0);
    let r = im::CallWindowProcW(field!(h, Header.original).read(), hwnd, msg, wp, lp);
    index.write(saved);
    r
}

/// `LRESULT DefSubclassProc(HWND, UINT, WPARAM, LPARAM)`: the next
/// callback in the chain, or the original procedure. Called outside any
/// callback of a subclassed window it is the original procedure; for a
/// window that is not subclassed it is 0.
pub extern "system" fn DefSubclassProc(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let h = header(hwnd);
    if h.is_null() {
        return 0;
    }
    if field!(h, Header.frame).read() == 0 {
        return im::CallWindowProcW(field!(h, Header.original).read(), hwnd, msg, wp, lp);
    }
    call_next(h, hwnd, msg, wp, lp)
}

/// The window procedure of a subclassed window: a frame from the top of
/// the chain; after the last frame, the holes closed, and after
/// WM_NCDESTROY the header dropped.
extern "system" fn master(hwnd: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let h = header(hwnd);
    if h.is_null() {
        return im::DefWindowProcW(hwnd, msg, wp, lp);
    }
    // The frame: the index to look below, the frame it hides. Reached only
    // through `at` from here on, as the calls below reach it.
    let mut frame = Frame { index: count(h), prev: field!(h, Header.frame).read() };
    let at = GuestPtr::of(&mut frame);
    field!(h, Header.frame).write(at.addr());
    field!(h, Header.frames).write(field!(h, Header.frames).read() + 1);
    let r = call_next(h, hwnd, msg, wp, lp);
    field!(h, Header.frame).write(field!(at, Frame.prev).read());
    let frames = field!(h, Header.frames).read() - 1;
    field!(h, Header.frames).write(frames);
    if msg == WM_NCDESTROY {
        field!(h, Header.dead).write(1);
    }
    if frames == 0 {
        locked(|| {
            if field!(h, Header.dead).read() != 0 {
                detach(hwnd, h, true);
                return;
            }
            if field!(h, Header.holes).read() != 0 {
                compact(h);
                if count(h) == 0 {
                    detach(hwnd, h, false);
                }
            }
        });
    }
    r
}
