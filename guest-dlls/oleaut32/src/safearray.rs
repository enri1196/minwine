//! SAFEARRAYs (D321, run r5's safearray family).
//!
//! A descriptor (`SafeArray`: `cDims`, `fFeatures`, `cbElements`,
//! `cLocks`, `pvData`, then the bounds, the last dimension first) is
//! preceded by a `SafeArrayPrefix` (D693), 16 bytes that hold the
//! `VARTYPE` (at -4) or the IID (at -16). `SafeArrayCreateVector` puts the
//! data in the same block (`FADF_CREATEVECTOR`); otherwise it is a block
//! of its own.

use core::mem::size_of;

use com::hr;
use com::variant::vt;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, read_ptr, write_ptr, write_u16, write_u32};
use nt_types::abi::{SafeArray, SafeArrayBound, SafeArrayPrefix};

use crate::bstr;
use crate::imports::HeapBlock;
use crate::variant;
use nt_types::Ptr;

const FADF_HAVEIID: u16 = 0x40;
const FADF_HAVEVARTYPE: u16 = 0x80;
const FADF_BSTR: u16 = 0x100;
const FADF_UNKNOWN: u16 = 0x200;
const FADF_DISPATCH: u16 = 0x400;
const FADF_VARIANT: u16 = 0x800;
const FADF_CREATEVECTOR: u16 = 0x2000;

/// The prefix's bytes before the descriptor (D693).
const PRE: u64 = size_of::<SafeArrayPrefix>() as u64;

const IID_IUNKNOWN: [u8; 16] = com::guid::IID_IUNKNOWN;
const IID_IDISPATCH: [u8; 16] = com::guid::ole(0x0002_0400);

/// A pointer element's size.
const POINTER: u32 = size_of::<Ptr>() as u32;

/// The element size and type flags of `t`; `None` for a type an array
/// cannot hold.
fn layout(t: u16) -> Option<(u32, u16)> {
    Some(match t {
        vt::BSTR => (POINTER, FADF_BSTR | FADF_HAVEVARTYPE),
        vt::UNKNOWN => (POINTER, FADF_UNKNOWN | FADF_HAVEIID),
        vt::DISPATCH => (POINTER, FADF_DISPATCH | FADF_HAVEIID),
        vt::VARIANT => (size_of::<nt_types::abi::Variant>() as u32, FADF_VARIANT | FADF_HAVEVARTYPE),
        vt::DECIMAL => (16, FADF_HAVEVARTYPE),
        _ => (com::variant::scalar_size(t)? as u32, FADF_HAVEVARTYPE),
    })
}

/// The descriptor at `psa`.
fn sa(psa: u64) -> GuestPtr<SafeArray> {
    GuestPtr::new(psa)
}

/// The prefix before the descriptor at `psa`.
fn prefix(psa: u64) -> GuestPtr<SafeArrayPrefix> {
    GuestPtr::new(psa - PRE)
}

fn dims(psa: u64) -> u32 {
    u32::from(field!(sa(psa), SafeArray.dims).read())
}

fn features(psa: u64) -> u16 {
    field!(sa(psa), SafeArray.features).read()
}

fn elem_size(psa: u64) -> u64 {
    u64::from(field!(sa(psa), SafeArray.element_size).read())
}

fn data(psa: u64) -> u64 {
    nt_types::wide(field!(sa(psa), SafeArray.data).read())
}

/// Bound `i` as stored (the last dimension is stored first).
fn bound_at(psa: u64, i: u32) -> GuestPtr<SafeArrayBound> {
    field!(sa(psa), SafeArray.bounds).cast::<SafeArrayBound>().add(i as usize)
}

/// Bound `i` as stored: (count, lbound).
fn bound(psa: u64, i: u32) -> (u32, i32) {
    let b = bound_at(psa, i).read();
    (b.elements, b.lbound)
}

fn count(psa: u64) -> u64 {
    (0..dims(psa)).fold(1u64, |acc, i| acc.saturating_mul(u64::from(bound(psa, i).0)))
}

