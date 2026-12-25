//! Shared COM helpers: vtables, foreign IUnknown calls, GUIDs, critical
//! sections, PROPVARIANTs and the log.

use alloc::vec::Vec;

use guest_common::log::Once;
use mfcore::{Guid, hr, vt};

use guest_common::field;

use crate::imports::{self as k, CoTaskBlock, HeapBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, PTR_BYTES, read_ptr, write_ptr};
use crate::store::Owned;

/// A vtable on the heap holding `fns`, built once at attach; 0 without
/// memory.
pub fn vtable(fns: &[u64]) -> u64 {
    HeapBlock::new_zeroed(PTR_BYTES * fns.len() as u64).map_or(0, |v| {
        for (i, &f) in fns.iter().enumerate() {
            write_ptr(v.addr() + PTR_BYTES * i as u64, f);
        }
        v.into_raw()
    })
}

/// Method `slot` of the COM object `o`.
pub fn method(o: u64, slot: u64) -> u64 {
    read_ptr(read_ptr(o) + PTR_BYTES * slot)
}

pub fn query_interface(o: u64, iid: u64, out: u64) -> u32 {
    ptr::call3(method(o, 0), o, iid, out) as u32
}

pub fn add_ref(o: u64) {
    if o != 0 {
        ptr::call1(method(o, 1), o);
    }
}

pub fn release(o: u64) {
    if o != 0 {
        ptr::call1(method(o, 2), o);
    }
}

pub fn read_guid(addr: u64) -> Guid {
    let mut g = [0u8; 16];
    g.copy_from_slice(ptr::bytes(addr, 16));
    g
}

pub fn write_guid(addr: u64, g: &Guid) {
    ptr::write_bytes(GuestPtr::new(addr), g);
}

/// The answer to QueryInterface on one of our objects `this` that
/// implements `iids`: AddRef through `add`, or E_NOINTERFACE.
pub fn qi(this: u64, iid: u64, out: u64, iids: &[Guid], add: extern "system" fn(nt_types::Ptr) -> u32) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let want = read_guid(iid);
    if iids.contains(&want) {
        add(nt_types::narrow(this));
        write_ptr(out, this);
        hr::S_OK
    } else {
        write_ptr(out, 0);
        hr::E_NOINTERFACE
    }
}

// ------------------------------------------------------------ critical sections

pub fn cs_init(cs: u64) {
    k::RtlInitializeCriticalSection(cs);
}
pub fn cs_enter(cs: u64) {
    k::RtlEnterCriticalSection(cs);
}
pub fn cs_leave(cs: u64) {
    k::RtlLeaveCriticalSection(cs);
}
pub fn cs_delete(cs: u64) {
    k::RtlDeleteCriticalSection(cs);
}

// ------------------------------------------------------------ PROPVARIANT

/// A `PROPVARIANT`: its type and its value, 16 bytes on x64 and 8 on x86.
/// The value's start holds a scalar or a pointer, or a counted array
/// (`caub`): the count, then the pointer in the second pointer-sized word.
#[repr(C)]
pub struct Pv {
    pub vt: u16,
    pub reserved: [u16; 3],
    pub value: [nt_types::Ptr; 2],
}

/// `PROPVARIANT`'s size.
pub const PV_SIZE: usize = size_of::<Pv>();

/// Where the value of the PROPVARIANT at `pv` is, and its second word.
fn value_at(pv: u64) -> (u64, u64) {
    let at = field!(pv_at(pv), Pv.value).addr();
    (at, at + PTR_BYTES)
}

fn pv_at(pv: u64) -> GuestPtr<Pv> {
    GuestPtr::new(pv)
}

/// The guest's wide string of `len` units at `addr`, copied; `None`
/// without memory.
pub fn wide_vec(addr: u64, len: usize) -> Option<Vec<u16, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(len).ok()?;
    v.extend(GuestSlice::new(GuestPtr::<u16>::new(addr), len).iter());
    Some(v)
}

/// The guest's `len` bytes at `addr`, copied.
pub fn byte_vec(addr: u64, len: usize) -> Option<Vec<u8, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(len).ok()?;
    v.extend_from_slice(ptr::bytes(addr, len));
    Some(v)
}

