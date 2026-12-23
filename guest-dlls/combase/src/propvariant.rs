//! `PropVariantClear` (D435) over `com::propvariant`'s rules, with
//! combase's CoTaskMem and BSTR functions.

use core::mem::size_of;

use com::bstr::Header;
use com::hr;
use com::propvariant::{self as pv, Element, Plan};
use guest_common::field;
use nt_types::abi::{ClipData, PropVariant, VersionedStream};

use crate::base;
use crate::errorinfo::bstr_free;
use crate::imports as k;
use crate::memory::CoTaskBlock;
use crate::ptr::{self, GuestPtr, read_ptr, write_ptr};
use nt_types::Ptr;

// `com::propvariant`'s strides are these structs' sizes.
const _: () = assert!(size_of::<PropVariant>() as u64 == pv::SIZE);
const _: () = assert!(size_of::<ClipData>() == nt_types::pick(16, 12));

/// The PROPVARIANT at `v`.
fn var(v: u64) -> GuestPtr<PropVariant> {
    GuestPtr::new(v)
}

/// The value or the pointer.
fn value(v: u64) -> u64 {
    nt_types::wide(field!(var(v), PropVariant.value).read())
}

/// A counted arm's count (`cElems`, `cbSize`): the value's low `DWORD`.
fn count(v: u64) -> u32 {
    field!(var(v), PropVariant.value).cast::<u32>().read()
}

/// A counted arm's pointer (`pBlobData`, `pElems`).
fn data(v: u64) -> u64 {
    nt_types::wide(field!(var(v), PropVariant.data).read())
}

fn release(p: u64) {
    if p != 0 {
        base::release(p);
    }
}

/// oleaut32's export `name` (NUL-terminated), loaded at its first use and
/// kept in `cache` (combase does not import oleaut32); 0 when it cannot be
/// had.
fn oleaut32_proc(cache: &core::sync::atomic::AtomicU64, name: &[u8]) -> u64 {
    let p = cache.load(core::sync::atomic::Ordering::Acquire);
    if p != 0 {
        return p;
    }
    let mut dll = [0u16; 13];
    for (d, c) in dll.iter_mut().zip("oleaut32.dll".encode_utf16()) {
        *d = c;
    }
    let m = k::LoadLibraryExW(ptr::addr_of(&mut dll), 0, 0);
    if m == 0 {
        return 0;
    }
    let mut sym = [0u8; 20];
    sym[..name.len()].copy_from_slice(name);
    let p = k::GetProcAddress(m, ptr::addr_of(&mut sym));
    cache.store(p, core::sync::atomic::Ordering::Release);
    p
}

/// oleaut32's `SafeArrayDestroy`, loaded at the first SAFEARRAY.
fn safe_array_destroy() -> u64 {
    static PROC: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    oleaut32_proc(&PROC, b"SafeArrayDestroy\0")
}

/// oleaut32's `SafeArrayCopy`, loaded at the first SAFEARRAY copied (D907).
fn safe_array_copy() -> u64 {
    static PROC: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    oleaut32_proc(&PROC, b"SafeArrayCopy\0")
}

/// Free a `CLIPDATA` block's data (its `pClipData`).
fn free_clip_data(clip: u64) {
    if clip != 0 {
        drop(CoTaskBlock::from_raw(nt_types::wide(field!(GuestPtr::<ClipData>::new(clip), ClipData.clip_data).read())));
    }
}

/// How deep vectors of PROPVARIANTs are cleared; deeper elements are only
/// zeroed.
const MAX_DEPTH: u32 = 64;

/// Free what the PROPVARIANT at `v`, of type plan `plan`, owns.
fn free(v: u64, plan: Plan, depth: u32) {
    let p = value(v);
    match plan {
        Plan::Nothing => {}
        Plan::Bstr => bstr_free(p),
        Plan::CoTask => drop(CoTaskBlock::from_raw(p)),
        Plan::Blob => drop(CoTaskBlock::from_raw(data(v))),
        Plan::Interface => release(p),
        Plan::ClipData => {
            free_clip_data(p);
            drop(CoTaskBlock::from_raw(p));
        }
        Plan::SafeArray => {
            if p != 0 {
                ptr::call1(safe_array_destroy(), p);
            }
        }
        Plan::VersionedStream => {
            if p != 0 {
                release(nt_types::wide(field!(GuestPtr::<VersionedStream>::new(p), VersionedStream.stream).read()));
            }
            drop(CoTaskBlock::from_raw(p));
        }
        Plan::Vector { size, each } => {
            let (count, elems) = (u64::from(count(v)), data(v));
            if elems != 0 {
                for i in 0..count {
                    let e = elems + i * size;
                    match each {
                        Element::Nothing => {}
                        Element::Bstr => bstr_free(read_ptr(e)),
                        Element::CoTask => drop(CoTaskBlock::from_raw(read_ptr(e))),
                        Element::ClipData => free_clip_data(e),
                        // Each element as PropVariantClear clears it, its
                        // result not kept (Wine's order).
                        Element::PropVariant => {
                            clear(e, depth + 1);
                        }
                    }
                }
            }
            drop(CoTaskBlock::from_raw(elems));
        }
    }
}

