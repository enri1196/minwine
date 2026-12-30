//! Interlocked singly linked lists (`SLIST_HEADER`, M6) in the x64 layout
//! Windows 8 and later use: the first word holds the depth (16 bits) and a
//! sequence number (48 bits, against ABA), the second the first entry's
//! address shifted right by 4 (entries are 16-byte aligned) above 4 header
//! bits. Every change is one `cmpxchg16b` of the whole header.
//!
//! The header is `nt_types::abi::SlistHeader`; its two words are only ever
//! loaded and stored atomically, at the addresses its fields name.

use guest_common::field;
use nt_types::abi::SlistHeader;
use nt_types::{NtStatus, Ptr};

use crate::except::RtlRaiseStatus;
use crate::ptr::{GuestPtr, LoadSize, cas_u128, try_load};

/// An `SLIST_ENTRY`: its `Next`, at the start of a block of the program's.
#[repr(transparent)]
pub struct Entry(Ptr); // raw-address: this width's layout

type EntryPtr = GuestPtr<Entry>;

fn next(entry: EntryPtr) -> GuestPtr<EntryPtr> {
    entry.cast()
}

type HeadPtr = GuestPtr<SlistHeader>;

/// A list's header as it was read: `Alignment` (depth and sequence) and
/// `Region` (type bits and the first entry).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Header {
    alignment: u64,
    region: u64,
}

impl Header {
    const DEPTH: u64 = 0xFFFF;
    const SEQUENCE_ONE: u64 = 1 << 16;
    const TYPE_BITS: u64 = 0xF;

    fn read(head: HeadPtr) -> Header {
        Header {
            alignment: field!(head, SlistHeader.alignment).load(),
            region: field!(head, SlistHeader.region).load(),
        }
    }

    fn first(self) -> EntryPtr {
        EntryPtr::new(self.region & !Header::TYPE_BITS) // raw-address: this width's layout
    }

    fn depth(self) -> u16 {
        self.alignment as u16
    }

    /// The header with another first entry and depth.
    fn with(self, first: EntryPtr, depth: u16) -> Header {
        Header {
            alignment: (self.alignment & !Header::DEPTH).wrapping_add(Header::SEQUENCE_ONE) | u64::from(depth),
            region: first.addr() | self.region & Header::TYPE_BITS, // raw-address: the header packs it
        }
    }

    /// `to` in place of this header, if the list still has it.
    fn change(self, head: HeadPtr, to: Header) -> bool {
        cas_u128(head.addr(), (self.alignment, self.region), (to.alignment, to.region)).0 // raw-address: `cas_u128` takes a number
    }
}

/// `VOID RtlInitializeSListHead(PSLIST_HEADER ListHead)`: raises
/// `STATUS_DATATYPE_MISALIGNMENT` for one not aligned to 16 bytes (native run
/// A13), which `cmpxchg16b` needs.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSListHead(head: HeadPtr) {
    let at = head.addr(); // raw-address: the CPU's rule for the exchange
    if !at.is_multiple_of(16) {
        RtlRaiseStatus(NtStatus::DATATYPE_MISALIGNMENT);
    }
    field!(head, SlistHeader.alignment).store(0);
    field!(head, SlistHeader.region).store(0);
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

/// `PSLIST_ENTRY RtlInterlockedPushListSList(PSLIST_HEADER ListHead, PSLIST_ENTRY List,
/// PSLIST_ENTRY ListEnd, ULONG Count)`: on x64, the same as the `Ex` form.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushListSList(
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
        let Some(after) = try_load(entry.cast(), LoadSize::Eight) else {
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
