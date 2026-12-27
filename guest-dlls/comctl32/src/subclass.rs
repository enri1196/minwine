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

use core::mem::size_of;

use guest_common::field;
use guest_common::ptr::{self, GuestFn, GuestPtr, start_of};
use guest_common::sync::RwLock;
use nt_types::Ptr;

use crate::block::{Place, Slot, Word, taken};
use crate::handle::Hwnd;
use crate::imports::{self as im, HeapBlock, SrwLocks};
use crate::window::{LParam, LResult, Message, WParam, Window, WndProc};

/// The headers' lock: GetWindowSubclass may read from any thread while the
/// owner changes the chain. Never held across a call into the program.
static CHAINS: RwLock<(), SrwLocks> = RwLock::new(());

const GWLP_WNDPROC: i32 = -4;
const WM_NCDESTROY: u32 = 0x82;

/// The code of a [`SubclassProc`]: the message, then the callback's ID and its
/// reference data, each a number or an address of the program's choice.
pub(crate) type SubclassFn = extern "system" fn(Hwnd, u32, WParam, LParam, Ptr, Ptr) -> LResult;

/// `SUBCLASSPROC`: a callback's address.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct SubclassProc(Ptr);

impl SubclassProc {
    const NULL: SubclassProc = SubclassProc(0);

    /// One of comctl32's own.
    pub(crate) fn ours(f: SubclassFn) -> SubclassProc {
        SubclassProc(nt_types::narrow(f as usize as u64))
    }

    fn call(self, window: Hwnd, m: Message, id: Ptr, data: Ptr) -> LResult {
        GuestFn::<SubclassFn>::new(self.word()).call((window, m.id, m.wp, m.lp, id, data))
    }
}

impl Word for SubclassProc {
    fn from_word(w: u64) -> SubclassProc {
        SubclassProc(nt_types::narrow(w))
    }
    fn word(self) -> u64 {
        nt_types::wide(self.0)
    }
}

/// `CC32SubclassInfo`, the property's name.
const PROP: &[u16] = &[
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
        original: Slot<WndProc> = 32,
        /// The innermost open [`Frame`] (NULL: none).
        frame: Slot<GuestPtr<Frame>> = 40,
        /// The [`Entry`] block.
        entries: Slot<GuestPtr<Entry>> = 48,
    }
}

nt_types::abi_struct! {
    // Before: the callback at 0, the id at 8, the data at 16 and `ENTRY` 24.
    #[layout(size = 24, no_padding)]
    /// One callback of the chain; a NULL callback is a hole.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Entry {
        proc: Slot<SubclassProc> = 0,
        id: Slot<Ptr> = 8,
        /// The reference data.
        data: Slot<Ptr> = 16,
    }
}

nt_types::abi_struct! {
    // Before: a `[u64; 2]`, the index at 0 and the hidden frame at 8.
    #[layout(size = 16, no_padding)]
    /// A message's frame, on [`master`]'s stack: the index below which
    /// DefSubclassProc looks for the next callback, and the frame it hides.
    #[repr(C)]
    struct Frame {
        index: Slot<usize> = 0,
        prev: Slot<GuestPtr<Frame>> = 8,
    }
}

/// The chain of a subclassed window: the window, and its header until
/// [`detach`](Self::detach).
#[derive(Clone, Copy)]
struct Chain {
    window: Hwnd,
    header: GuestPtr<Header>,
}

/// The window is one the helpers may change: it exists and the calling
/// thread owns it (Windows' documentation: the helpers do not work across
/// threads).
fn own_window(window: Hwnd) -> bool {
    window.exists() && im::GetWindowThreadProcessId(window, GuestPtr::null()) == im::GetCurrentThreadId()
}

impl Chain {
    /// The window's chain, if it is subclassed.
    fn of(window: Hwnd) -> Option<Chain> {
        let header = im::GetPropW(window, start_of(PROP)).cast::<Header>();
        (!header.is_null() && field!(header, Header.magic).read() == MAGIC).then_some(Chain { window, header })
    }

