//! The shared helpers: HRESULTs, the heap, vtables, the DLL's object and
//! lock counts, window-bridge operation 113, and the creation checks
//! (D460).

use core::num::NonZeroU32;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::handle::HModule;
use guest_common::log::{Once, log};
pub use nt_types::abi::Guid;
use nt_types::abi::IUnknownVtbl;
use nt_types::window::{self as op, dinput as sel};
use nt_types::{NtStatus, Ptr, RawCall, Sysno, narrow};

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestFn, GuestPtr, GuestSlice};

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
const ERROR_NOACCESS: u32 = 998;

// ------------------------------------------------------------ vtables

/// A vtable on the heap holding `fns`, built once, at attach, for the
/// rest of the process; NULL without memory. Every one starts with
/// `IUnknown`'s methods.
pub fn vtable(fns: &[u64]) -> GuestPtr<IUnknownVtbl> {
    HeapBlock::new_zeroed(fns.len() as u64 * size_of::<Ptr>() as u64).map_or(GuestPtr::null(), |v| {
        let slots = GuestPtr::<Ptr>::new(v.into_raw());
        for (i, f) in fns.iter().enumerate() {
            slots.add(i).write(narrow(*f));
        }
        slots.cast()
    })
}

// ------------------------------------------------------------ unloading

/// Objects and class factories alive (DllCanUnloadNow, D460).
static LIVE: AtomicU32 = AtomicU32::new(0);
/// LockServer's count.
static LOCKS: AtomicU32 = AtomicU32::new(0);

/// The new object whose block is `o`, its references counted from here: one
/// of the DLL's live objects until its last `Release` calls [`free_object`].
pub fn counted<T>(o: HeapBlock) -> GuestPtr<T> {
    LIVE.fetch_add(1, Ordering::AcqRel);
    GuestPtr::new(o.into_raw())
}

/// Free the object `o`, which [`counted`] handed over, its last reference
/// gone.
pub fn free_object<T>(o: GuestPtr<T>) {
    drop(HeapBlock::from_raw(o.addr()));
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

// ------------------------------------------------------------ what the operation read

/// Read the `len` bytes at `at` as the operation did, so a pointer it could
/// not read faults here, in the caller's thread.
pub fn touch(at: GuestPtr<u8>, len: usize) {
    for b in GuestSlice::new(at, len).iter() {
        core::hint::black_box(b);
    }
}

/// Read the `T` at `p` byte by byte, as [`touch`] does.
pub fn touch_one<T>(p: GuestPtr<T>) {
    touch(p.cast(), size_of::<T>());
}

// ------------------------------------------------------------ operation 113

/// What operation 113 answers.
#[derive(Clone, Copy)]
pub struct Answer {
    /// The method's HRESULT. A bridge error is a failure: a stale device id
    /// is an uninitialized device.
    pub hr: u32,
    /// The answer's count or id, 0 for a bridge error.
    pub high: u32,
    /// The operation could not read what a pointer of the caller's points
    /// to (ERROR_NOACCESS).
    pub unread: bool,
}

/// Window-bridge operation 113 (`docs/abi.md` "M9 DirectInput"), whose
/// arguments are numbers: a selector, then what it takes.
pub fn call(args: &[u64]) -> Answer {
    let failure = |hr, unread| Answer { hr, high: 0, unread };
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
        return failure(E_FAIL, false);
    }
    match result.error {
        0 => Answer { hr: result.value as u32, high: (result.value >> 32) as u32, unread: false },
        ERROR_INVALID_HANDLE => failure(NOTINITIALIZED, false),
        e => failure(E_FAIL, e == ERROR_NOACCESS),
    }
}

/// A device of the host's, by its id.
#[derive(Clone, Copy)]
pub struct Host(NonZeroU32);

impl Host {
    /// `None` for 0, an uninitialized device's.
    pub fn new(id: u32) -> Option<Host> {
        NonZeroU32::new(id).map(Host)
    }

    pub fn id(self) -> u32 {
        self.0.get()
    }

