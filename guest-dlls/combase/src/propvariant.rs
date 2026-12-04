//! `PropVariantClear` (D435) over `com::propvariant`'s rules, with
//! combase's CoTaskMem and BSTR functions.

use core::mem::size_of;

use com::hr;
use com::propvariant::{self as pv, Element, Plan};
use guest_common::field;
use nt_types::abi::{ClipData, PropVariant, VersionedStream};

use crate::base;
use crate::errorinfo::bstr_free;
use crate::imports as k;
use crate::memory::CoTaskBlock;
use crate::ptr::{self, GuestPtr, read_u64};

// `com::propvariant`'s strides are these structs' sizes.
const _: () = assert!(size_of::<PropVariant>() as u64 == pv::SIZE);
const _: () = assert!(size_of::<ClipData>() == 16);

/// The PROPVARIANT at `v`.
fn var(v: u64) -> GuestPtr<PropVariant> {
    GuestPtr::new(v)
}

/// The value or the pointer.
fn value(v: u64) -> u64 {
    field!(var(v), PropVariant.value).read()
}

/// A counted arm's count (`cElems`, `cbSize`): the value's low `DWORD`.
fn count(v: u64) -> u32 {
    field!(var(v), PropVariant.value).cast::<u32>().read()
}

/// A counted arm's pointer (`pBlobData`, `pElems`).
fn data(v: u64) -> u64 {
    field!(var(v), PropVariant.data).read()
}

fn release(p: u64) {
    if p != 0 {
        base::release(p);
    }
}

/// oleaut32's `SafeArrayDestroy`, loaded at the first SAFEARRAY (combase
/// does not import oleaut32); 0 when it cannot be had.
fn safe_array_destroy() -> u64 {
    static PROC: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    let p = PROC.load(core::sync::atomic::Ordering::Acquire);
    if p != 0 {
        return p;
    }
    let mut name = [0u16; 13];
    for (d, c) in name.iter_mut().zip("oleaut32.dll".encode_utf16()) {
        *d = c;
    }
    let m = k::LoadLibraryExW(ptr::addr_of(&mut name), 0, 0);
    if m == 0 {
        return 0;
    }
    let mut sym = *b"SafeArrayDestroy\0";
    let p = k::GetProcAddress(m, ptr::addr_of(&mut sym));
    PROC.store(p, core::sync::atomic::Ordering::Release);
    p
}

/// Free a `CLIPDATA` block's data (its `pClipData`).
fn free_clip_data(clip: u64) {
    if clip != 0 {
        drop(CoTaskBlock::from_raw(field!(GuestPtr::<ClipData>::new(clip), ClipData.clip_data).read()));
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
                release(field!(GuestPtr::<VersionedStream>::new(p), VersionedStream.stream).read());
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
                        Element::Bstr => bstr_free(read_u64(e)),
                        Element::CoTask => drop(CoTaskBlock::from_raw(read_u64(e))),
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
pub extern "system" fn PropVariantClear(v: u64) -> u32 {
    if v == 0 {
        return hr::S_OK;
    }
    clear(v, 0)
}