    /// A new header with the master procedure installed; `None` when that
    /// fails.
    fn attach(window: Hwnd) -> Option<Chain> {
        let block = HeapBlock::new_zeroed(size_of::<Header>() as u64)?;
        let header = GuestPtr::<Header>::new(block.addr());
        field!(header, Header.magic).write(MAGIC);
        field!(header, Header.thread).write(im::GetCurrentThreadId());
        if im::SetPropW(window, start_of(PROP), header.cast()) == 0 {
            return None;
        }
        ptr::set_last_error(0);
        let original = im::SetWindowLongPtrW(window, GWLP_WNDPROC, WndProc::ours(master).word());
        if original == 0 && ptr::last_error() != 0 {
            im::RemovePropW(window, start_of(PROP));
            return None;
        }
        field!(header, Header.original).set(WndProc::from_wide(original));
        // The window property's until `detach`.
        let header = GuestPtr::new(block.into_raw());
        Some(Chain { window, header })
    }

    /// Drop the header: the original procedure back when the master one is
    /// still the window's; otherwise (`force` aside) the header stays, empty,
    /// and the master procedure passes messages on.
    fn detach(self, force: bool) {
        if WndProc::from_wide(im::GetWindowLongPtrW(self.window, GWLP_WNDPROC)) == WndProc::ours(master) {
            im::SetWindowLongPtrW(self.window, GWLP_WNDPROC, self.original().word());
        } else if !force {
            return;
        }
        im::RemovePropW(self.window, start_of(PROP));
        field!(self.header, Header.magic).write(0);
        drop(taken(field!(self.header, Header.entries)));
        drop(HeapBlock::from_raw(self.header.addr()));
    }

    fn original(self) -> WndProc {
        field!(self.header, Header.original).get()
    }

    fn count(self) -> usize {
        field!(self.header, Header.count).read() as usize
    }

    fn frames(self) -> GuestPtr<u32> {
        field!(self.header, Header.frames)
    }

    fn frame(self) -> GuestPtr<Slot<GuestPtr<Frame>>> {
        field!(self.header, Header.frame)
    }

    fn entry(self, i: usize) -> GuestPtr<Entry> {
        field!(self.header, Header.entries).get().add(i)
    }

    /// The live entry of (callback, id).
    fn find(self, proc: SubclassProc, id: Ptr) -> Option<GuestPtr<Entry>> {
        (0..self.count()).map(|i| self.entry(i)).find(|e| {
            let e = e.read();
            e.proc.get() == proc && e.id.get() == id
        })
    }

    /// Close the holes (no frame is open).
    fn compact(self) {
        let mut kept = 0;
        for i in 0..self.count() {
            let e = self.entry(i).read();
            if e.proc.get() != SubclassProc::NULL {
                self.entry(kept).write(e);
                kept += 1;
            }
        }
        field!(self.header, Header.count).write(kept as u32);
        field!(self.header, Header.holes).write(0);
    }

    /// No frame is open: the holes close, and an empty chain ends.
    fn tidy(self) {
        if field!(self.header, Header.holes).read() != 0 {
            self.compact();
            if self.count() == 0 {
                self.detach(false);
            }
        }
    }

    /// Room for one more entry.
    fn reserve(self) -> bool {
        let (n, cap) = (self.count(), field!(self.header, Header.capacity).read());
        if n < cap as usize {
            return true;
        }
        let new_cap = (cap * 2).max(4);
        let size = size_of::<Entry>() as u64;
        let Some(entries) = HeapBlock::new_zeroed(u64::from(new_cap) * size) else { return false };
        if let Some(old) = taken(field!(self.header, Header.entries)) {
            ptr::copy(entries.addr(), old.addr(), n as u64 * size);
        }
        // The header's until `detach`.
        field!(self.header, Header.entries).set(GuestPtr::new(entries.into_raw()));
        field!(self.header, Header.capacity).write(new_cap);
        true
    }

    /// The callback on top, or its new reference data where it is.
    fn add(self, proc: SubclassProc, id: Ptr, data: Ptr) -> bool {
        if let Some(e) = self.find(proc, id) {
            field!(e, Entry.data).set(data);
            return true;
        }
        if !self.reserve() {
            if self.count() == 0 && self.frames().read() == 0 {
                self.detach(false);
            }
            return false;
        }
        let n = self.count();
        self.entry(n).write(Entry { proc: Slot::new(proc), id: Slot::new(id), data: Slot::new(data) });
        field!(self.header, Header.count).write(n as u32 + 1);
        true
    }