    /// Operation 113's `selector` on this device, with `args` after its id.
    pub fn call(self, selector: u64, args: &[u64]) -> Answer {
        let mut all = [0u64; 8];
        all[0] = selector;
        all[1] = self.id().into();
        all[2..][..args.len()].copy_from_slice(args);
        call(&all[..2 + args.len()])
    }

    pub fn close(self) {
        let _ = self.call(sel::CLOSE, &[]);
    }
}

// ------------------------------------------------------------ enumerations

/// `LPDIENUMDEVICESCALLBACK` and `LPDIENUMDEVICEOBJECTSCALLBACK`: a record
/// `T` and the program's context; DIENUM_STOP (0) ends the enumeration.
type EnumCallback<T> = extern "system" fn(record: GuestPtr<T>, context: Ptr) -> u32;

/// A page of a list, for the operation to fill.
pub struct Page<T> {
    pub records: GuestPtr<T>,
    /// The list's index of the page's first record.
    pub first: u32,
    /// The most records it holds.
    pub capacity: u32,
}

/// The room of a page: 8 DIDEVICEINSTANCEW, or 16 DIDEVICEOBJECTINSTANCEW.
const PAGE_WORDS: usize = 2304;

/// Give the program's callback each record of a list, a page at a time from
/// `fill`, with no host lock held, until DIENUM_STOP. `fill` answers how many
/// records the whole list has.
pub fn enumerate<T>(callback: Ptr, context: Ptr, fill: impl Fn(Page<T>) -> Answer) -> u32 {
    let callback = GuestFn::<EnumCallback<T>>::new(nt_types::wide(callback));
    let mut room = [0u32; PAGE_WORDS];
    let capacity = (size_of_val(&room) / size_of::<T>()) as u32;
    let records = GuestPtr::of(&mut room).cast::<T>();
    let mut first = 0u32;
    loop {
        let list = fill(Page { records, first, capacity });
        if list.hr != S_OK {
            return list.hr;
        }
        let n = list.high.saturating_sub(first).min(capacity);
        for i in 0..n {
            if callback.call((records.add(i as usize), context)) == 0 {
                return S_OK;
            }
        }
        first += n;
        if n == 0 || first >= list.high {
            return S_OK;
        }
    }
}

// ------------------------------------------------------------ creation checks

/// The rules that a creation and an `Initialize` share: the module, then the
/// version.
pub fn check_creation(legacy: bool, hinst: HModule, version: u32) -> Result<(), u32> {
    if !is_module(hinst) {
        return Err(E_INVALIDARG);
    }
    match if legacy { version_legacy(version) } else { version8(version) } {
        S_OK => Ok(()),
        hr => Err(hr),
    }
}

/// `hinst` is a loaded module (r2 `create8-bogus-*`: a value that is not
/// one is E_INVALIDARG, as NULL is).
fn is_module(hinst: HModule) -> bool {
    if hinst.is_null() {
        return false;
    }
    let mut base = HModule::NULL;
    k::RtlPcToFileHeader(hinst, GuestPtr::of(&mut base)) != 0 && base == hinst
}

/// DirectInput 8's version rule (r2 `create8-*`, `init8-*`): 0x0800 only;
/// 0 is DIERR_NOTINITIALIZED, below is BETA, above is OLD.
fn version8(v: u32) -> u32 {
    match v {
        0 => NOTINITIALIZED,
        0x0800 => S_OK,
        v if v < 0x0800 => BETA_VERSION,
        _ => OLD_VERSION,
    }
}

/// dinput.dll's version rule (r2 `dicreate-*`, D460): 0x0300 to 0x0700;
/// above is OLD; 0 and 1 to 0x02FF as DirectInput 8's (minwine's rule).
fn version_legacy(v: u32) -> u32 {
    match v {
        0 => NOTINITIALIZED,
        0x0300..=0x0700 => S_OK,
        v if v < 0x0300 => BETA_VERSION,
        _ => OLD_VERSION,
    }
}

// ------------------------------------------------------------ the log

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
