//! `RtlGetUnloadEventTrace` (D1277): the last 64 DLLs the process unloaded,
//! in ntdll's own data, where Learn says another process reads them.

use core::sync::atomic::{AtomicU16, AtomicU32, AtomicUsize, Ordering};

use guest_common::field;
use nt_types::abi::LdrDataTableEntry;
use nt_types::{Ptr, narrow, wide};

use crate::image::entry_for;
use crate::ldrextra::identity;
use crate::ptr::{GuestPtr, write_ptr};

/// `RTL_UNLOAD_EVENT_TRACE`, with phnt's `Version`.
#[repr(C)]
struct Event {
    base: AtomicUsize,
    size: AtomicUsize,
    sequence: AtomicU32,
    time_date_stamp: AtomicU32,
    checksum: AtomicU32,
    name: [AtomicU16; 32],
    version: [AtomicU32; 2],
}

/// `RTL_UNLOAD_EVENT_TRACE_NUMBER`.
const EVENTS: usize = 64;

static TRACE: [Event; EVENTS] = [const {
    Event {
        base: AtomicUsize::new(0),
        size: AtomicUsize::new(0),
        sequence: AtomicU32::new(0),
        time_date_stamp: AtomicU32::new(0),
        checksum: AtomicU32::new(0),
        name: [const { AtomicU16::new(0) }; 32],
        version: [const { AtomicU32::new(0) }; 2],
    }
}; EVENTS];

static UNLOADED: AtomicU32 = AtomicU32::new(0);

/// What `RtlGetUnloadEventTraceEx` gives the addresses of.
static ELEMENT_SIZE: AtomicU32 = AtomicU32::new(size_of::<Event>() as u32);
static ELEMENT_COUNT: AtomicU32 = AtomicU32::new(EVENTS as u32);
static ARRAY: AtomicUsize = AtomicUsize::new(0);

fn address<T>(v: &'static T) -> u64 {
    core::ptr::from_ref(v) as u64
}

/// The DLL at `base` is being unloaded: under the loader lock, while it is
/// still mapped and listed. The first event has the sequence 0 (inferred), and
/// the oldest one goes when there is no room. The version stays 0.
pub(crate) fn record(base: u64) {
    let Some(e) = entry_for(base) else { return };
    let sequence = UNLOADED.fetch_add(1, Ordering::Relaxed);
    let event = &TRACE[sequence as usize % EVENTS];
    let [stamp, _, _, checksum] = identity(narrow(base)).unwrap_or_default();
    event.base.store(base as usize, Ordering::Relaxed);
    event.size.store(field!(e, LdrDataTableEntry.size_of_image).read() as usize, Ordering::Relaxed);
    event.sequence.store(sequence, Ordering::Relaxed);
    event.time_date_stamp.store(stamp, Ordering::Relaxed);
    event.checksum.store(checksum, Ordering::Relaxed);
    let name = field!(e, LdrDataTableEntry.base_dll_name).read();
    let units = GuestPtr::<u16>::new(name.buffer.addr());
    for (i, to) in event.name.iter().enumerate() {
        let unit = if i < usize::from(name.length) / 2 { units.add(i).read() } else { 0 };
        to.store(unit, Ordering::Relaxed);
    }
}

/// `PRTL_UNLOAD_EVENT_TRACE RtlGetUnloadEventTrace(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUnloadEventTrace() -> u64 {
    address(&TRACE)
}

/// `VOID RtlGetUnloadEventTraceEx(PULONG *ElementSize, PULONG *ElementCount,
/// PVOID *EventTrace)`: the addresses of three variables of ntdll, which are
/// the same in every process: Learn says so of the first two. That the third
/// is the address of a pointer to the array too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUnloadEventTraceEx(size: Ptr, count: Ptr, trace: Ptr) {
    ARRAY.store(address(&TRACE) as usize, Ordering::Relaxed);
    write_ptr(wide(size), address(&ELEMENT_SIZE));
    write_ptr(wide(count), address(&ELEMENT_COUNT));
    write_ptr(wide(trace), address(&ARRAY));
}
