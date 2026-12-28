//! The notification clients and their worker thread (D481, D490).
//!
//! The clients are one list for the process under an SRW lock. The worker
//! holds the lock shared while it calls the clients for one record;
//! Register and Unregister take it exclusive, so Unregister returns only
//! once no callback to that client can still run. The worker also delivers
//! the session events (`session`, D490 item 1), and a removed endpoint
//! disconnects its sessions.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;

use alloc::vec::Vec;
use guest_common::com::IMMNotificationClient;
use nt_types::window::audio as sel;
use wasapi::hr;
use wasapi::id;
use wasapi::notify::{self as list, Callback, Formats, MAX_CLIENTS};
use wasapi::props;
use wasapi::table::{self, Note};

use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::ptr::GuestPtr;
use crate::table::Table;
use crate::{base, session};

/// The clients' addresses, 0 for a free slot, as `wasapi::notify` keeps them.
static CLIENTS: RwLock<[u64; MAX_CLIENTS]> = RwLock::new([0; MAX_CLIENTS]);
/// 0 no worker, 1 the worker was started.
static WORKER: AtomicU32 = AtomicU32::new(0);
/// The worker's event (0 until it made it).
static EVENT: AtomicU64 = AtomicU64::new(0);

/// Whether the worker was started: queued session events will be delivered.
pub fn running() -> bool {
    WORKER.load(Ordering::Acquire) != 0
}

/// Wake the worker for queued session events (D490 item 1).
pub fn wake() {
    let ev = EVENT.load(Ordering::Acquire);
    if ev != 0 {
        k::SetEvent(ev);
    }
}