/// Clear the PROPVARIANT at `v`: free what it owns and zero it; a type
/// [`pv::plan`] refuses frees nothing.
fn clear(v: u64, depth: u32) -> u32 {
    let plan = pv::plan(field!(var(v), PropVariant.vt).read());
    let hr = match plan {
        // A SAFEARRAY needs oleaut32.
        Some(Plan::SafeArray) if value(v) != 0 && safe_array_destroy() == 0 => hr::STG_E_INVALIDPARAMETER,
        Some(p) => {
            if depth <= MAX_DEPTH {
                free(v, p, depth);
            }
            hr::S_OK
        }
        None => hr::STG_E_INVALIDPARAMETER,
    };
    var(v).write(PropVariant::default());
    hr
}

/// `HRESULT PropVariantClear(PROPVARIANT *pvar)`: frees what the value owns
/// and zeroes the PROPVARIANT (`VT_EMPTY`). NULL is S_OK. A type it does
/// not know is `STG_E_INVALIDPARAMETER`: nothing is freed and the
/// PROPVARIANT is zeroed all the same (as the oracle Wine 11.22 does;
/// D435). The elements of a vector of PROPVARIANTs are cleared each the
/// same way, their results not kept.
#[unsafe(no_mangle)]
pub extern "system" fn PropVariantClear(v: Ptr) -> u32 {
    let v = nt_types::wide(v);
    if v == 0 {
        return hr::S_OK;
    }
    clear(v, 0)
}

// ------------------------------------------------------------ PropVariantCopy (D907)

/// A CoTaskMem copy of the `n` bytes at `src`; `Err(E_OUTOFMEMORY)`
/// without memory. NULL stays NULL.
fn co_task_copy(src: u64, n: u64) -> Result<u64, u32> {
    if src == 0 {
        return Ok(0);
    }
    let b = CoTaskBlock::new(n.max(1)).ok_or(hr::E_OUTOFMEMORY)?;
    ptr::copy(b.addr(), src, n);
    Ok(b.into_raw())
}

/// A copy of the CoTaskMem string at `p` (`wide`: UTF-16), its NUL
/// included.
fn string_copy(p: u64, wide: bool) -> Result<u64, u32> {
    if p == 0 {
        return Ok(0);
    }
    let n = if wide { 2 * (ptr::wcslen(p) as u64 + 1) } else { ptr::strlen(p) as u64 + 1 };
    co_task_copy(p, n)
}

/// A copy of the BSTR at `p`, by its byte length (embedded NULs kept).
fn bstr_copy(p: u64) -> Result<u64, u32> {
    if p == 0 {
        return Ok(0);
    }
    let len = field!(GuestPtr::<Header>::new(p - com::bstr::HEADER), Header.byte_len).read();
    let size = com::bstr::block_size(u64::from(len)).ok_or(hr::E_OUTOFMEMORY)?;
    let b = crate::imports::HeapBlock::new(size).ok_or(hr::E_OUTOFMEMORY)?;
    field!(GuestPtr::<Header>::new(b.addr()), Header.byte_len).write(len);
    let q = b.addr() + com::bstr::HEADER;
    ptr::copy(q, p, u64::from(len));
    GuestPtr::<u16>::new(q + u64::from(len)).write(0);
    Ok(b.into_raw() + com::bstr::HEADER)
}

/// A copy of the `CLIPDATA` at `src` into `dst` (both in place): its
/// `cbSize` counts the `ulClipFmt` word before the data (Learn's CLIPDATA).
fn clip_copy(dst: u64, src: u64) -> Result<(), u32> {
    let (s, d) = (GuestPtr::<ClipData>::new(src), GuestPtr::<ClipData>::new(dst));
    let size = field!(s, ClipData.size).read();
    let data = co_task_copy(nt_types::wide(field!(s, ClipData.clip_data).read()), u64::from(size.saturating_sub(4)))?;
    field!(d, ClipData.size).write(size);
    field!(d, ClipData.clip_fmt).write(field!(s, ClipData.clip_fmt).read());
    field!(d, ClipData.clip_data).write(nt_types::narrow(data));
    Ok(())
}