/// The descriptor for `t` with `n` dimensions (`bounds` in the caller's
/// order) and `data` bytes of data in the same block, or 0.
fn descriptor(t: u16, n: u32, bounds: &[(u32, i32)], inline: bool) -> u64 {
    let Some((size, flags)) = layout(t) else { return 0 };
    let total: u64 = bounds.iter().fold(1u64, |a, b| a.saturating_mul(u64::from(b.0)));
    let desc = SafeArray::descriptor_size(n);
    let data = if inline { total.saturating_mul(u64::from(size)) } else { 0 };
    let Some(owner) = HeapBlock::new_zeroed(PRE + desc + data) else {
        return 0;
    };
    let block = owner.addr();
    let psa = block + PRE;
    let a = sa(psa);
    field!(a, SafeArray.dims).write(n as u16);
    field!(a, SafeArray.features).write(flags | if inline { FADF_CREATEVECTOR } else { 0 });
    field!(a, SafeArray.element_size).write(size);
    for (i, &(c, lb)) in bounds.iter().rev().enumerate() {
        bound_at(psa, i as u32).write(SafeArrayBound { elements: c, lbound: lb });
    }
    if flags & FADF_HAVEIID != 0 {
        let iid = if t == vt::DISPATCH { IID_IDISPATCH } else { IID_IUNKNOWN };
        prefix(psa).write(SafeArrayPrefix::of_iid(iid));
    } else {
        field!(prefix(psa), SafeArrayPrefix.vartype).write(u32::from(t));
    }
    if inline {
        field!(a, SafeArray.data).write(nt_types::narrow(psa + desc));
    } else {
        let Some(d) = HeapBlock::new_zeroed(total.saturating_mul(u64::from(size)).max(1)) else {
            return 0;
        };
        // The array's until `SafeArrayDestroy`.
        field!(a, SafeArray.data).write(nt_types::narrow(d.into_raw()));
    }
    // The caller's until `SafeArrayDestroy`.
    owner.into_raw() + PRE
}

/// `SAFEARRAY *SafeArrayCreate(VARTYPE vt, UINT cDims, SAFEARRAYBOUND *rgsabound)`
pub extern "system" fn SafeArrayCreate(t: u16, n: u32, bounds: Ptr) -> u64 {
    let bounds = nt_types::wide(bounds);
    if n == 0 || bounds == 0 || n > 64 || matches!(t, vt::EMPTY | vt::NULL) {
        return 0;
    }
    let given = GuestPtr::<SafeArrayBound>::new(bounds);
    let mut b = [(0u32, 0i32); 64];
    for (i, slot) in b.iter_mut().take(n as usize).enumerate() {
        let g = given.add(i).read();
        *slot = (g.elements, g.lbound);
    }
    descriptor(t, n, &b[..n as usize], false)
}

/// `SAFEARRAY *SafeArrayCreateVector(VARTYPE vt, LONG lLbound, ULONG cElements)`
pub extern "system" fn SafeArrayCreateVector(t: u16, lb: i32, n: u32) -> u64 {
    if matches!(t, vt::EMPTY | vt::NULL) {
        return 0;
    }
    descriptor(t, 1, &[(n, lb)], true)
}

/// The address of the element at the caller's indices (the first index is
/// the first dimension, which varies fastest).
fn element(psa: u64, indices: u64) -> Result<u64, u32> {
    let n = dims(psa);
    let mut off: u64 = 0;
    let mut stride: u64 = 1;
    for i in 0..n {
        let (c, lb) = bound(psa, n - 1 - i);
        let idx = GuestPtr::<i32>::new(indices).add(i as usize).read();
        let rel = i64::from(idx) - i64::from(lb);
        if rel < 0 || rel >= i64::from(c) {
            return Err(hr::DISP_E_BADINDEX);
        }
        off += rel as u64 * stride;
        stride = stride.saturating_mul(u64::from(c));
    }
    Ok(data(psa) + off * elem_size(psa))
}

/// `HRESULT SafeArrayPutElement(SAFEARRAY *psa, LONG *rgIndices, void *pv)`
pub extern "system" fn SafeArrayPutElement(psa: Ptr, indices: Ptr, pv: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    let indices = nt_types::wide(indices);
    let pv = nt_types::wide(pv);
    if psa == 0 || indices == 0 {
        return hr::E_INVALIDARG;
    }
    let at = match element(psa, indices) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let f = features(psa);
    if f & FADF_BSTR != 0 {
        let new = bstr::dup(pv);
        if pv != 0 && new == 0 {
            return hr::E_OUTOFMEMORY;
        }
        bstr::free(read_ptr(at));
        write_ptr(at, new);
    } else if f & (FADF_UNKNOWN | FADF_DISPATCH) != 0 {
        if pv != 0 {
            variant::add_ref(pv);
        }
        let old = read_ptr(at);
        write_ptr(at, pv);
        if old != 0 {
            variant::release(old);
        }
    } else if f & FADF_VARIANT != 0 {
        return variant::VariantCopy(nt_types::narrow(at), nt_types::narrow(pv));
    } else {
        ptr::copy(at, pv, elem_size(psa));
    }
    hr::S_OK
}

