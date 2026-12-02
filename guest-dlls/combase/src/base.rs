//! combase's shared helpers: the lock, the heap, vtables, calls through
//! interface pointers, and each thread's state (D318).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, addr_of, read_u32, read_u64, write_u32, write_u64};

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

// ------------------------------------------------------------ interfaces

/// Method `slot` of interface pointer `obj`.
pub fn method(obj: u64, slot: u64) -> u64 {
    read_u64(read_u64(obj) + 8 * slot)
}

pub fn add_ref(obj: u64) -> u32 {
    ptr::call1(method(obj, 1), obj) as u32
}

pub fn release(obj: u64) -> u32 {
    ptr::call1(method(obj, 2), obj) as u32
}

/// `obj->QueryInterface(iid)`: the interface or the HRESULT.
pub fn qi(obj: u64, iid: &[u8; 16]) -> Result<u64, u32> {
    let mut g = *iid;
    let mut out = 0u64;
    let hr = ptr::call3(method(obj, 0), obj, addr_of(&mut g), addr_of(&mut out)) as u32;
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
    for (i, b) in g.iter_mut().enumerate() {
        *b = ptr::read_u8(addr + i as u64);
    }
    g
}

pub fn write_guid(addr: u64, g: &[u8; 16]) {
    for (i, &b) in g.iter().enumerate() {
        ptr::write_u8(addr + i as u64, b);
    }
}

pub fn failed(hr: u32) -> bool {
    hr & 0x8000_0000 != 0
}

// ------------------------------------------------------------ thread state

/// Each thread's state, a heap block found through a TLS slot.
pub mod ts {
    /// Apartment index + 1, 0 for none.
    pub const APT: u64 = 0;
    /// `CoInitialize(Ex)` count.
    pub const INIT: u64 = 8;
    /// The thread's error object (`SetErrorInfo`).
    pub const ERRINFO: u64 = 16;
    /// `CoSetCancelObject`'s object.
    pub const CANCEL: u64 = 24;
    /// The calling thread of the incoming call this thread runs (0 for none
    /// or an MTA caller).
    pub const CALLER: u64 = 32;
    /// 1 on combase's MTA worker threads.
    pub const WORKER: u64 = 36;
    /// 1 on minwine's own DLL worker threads (`minwine_com_internal_thread`,
    /// D561): their MTA membership is not the program's.
    pub const INTERNAL: u64 = 40;
    pub const SIZE: u64 = 48;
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
        b = HeapBlock::new_zeroed(ts::SIZE).map_or(0, HeapBlock::into_raw);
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

pub fn ts_u64(field: u64) -> u64 {
    let b = state_if_any();
    if b == 0 { 0 } else { read_u64(b + field) }
}

pub fn ts_u32(field: u64) -> u32 {
    let b = state_if_any();
    if b == 0 { 0 } else { read_u32(b + field) }
}

pub fn set_ts_u64(field: u64, v: u64) {
    let b = state();
    if b != 0 {
        write_u64(b + field, v);
    }
}

pub fn set_ts_u32(field: u64, v: u32) {
    let b = state();
    if b != 0 {
        write_u32(b + field, v);
    }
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
        for (i, &u) in buf[..n].iter().enumerate() {
            ptr::write_u16(b.addr() + 2 * i as u64, u);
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
    (0..n as u64).map(move |i| ptr::read_u16(p + 2 * i))
}

/// A static counter's next value (never 0).
pub fn next(c: &AtomicU64) -> u64 {
    c.fetch_add(1, Ordering::Relaxed) + 1
}
