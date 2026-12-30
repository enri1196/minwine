//! Interlocked singly linked lists (`SLIST_HEADER`) in the x86 layout
//! (D1131): one 8-byte word, the first entry's address in its low 32 bits,
//! the depth in the next 16 and a sequence number (against ABA) in the top
//! 16. Every change is one `cmpxchg8b` of the whole header, which `winnt.h`
//! aligns to 8 bytes. An entry's first 4 bytes are its `Next`.
//!
//! The x64 layout is `slist.rs`; this file replaces it in the i686 build.

use nt_types::Ptr;

use crate::ptr::{GuestPtr, LoadSize, try_load};

/// An `SLIST_ENTRY`: its `Next`, at the start of a block of the program's.
#[repr(transparent)]
pub struct Entry(Ptr); // raw-address: this width's layout

type EntryPtr = GuestPtr<Entry>;

fn next(entry: EntryPtr) -> GuestPtr<EntryPtr> {
    entry.cast()
}

/// The x86 `SLIST_HEADER`, a [`Header`].
#[repr(transparent)]
pub struct Head(u64);

type HeadPtr = GuestPtr<Head>;

/// A list's header as it was read.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Header(u64);

impl Header {
    const DEPTH_SHIFT: u32 = 32;
    const SEQUENCE_SHIFT: u32 = 48;

    fn word(head: HeadPtr) -> GuestPtr<u64> {
        head.cast()
    }

    fn read(head: HeadPtr) -> Header {
        Header(Header::word(head).load())
    }

    fn first(self) -> EntryPtr {
        EntryPtr::new(self.0 & 0xFFFF_FFFF) // raw-address: the header packs it
    }

    fn depth(self) -> u16 {
        (self.0 >> Header::DEPTH_SHIFT) as u16
    }

    /// The header with another first entry and depth.
    fn with(self, first: EntryPtr, depth: u16) -> Header {
        let sequence = (self.0 >> Header::SEQUENCE_SHIFT) + 1;
        Header(sequence << Header::SEQUENCE_SHIFT | u64::from(depth) << Header::DEPTH_SHIFT | first.addr()) // raw-address: the header packs it
    }

    /// `to` in place of this header, if the list still has it.
    fn change(self, head: HeadPtr, to: Header) -> bool {
        Header::word(head).compare_exchange(self.0, to.0)
    }
}

/// `VOID RtlInitializeSListHead(PSLIST_HEADER ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSListHead(head: HeadPtr) {
    Header::word(head).store(0);
}

/// `PSLIST_ENTRY RtlFirstEntrySList(const SLIST_HEADER *ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFirstEntrySList(head: HeadPtr) -> EntryPtr {
    Header::read(head).first()
}

/// `USHORT RtlQueryDepthSList(PSLIST_HEADER ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryDepthSList(head: HeadPtr) -> u16 {
    Header::read(head).depth()
}

/// `PSLIST_ENTRY RtlInterlockedPushEntrySList(PSLIST_HEADER ListHead, PSLIST_ENTRY ListEntry)`:
/// the previous first entry.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushEntrySList(head: HeadPtr, entry: EntryPtr) -> EntryPtr {
    RtlInterlockedPushListSListEx(head, entry, entry, 1)
}

/// `PSLIST_ENTRY RtlInterlockedPushListSListEx(PSLIST_HEADER ListHead, PSLIST_ENTRY List,
/// PSLIST_ENTRY ListEnd, ULONG Count)`: push the chain `list..=last` of `count`
/// entries; the previous first entry.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushListSListEx(
    head: HeadPtr,
    list: EntryPtr,
    last: EntryPtr,
    count: u32,
) -> EntryPtr {
    loop {
        let h = Header::read(head);
        next(last).write(h.first());
        if h.change(head, h.with(list, h.depth().wrapping_add(count as u16))) {
            return h.first();
        }
    }
}

/// `PSLIST_ENTRY FASTCALL RtlInterlockedPushListSList(PSLIST_HEADER ListHead, PSLIST_ENTRY List,
/// PSLIST_ENTRY ListEnd, ULONG Count)`: `fastcall` on x86 (`winnt.h`), the
/// `Ex` form otherwise.
#[unsafe(no_mangle)]
pub extern "fastcall" fn RtlInterlockedPushListSList(
    head: HeadPtr,
    list: EntryPtr,
    last: EntryPtr,
    count: u32,
) -> EntryPtr {
    RtlInterlockedPushListSListEx(head, list, last, count)
}

/// `PSLIST_ENTRY RtlInterlockedPopEntrySList(PSLIST_HEADER ListHead)`: NULL
/// when empty. Another thread may pop the entry and free its memory before
/// this one has read it, which starts again then, as on Windows (native run
/// A13): only an entry that is in the list raises the fault.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPopEntrySList(head: HeadPtr) -> EntryPtr {
    loop {
        let h = Header::read(head);
        let entry = h.first();
        if entry.is_null() {
            return entry;
        }
        let Some(after) = try_load(entry.cast(), LoadSize::Four) else {
            if Header::read(head) == h {
                next(entry).read_once();
            }
            continue;
        };
        let after = EntryPtr::new(after); // raw-address: the assembly gives numbers
        if h.change(head, h.with(after, h.depth().wrapping_sub(1))) {
            return entry;
        }
    }
}

/// `PSLIST_ENTRY RtlInterlockedFlushSList(PSLIST_HEADER ListHead)`: the
/// whole chain, the list left empty.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedFlushSList(head: HeadPtr) -> EntryPtr {
    loop {
        let h = Header::read(head);
        let entry = h.first();
        if entry.is_null() || h.change(head, h.with(EntryPtr::null(), 0)) {
            return entry;
        }
    }
}