/// `HRESULT SafeArrayPtrOfIndex(SAFEARRAY *psa, LONG *rgIndices, void
/// **ppvData)`: the element's address.
pub extern "system" fn SafeArrayPtrOfIndex(psa: Ptr, indices: Ptr, out: Ptr) -> u32 {
    let (psa, indices, out) = (nt_types::wide(psa), nt_types::wide(indices), nt_types::wide(out));
    if psa == 0 || indices == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    match element(psa, indices) {
        Ok(at) => {
            write_ptr(out, at);
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `HRESULT SafeArrayGetElement(SAFEARRAY *psa, LONG *rgIndices, void *pv)`
pub extern "system" fn SafeArrayGetElement(psa: Ptr, indices: Ptr, pv: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    let indices = nt_types::wide(indices);
    let pv = nt_types::wide(pv);
    if psa == 0 || indices == 0 || pv == 0 {
        return hr::E_INVALIDARG;
    }
    let at = match element(psa, indices) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let f = features(psa);
    if f & FADF_BSTR != 0 {
        let v = read_ptr(at);
        let c = bstr::dup(v);
        if v != 0 && c == 0 {
            return hr::E_OUTOFMEMORY;
        }
        write_ptr(pv, c);
    } else if f & (FADF_UNKNOWN | FADF_DISPATCH) != 0 {
        let v = read_ptr(at);
        if v != 0 {
            variant::add_ref(v);
        }
        write_ptr(pv, v);
    } else if f & FADF_VARIANT != 0 {
        variant::VariantInit(nt_types::narrow(pv));
        return variant::VariantCopy(nt_types::narrow(pv), nt_types::narrow(at));
    } else {
        ptr::copy(pv, at, elem_size(psa));
    }
    hr::S_OK
}

/// `UINT SafeArrayGetDim(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayGetDim(psa: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    if psa == 0 { 0 } else { dims(psa) }
}

/// `UINT SafeArrayGetElemsize(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayGetElemsize(psa: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    if psa == 0 { 0 } else { field!(sa(psa), SafeArray.element_size).read() }
}

fn bound_of(psa: u64, n: u32, out: u64, upper: bool) -> u32 {
    if psa == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let d = dims(psa);
    if n == 0 || n > d {
        return hr::DISP_E_BADINDEX;
    }
    let (c, lb) = bound(psa, d - n);
    let v = if upper { lb.wrapping_add(c as i32).wrapping_sub(1) } else { lb };
    write_u32(out, v as u32);
    hr::S_OK
}

/// `HRESULT SafeArrayGetLBound(SAFEARRAY *psa, UINT nDim, LONG *plLbound)`
pub extern "system" fn SafeArrayGetLBound(psa: Ptr, n: u32, out: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    let out = nt_types::wide(out);
    bound_of(psa, n, out, false)
}

/// `HRESULT SafeArrayGetUBound(SAFEARRAY *psa, UINT nDim, LONG *plUbound)`
pub extern "system" fn SafeArrayGetUBound(psa: Ptr, n: u32, out: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    let out = nt_types::wide(out);
    bound_of(psa, n, out, true)
}

/// `HRESULT SafeArrayGetVartype(SAFEARRAY *psa, VARTYPE *pvt)`
pub extern "system" fn SafeArrayGetVartype(psa: Ptr, out: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    let out = nt_types::wide(out);
    if psa == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let f = features(psa);
    let t = if f & FADF_HAVEVARTYPE != 0 {
        field!(prefix(psa), SafeArrayPrefix.vartype).read() as u16
    } else if f & FADF_DISPATCH != 0 {
        vt::DISPATCH
    } else if f & FADF_UNKNOWN != 0 {
        vt::UNKNOWN
    } else {
        return hr::E_INVALIDARG;
    };
    write_u16(out, t);
    hr::S_OK
}

/// `HRESULT SafeArrayLock(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayLock(psa: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    if psa == 0 {
        return hr::E_INVALIDARG;
    }
    let locks = field!(sa(psa), SafeArray.locks);
    let n = locks.read();
    if n == u32::MAX {
        return hr::E_UNEXPECTED;
    }
    locks.write(n + 1);
    hr::S_OK
}