/// `RegisterEndpointNotificationCallback`: no AddRef; the worker starts at
/// the first success.
pub fn register(client: GuestPtr<IMMNotificationClient>) -> u32 {
    let mut clients = CLIENTS.write();
    let r = list::register(&mut clients, client.addr());
    drop(clients);
    match r {
        Ok(_) => {
            start_worker();
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `UnregisterEndpointNotificationCallback`: no Release; returns after any
/// callback running on the worker.
pub fn unregister(client: GuestPtr<IMMNotificationClient>) -> u32 {
    let mut clients = CLIENTS.write();
    list::unregister(&mut clients, client.addr()).map_or_else(|e| e, |_| hr::S_OK)
}

/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
const INFINITE: u32 = u32::MAX;
const COINIT_MULTITHREADED: u32 = 0;

/// Start the worker at the first successful registration of either kind
/// (D481, D490 item 1).
pub fn start_worker() {
    if WORKER.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    // Pinned: the worker runs the DLL's code for the rest of the process
    // (D481); the pin is not counted by DllCanUnloadNow (D512).
    let mut module: Ptr = 0;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, crate::f!(worker), GuestPtr::of(&mut module));
    let t = k::CreateThread(0, 0, crate::f!(worker), 0, 0, 0);
    if t == 0 {
        base::once(8, &[b"mmdevapi: the notification worker could not start; no device notifications (D481)"]);
        return;
    }
    k::CloseHandle(t);
}

/// The worker (D481, D490): MTA, its event given to NOTIFY, what was
/// queued before dropped, the device formats known, then every record and
/// every session event delivered.
extern "system" fn worker(_param: Ptr) -> u32 {
    // minwine's own thread: its MTA is not the program's (D561).
    k::minwine_com_internal_thread();
    k::CoInitializeEx(0, COINIT_MULTITHREADED);
    let ev = k::CreateEventW(0, 0, 0, 0);
    let block = notifications_block();
    let set = ev != 0 && base::call(&[sel::NOTIFY, ev]).is_some_and(|v| v as u32 == 0);
    let Some(mut buf) = block.filter(|_| set) else {
        base::once(8, &[b"mmdevapi: the notification worker could not start; no device notifications (D481)"]);
        return 0;
    };
    EVENT.store(ev, Ordering::Release);
    let mut formats = Formats::default();
    drain(&mut buf, false, &mut formats);
    if let Some(t) = Table::read() {
        for i in 0..t.count() {
            if let Some(e) = t.get(i) {
                let dev = t.device_format(i);
                formats.know(e.flow, &e.guid, dev.map_or(0, |d| d.channels));
            }
        }
    }
    loop {
        session::deliver_all();
        k::WaitForSingleObject(ev, INFINITE);
        drain(&mut buf, true, &mut formats);
    }
}

/// The worker's NOTIFICATIONS block, zeroed: its owner for the life of the
/// worker; operation 114 writes the records through its address (D481,
/// D709). `None` without memory.
fn notifications_block() -> Option<Vec<u8, ProcessHeap>> {
    let mut b = Vec::new_in(ProcessHeap::new());
    b.try_reserve_exact(table::MAX_RECORDS * table::NOTIFICATION).ok()?;
    b.resize(table::MAX_RECORDS * table::NOTIFICATION, 0);
    Some(b)
}

/// Take every queued record into `buf`; deliver them when `deliver`.
fn drain(buf: &mut [u8], deliver: bool, formats: &mut Formats) {
    loop {
        let answer = base::call(&[sel::NOTIFICATIONS, buf.as_mut_ptr() as u64, table::MAX_RECORDS as u64]);
        let Some(v) = answer else { return };
        if v as u32 != 0 {
            return;
        }
        let n = ((v & sel::COUNT_MASK) >> 32) as usize;
        if v & sel::LOST != 0 && deliver {
            base::once(4, &[b"mmdevapi: notifications lost; no callback can name them (D481)"]);
        }
        if deliver {
            for rec in buf.as_chunks::<{ table::NOTIFICATION }>().0.iter().take(n) {
                if let Some(note) = table::note(rec) {
                    deliver_one(&note, formats);
                }
            }
        }
        if n < table::MAX_RECORDS {
            return;
        }
    }
}

/// The channels PipeWire reports for endpoint `guid` of `flow` now (0: none).
fn channels_now(note: &Note) -> u32 {
    Table::read()
        .and_then(|t| {
            let i = t.find(note.flow, &note.guid)?;
            t.device_format(i)
        })
        .map_or(0, |d| d.channels)
}

/// Call every client for one record, under the shared lock; a removed
/// endpoint's sessions are disconnected (D490 item 2).
fn deliver_one(note: &Note, formats: &mut Formats) {
    let changed = match note.kind {
        table::KIND_FORMAT_CHANGED => formats.update(note.flow, &note.guid, note.channels),
        table::KIND_ADDED => {
            formats.know(note.flow, &note.guid, channels_now(note));
            false
        }
        table::KIND_REMOVED => {
            session::with(|t| t.disconnect(note.flow, &note.guid));
            false
        }
        _ => false,
    };
    let calls = list::callbacks(note, changed);
    if calls.iter().next().is_none() {
        return;
    }
    let key = props::PKEY_AUDIOENGINE_DEVICEFORMAT;
    let text = id::format(note.flow, &note.guid);
    let id_ptr = if note.no_endpoint() { GuestPtr::null() } else { GuestPtr::<u16>::new(text.as_ptr() as u64) };
    if id_ptr.is_null() && !matches!(calls.iter().next(), Some(Callback::DefaultChanged { .. })) {
        return;
    }
    // Held while the clients are called, so none is called after its
    // Unregister returned.
    let clients = CLIENTS.read();
    for &client in clients.iter().filter(|&&c| c != 0) {
        let client = GuestPtr::<IMMNotificationClient>::new(client);
        for call in calls.iter() {
            match call {
                Callback::StateChanged(state) => client.on_device_state_changed(id_ptr, state),
                Callback::Added => client.on_device_added(id_ptr),
                Callback::DefaultChanged { flow, role } => client.on_default_device_changed(flow, role, id_ptr),
                Callback::PropertyChanged => client.on_property_value_changed(id_ptr, key),
            };
        }
    }
    drop(clients);
    core::hint::black_box(&text);
}
