//! The process's session table, the IAudioSessionEvents registrations and
//! the delivery of session events (D489, D490).
//!
//! Locks, never taken in the other order: a client's lock, then the
//! table's; the registrations' lock, then the table's. The table's lock is
//! never held during a callback; the registrations' lock is held shared
//! while one event's clients are called and exclusive in Register and
//! Unregister, so no callback reaches a client after its Unregister
//! returned (D489 item 6, as D481).

use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use wasapi::session::{self as ws, Event, EventKind, Freed, Handle, MAX_REGISTRATIONS, Table};
use wasapi::{guid, hr};

use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::ptr::{self, call2, call3};
use crate::{base, notify};

/// The table's heap block (made at attach).
static TABLE: AtomicU64 = AtomicU64::new(0);
/// SRW locks (SRWLOCK_INIT is 0).
static TABLE_LOCK: AtomicU64 = AtomicU64::new(0);
static REG_LOCK: AtomicU64 = AtomicU64::new(0);
/// The next session's grouping parameter is in the table (D517, D519).
static GROUPING_SET: AtomicBool = AtomicBool::new(false);
/// The registrations: session handle, client (0: free).
static REGS: [AtomicU64; 2 * MAX_REGISTRATIONS] = [const { AtomicU64::new(0) }; 2 * MAX_REGISTRATIONS];

fn addr(a: &AtomicU64) -> u64 {
    core::ptr::from_ref(a) as u64
}

/// Make the table (at attach), for the rest of the process; false without
/// memory.
pub fn init() -> bool {
    match guest_common::try_box!(Table::new(), ProcessHeap::new()) {
        Ok(t) => {
            TABLE.store(core::ptr::from_mut(Box::leak(t)) as u64, Ordering::Release);
            true
        }
        Err(_) => false,
    }
}

/// Run `f` on the table under its lock. Afterwards, without the lock: the
/// texts of dropped events are freed, a loss is logged once, and queued
/// events wake the worker, or are dropped when no worker runs (then
/// nothing is registered to receive them).
pub fn with<T>(f: impl FnOnce(&mut Table) -> T) -> T {
    k::RtlAcquireSRWLockExclusive(addr(&TABLE_LOCK));
    let t = ptr::obj::<Table>(TABLE.load(Ordering::Acquire));
    if !GROUPING_SET.load(Ordering::Relaxed) {
        // The first session's GUID, made at the first use rather than at
        // attach (D517: Windows' default grouping parameter is not
        // GUID_NULL).
        next_grouping(t);
        GROUPING_SET.store(true, Ordering::Relaxed);
    }
    let r = f(t);
    if t.take_made() {
        // One grouping parameter per session (D519: native run r5
        // `sess2-grouping-two-sessions other`): a new one for the next.
        next_grouping(t);
    }
    let lost = t.take_lost();
    let (orphans, n) = t.take_orphans();
    let mut dropped = [0u64; ws::MAX_EVENTS];
    let mut nd = 0;
    let pending = t.pending() != 0;
    if pending && !notify::running() {
        while let Some((e, _)) = t.pop() {
            if let Some(text) = e.kind.text() {
                dropped[nd] = text;
                nd += 1;
            }
        }
    }
    k::RtlReleaseSRWLockExclusive(addr(&TABLE_LOCK));
    for &o in orphans[..n].iter().chain(dropped[..nd].iter()) {
        free_text(o);
    }
    if lost {
        base::once(256, &[b"mmdevapi: session events lost; the oldest were dropped (D489)"]);
    }
    if pending && notify::running() {
        notify::wake();
    }
    r
}

/// A fresh GUID for the next session's grouping parameter (kept as it was
/// when `CoCreateGuid` fails).
fn next_grouping(t: &mut Table) {
    let mut g: guid::Guid = [0; 16];
    if k::CoCreateGuid(ptr::addr_of(&mut g)) == hr::S_OK {
        t.set_default_grouping(&g);
    }
}

/// Free a text the table gave up: a session's name or icon path, or an
/// event's copy, made by `sessobj::set_text` (0: nothing).
pub fn free_text(text: u64) {
    drop(HeapBlock::from_raw(text));
}

/// Free what a freed session left.
pub fn free_texts(f: Freed) {
    free_text(f.name);
    free_text(f.icon);
}