/// `HRESULT SafeArrayUnlock(SAFEARRAY *psa)`: `E_UNEXPECTED` when not
/// locked (run r5).
pub extern "system" fn SafeArrayUnlock(psa: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    if psa == 0 {
        return hr::E_INVALIDARG;
    }
    let locks = field!(sa(psa), SafeArray.locks);
    let n = locks.read();
    if n == 0 {
        return hr::E_UNEXPECTED;
    }
    locks.write(n - 1);
    hr::S_OK
}

/// `HRESULT SafeArrayAccessData(SAFEARRAY *psa, void **ppvData)`
pub extern "system" fn SafeArrayAccessData(psa: Ptr, out: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    let out = nt_types::wide(out);
    if psa == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let r = SafeArrayLock(nt_types::narrow(psa));
    if r == hr::S_OK {
        write_ptr(out, data(psa));
    }
    r
}

/// `HRESULT SafeArrayUnaccessData(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayUnaccessData(psa: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    SafeArrayUnlock(nt_types::narrow(psa))
}

/// Free each element's resources.
fn clear_elements(psa: u64) {
    let f = features(psa);
    let data = data(psa);
    let size = elem_size(psa);
    for i in 0..count(psa) {
        let at = data + i * size;
        if f & FADF_BSTR != 0 {
            bstr::free(read_ptr(at));
            write_ptr(at, 0);
        } else if f & (FADF_UNKNOWN | FADF_DISPATCH) != 0 {
            let p = read_ptr(at);
            if p != 0 {
                variant::release(p);
            }
            write_ptr(at, 0);
        } else if f & FADF_VARIANT != 0 {
            variant::VariantClear(nt_types::narrow(at));
        }
    }
}

/// `HRESULT SafeArrayDestroy(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayDestroy(psa: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    if psa == 0 {
        return hr::S_OK;
    }
    if field!(sa(psa), SafeArray.locks).read() != 0 {
        return hr::DISP_E_ARRAYISLOCKED;
    }
    clear_elements(psa);
    if features(psa) & FADF_CREATEVECTOR == 0 {
        drop(HeapBlock::from_raw(data(psa)));
    }
    drop(HeapBlock::from_raw(psa - PRE));
    hr::S_OK
}

/// `HRESULT SafeArrayCopy(SAFEARRAY *psa, SAFEARRAY **ppsaOut)`: a plain
/// copy, deep for owned elements.
pub extern "system" fn SafeArrayCopy(psa: Ptr, out: Ptr) -> u32 {
    let psa = nt_types::wide(psa);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    if psa == 0 {
        return hr::S_OK;
    }
    let mut t = 0u16;
    if SafeArrayGetVartype(nt_types::narrow(psa), nt_types::narrow(ptr::addr_of(&mut t))) != hr::S_OK {
        return hr::E_INVALIDARG;
    }
    let n = dims(psa);
    let mut b = [(0u32, 0i32); 64];
    for i in 0..n {
        b[i as usize] = bound(psa, n - 1 - i);
    }
    let c = descriptor(t, n, &b[..n as usize], false);
    if c == 0 {
        return hr::E_OUTOFMEMORY;
    }
    let f = features(psa);
    let (src, dst, size) = (data(psa), data(c), elem_size(psa));
    for i in 0..count(psa) {
        let (s, d) = (src + i * size, dst + i * size);
        if f & FADF_BSTR != 0 {
            write_ptr(d, bstr::dup(read_ptr(s)));
        } else if f & (FADF_UNKNOWN | FADF_DISPATCH) != 0 {
            let p = read_ptr(s);
            if p != 0 {
                variant::add_ref(p);
            }
            write_ptr(d, p);
        } else if f & FADF_VARIANT != 0 {
            variant::VariantCopy(nt_types::narrow(d), nt_types::narrow(s));
        } else {
            ptr::copy(d, s, size);
        }
    }
    write_ptr(out, c);
    hr::S_OK
}
