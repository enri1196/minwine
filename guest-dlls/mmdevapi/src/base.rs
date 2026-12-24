//! The shared helpers: vtables, the DLL's object and lock counts,
//! window-bridge operation 114 and the log (D479).

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use nt_types::abi::{Guid as AbiGuid, IUnknownVtbl};
use nt_types::window::{self as op};
use nt_types::{NtStatus, Ptr, RawCall, Sysno, narrow};
use wasapi::guid::Guid;
use wasapi::{hr, status};

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, vtbl};

// ------------------------------------------------------------ vtables

/// A vtable on the heap holding `fns`, built once, at attach, for the
/// rest of the process; 0 without memory. For the interfaces whose vtable
/// `nt_types::abi` does not define; the others are [`vtable_of`]'s.
pub fn vtable(fns: &[u64]) -> u64 {
    HeapBlock::new_zeroed(size_of::<Ptr>() as u64 * fns.len() as u64).map_or(0, |v| {
        let slots = GuestSlice::new(GuestPtr::<Ptr>::new(v.addr()), fns.len());
        for (i, &f) in fns.iter().enumerate() {
            slots.set(i, narrow(f));
        }
        v.into_raw()
    })
}

/// The vtable `v`, one of `nt_types::abi`'s SDK vtable structs (its slots
/// by name), on the heap as [`vtable`] makes one: the same block of 8
/// bytes a method, written whole before anyone has its address.
pub fn vtable_of<V: Pod>(v: V) -> u64 {
    HeapBlock::new_zeroed(size_of::<V>() as u64).map_or(0, |b| {
        GuestPtr::<V>::new(b.addr()).write(v);
        b.into_raw()
    })
}

/// The IUnknown part of a vtable of this DLL's.
pub fn unknown(query_interface: u64, add_ref: u64, release: u64) -> IUnknownVtbl {
    IUnknownVtbl { query_interface: narrow(query_interface), add_ref: narrow(add_ref), release: narrow(release) }
}

/// Method `slot` of the COM object `o`: element `slot` of its vtable's
/// function addresses. Only for the program's callbacks whose slots
/// `wasapi` numbers (the notification client's and the session events');
/// IUnknown's methods are [`release`]'s, [`add_ref`]'s and
/// [`query_interface`]'s.
pub fn method(o: u64, slot: usize) -> u64 {
    let slots = GuestPtr::<Ptr>::new(ptr::read_ptr(o));
    nt_types::wide(slots.add(slot).read())
}

/// `IUnknown::QueryInterface` on `o`.
pub fn query_interface(o: u64, iid: u64, out: u64) -> u32 {
    ptr::call3(nt_types::wide(field!(vtbl::<IUnknownVtbl>(o), IUnknownVtbl.query_interface).read()), o, iid, out) as u32
}

/// `IUnknown::Release` on `o`.
pub fn release(o: u64) {
    ptr::call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(o), IUnknownVtbl.release).read()), o);
}

/// `IUnknown::AddRef` on `o`.
pub fn add_ref(o: u64) {
    ptr::call1(nt_types::wide(field!(vtbl::<IUnknownVtbl>(o), IUnknownVtbl.add_ref).read()), o);
}

/// The GUID at `addr` (a bad pointer faults in the caller).
pub fn read_guid(addr: u64) -> Guid {
    GuestPtr::<AbiGuid>::new(addr).read().to_bytes()
}

/// Read the IID at `iid` from its last `DWORD` (`Data4[4..8]`), the first
/// access to it: a NULL IID faults at address 12 in the caller, an access
/// violation as on Windows, and never reaches a debug build's NULL check
/// (D507 for ActivateAudioInterfaceAsync, D516 for IMMDevice::Activate).
/// `black_box` keeps the read.
pub fn touch_iid(iid: u64) {
    let tail = field!(GuestPtr::<AbiGuid>::new(iid), AbiGuid.data4).cast::<[u32; 2]>();
    core::hint::black_box(GuestSlice::from(tail).get(1));
}

// ------------------------------------------------------------ the free-threaded marshaler

/// Aggregate the free-threaded marshaler into the object whose IUnknown is
/// `outer` (D479, D320): its inner IUnknown, or 0 when combase refused.
pub fn ftm(outer: u64) -> u64 {
    let mut inner = 0u64;
    if k::CoCreateFreeThreadedMarshaler(outer, ptr::addr_of(&mut inner)) != hr::S_OK {
        return 0;
    }
    inner
}

/// QueryInterface(IID_IMarshal) through the marshaler `inner`; it counts
/// the reference on the outer object.
pub fn ftm_marshal(inner: u64, iid: u64, out: u64) -> u32 {
    query_interface(inner, iid, out)
}

