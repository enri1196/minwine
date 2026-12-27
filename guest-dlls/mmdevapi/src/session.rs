//! The process's session table, the IAudioSessionEvents registrations and
//! the delivery of session events (D489, D490).
//!
//! Locks, never taken in the other order: a client's lock, then the
//! table's; the registrations' lock, then the table's. The table's lock is
//! never held during a callback; the registrations' lock is held shared
//! while one event's clients are called and exclusive in Register and
//! Unregister, so no callback reaches a client after its Unregister
//! returned (D489 item 6, as D481).

use core::sync::atomic::{AtomicBool, Ordering};

use alloc::boxed::Box;
use guest_common::com::IAudioSessionEvents;
use wasapi::session::{self as ws, Event, EventKind, Freed, Handle, MAX_REGISTRATIONS, Table};
use wasapi::{guid, hr};

use crate::imports::{self as k, HeapBlock, ProcessHeap, RwLock};
use crate::ptr::GuestPtr;
use crate::{base, notify};

/// The table, on the process heap: `None` until the attach makes it.
static TABLE: RwLock<Option<Box<Table, ProcessHeap>>> = RwLock::new(None);
/// The next session's grouping parameter is in the table (D517, D519).
static GROUPING_SET: AtomicBool = AtomicBool::new(false);
/// The registrations: session handle, client's address (0: free), as
/// `wasapi::session` keeps them.
static REGS: RwLock<[(u64, u64); MAX_REGISTRATIONS]> = RwLock::new([(0, 0); MAX_REGISTRATIONS]);

/// Make the table (at attach), for the rest of the process; false without
/// memory.
pub fn init() -> bool {
    let table = guest_common::try_box!(Table::new(), ProcessHeap::new()).ok();
    let made = table.is_some();
    *TABLE.write() = table;
    made
}

/// Run `f` on the table under its lock. Afterwards, without the lock: the
/// texts of dropped events are freed, a loss is logged once, and queued
/// events wake the worker, or are dropped when no worker runs (then
/// nothing is registered to receive them).
pub fn with<T>(f: impl FnOnce(&mut Table) -> T) -> T {
    let mut dropped = [0u64; ws::MAX_EVENTS];
    let mut nd = 0;
    let mut table = TABLE.write();
    let t = table.as_mut().expect("mmdevapi: the session table used before the attach made it");
    if !GROUPING_SET.load(Ordering::Relaxed) {
        // The first session's GUID, made at the first use rather than
        // at attach (D517: Windows' default grouping parameter is not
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
    let pending = t.pending() != 0;
    if pending && !notify::running() {
        while let Some((e, _)) = t.pop() {
            if let Some(text) = e.kind.text() {
                dropped[nd] = text;
                nd += 1;
            }
        }
    }
    drop(table);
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
    if k::CoCreateGuid(GuestPtr::of(&mut g)) == hr::S_OK {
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

/// `RegisterAudioSessionNotification(client)` on session `h` (D489 item 6):
/// the client's AddRef on success; the worker starts (D490 item 1).
pub fn register(h: Handle, client: GuestPtr<IAudioSessionEvents>) -> u32 {
    if client.is_null() {
        return hr::E_POINTER;
    }
    if let Err(e) = with(|t| t.check(h)) {
        return e;
    }
    client.add_ref();
    let mut regs = REGS.write();
    let r = ws::register(&mut regs, h, client.addr());
    if r.is_ok() {
        with(|t| t.registered(h, true));
    }
    drop(regs);
    match r {
        Ok(_) => {
            notify::start_worker();
            hr::S_OK
        }
        Err(e) => {
            client.release();
            e
        }
    }
}

/// `UnregisterAudioSessionNotification(client)`: once it returns no
/// callback reaches the client; then its Release.
pub fn unregister(h: Handle, client: GuestPtr<IAudioSessionEvents>) -> u32 {
    let mut regs = REGS.write();
    let r = ws::unregister(&mut regs, h, client.addr()).map(|_| with(|t| t.registered(h, false)));
    drop(regs);
    match r {
        Ok(freed) => {
            free_texts(freed);
            client.release();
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
    let context = GuestPtr::of(&mut ctx);
    let mut levels = [0f32; 8];
    let mut param: guid::Guid = [0; 16];
    let regs = REGS.read();
    for &(_, client) in regs.iter().filter(|r| r.0 == e.session.to_raw() && r.1 != 0) {
        let client = GuestPtr::<IAudioSessionEvents>::new(client);
        match e.kind {
            EventKind::DisplayName { text } => client.on_display_name_changed(GuestPtr::new(text), context),
            EventKind::IconPath { text } => client.on_icon_path_changed(GuestPtr::new(text), context),
            EventKind::SimpleVolume { level, mute } => client.on_simple_volume_changed(level, u32::from(mute), context),
            EventKind::ChannelVolume { count, levels: l, changed } => {
                levels = l;
                client.on_channel_volume_changed(count, GuestPtr::of(&mut levels).cast(), changed, context)
            }
            EventKind::Grouping { param: p } => {
                param = p;
                client.on_grouping_param_changed(GuestPtr::of(&mut param), context)
            }
            EventKind::State(s) => client.on_state_changed(s),
            EventKind::Disconnected(reason) => client.on_session_disconnected(reason),
        };
    }
    drop(regs);
    core::hint::black_box((&ctx, &levels, &param));
}
