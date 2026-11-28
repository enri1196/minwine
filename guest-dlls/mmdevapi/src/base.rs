//! The shared helpers: the heap, vtables, the DLL's object and lock counts,
//! window-bridge operation 114, CoTaskMem strings and the log (D479).

use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::window::{self as op};
use nt_types::{NtStatus, RawCall, Sysno};
use wasapi::guid::Guid;
use wasapi::{hr, status};

use crate::imports as k;
use crate::ptr::{self, write_u16, write_u64};

// ------------------------------------------------------------ the heap

/// A zeroed block of the process heap; 0 on failure.
pub fn alloc(n: u64) -> u64 {
    k::RtlAllocateHeap(k::GetProcessHeap(), 0x8, n)
}

pub fn free(p: u64) {
    if p != 0 {
        k::RtlFreeHeap(k::GetProcessHeap(), 0, p);
    }
}

/// A vtable on the heap holding `fns` (built once, at attach).
pub fn vtable(fns: &[u64]) -> u64 {
    let v = alloc(8 * fns.len() as u64);
    if v != 0 {
        for (i, &f) in fns.iter().enumerate() {
            write_u64(v + 8 * i as u64, f);
        }
    }
    v
}

/// The address of a function, for a vtable.
#[macro_export]
macro_rules! f {
    ($f:expr) => {
        $crate::ptr::fn_addr($f as *const ())
    };
}

/// Method `slot` of the COM object `o`.
pub fn method(o: u64, slot: usize) -> u64 {
    ptr::read_u64(ptr::read_u64(o) + 8 * slot as u64)
}

/// `IUnknown::Release` on `o`.
pub fn release(o: u64) {
    ptr::call1(method(o, 2), o);
}

/// `IUnknown::AddRef` on `o`.
pub fn add_ref(o: u64) {
    ptr::call1(method(o, 1), o);
}

/// The GUID at `addr` (a bad pointer faults in the caller).
pub fn read_guid(addr: u64) -> Guid {
    let mut g = [0u8; 16];
    g.copy_from_slice(ptr::bytes(addr, 16));
    g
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
    ptr::call3(method(inner, 0), inner, iid, out) as u32
}

// ------------------------------------------------------------ unloading

/// Objects and class factories alive (DllCanUnloadNow, D479), the
/// process's enumerator excepted (D507).
static LIVE: AtomicU32 = AtomicU32::new(0);
/// LockServer's count.
static LOCKS: AtomicU32 = AtomicU32::new(0);

pub fn object_made() {
    LIVE.fetch_add(1, Ordering::AcqRel);
}

pub fn object_freed() {
    LIVE.fetch_sub(1, Ordering::AcqRel);
}

/// LockServer(TRUE) or (FALSE); an unlock without a lock changes nothing.
pub fn lock_server(lock: bool) {
    if lock {
        LOCKS.fetch_add(1, Ordering::AcqRel);
    } else {
        let _ = LOCKS.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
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
    let mut slots = [0u64; 12];
    for (s, a) in slots.iter_mut().zip(args) {
        *s = *a;
    }
    let mut result = [0u64; 2];
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::AUDIO), slots.as_ptr() as u64, result.as_mut_ptr() as u64],
    ));
    (status == NtStatus::SUCCESS && result[1] == 0).then_some(result[0])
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
        if NOTED.fetch_or(2, Ordering::Relaxed) & 2 == 0 {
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

// ------------------------------------------------------------ CoTaskMem

/// A `CoTaskMemAlloc` copy of `units` with a NUL, or 0 without memory.
pub fn cotask_string(units: impl Iterator<Item = u16> + Clone) -> u64 {
    let n = units.clone().count() as u64;
    let p = k::CoTaskMemAlloc(2 * (n + 1));
    if p == 0 {
        return 0;
    }
    let mut a = p;
    for u in units {
        write_u16(a, u);
        a += 2;
    }
    write_u16(a, 0);
    p
}

/// A `CoTaskMemAlloc` copy of `bytes`, or 0 without memory.
pub fn cotask_bytes(bytes: &[u8]) -> u64 {
    let p = k::CoTaskMemAlloc(bytes.len() as u64);
    if p != 0 {
        ptr::bytes_mut(p, bytes.len()).copy_from_slice(bytes);
    }
    p
}

// ------------------------------------------------------------ the log

/// One `MinwineLog` line (D66).
pub fn log(parts: &[&[u8]]) {
    let mut buf = [0u8; 256];
    let mut n = 0;
    for &b in parts.iter().flat_map(|p| p.iter()) {
        if n < buf.len() {
            buf[n] = b;
            n += 1;
        }
    }
    let _ = ptr::gate_call(&RawCall::new(Sysno::MinwineLog, &[buf.as_ptr() as u64, n as u64]));
}

/// Lines already written: 2 a pending status, 4 lost notifications, 8 the
/// worker's failure, 16 a left-out stream flag (D483), 64 unmapped session
/// channel levels, 128 the session enumeration, 256 lost session events
/// (D489), 512 a process-loopback activation (D493). (1 and 32 were slice
/// 3's and 4's temporary refusals.)
static NOTED: AtomicU32 = AtomicU32::new(0);

/// Log `parts` once per process under `bit`.
pub fn once(bit: u32, parts: &[&[u8]]) {
    if NOTED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        log(parts);
    }
}