// ------------------------------------------------------------ unloading

/// Objects and class factories alive (DllCanUnloadNow, D479), the
/// process's enumerator excepted (D507).
static LIVE: AtomicU32 = AtomicU32::new(0);
/// LockServer's count.
static LOCKS: AtomicU32 = AtomicU32::new(0);

/// The new object `o`, its references counted from here: one of the DLL's
/// live objects until its last `Release` calls [`free_object`].
pub fn counted(o: HeapBlock) -> u64 {
    LIVE.fetch_add(1, Ordering::AcqRel);
    o.into_raw()
}

/// Free the object `o`, which [`counted`] handed over, its last reference
/// gone.
pub fn free_object(o: u64) {
    drop(HeapBlock::from_raw(o));
    LIVE.fetch_sub(1, Ordering::AcqRel);
}

/// LockServer(TRUE) or (FALSE); an unlock without a lock changes nothing.
pub fn lock_server(lock: bool) {
    if lock {
        LOCKS.fetch_add(1, Ordering::AcqRel);
    } else {
        let _ = LOCKS.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
    }
}

/// `HRESULT DllCanUnloadNow(void)`: S_OK exactly when no object, factory
/// or lock is alive (D479), the program's references to the process's
/// enumerator included (D516, amending D507 and D512): with only the
/// enumerator held, Windows answered S_FALSE right after
/// `CoCreateInstance` in run r3 and twice in run r4 (`observe
/// unload-only-enumerator 0x1`, again a second later), and S_OK once the
/// program had released it (r2 to r4 `unload-nothing-alive`); run r2's
/// S_OK with the enumerator held, after two GetDefaultAudioEndpoint calls
/// on a runner without a device, stays unexplained. The DLL's own
/// reference on the enumerator, the notification worker, a registration
/// and the pins do not count (D512; a registration was only ever observed
/// with the enumerator held). The pins (the enumerator, the worker, the
/// completion threads) keep the code mapped whatever combase's
/// `CoFreeUnusedLibraries` does with the answer.
pub fn can_unload_now() -> u32 {
    let idle = LIVE.load(Ordering::Acquire) == 0 && LOCKS.load(Ordering::Acquire) == 0 && !crate::enumerator::held();
    if idle { hr::S_OK } else { hr::S_FALSE }
}

// ------------------------------------------------------------ operation 114

/// Window-bridge operation 114 (`docs/abi.md`, "M9 audio service"): the
/// answer (NTSTATUS low, a count or flags high). `None` when the gate
/// itself refused the call, which the bridge never does for a known
/// operation.
pub fn call(args: &[u64]) -> Option<u64> {
    let mut request = op::WindowCall::default();
    for (s, a) in request.args.iter_mut().zip(args) {
        *s = *a;
    }
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::AUDIO), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    (status == NtStatus::SUCCESS && result.error == 0 && result.reserved == 0).then_some(result.value)
}

/// The HRESULT of an operation 114 answer (D482): a pending status is
/// `E_FAIL`, logged once.
pub fn code(answer: Option<u64>) -> u32 {
    code_with(answer, status::hresult)
}

/// The status in an operation 114 answer (`u32::MAX` when the gate
/// refused the call).
pub fn status_of(answer: Option<u64>) -> u32 {
    answer.map_or(u32::MAX, |v| v as u32)
}

/// [`code`] with a call site's own map (D486 item 5): a status the map
/// leaves pending is `E_FAIL`, logged once.
pub fn code_with(answer: Option<u64>, map: fn(u32) -> Option<u32>) -> u32 {
    let st = status_of(answer);
    map(st).unwrap_or_else(|| {
        if NOTED.first(2) {
            log(&[b"mmdevapi: operation 114 answered 0x", &hex32(st), b", which has no HRESULT yet (D482)"]);
        }
        hr::E_FAIL
    })
}

fn hex32(v: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    for (i, o) in out.iter_mut().enumerate() {
        *o = b"0123456789abcdef"[(v >> (28 - 4 * i) & 15) as usize];
    }
    out
}

// ------------------------------------------------------------ the log

use guest_common::log::Once;
pub use guest_common::log::log;

/// Lines already written: 2 a pending status, 4 lost notifications, 8 the
/// worker's failure, 16 a left-out stream flag (D483), 64 unmapped session
/// channel levels, 128 the session enumeration, 256 lost session events
/// (D489), 512 a process-loopback activation (D493). (1 and 32 were slice
/// 3's and 4's temporary refusals.)
static NOTED: Once = Once::new();

/// Log `parts` once per process under `bit`.
pub fn once(bit: u32, parts: &[&[u8]]) {
    NOTED.log(bit.into(), parts);
}
