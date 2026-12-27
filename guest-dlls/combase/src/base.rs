//! combase's shared helpers: the lock, the heap, vtables, calls through
//! interface pointers, and each thread's state (D318).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::com::{IMessageFilter, IUnknown};
use guest_common::field;
use nt_types::abi::IUnknownVtbl;

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr, Pod, addr_of, vtbl};

// ------------------------------------------------------------ the lock

/// One SRW lock for combase's tables.
static LOCK: AtomicU64 = AtomicU64::new(0);

pub struct Guard;

pub fn lock() -> Guard {
    k::RtlAcquireSRWLockExclusive(LOCK.as_ptr() as u64);
    Guard
}

impl Drop for Guard {
    fn drop(&mut self) {
        k::RtlReleaseSRWLockExclusive(LOCK.as_ptr() as u64);
    }
}

// ------------------------------------------------------------ vtables

/// A vtable on the heap holding `fns`, built once, at attach, for the
/// rest of the process; 0 without memory.
pub fn vtable(fns: &[u64]) -> u64 {
    HeapBlock::new_zeroed(ptr::PTR_BYTES * fns.len() as u64).map_or(0, |v| {
        let slots = GuestPtr::<nt_types::Ptr>::new(v.addr());
        for (i, &f) in fns.iter().enumerate() {
            slots.add(i).write(nt_types::narrow(f));
        }
        v.into_raw()
    })
}

// ------------------------------------------------------------ interfaces

/// The `IUnknown` methods of interface pointer `obj` (D693: every vtable
/// starts with them).
pub fn unknown(obj: u64) -> GuestPtr<IUnknownVtbl> {
    vtbl(obj)
}

pub fn add_ref(obj: u64) -> u32 {
    ptr::call1(nt_types::wide(field!(unknown(obj), IUnknownVtbl.add_ref).read()), obj) as u32
}

pub fn release(obj: u64) -> u32 {
    ptr::call1(nt_types::wide(field!(unknown(obj), IUnknownVtbl.release).read()), obj) as u32
}

/// `obj->QueryInterface(iid)`: the interface or the HRESULT.
pub fn qi(obj: u64, iid: &[u8; 16]) -> Result<u64, u32> {
    let mut g = *iid;
    let mut out = 0u64;
    let query = field!(unknown(obj), IUnknownVtbl.query_interface).read();
    let hr = ptr::call3(nt_types::wide(query), obj, addr_of(&mut g), addr_of(&mut out)) as u32;
    if hr & 0x8000_0000 != 0 {
        Err(hr)
    } else if out == 0 {
        Err(com::hr::E_NOINTERFACE)
    } else {
        Ok(out)
    }
}

/// The object's identity (its IUnknown), with a reference.
pub fn identity(obj: u64) -> Result<u64, u32> {
    qi(obj, &com::guid::IID_IUNKNOWN)
}

pub fn read_guid(addr: u64) -> [u8; 16] {
    let mut g = [0u8; 16];
    let bytes = GuestPtr::<u8>::new(addr);
    for (i, b) in g.iter_mut().enumerate() {
        *b = bytes.add(i).read();
    }
    g
}

pub fn write_guid(addr: u64, g: &[u8; 16]) {
    let bytes = GuestPtr::<u8>::new(addr);
    for (i, &b) in g.iter().enumerate() {
        bytes.add(i).write(b);
    }
}

pub fn failed(hr: u32) -> bool {
    hr & 0x8000_0000 != 0
}

// ------------------------------------------------------------ thread state

/// Each thread's state: a zeroed process-heap block found through a TLS slot,
/// which only its own thread uses. It is reached through `GuestPtr`
/// projections ([`ts`], [`ts_get`], [`ts_set`]), never a Rust reference: the
/// program's code runs between its uses.
#[repr(C)]
pub struct ThreadState {
    /// Apartment index + 1, 0 for none.
    pub apt: u64,
    /// `CoInitialize(Ex)` count.
    pub init: u32,
    /// The thread's error object (`SetErrorInfo`).
    pub errinfo: u64,
    /// `CoRegisterMessageFilter`'s filter, a reference of the thread's.
    pub filter: GuestPtr<IMessageFilter>,
    /// The calling thread of the incoming call this thread runs (0 for none
    /// or an MTA caller).
    pub caller: u32,
    /// 1 on combase's MTA worker threads.
    pub worker: u32,
    /// 1 on minwine's own DLL worker threads (`minwine_com_internal_thread`,
    /// D561): their MTA membership is not the program's.
    pub internal: u32,
    /// How many calls of its own the thread waits for.
    pub waiting: u32,
    /// `CoSwitchCallContext`'s object, which has no reference.
    pub context: GuestPtr<IUnknown>,
    /// COM's own context of the call being served, made when asked for; a
    /// reference of the thread's.
    pub call_object: GuestPtr<IUnknown>,
    /// How many calls the thread serves, one inside the other.
    pub serving: u32,
    /// The logical thread's GUID, zero until it is asked for.
    pub logical: [u64; 2],
}

