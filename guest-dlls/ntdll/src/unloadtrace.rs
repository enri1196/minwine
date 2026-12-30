//! `RtlGetUnloadEventTrace` (D1277): the last 64 DLLs the process unloaded,
//! in ntdll's own data, where Learn says another process reads them.

use core::sync::atomic::{AtomicU16, AtomicU32, AtomicUsize, Ordering};

use guest_common::field;
use guest_common::handle::HModule;
use nt_types::abi::LdrDataTableEntry;

use crate::image::module_entry;
use crate::ldrextra::identity;
use crate::ptr::GuestPtr;
use crate::resource::file_version;
use crate::text::counted;

/// `RTL_UNLOAD_EVENT_TRACE`, with phnt's `Version`.
#[repr(C)]
pub struct Event {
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

fn address<T, U>(v: &'static T) -> GuestPtr<U> {
    GuestPtr::new(core::ptr::from_ref(v) as u64) // raw-address: where the static is
}

/// `module` is being unloaded: under the loader lock, while it is
/// still mapped and listed. The first event has the sequence 0 (inferred), and
/// the oldest one goes when there is no room. The version is the file's, of its version
/// resource (run A35).
pub(crate) fn record(module: HModule) {
    let Some(e) = module_entry(module) else { return };
    let sequence = UNLOADED.fetch_add(1, Ordering::Relaxed);
    let event = &TRACE[sequence as usize % EVENTS];
    let [stamp, _, _, checksum] = identity(module).unwrap_or_default();
    event.base.store(module.arg() as usize, Ordering::Relaxed);
    event.size.store(field!(e, LdrDataTableEntry.size_of_image).read() as usize, Ordering::Relaxed);
    event.sequence.store(sequence, Ordering::Relaxed);
    event.time_date_stamp.store(stamp, Ordering::Relaxed);
    event.checksum.store(checksum, Ordering::Relaxed);
    for (to, part) in event.version.iter().zip(file_version(module)) {
        to.store(part, Ordering::Relaxed);
    }
    let name = field!(e, LdrDataTableEntry.base_dll_name).read();
    for (to, unit) in event.name.iter().zip(counted(name).iter().chain(core::iter::repeat(0))) {
        to.store(unit, Ordering::Relaxed);
    }
}

/// `PRTL_UNLOAD_EVENT_TRACE RtlGetUnloadEventTrace(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUnloadEventTrace() -> GuestPtr<Event> {
    address(&TRACE)
}

/// `VOID RtlGetUnloadEventTraceEx(PULONG *ElementSize, PULONG *ElementCount,
/// PVOID *EventTrace)`: the addresses of three variables of ntdll, which are
/// the same in every process: Learn says so of the first two. That the third
/// is the address of a pointer to the array too is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetUnloadEventTraceEx(
    size: GuestPtr<GuestPtr<u32>>,
    count: GuestPtr<GuestPtr<u32>>,
    trace: GuestPtr<GuestPtr<GuestPtr<Event>>>,
) {
    ARRAY.store(core::ptr::from_ref(&TRACE) as usize, Ordering::Relaxed);
    size.write(address(&ELEMENT_SIZE));
    count.write(address(&ELEMENT_COUNT));
    trace.write(address(&ARRAY));
}