/// Run `f` on a copy of the registrations under the exclusive lock, and
/// store the copy back.
fn with_regs<T>(f: impl FnOnce(&mut [(u64, u64); MAX_REGISTRATIONS]) -> T) -> T {
    k::RtlAcquireSRWLockExclusive(addr(&REG_LOCK));
    let mut slots = [(0u64, 0u64); MAX_REGISTRATIONS];
    for (i, s) in slots.iter_mut().enumerate() {
        *s = (REGS[2 * i].load(Ordering::Acquire), REGS[2 * i + 1].load(Ordering::Acquire));
    }
    let r = f(&mut slots);
    for (i, s) in slots.iter().enumerate() {
        REGS[2 * i].store(s.0, Ordering::Release);
        REGS[2 * i + 1].store(s.1, Ordering::Release);
    }
    k::RtlReleaseSRWLockExclusive(addr(&REG_LOCK));
    r
}

/// `RegisterAudioSessionNotification(client)` on session `h` (D489 item 6):
/// the client's AddRef on success; the worker starts (D490 item 1).
pub fn register(h: Handle, client: u64) -> u32 {
    if client == 0 {
        return hr::E_POINTER;
    }
    if let Err(e) = with(|t| t.check(h)) {
        return e;
    }
    base::add_ref(client);
    let r = with_regs(|s| {
        let r = ws::register(s, h, client);
        if r.is_ok() {
            with(|t| t.registered(h, true));
        }
        r
    });
    match r {
        Ok(_) => {
            notify::start_worker();
            hr::S_OK
        }
        Err(e) => {
            base::release(client);
            e
        }
    }
}

/// `UnregisterAudioSessionNotification(client)`: once it returns no
/// callback reaches the client; then its Release.
pub fn unregister(h: Handle, client: u64) -> u32 {
    let r = with_regs(|s| ws::unregister(s, h, client).map(|_| with(|t| t.registered(h, false))));
    match r {
        Ok(freed) => {
            free_texts(freed);
            base::release(client);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// The worker's turn (D490 item 1): every queued event, in order, to its
/// session's clients when they are to be called.
pub fn deliver_all() {
    while let Some((e, deliverable)) = with(Table::pop) {
        if deliverable {
            deliver(&e);
        }
        if let Some(text) = e.kind.text() {
            free_text(text);
        }
    }
}

/// Call each client registered on `e`'s session, under the shared lock.
fn deliver(e: &Event) {
    // A NULL context reaches the callback as a pointer to GUID_NULL (D519:
    // native run r5 `sess2-events-null-context-given 1`; the value Windows
    // passes is to check).
    let mut ctx: guid::Guid = e.context.unwrap_or([0; 16]);
    let ctx_ptr = ptr::addr_of(&mut ctx);
    let mut levels = [0f32; 8];
    let mut param: guid::Guid = [0; 16];
    let slot = e.kind.slot();
    k::RtlAcquireSRWLockShared(addr(&REG_LOCK));
    for i in 0..MAX_REGISTRATIONS {
        if REGS[2 * i].load(Ordering::Acquire) != e.session.to_raw() {
            continue;
        }
        let client = REGS[2 * i + 1].load(Ordering::Acquire);
        if client == 0 {
            continue;
        }
        let m = base::method(client, slot);
        match e.kind {
            EventKind::DisplayName { text } | EventKind::IconPath { text } => {
                call3(m, client, text, ctx_ptr);
            }
            EventKind::SimpleVolume { level, mute } => {
                ptr::GuestFn::<ptr::OnSimpleVolumeChanged>::new(m).call((client, level, u32::from(mute), ctx_ptr));
            }
            EventKind::ChannelVolume { count, levels: l, changed } => {
                levels = l;
                ptr::call5(m, client, u64::from(count), ptr::addr_of(&mut levels), u64::from(changed), ctx_ptr);
            }
            EventKind::Grouping { param: p } => {
                param = p;
                call3(m, client, ptr::addr_of(&mut param), ctx_ptr);
            }
            EventKind::State(s) | EventKind::Disconnected(s) => {
                call2(m, client, u64::from(s));
            }
        }
    }
    k::RtlReleaseSRWLockShared(addr(&REG_LOCK));
    core::hint::black_box((&ctx, &levels, &param));
}
