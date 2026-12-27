//! The per-thread buffers of `gethostbyname`/`gethostbyaddr`, `inet_ntoa`
//! (D749 item 8), `getprotoby*` and `getservby*` (D1074): one process-heap
//! block per thread in a TLS slot, made at first use. A result stays valid
//! until the same thread's next call of its family.
//!
//! The DLL keeps a list of the blocks (D1441): a thread's own goes when the
//! thread ends, and the others go with the DLL, whose threads that still run
//! are never told of the unload.

use core::sync::atomic::{AtomicU32, Ordering};

use alloc::vec::Vec;

use winsock::database::ENTRY_SIZE;

use crate::error::{R, WSAENOBUFS};
use crate::imports::{self as im, HeapBlock, ProcessHeap, RwLock};
use crate::ptr::{self, GuestPtr};

/// The bytes of a `hostent`, its two pointer arrays, the addresses and the
/// name.
pub const HOST_SIZE: usize = 1024;

/// A thread's buffers.
#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct Buffers {
    pub host: [u8; HOST_SIZE],
    /// `inet_ntoa`'s text.
    pub address: [u8; 16],
    /// A `protoent` and a `servent`, each with its alias list and its strings.
    pub protocol: [u8; ENTRY_SIZE],
    pub service: [u8; ENTRY_SIZE],
}

/// The TLS slot, [`NO_SLOT`] without one.
static SLOT: AtomicU32 = AtomicU32::new(NO_SLOT);
/// `TLS_OUT_OF_INDEXES`.
const NO_SLOT: u32 = u32::MAX;

/// Every thread's block; `None` before the first.
static BLOCKS: RwLock<Option<Vec<HeapBlock, ProcessHeap>>> = RwLock::new(None);

/// The DLL is loaded: false without a TLS slot.
pub fn init() -> bool {
    let slot = im::TlsAlloc();
    SLOT.store(slot, Ordering::Relaxed);
    slot != NO_SLOT
}

/// This thread's buffers, made at first use. The last error is kept:
/// `TlsGetValue` sets it.
pub fn buffers() -> R<GuestPtr<Buffers>> {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == NO_SLOT {
        return Err(WSAENOBUFS);
    }
    let saved = ptr::last_error();
    let mut mine = GuestPtr::new(im::TlsGetValue(slot));
    if mine.is_null() {
        mine = new_block(slot).ok_or(WSAENOBUFS)?;
    }
    ptr::set_last_error(saved);
    Ok(mine)
}

fn new_block(slot: u32) -> Option<GuestPtr<Buffers>> {
    let block = HeapBlock::new_zeroed(size_of::<Buffers>() as u64)?;
    let at = GuestPtr::<Buffers>::new(block.addr());
    if im::TlsSetValue(slot, at.addr()) == 0 {
        return None;
    }
    let mut blocks = BLOCKS.write();
    let blocks = blocks.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()));
    if blocks.try_reserve(1).is_err() {
        im::TlsSetValue(slot, 0);
        return None;
    }
    blocks.push(block);
    Some(at)
}

/// The thread ends.
pub fn end() {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == NO_SLOT {
        return;
    }
    let mine = im::TlsGetValue(slot);
    if mine == 0 {
        return;
    }
    im::TlsSetValue(slot, 0);
    let mut blocks = BLOCKS.write();
    let Some(blocks) = blocks.as_mut() else { return };
    if let Some(i) = blocks.iter().position(|b| b.addr() == mine) {
        blocks.swap_remove(i);
    }
}

/// The DLL is unloaded, and the process goes on.
pub fn unload() {
    let slot = SLOT.swap(NO_SLOT, Ordering::Relaxed);
    if slot != NO_SLOT {
        im::TlsFree(slot);
    }
    *BLOCKS.write() = None;
}