/// Make the PROPVARIANT at `dst`, already a byte copy of `src`, own copies
/// of what `src` owns. On an error what was copied stays for `clear` to
/// free: each pointer is either the copy or NULL.
fn deep_copy(dst: u64, src: u64, vt: u16, plan: Plan, depth: u32) -> Result<(), u32> {
    let v = value(src);
    let set = |p: u64| field!(var(dst), PropVariant.value).write(nt_types::narrow(p));
    match plan {
        Plan::Nothing => {}
        Plan::Bstr => {
            set(0);
            set(bstr_copy(v)?);
        }
        Plan::CoTask => {
            set(0);
            set(match vt {
                pv::VT_LPSTR => string_copy(v, false)?,
                pv::VT_LPWSTR => string_copy(v, true)?,
                _ => co_task_copy(v, 16)?,
            });
        }
        Plan::Blob => {
            field!(var(dst), PropVariant.data).write(0);
            let d = co_task_copy(data(src), u64::from(count(src)))?;
            field!(var(dst), PropVariant.data).write(nt_types::narrow(d));
        }
        Plan::Interface => {
            if v != 0 {
                base::add_ref(v);
            }
        }
        Plan::ClipData => {
            set(0);
            if v != 0 {
                let b = CoTaskBlock::new(size_of::<ClipData>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
                GuestPtr::<ClipData>::new(b.addr()).write(ClipData::default());
                let c = b.into_raw();
                set(c);
                clip_copy(c, v)?;
            }
        }
        Plan::VersionedStream => {
            set(0);
            if v != 0 {
                let c = co_task_copy(v, size_of::<VersionedStream>() as u64)?;
                let stream = field!(GuestPtr::<VersionedStream>::new(c), VersionedStream.stream).read();
                if stream != 0 {
                    base::add_ref(nt_types::wide(stream));
                }
                set(c);
            }
        }
        Plan::SafeArray => {
            set(0);
            if v != 0 {
                let f = safe_array_copy();
                if f == 0 {
                    return Err(hr::STG_E_INVALIDPARAMETER);
                }
                let mut out = 0u64;
                let r = ptr::call2(f, v, ptr::addr_of(&mut out)) as u32;
                if base::failed(r) {
                    return Err(r);
                }
                set(out);
            }
        }
        Plan::Vector { size, each } => {
            let (n, elems) = (u64::from(count(src)), data(src));
            field!(var(dst), PropVariant.data).write(0);
            if elems == 0 {
                return Ok(());
            }
            let total = n.checked_mul(size).ok_or(hr::E_OUTOFMEMORY)?;
            let b = CoTaskBlock::new(total.max(1)).ok_or(hr::E_OUTOFMEMORY)?;
            let copy = b.addr();
            // Owned pointers zeroed first, so a failure part way leaves
            // nothing `clear` would free twice.
            if each == Element::Nothing {
                ptr::copy(copy, elems, total);
            } else {
                ptr::fill(copy, total, 0);
            }
            field!(var(dst), PropVariant.data).write(nt_types::narrow(b.into_raw()));
            for i in 0..n {
                let (d, e) = (copy + i * size, elems + i * size);
                match each {
                    Element::Nothing => {}
                    Element::Bstr => write_ptr(d, bstr_copy(read_ptr(e))?),
                    Element::CoTask => write_ptr(d, string_copy(read_ptr(e), vt & !pv::VT_VECTOR == pv::VT_LPWSTR)?),
                    Element::ClipData => clip_copy(d, e)?,
                    Element::PropVariant => {
                        let r = copy_into(d, e, depth + 1);
                        if base::failed(r) {
                            return Err(r);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Copy the PROPVARIANT at `src` into `dst`; on an error `dst` is cleared
/// (inferred) and the error returned.
fn copy_into(dst: u64, src: u64, depth: u32) -> u32 {
    let vt = field!(var(src), PropVariant.vt).read();
    let Some(plan) = pv::plan(vt).filter(|_| depth <= MAX_DEPTH) else {
        var(dst).write(PropVariant::default());
        return hr::STG_E_INVALIDPARAMETER;
    };
    var(dst).write(var(src).read());
    match deep_copy(dst, src, vt, plan, depth) {
        Ok(()) => hr::S_OK,
        Err(e) => {
            clear(dst, depth);
            e
        }
    }
}

/// `HRESULT PropVariantCopy(PROPVARIANT *pvarDest, const PROPVARIANT
/// *pvarSrc)` (D907): Learn's deep copy. The value is copied as
/// `PropVariantClear` would free it: strings, BSTRs (by their length),
/// CLSIDs, blobs, CLIPDATA, versioned streams and vectors are copied,
/// interfaces get a reference (`AddRef`), a SAFEARRAY goes through
/// oleaut32's `SafeArrayCopy`, a `VT_BYREF` value is copied as the pointer.
/// `pvarDest` is not cleared first (Learn: it is overwritten). A type
/// `PropVariantClear` refuses is `STG_E_INVALIDPARAMETER` with `pvarDest`
/// zeroed (inferred); out of memory is `E_OUTOFMEMORY`.
#[unsafe(no_mangle)]
pub extern "system" fn PropVariantCopy(dst: Ptr, src: Ptr) -> u32 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    copy_into(dst, src, 0)
}
