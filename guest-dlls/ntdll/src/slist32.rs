//! Interlocked singly linked lists (`SLIST_HEADER`) in the x86 layout
//! (D1131): one 8-byte word, the first entry's address in its low 32 bits,
//! the depth in the next 16 and a sequence number (against ABA) in the top
//! 16. Every change is one `cmpxchg8b` of the whole header, which `winnt.h`
//! aligns to 8 bytes. An entry's first 4 bytes are its `Next`.
//!
//! The x64 layout is `slist.rs`; this file replaces it in the i686 build.

use crate::ptr::{self, cas_u64};
use nt_types::Ptr;

const FIRST_MASK: u64 = 0xFFFF_FFFF;
const DEPTH_SHIFT: u32 = 32;
const DEPTH_MASK: u64 = 0xFFFF << DEPTH_SHIFT;
const SEQUENCE_ONE: u64 = 1 << 48;

fn first(h: u64) -> u64 {
    h & FIRST_MASK
}

fn depth(h: u64) -> u64 {
    (h & DEPTH_MASK) >> DEPTH_SHIFT
}

/// The header after a change to `first` and `delta` entries more.
fn next(h: u64, first: u64, delta: i64) -> u64 {
    let depth = (depth(h) as i64 + delta) as u64 & 0xFFFF;
    ((h & !(FIRST_MASK | DEPTH_MASK)).wrapping_add(SEQUENCE_ONE)) | depth << DEPTH_SHIFT | (first & FIRST_MASK)
}

/// `VOID RtlInitializeSListHead(PSLIST_HEADER ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSListHead(head: Ptr) {
    ptr::store_u64(nt_types::wide(head), 0);
}

/// `PSLIST_ENTRY RtlFirstEntrySList(const SLIST_HEADER *ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFirstEntrySList(head: Ptr) -> u64 {
    first(ptr::load_u64(nt_types::wide(head)))
}

/// `USHORT RtlQueryDepthSList(PSLIST_HEADER ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryDepthSList(head: Ptr) -> u16 {
    depth(ptr::load_u64(nt_types::wide(head))) as u16
}

/// Push the chain `list..=last` (`count` entries); the previous first
/// entry.
fn push_list(head: u64, list: u64, last: u64, count: u64) -> u64 {
    loop {
        let h = ptr::load_u64(head);
        ptr::write_u32(last, first(h) as u32);
        if cas_u64(head, h, next(h, list, count as i64)) {
            return first(h);
        }
    }
}

/// `PSLIST_ENTRY RtlInterlockedPushEntrySList(PSLIST_HEADER ListHead, PSLIST_ENTRY ListEntry)`:
/// the previous first entry.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushEntrySList(head: Ptr, entry: Ptr) -> u64 {
    let entry = nt_types::wide(entry);
    push_list(nt_types::wide(head), entry, entry, 1)
}

/// `PSLIST_ENTRY RtlInterlockedPushListSListEx(PSLIST_HEADER ListHead, PSLIST_ENTRY List,
/// PSLIST_ENTRY ListEnd, ULONG Count)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushListSListEx(head: Ptr, list: Ptr, last: Ptr, count: u32) -> u64 {
    push_list(nt_types::wide(head), nt_types::wide(list), nt_types::wide(last), u64::from(count))
}

/// `PSLIST_ENTRY FASTCALL RtlInterlockedPushListSList(PSLIST_HEADER ListHead, PSLIST_ENTRY List,
/// PSLIST_ENTRY ListEnd, ULONG Count)`: `fastcall` on x86 (`winnt.h`), the
/// `Ex` form otherwise.
#[unsafe(no_mangle)]
pub extern "fastcall" fn RtlInterlockedPushListSList(head: Ptr, list: Ptr, last: Ptr, count: u32) -> u64 {
    RtlInterlockedPushListSListEx(head, list, last, count)
}

/// `PSLIST_ENTRY RtlInterlockedPopEntrySList(PSLIST_HEADER ListHead)`: NULL
/// when empty.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPopEntrySList(head: Ptr) -> u64 {
    let head = nt_types::wide(head);
    loop {
        let h = ptr::load_u64(head);
        let entry = first(h);
        if entry == 0 {
            return 0;
        }
        let after = u64::from(ptr::read_u32(entry));
        if cas_u64(head, h, next(h, after, -1)) {
            return entry;
        }
    }
}

/// `PSLIST_ENTRY RtlInterlockedFlushSList(PSLIST_HEADER ListHead)`: the
/// whole chain, the list left empty.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedFlushSList(head: Ptr) -> u64 {
    let head = nt_types::wide(head);
    loop {
        let h = ptr::load_u64(head);
        let entry = first(h);
        if entry == 0 {
            return 0;
        }
        if cas_u64(head, h, next(h, 0, -(depth(h) as i64))) {
            return entry;
        }
    }
}