    /// The next callback below the innermost frame's index, or the original
    /// procedure; the frame's index is put back after the call, so a callback
    /// that calls DefSubclassProc twice reaches the same next one twice.
    fn call_next(self, m: Message) -> LResult {
        // The frame is on the stack of the `master` call that opened it, which
        // outlives this call, wherever the header goes meanwhile.
        let index = field!(self.frame().get(), Frame.index);
        let saved = index.get();
        for i in (0..saved).rev() {
            let e = self.entry(i).read();
            if e.proc.get() != SubclassProc::NULL {
                index.set(i);
                let r = e.proc.get().call(self.window, m, e.id.get(), e.data.get());
                index.set(saved);
                return r;
            }
        }
        index.set(0);
        let r = self.original().call(self.window, m);
        index.set(saved);
        r
    }
}

/// `BOOL SetWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass,
/// DWORD_PTR dwRefData)`: installs the callback on top, or gives an
/// installed one its new reference data where it is. A NULL callback, a
/// window that does not exist or another thread's window is FALSE.
pub extern "system" fn SetWindowSubclass(window: Hwnd, proc: SubclassProc, id: Ptr, data: Ptr) -> u32 {
    if proc == SubclassProc::NULL || !own_window(window) {
        return 0;
    }
    let _chains = CHAINS.write();
    Chain::of(window).or_else(|| Chain::attach(window)).is_some_and(|c| c.add(proc, id, data)).into()
}

/// `BOOL GetWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass,
/// DWORD_PTR *pdwRefData)`: TRUE and the reference data when the callback
/// is installed; otherwise FALSE and 0 in `*pdwRefData`.
pub extern "system" fn GetWindowSubclass(window: Hwnd, proc: SubclassProc, id: Ptr, data_out: GuestPtr<Ptr>) -> u32 {
    let found = if proc != SubclassProc::NULL && window.exists() {
        let _chains = CHAINS.read();
        Chain::of(window).and_then(|c| c.find(proc, id)).map(|e| field!(e, Entry.data).get())
    } else {
        None
    };
    if !data_out.is_null() {
        data_out.write(found.unwrap_or(0));
    }
    found.is_some().into()
}

/// `BOOL RemoveWindowSubclass(HWND, SUBCLASSPROC, UINT_PTR uIdSubclass)`:
/// TRUE when the callback was installed. During a message the callback
/// leaves a hole the frames skip; the last callback gone, the original
/// procedure comes back.
pub extern "system" fn RemoveWindowSubclass(window: Hwnd, proc: SubclassProc, id: Ptr) -> u32 {
    if proc == SubclassProc::NULL || !own_window(window) {
        return 0;
    }
    let _chains = CHAINS.write();
    let Some(c) = Chain::of(window) else { return 0 };
    let Some(e) = c.find(proc, id) else { return 0 };
    field!(e, Entry.proc).set(SubclassProc::NULL);
    let holes = field!(c.header, Header.holes);
    holes.write(holes.read() + 1);
    if c.frames().read() == 0 {
        c.tidy();
    }
    1
}

/// `LRESULT DefSubclassProc(HWND, UINT, WPARAM, LPARAM)`: the next
/// callback in the chain, or the original procedure. Called outside any
/// callback of a subclassed window it is the original procedure; for a
/// window that is not subclassed it is 0.
pub extern "system" fn DefSubclassProc(window: Hwnd, id: u32, wp: WParam, lp: LParam) -> LResult {
    let m = Message { id, wp, lp };
    match Chain::of(window) {
        None => LResult::ZERO,
        Some(c) if c.frame().get().is_null() => c.original().call(window, m),
        Some(c) => c.call_next(m),
    }
}

/// The window procedure of a subclassed window: a frame from the top of
/// the chain; after the last frame, the holes closed, and after
/// WM_NCDESTROY the header dropped.
extern "system" fn master(window: Hwnd, id: u32, wp: WParam, lp: LParam) -> LResult {
    let m = Message { id, wp, lp };
    let Some(c) = Chain::of(window) else { return window.default_proc(m) };
    // The frame: the index to look below, the frame it hides. Reached only
    // through `at` from here on, as the calls below reach it.
    let mut frame = Frame { index: Slot::new(c.count()), prev: Slot::new(c.frame().get()) };
    let at = GuestPtr::of(&mut frame);
    c.frame().set(at);
    c.frames().write(c.frames().read() + 1);
    let r = c.call_next(m);
    c.frame().set(field!(at, Frame.prev).get());
    let frames = c.frames().read() - 1;
    c.frames().write(frames);
    if id == WM_NCDESTROY {
        field!(c.header, Header.dead).write(1);
    }
    if frames == 0 {
        let _chains = CHAINS.write();
        if field!(c.header, Header.dead).read() != 0 {
            c.detach(true);
        } else {
            c.tidy();
        }
    }
    r
}
