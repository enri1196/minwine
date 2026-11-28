//! The notification clients and their worker thread (D481).
//!
//! The clients are one list for the process under an SRW lock. The worker
//! holds the lock shared while it calls the clients for one record;
//! Register and Unregister take it exclusive, so Unregister returns only
//! once no callback to that client can still run.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use nt_types::window::audio as sel;
use wasapi::id;
use wasapi::notify::{self as list, Callback, MAX_CLIENTS};
use wasapi::table::{self, Note};

use crate::base;
use crate::imports as k;
use crate::ptr::{self, call2, call3, call4};

/// The SRW lock over [`CLIENTS`] (SRWLOCK_INIT is 0).
static LOCK: AtomicU64 = AtomicU64::new(0);
static CLIENTS: [AtomicU64; MAX_CLIENTS] = [const { AtomicU64::new(0) }; MAX_CLIENTS];
/// 0 no worker, 1 the worker was started.
static WORKER: AtomicU32 = AtomicU32::new(0);

fn lock() -> u64 {
    core::ptr::from_ref(&LOCK) as u64
}

/// Run `f` on a copy of the list under the exclusive lock, and store the
/// copy back.
fn with_list(f: impl FnOnce(&mut [u64; MAX_CLIENTS]) -> u32) -> u32 {
    k::RtlAcquireSRWLockExclusive(lock());
    let mut slots = [0u64; MAX_CLIENTS];
    for (s, c) in slots.iter_mut().zip(CLIENTS.iter()) {
        *s = c.load(Ordering::Acquire);
    }
    let h = f(&mut slots);
    for (s, c) in slots.iter().zip(CLIENTS.iter()) {
        c.store(*s, Ordering::Release);
    }
    k::RtlReleaseSRWLockExclusive(lock());
    h
}

/// `RegisterEndpointNotificationCallback`: no AddRef; the worker starts at
/// the first success.
pub fn register(client: u64) -> u32 {
    let h = with_list(|s| list::register(s, client).map_or_else(|e| e, |_| wasapi::hr::S_OK));
    if h == wasapi::hr::S_OK {
        start_worker();
    }
    h
}

/// `UnregisterEndpointNotificationCallback`: no Release; returns after any
/// callback running on the worker.
pub fn unregister(client: u64) -> u32 {
    with_list(|s| list::unregister(s, client).map_or_else(|e| e, |_| wasapi::hr::S_OK))
}

/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
const INFINITE: u32 = u32::MAX;
const COINIT_MULTITHREADED: u32 = 0;

fn start_worker() {
    if WORKER.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    let mut module = 0u64;
    if k::GetModuleHandleExW(PIN_FROM_ADDRESS, crate::f!(worker), ptr::addr_of(&mut module)) != 0 {
        base::pinned();
    }
    let t = k::CreateThread(0, 0, crate::f!(worker), 0, 0, 0);
    if t == 0 {
        base::once(8, &[b"mmdevapi: the notification worker could not start; no device notifications (D481)"]);
        return;
    }
    k::CloseHandle(t);
}

/// The worker (D481): MTA, its event given to NOTIFY, what was queued
/// before dropped, then every record delivered.
extern "system" fn worker(_param: u64) -> u32 {
    k::CoInitializeEx(0, COINIT_MULTITHREADED);
    let ev = k::CreateEventW(0, 0, 0, 0);
    let buf = base::alloc((table::MAX_RECORDS * table::NOTIFICATION) as u64);
    let set = ev != 0 && base::call(&[sel::NOTIFY, ev]).is_some_and(|v| v as u32 == 0);
    if buf == 0 || !set {
        base::once(8, &[b"mmdevapi: the notification worker could not start; no device notifications (D481)"]);
        return 0;
    }
    drain(buf, false);
    loop {
        k::WaitForSingleObject(ev, INFINITE);
        drain(buf, true);
    }
}

/// Take every queued record; deliver them when `deliver`.
fn drain(buf: u64, deliver: bool) {
    loop {
        let Some(v) = base::call(&[sel::NOTIFICATIONS, buf, table::MAX_RECORDS as u64]) else { return };
        if v as u32 != 0 {
            return;
        }
        let n = ((v & sel::COUNT_MASK) >> 32) as usize;
        if v & sel::LOST != 0 && deliver {
            base::once(4, &[b"mmdevapi: notifications lost; no callback can name them (D481)"]);
        }
        if deliver {
            for i in 0..n.min(table::MAX_RECORDS) {
                let rec = ptr::bytes(buf + (i * table::NOTIFICATION) as u64, table::NOTIFICATION);
                if let Some(note) = table::note(rec) {
                    deliver_one(&note);
                }
            }
        }
        if n < table::MAX_RECORDS {
            return;
        }
    }
}

/// Call every client for one record, under the shared lock.
fn deliver_one(note: &Note) {
    let calls = list::callbacks(note);
    if calls.iter().next().is_none() {
        return;
    }
    let text = id::format(note.flow, &note.guid);
    let id_ptr = if note.no_endpoint() { 0 } else { text.as_ptr() as u64 };
    if id_ptr == 0 && !matches!(calls.iter().next(), Some(Callback::DefaultChanged { .. })) {
        return;
    }
    k::RtlAcquireSRWLockShared(lock());
    for c in CLIENTS.iter() {
        let client = c.load(Ordering::Acquire);
        if client == 0 {
            continue;
        }
        for call in calls.iter() {
            let m = base::method(client, call.slot());
            match call {
                Callback::StateChanged(state) => {
                    call3(m, client, id_ptr, u64::from(state));
                }
                Callback::Added => {
                    call2(m, client, id_ptr);
                }
                Callback::DefaultChanged { flow, role } => {
                    call4(m, client, u64::from(flow), u64::from(role), id_ptr);
                }
            }
        }
    }
    k::RtlReleaseSRWLockShared(lock());
    core::hint::black_box(&text);
}
