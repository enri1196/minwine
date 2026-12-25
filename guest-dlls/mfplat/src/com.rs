//! Shared COM helpers: vtables, foreign IUnknown calls, PROPVARIANTs and the
//! log.

use alloc::vec::Vec;

use guest_common::log::Once;
use mfcore::{Guid, hr, vt};
use nt_types::{Ptr, narrow, wide};

use guest_common::field;

use crate::imports::{CoTaskBlock, HeapBlock, ProcessHeap};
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

/// The answer to QueryInterface on one of our objects `this` that
/// implements `iids`: AddRef through `add`, or E_NOINTERFACE.
pub fn qi<T>(
    this: GuestPtr<T>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<Ptr>,
    iids: &[Guid],
    add: extern "system" fn(GuestPtr<T>) -> u32,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    let want = iid.read();
    if iids.contains(&want) {
        add(this);
        out.write(this.arg());
        hr::S_OK
    } else {
        out.write(0);
        hr::E_NOINTERFACE
    }
}

// ------------------------------------------------------------ PROPVARIANT

/// A `PROPVARIANT`: its type and its value, 16 bytes on x64 and 8 on x86.
/// The value's start holds a scalar or a pointer, or a counted array
/// (`caub`): the count, then the pointer in the second pointer-sized word.
#[repr(C)]
#[derive(Default)]
pub struct Pv {
    pub vt: u16,
    pub reserved: [u16; 3],
    pub value: [nt_types::Ptr; 2],
}

/// Where the value of the PROPVARIANT at `pv` is, and its second word.
fn value_at(pv: GuestPtr<Pv>) -> (GuestPtr<Ptr>, GuestPtr<Ptr>) {
    let at = field!(pv, Pv.value).cast::<Ptr>();
    (at, at.add(1))
}

/// Empty the PROPVARIANT at `pv`.
fn zero_pv(pv: GuestPtr<Pv>) {
    ptr::fill(pv.addr(), size_of::<Pv>() as u64, 0);
}

/// The guest's wide string at `s`, up to its NUL, copied; `None` without
/// memory.
pub fn wide_vec(s: GuestPtr<u16>) -> Option<Vec<u16, ProcessHeap>> {
    let len = ptr::wcslen(s.addr());
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(len).ok()?;
    v.extend(GuestSlice::new(s, len).iter());
    Some(v)
}

/// The guest's `len` bytes at `b`, copied.
pub fn byte_vec(b: GuestPtr<u8>, len: usize) -> Option<Vec<u8, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(len).ok()?;
    v.extend_from_slice(ptr::bytes(b.addr(), len));
    Some(v)
}

/// The value in the PROPVARIANT at `pv`, copied (an interface without a
/// new reference). Err: MF_E_INVALIDTYPE for a type attributes cannot
/// hold, E_OUTOFMEMORY.
pub fn read_pv(pv: GuestPtr<Pv>) -> Result<Owned, u32> {
    let (at, second) = value_at(pv);
    Ok(match field!(pv, Pv.vt).read() {
        vt::UINT32 => Owned::U32(at.cast().read()),
        vt::UINT64 => Owned::U64(at.cast().read()),
        vt::DOUBLE => Owned::F64(f64::from_bits(at.cast().read())),
        vt::GUID => {
            let p = GuestPtr::<Guid>::new(wide(at.read()));
            if p.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            Owned::Guid(p.read())
        }
        vt::STRING => {
            let p = GuestPtr::<u16>::new(wide(at.read()));
            if p.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            Owned::Str(wide_vec(p).ok_or(hr::E_OUTOFMEMORY)?)
        }
        vt::BLOB => {
            let n = at.cast::<u32>().read() as usize;
            let b = GuestPtr::new(wide(second.read()));
            Owned::Blob(if n == 0 {
                Vec::new_in(ProcessHeap::new())
            } else {
                byte_vec(b, n).ok_or(hr::E_OUTOFMEMORY)?
            })
        }
        vt::IUNKNOWN => Owned::Unknown(wide(at.read())),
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
pub fn write_pv(pv: GuestPtr<Pv>, v: &Owned) -> u32 {
    zero_pv(pv);
    let (at, second) = value_at(pv);
    match v {
        Owned::U32(x) => at.cast().write(*x),
        Owned::U64(x) => at.cast().write(*x),
        Owned::F64(x) => at.cast().write(x.to_bits()),
        Owned::Guid(g) => {
            let p = co_copy(g);
            if p == 0 {
                return hr::E_OUTOFMEMORY;
            }
            at.write(narrow(p));
        }
        Owned::Str(s) => {
            let p = co_wide(s);
            if p == 0 {
                return hr::E_OUTOFMEMORY;
            }
            at.write(narrow(p));
        }
        Owned::Blob(b) => {
            let p = co_copy(b);
            if p == 0 {
                return hr::E_OUTOFMEMORY;
            }
            at.cast().write(b.len() as u32);
            second.write(narrow(p));
        }
        Owned::Unknown(p) => {
            add_ref(*p);
            at.write(narrow(*p));
        }
    }
    field!(pv, Pv.vt).write(v.view().vt());
    hr::S_OK
}

/// PropVariantClear for the types [`write_pv`] writes.
pub fn clear_pv(pv: GuestPtr<Pv>) {
    let (at, second) = value_at(pv);
    match field!(pv, Pv.vt).read() {
        vt::GUID | vt::STRING => drop(CoTaskBlock::from_raw(wide(at.read()))),
        vt::BLOB => drop(CoTaskBlock::from_raw(wide(second.read()))),
        vt::IUNKNOWN => release(wide(at.read())),
        _ => {}
    }
    zero_pv(pv);
}

// ------------------------------------------------------------ the log

pub use guest_common::log::log;

static NOTED: Once = Once::new();

/// Log `parts` once per process under `bit`.
pub fn once(bit: u64, parts: &[&[u8]]) {
    NOTED.log(bit, parts);
}
