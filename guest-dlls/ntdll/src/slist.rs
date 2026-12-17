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

use crate::ptr::{self, GuestPtr, cas_u128};
use nt_types::Ptr;

const DEPTH_MASK: u64 = 0xFFFF;
const SEQUENCE_ONE: u64 = 1 << 16;
const TYPE_BITS: u64 = 0xF;

fn first(hi: u64) -> u64 {
    hi & !TYPE_BITS
}

/// The addresses of the header's two words, `Alignment` (depth and
/// sequence) and `Region` (type bits and the first entry).
fn words(head: u64) -> (u64, u64) {
    let h = GuestPtr::<SlistHeader>::new(head);
    (field!(h, SlistHeader.alignment).addr(), field!(h, SlistHeader.region).addr())
}

fn read(head: u64) -> (u64, u64) {
    let (lo, hi) = words(head);
    (ptr::load_u64(lo), ptr::load_u64(hi))
}

/// The header word after a change of `delta` entries.
fn next_lo(lo: u64, delta: i64) -> u64 {
    let depth = ((lo & DEPTH_MASK) as i64 + delta) as u64 & DEPTH_MASK;
    (lo & !DEPTH_MASK).wrapping_add(SEQUENCE_ONE) | depth
}

/// `VOID RtlInitializeSListHead(PSLIST_HEADER ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInitializeSListHead(head: Ptr) {
    let head = nt_types::wide(head);
    let (lo, hi) = words(head);
    ptr::store_u64(lo, 0);
    ptr::store_u64(hi, 0);
}

/// `PSLIST_ENTRY RtlFirstEntrySList(const SLIST_HEADER *ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlFirstEntrySList(head: Ptr) -> u64 {
    let head = nt_types::wide(head);
    first(ptr::load_u64(words(head).1))
}

/// `USHORT RtlQueryDepthSList(PSLIST_HEADER ListHead)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryDepthSList(head: Ptr) -> u16 {
    let head = nt_types::wide(head);
    (ptr::load_u64(words(head).0) & DEPTH_MASK) as u16
}

/// Push the chain `list..=last` (`count` entries); the previous first
/// entry.
fn push_list(head: u64, list: u64, last: u64, count: u64) -> u64 {
    loop {
        let (lo, hi) = read(head);
        ptr::write_u64(last, first(hi));
        let new = (next_lo(lo, count as i64), list | (hi & TYPE_BITS));
        if cas_u128(head, (lo, hi), new).0 {
            return first(hi);
        }
    }
}

/// `PSLIST_ENTRY RtlInterlockedPushEntrySList(PSLIST_HEADER ListHead, PSLIST_ENTRY ListEntry)`:
/// the previous first entry.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushEntrySList(head: Ptr, entry: Ptr) -> u64 {
    let head = nt_types::wide(head);
    let entry = nt_types::wide(entry);
    push_list(head, entry, entry, 1)
}

/// `PSLIST_ENTRY RtlInterlockedPushListSListEx(PSLIST_HEADER ListHead, PSLIST_ENTRY List,
/// PSLIST_ENTRY ListEnd, ULONG Count)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushListSListEx(head: Ptr, list: Ptr, last: Ptr, count: u32) -> u64 {
    let head = nt_types::wide(head);
    let list = nt_types::wide(list);
    let last = nt_types::wide(last);
    push_list(head, list, last, count as u64)
}

/// `PSLIST_ENTRY RtlInterlockedPushListSList(PSLIST_HEADER ListHead, PSLIST_ENTRY List,
/// PSLIST_ENTRY ListEnd, ULONG Count)`: on x64, the same as the `Ex` form.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPushListSList(head: u64, list: u64, last: u64, count: u32) -> u64 {
    push_list(head, list, last, count as u64)
}

/// `PSLIST_ENTRY RtlInterlockedPopEntrySList(PSLIST_HEADER ListHead)`: NULL
/// when empty.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInterlockedPopEntrySList(head: Ptr) -> u64 {
    let head = nt_types::wide(head);
    loop {
        let (lo, hi) = read(head);
        let entry = first(hi);
        if entry == 0 {
            return 0;
        }
        let next = ptr::read_u64(entry);
        if cas_u128(head, (lo, hi), (next_lo(lo, -1), next | (hi & TYPE_BITS))).0 {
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
        let (lo, hi) = read(head);
        let entry = first(hi);
        if entry == 0 {
            return 0;
        }
        let depth = lo & DEPTH_MASK;
        if cas_u128(head, (lo, hi), (next_lo(lo, -(depth as i64)), hi & TYPE_BITS)).0 {
            return entry;
        }
    }
}
