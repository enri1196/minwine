//! The shared helpers: HRESULTs, the heap, vtables, the DLL's object and
//! lock counts, window-bridge operation 113, and the creation checks
//! (D460).

use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::window::{self as op};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, write_u64};

// HRESULTs (digest 0).
pub const S_OK: u32 = 0;
pub const S_FALSE: u32 = 1;
pub const E_NOTIMPL: u32 = 0x8000_4001;
/// DIERR_UNSUPPORTED.
pub const UNSUPPORTED: u32 = E_NOTIMPL;
pub const E_NOINTERFACE: u32 = 0x8000_4002;
pub const E_POINTER: u32 = 0x8000_4003;
/// DIERR_GENERIC.
pub const E_FAIL: u32 = 0x8000_4005;
pub const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
pub const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;
/// DIERR_DEVICENOTREG (REGDB_E_CLASSNOTREG).
pub const DEVICENOTREG: u32 = 0x8004_0154;
pub const E_OUTOFMEMORY: u32 = 0x8007_000E;
/// DIERR_NOTINITIALIZED.
pub const NOTINITIALIZED: u32 = 0x8007_0015;
pub const E_INVALIDARG: u32 = 0x8007_0057;
/// DIERR_OLDDIRECTINPUTVERSION and DIERR_BETADIRECTINPUTVERSION.
pub const OLD_VERSION: u32 = 0x8007_047E;
pub const BETA_VERSION: u32 = 0x8007_0481;

/// The bridge's Win32 errors (`docs/abi.md` "M9 DirectInput").
const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_NOACCESS: u32 = 998;

pub fn failed(hr: u32) -> bool {
    hr & 0x8000_0000 != 0
}

// ------------------------------------------------------------ vtables

/// A vtable on the heap holding `fns`, built once, at attach, for the
/// rest of the process; 0 without memory.
pub fn vtable(fns: &[u64]) -> u64 {
    HeapBlock::new_zeroed(8 * fns.len() as u64).map_or(0, |v| {
        for (i, &f) in fns.iter().enumerate() {
            write_u64(v.addr() + 8 * i as u64, f);
        }
        v.into_raw()
    })
}

/// The address of a function, for a vtable.
#[macro_export]
macro_rules! f {
    ($f:expr) => {
        $crate::ptr::fn_addr($f as *const ())
    };
}

// ------------------------------------------------------------ unloading

/// Objects and class factories alive (DllCanUnloadNow, D460).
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
/// or lock is alive (D460).
pub fn can_unload_now() -> u32 {
    if LIVE.load(Ordering::Acquire) == 0 && LOCKS.load(Ordering::Acquire) == 0 { S_OK } else { S_FALSE }
}

// ------------------------------------------------------------ GUIDs

pub type Guid = [u8; 16];

/// The GUID at `addr` (a bad pointer faults in the caller).
pub fn read_guid(addr: u64) -> Guid {
    let mut g = [0u8; 16];
    g.copy_from_slice(ptr::bytes(addr, 16));
    g
}

/// Read `len` bytes at `addr` as the operation did, so a pointer it could
/// not read faults here, in the caller's thread.
pub fn touch(addr: u64, len: u64) {
    for i in 0..len {
        core::hint::black_box(ptr::read_u8(addr.wrapping_add(i)));
    }
}

// ------------------------------------------------------------ operation 113

/// Window-bridge operation 113 (`docs/abi.md` "M9 DirectInput"): the
/// answer (HRESULT low, count or id high), or the bridge's Win32 error.
pub fn call(args: &[u64]) -> Result<u64, u32> {
    let mut slots = [0u64; 12];
    for (s, a) in slots.iter_mut().zip(args) {
        *s = *a;
    }
    let mut result = [0u64; 2];
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::DINPUT), slots.as_ptr() as u64, result.as_mut_ptr() as u64],
    ));
    if status != NtStatus::SUCCESS {
        return Err(u32::MAX);
    }
    match result[1] as u32 {
        0 => Ok(result[0]),
        e => Err(e),
    }
}

/// An answer's HRESULT; a bridge error as the method's failure (a stale
/// device id is an uninitialized device).
pub fn code(r: Result<u64, u32>) -> u32 {
    match r {
        Ok(v) => v as u32,
        Err(ERROR_INVALID_HANDLE) => NOTINITIALIZED,
        Err(_) => E_FAIL,
    }
}

/// The answer's high half (a count or an id).
pub fn high(v: u64) -> u32 {
    (v >> 32) as u32
}

// ------------------------------------------------------------ creation checks

/// `hinst` is the base of a loaded module (r2 `create8-bogus-*`: a value
/// that is not one is E_INVALIDARG, as NULL is).
pub fn is_module(hinst: u64) -> bool {
    if hinst == 0 {
        return false;
    }
    let mut base = 0u64;
    k::RtlPcToFileHeader(hinst, ptr::addr_of(&mut base)) != 0 && base == hinst
}

/// DirectInput 8's version rule (r2 `create8-*`, `init8-*`): 0x0800 only;
/// 0 is DIERR_NOTINITIALIZED, below is BETA, above is OLD.
pub fn version8(v: u32) -> u32 {
    match v {
        0 => NOTINITIALIZED,
        0x0800 => S_OK,
        v if v < 0x0800 => BETA_VERSION,
        _ => OLD_VERSION,
    }
}

/// dinput.dll's version rule (r2 `dicreate-*`, D460): 0x0300 to 0x0700;
/// above is OLD; 0 and 1 to 0x02FF as DirectInput 8's (minwine's rule).
pub fn version_legacy(v: u32) -> u32 {
    match v {
        0 => NOTINITIALIZED,
        0x0300..=0x0700 => S_OK,
        v if v < 0x0300 => BETA_VERSION,
        _ => OLD_VERSION,
    }
}

// ------------------------------------------------------------ the log

/// One `MinwineLog` line (D66).
fn log(parts: &[&[u8]]) {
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

static NOTED: AtomicU32 = AtomicU32::new(0);

/// DirectInput's action mapping asked for (D461): logged once per DLL.
pub fn action_mapping_absent(method: &str) {
    if NOTED.fetch_or(1, Ordering::Relaxed) & 1 == 0 {
        log(&[
            b"restriction directinput-action-mapping absent: ",
            method.as_bytes(),
            b" asked; DirectInput's action mapping is not implemented and answers DIERR_UNSUPPORTED (D461)",
        ]);
    }
}