/// The value in the PROPVARIANT at `pv`, copied (an interface without a
/// new reference). Err: MF_E_INVALIDTYPE for a type attributes cannot
/// hold, E_OUTOFMEMORY.
pub fn read_pv(pv: u64) -> Result<Owned, u32> {
    let p = pv_at(pv);
    let (at, second) = value_at(pv);
    Ok(match field!(p, Pv.vt).read() {
        vt::UINT32 => Owned::U32(ptr::read_u32(at)),
        vt::UINT64 => Owned::U64(ptr::read_u64(at)),
        vt::DOUBLE => Owned::F64(f64::from_bits(ptr::read_u64(at))),
        vt::GUID => {
            let p = read_ptr(at);
            if p == 0 {
                return Err(hr::E_INVALIDARG);
            }
            Owned::Guid(read_guid(p))
        }
        vt::STRING => {
            let p = read_ptr(at);
            if p == 0 {
                return Err(hr::E_INVALIDARG);
            }
            Owned::Str(wide_vec(p, ptr::wcslen(p)).ok_or(hr::E_OUTOFMEMORY)?)
        }
        vt::BLOB => {
            let n = ptr::read_u32(at) as usize;
            let b = read_ptr(second);
            Owned::Blob(if n == 0 {
                Vec::new_in(ProcessHeap::new())
            } else {
                byte_vec(b, n).ok_or(hr::E_OUTOFMEMORY)?
            })
        }
        vt::IUNKNOWN => Owned::Unknown(read_ptr(at)),
        _ => return Err(hr::MF_E_INVALIDTYPE),
    })
}

/// A CoTaskMem copy of `bytes`; 0 without memory.
pub fn co_copy(bytes: &[u8]) -> u64 {
    let Some(b) = CoTaskBlock::new(bytes.len().max(1) as u64) else { return 0 };
    ptr::write_bytes(GuestPtr::new(b.addr()), bytes);
    b.into_raw()
}

/// A CoTaskMem copy of the wide string `s` and its NUL; 0 without memory.
pub fn co_wide(s: &[u16]) -> u64 {
    let Some(b) = CoTaskBlock::new(2 * (s.len() as u64 + 1)) else { return 0 };
    let w = GuestPtr::<u16>::new(b.addr());
    GuestSlice::new(w, s.len()).copy_from(s);
    w.add(s.len()).write(0);
    b.into_raw()
}

/// Write `v` into the PROPVARIANT at `pv` as the caller's to clear.
pub fn write_pv(pv: u64, v: &Owned) -> u32 {
    ptr::fill(pv, PV_SIZE as u64, 0);
    let (at, second) = value_at(pv);
    match v {
        Owned::U32(x) => ptr::write_u32(at, *x),
        Owned::U64(x) => ptr::write_u64(at, *x),
        Owned::F64(x) => ptr::write_u64(at, x.to_bits()),
        Owned::Guid(g) => {
            let p = co_copy(g);
            if p == 0 {
                return hr::E_OUTOFMEMORY;
            }
            write_ptr(at, p);
        }
        Owned::Str(s) => {
            let p = co_wide(s);
            if p == 0 {
                return hr::E_OUTOFMEMORY;
            }
            write_ptr(at, p);
        }
        Owned::Blob(b) => {
            let p = co_copy(b);
            if p == 0 {
                return hr::E_OUTOFMEMORY;
            }
            ptr::write_u32(at, b.len() as u32);
            write_ptr(second, p);
        }
        Owned::Unknown(p) => {
            add_ref(*p);
            write_ptr(at, *p);
        }
    }
    field!(pv_at(pv), Pv.vt).write(v.view().vt());
    hr::S_OK
}

/// PropVariantClear for the types [`write_pv`] writes.
pub fn clear_pv(pv: u64) {
    let p = pv_at(pv);
    let (at, second) = value_at(pv);
    match field!(p, Pv.vt).read() {
        vt::GUID | vt::STRING => drop(CoTaskBlock::from_raw(read_ptr(at))),
        vt::BLOB => drop(CoTaskBlock::from_raw(read_ptr(second))),
        vt::IUNKNOWN => release(read_ptr(at)),
        _ => {}
    }
    ptr::fill(pv, PV_SIZE as u64, 0);
}

// ------------------------------------------------------------ the log

pub use guest_common::log::log;

static NOTED: Once = Once::new();

/// Log `parts` once per process under `bit`.
pub fn once(bit: u64, parts: &[&[u8]]) {
    NOTED.log(bit, parts);
}