/// [`ThreadState`]'s fields, as the projections [`ts_get`] and [`ts_set`]
/// take.
pub mod ts {
    use guest_common::com::{IMessageFilter, IUnknown};
    use guest_common::field;

    use super::ThreadState;
    use crate::ptr::GuestPtr;

    type State = GuestPtr<ThreadState>;

    pub fn apt(s: State) -> GuestPtr<u64> {
        field!(s, ThreadState.apt)
    }
    pub fn init(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.init)
    }
    pub fn errinfo(s: State) -> GuestPtr<u64> {
        field!(s, ThreadState.errinfo)
    }
    pub fn filter(s: State) -> GuestPtr<GuestPtr<IMessageFilter>> {
        field!(s, ThreadState.filter)
    }
    pub fn waiting(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.waiting)
    }
    pub fn context(s: State) -> GuestPtr<GuestPtr<IUnknown>> {
        field!(s, ThreadState.context)
    }
    pub fn call_object(s: State) -> GuestPtr<GuestPtr<IUnknown>> {
        field!(s, ThreadState.call_object)
    }
    pub fn serving(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.serving)
    }
    pub fn logical(s: State) -> GuestPtr<[u64; 2]> {
        field!(s, ThreadState.logical)
    }
    pub fn caller(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.caller)
    }
    pub fn worker(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.worker)
    }
    pub fn internal(s: State) -> GuestPtr<u32> {
        field!(s, ThreadState.internal)
    }
}

static SLOT: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn init_tls() -> bool {
    let s = k::TlsAlloc();
    SLOT.store(s, Ordering::Relaxed);
    s != u32::MAX
}

/// This thread's state, made on first use; 0 if it cannot be.
pub fn state() -> u64 {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == u32::MAX {
        return 0;
    }
    let saved = k::GetLastError();
    let mut b = k::TlsGetValue(slot);
    if b == 0 {
        // The slot owns it until `drop_state`.
        b = HeapBlock::new_zeroed(core::mem::size_of::<ThreadState>() as u64).map_or(0, HeapBlock::into_raw);
        if b != 0 {
            k::TlsSetValue(slot, b);
        }
    }
    k::SetLastError(saved);
    b
}

/// This thread's state if it has one (does not make it).
pub fn state_if_any() -> u64 {
    let slot = SLOT.load(Ordering::Relaxed);
    if slot == u32::MAX {
        return 0;
    }
    let saved = k::GetLastError();
    let b = k::TlsGetValue(slot);
    k::SetLastError(saved);
    b
}

pub fn drop_state() {
    let slot = SLOT.load(Ordering::Relaxed);
    if let Some(b) = HeapBlock::from_raw(state_if_any()) {
        k::TlsSetValue(slot, 0);
        drop(b);
    }
}

/// A field ([`ts`]) of this thread's state; 0 if it has none.
pub fn ts_get<F: Pod + Default>(field: fn(GuestPtr<ThreadState>) -> GuestPtr<F>) -> F {
    let b = state_if_any();
    if b == 0 { F::default() } else { field(GuestPtr::new(b)).read() }
}

/// Set a field ([`ts`]) of this thread's state, made on first use.
pub fn ts_set<F: Pod>(field: fn(GuestPtr<ThreadState>) -> GuestPtr<F>, v: F) {
    let b = state();
    if b != 0 {
        field(GuestPtr::new(b)).write(v);
    }
}

/// Set a field ([`ts`]) of this thread's state: what it was.
pub fn ts_replace<F: Pod + Default>(field: fn(GuestPtr<ThreadState>) -> GuestPtr<F>, v: F) -> F {
    let was = ts_get(field);
    ts_set(field, v);
    was
}

// ------------------------------------------------------------ strings

/// A NUL-terminated UTF-16 string on the heap.
pub struct Wide(HeapBlock);

impl Wide {
    pub fn of(units: impl Iterator<Item = u16>) -> Option<Wide> {
        let mut buf = [0u16; 600];
        let mut n = 0;
        for u in units {
            if n + 1 >= buf.len() {
                return None;
            }
            buf[n] = u;
            n += 1;
        }
        let b = HeapBlock::new_zeroed(2 * (n as u64 + 1))?;
        let units = GuestPtr::<u16>::new(b.addr());
        for (i, &u) in buf[..n].iter().enumerate() {
            units.add(i).write(u);
        }
        Some(Wide(b))
    }

    /// The string's address.
    pub fn addr(&self) -> u64 {
        self.0.addr()
    }
}

/// The units of the NUL-terminated string at `p`.
pub fn units(p: u64) -> impl Iterator<Item = u16> + Clone {
    let n = if p == 0 { 0 } else { ptr::wcslen(p) };
    ptr::GuestSlice::new(GuestPtr::<u16>::new(p), n).iter()
}

/// A static counter's next value (never 0).
pub fn next(c: &AtomicU64) -> u64 {
    c.fetch_add(1, Ordering::Relaxed) + 1
}
