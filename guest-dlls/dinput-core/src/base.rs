//! The shared helpers: HRESULTs, the heap, vtables, the DLL's object and
//! lock counts, window-bridge operation 113, and the creation checks
//! (D460).

use core::sync::atomic::{AtomicU32, Ordering};

use nt_types::window::{self as op};
use nt_types::{NtStatus, Ptr, RawCall, Sysno, narrow};

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, GuestSlice};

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
    HeapBlock::new_zeroed(fns.len() as u64 * size_of::<Ptr>() as u64).map_or(0, |v| {
        let slots = GuestPtr::<Ptr>::new(v.addr());
        for (i, f) in fns.iter().enumerate() {
            slots.add(i).write(narrow(*f));
        }
        v.into_raw()
    })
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

pub use nt_types::abi::Guid;

/// The GUID at `addr` (a bad pointer faults in the caller).
pub fn read_guid(addr: u64) -> Guid {
    GuestPtr::<Guid>::new(addr).read()
}

/// Read `len` bytes at `addr` as the operation did, so a pointer it could
/// not read faults here, in the caller's thread.
pub fn touch(addr: u64, len: u64) {
    for b in GuestSlice::new(GuestPtr::<u8>::new(addr), len as usize).iter() {
        core::hint::black_box(b);
    }
}

/// Read the `T` at `p` byte by byte, as [`touch`] does.
pub fn touch_one<T>(p: GuestPtr<T>) {
    touch(p.addr(), core::mem::size_of::<T>() as u64);
}

// ------------------------------------------------------------ operation 113

/// Window-bridge operation 113 (`docs/abi.md` "M9 DirectInput"): the
/// answer (HRESULT low, count or id high), or the bridge's Win32 error.
pub fn call(args: &[u64]) -> Result<u64, u32> {
    let mut request = op::WindowCall::default();
    for (s, a) in request.args.iter_mut().zip(args) {
        *s = *a;
    }
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::DINPUT), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != NtStatus::SUCCESS {
        return Err(u32::MAX);
    }
    match result.error {
        0 => Ok(result.value),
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

use guest_common::log::{Once, log};

static NOTED: Once = Once::new();

/// DirectInput's action mapping asked for (D461): logged once per DLL.
pub fn action_mapping_absent(method: &str) {
    if NOTED.first(1) {
        log(&[
            b"restriction directinput-action-mapping absent: ",
            method.as_bytes(),
            b" asked; DirectInput's action mapping is not implemented and answers DIERR_UNSUPPORTED (D461)",
        ]);
    }
}
