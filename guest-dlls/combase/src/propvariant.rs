//! `PropVariantClear` (D435) and `PropVariantCopy` (D907, D1487) over
//! `com::propvariant`'s rules, with combase's CoTaskMem and BSTRs.

use core::ffi::CStr;

use com::hr;
use com::propvariant::{self as pv, Element, Plan};
use guest_common::com::{Com, IRecordInfo, IUnknown, Record};
use guest_common::field;
use guest_common::object::{Answer, OK, check, code};
use nt_types::abi::{ClipData, PropVariant, VersionedStream};
use nt_types::{Ptr, wide};

use crate::base::Wide;
use crate::bstr::Bstr;
use crate::handle::{Loaded, export};
use crate::imports::RwLock;
use crate::memory::CoTaskBlock;
use crate::ptr::{self, BstrBlob, GuestFn, GuestPtr, GuestSlice, Signature, strlen, wide_str};

// `com::propvariant`'s strides are these structs' sizes.
const _: () = assert!(size_of::<PropVariant>() as u64 == pv::SIZE);
const _: () = assert!(size_of::<ClipData>() == nt_types::pick(16, 12));

/// How deep vectors of PROPVARIANTs are cleared and copied.
const MAX_DEPTH: u32 = 64;

// ------------------------------------------------------------ its parts

/// The value as a pointer.
fn pointer<T>(v: &PropVariant) -> GuestPtr<T> {
    GuestPtr::new(wide(v.value))
}

/// `VT_RECORD`'s description.
fn description(v: &PropVariant) -> GuestPtr<IRecordInfo> {
    GuestPtr::new(wide(v.data))
}

/// How many bytes or elements a counted value has (`cbSize`, `cElems`): the
/// value's low `DWORD`.
fn count(v: &PropVariant) -> u32 {
    wide(v.value) as u32 // raw-address: a count in the value field, not an address
}

/// The bytes or elements of a counted value (`pBlobData`, `pElems`); none for
/// NULL.
fn counted<T>(v: &PropVariant) -> GuestSlice<T> {
    let data = GuestPtr::new(wide(v.data));
    GuestSlice::new(data, if data.is_null() { 0 } else { count(v) as usize })
}

/// A `SAFEARRAY`, which only oleaut32 looks into.
enum SafeArray {}
type SafeArrayDestroy = extern "system" fn(GuestPtr<SafeArray>) -> u32;
type SafeArrayCopy = extern "system" fn(GuestPtr<SafeArray>, GuestPtr<GuestPtr<SafeArray>>) -> u32;

/// oleaut32's export `name`. combase does not import oleaut32, which is loaded
/// for the first SAFEARRAY and stays.
fn oleaut32<F: Signature>(name: &'static CStr) -> Option<GuestFn<F>> {
    static DLL: RwLock<Option<Loaded>> = RwLock::new(None);
    let there = {
        let dll = DLL.read();
        dll.as_ref().map(Loaded::handle)
    };
    let module = match there {
        Some(module) => module,
        None => {
            // Its `DllMain` runs here, with no lock of ours.
            let new = Loaded::load(&Wide::of("oleaut32.dll".encode_utf16())?).ok()?;
            let module = new.handle();
            let mut dll = DLL.write();
            // Another thread's keeps it loaded as well.
            let _old = dll.replace(new);
            drop(dll);
            module
        }
    };
    export(module, name)
}

// ------------------------------------------------------------ PropVariantClear

fn free_clip_data(clip: &ClipData) {
    drop(CoTaskBlock::from_raw(wide(clip.clip_data)));
}

/// Free what `v`, of type plan `plan`, owns. A vector's answer is that of its
/// first element which has a type that [`pv::plan_to_clear`] has not; all are freed.
fn free(v: &PropVariant, plan: Plan, depth: u32) -> Answer {
    let mut answer = OK;
    match plan {
        Plan::Nothing => {}
        Plan::Bstr => drop(Bstr::from_raw(pointer(v))),
        Plan::CoTask => drop(CoTaskBlock::from_raw(wide(v.value))),
        Plan::Blob => drop(CoTaskBlock::from_raw(wide(v.data))),
        Plan::Interface => drop(Com::from_raw(pointer::<IUnknown>(v))),
        Plan::ClipData => {
            let block = CoTaskBlock::from_raw(wide(v.value));
            if block.is_some() {
                free_clip_data(&pointer(v).read());
            }
        }
        Plan::VersionedStream => {
            let block = CoTaskBlock::from_raw(wide(v.value));
            if block.is_some() {
                let stream = pointer::<VersionedStream>(v).read().stream;
                drop(Com::from_raw(GuestPtr::<IUnknown>::new(wide(stream))));
            }
        }
        Plan::SafeArray => {
            if let Some(destroy) = oleaut32::<SafeArrayDestroy>(c"SafeArrayDestroy") {
                destroy.call((pointer(v),));
            }
        }
        // As `VariantClear` does it: without a description nothing is known of it.
        Plan::Record => {
            if let Some(info) = Com::from_raw(description(v))
                && let Some(block) = CoTaskBlock::from_raw(wide(v.value))
            {
                info.ptr().record_clear(pointer(v));
                drop(block);
            }
        }
        Plan::Vector { each, .. } => {
            match each {
                Element::Nothing => {}
                Element::Bstr => counted(v).iter().for_each(|text| drop(Bstr::from_raw(text))),
                Element::CoTask => {
                    counted::<GuestPtr<u8>>(v).iter().for_each(|p| drop(CoTaskBlock::from_raw(p.addr())));
                }
                Element::Blob => {
                    counted::<BstrBlob>(v).iter().for_each(|b| drop(CoTaskBlock::from_raw(b.data.addr())));
                }
                Element::ClipData => counted(v).iter().for_each(|clip| free_clip_data(&clip)),
                Element::PropVariant => {
                    answer = elements(v).fold(OK, |answer, element| answer.and(clear(element, depth + 1)));
                }
            }
            drop(CoTaskBlock::from_raw(wide(v.data)));
        }
    }
    answer
}

/// Where the elements of a vector of PROPVARIANTs are.
fn elements(v: &PropVariant) -> impl Iterator<Item = GuestPtr<PropVariant>> {
    let all = counted::<PropVariant>(v);
    (0..all.len()).map(move |i| all.ptr().add(i))
}

/// Clear the PROPVARIANT at `v`: free what it owns and zero it; a type
/// [`pv::plan_to_clear`] refuses frees nothing. The release of an object may come back to
/// it: it is `VT_EMPTY` by then, as on Windows (native run D2, 52150303458).
fn clear(v: GuestPtr<PropVariant>, depth: u32) -> Answer {
    let was = v.read();
    field!(v, PropVariant.vt).write(pv::VT_EMPTY);
    let answer = match pv::plan_to_clear(was.vt) {
        // A SAFEARRAY needs oleaut32.
        Some(Plan::SafeArray) if was.value != 0 && oleaut32::<SafeArrayDestroy>(c"SafeArrayDestroy").is_none() => {
            Err(hr::STG_E_INVALIDPARAMETER)
        }
        Some(Plan::SafeArray) if was.value == 0 => OK,
        // What is deeper is only zeroed.
        Some(plan) if depth <= MAX_DEPTH => free(&was, plan, depth),
        Some(_) => OK,
        None => Err(hr::STG_E_INVALIDPARAMETER),
    };
    v.write(PropVariant::default());
    answer
}

/// `HRESULT PropVariantClear(PROPVARIANT *pvar)`: frees what the value owns
/// and zeroes the PROPVARIANT (`VT_EMPTY`). NULL is S_OK. A type it does
/// not know is `STG_E_INVALIDPARAMETER`: nothing is freed and the
/// PROPVARIANT is zeroed all the same (D435). The elements of a vector of
/// PROPVARIANTs are cleared each the same way, all of them, and the vector
/// answers what the first unknown one does (native run D9).
#[unsafe(no_mangle)]
pub extern "system" fn PropVariantClear(v: GuestPtr<PropVariant>) -> u32 {
    if v.is_null() { hr::S_OK } else { code(clear(v, 0)) }
}

// ------------------------------------------------------------ PropVariantCopy (D907)

/// A PROPVARIANT that combase makes, freed unless the program gets it.
struct Copied {
    v: PropVariant,
    plan: Plan,
    depth: u32,
}

impl Copied {
    fn into_inner(self) -> PropVariant {
        let v = self.v;
        core::mem::forget(self);
        v
    }
}

impl Drop for Copied {
    fn drop(&mut self) {
        let _its_types_are_known = free(&self.v, self.plan, self.depth);
    }
}

/// The address of a block that the program gets.
fn raw(block: CoTaskBlock) -> Ptr {
    nt_types::narrow(block.into_raw())
}

/// A CoTaskMem copy of `from`; `Err(E_OUTOFMEMORY)` without memory. NULL stays
/// NULL.
fn block_copy(from: GuestSlice<u8>) -> Result<Ptr, u32> {
    if from.is_null() {
        return Ok(0);
    }
    let len = from.len() as u64;
    let new = CoTaskBlock::new(len.max(1)).ok_or(hr::E_OUTOFMEMORY)?;
    ptr::copy(new.addr(), from.ptr().addr(), len);
    Ok(raw(new))
}

/// A copy of the CoTaskMem string at `p`, UTF-16 for `VT_LPWSTR`, its NUL
/// included.
fn string_copy(p: GuestPtr<u8>, vt: u16) -> Result<Ptr, u32> {
    let len = match vt {
        _ if p.is_null() => 0,
        pv::VT_LPWSTR => 2 * (wide_str(p.cast()).len() + 1),
        _ => strlen(p.addr()) + 1,
    };
    block_copy(GuestSlice::new(p, len))
}

/// A copy of the BSTR at `p`: up to its first NUL, whatever its count says, as
/// native run D9 shows. An odd last byte is a unit with a zero.
fn bstr_copy(p: GuestPtr<u16>) -> Result<GuestPtr<u16>, u32> {
    if p.is_null() { Ok(p) } else { Bstr::of(p).map(Bstr::into_raw).ok_or(hr::E_OUTOFMEMORY) }
}

/// A record in a block of its own, whose fields the description at `info` copies.
fn record_copy(from: GuestPtr<Record>, info: GuestPtr<IRecordInfo>) -> Result<Ptr, u32> {
    let succeeded = |answer: u32| if answer & 0x8000_0000 == 0 { Ok(()) } else { Err(answer) };
    let mut size = 0u32;
    succeeded(info.get_size(GuestPtr::of(&mut size)))?;
    let block = CoTaskBlock::new_zeroed(size.max(1).into()).ok_or(hr::E_OUTOFMEMORY)?;
    succeeded(info.record_copy(from, GuestPtr::new(block.addr())))?;
    Ok(raw(block))
}

/// A copy of a `CLIPDATA`: its `cbSize` counts the `ulClipFmt` word before the
/// data (Learn's CLIPDATA).
fn clip_copy(from: &ClipData) -> Result<ClipData, u32> {
    let data = GuestSlice::new(GuestPtr::new(wide(from.clip_data)), from.size.saturating_sub(4) as usize);
    Ok(ClipData { clip_data: block_copy(data)?, ..*from })
}

/// A copy of `v`, of type plan `plan`, that owns copies of what `v` owns.
fn deep_copy(v: &PropVariant, plan: Plan, depth: u32) -> Result<Copied, u32> {
    let with = |v: PropVariant| Copied { v, plan, depth };
    let with_value = |value: Ptr| with(PropVariant { value, ..*v });
    let with_data = |data: Ptr| with(PropVariant { data, ..*v });
    // Only a counted value is NULL in another place.
    let is_null = v.value == 0 && !matches!(plan, Plan::Blob | Plan::Record | Plan::Vector { .. });
    Ok(match plan {
        _ if is_null => with(*v),
        Plan::Nothing => with(*v),
        Plan::Bstr => with_value(bstr_copy(pointer(v))?.arg()),
        Plan::CoTask if v.vt == pv::VT_CLSID => with_value(block_copy(GuestSlice::new(pointer(v), 16))?),
        Plan::CoTask => with_value(string_copy(pointer(v), v.vt)?),
        Plan::Blob if v.data == 0 && count(v) != 0 => return Err(hr::STG_E_INVALIDPARAMETER),
        Plan::Blob => with_data(block_copy(GuestSlice::new(GuestPtr::new(wide(v.data)), count(v) as usize))?),
        Plan::Interface => {
            pointer::<IUnknown>(v).add_ref();
            with(*v)
        }
        // Without its description a record cannot be copied, and one that is not there
        // can (native run D27).
        Plan::Record => {
            let info = description(v);
            let value = match (v.value, info.is_null()) {
                (0, _) => 0,
                (_, true) => return Err(hr::E_INVALIDARG),
                (_, false) => record_copy(pointer(v), info)?,
            };
            if !info.is_null() {
                info.add_ref();
            }
            with_value(value)
        }
        Plan::ClipData => {
            let block = CoTaskBlock::new(size_of::<ClipData>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
            GuestPtr::new(block.addr()).write(clip_copy(&pointer(v).read())?);
            with_value(raw(block))
        }
        Plan::VersionedStream => {
            let block = CoTaskBlock::new(size_of::<VersionedStream>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
            let from = pointer::<VersionedStream>(v).read();
            let _the_copy_s = Com::of(GuestPtr::<IUnknown>::new(wide(from.stream))).map(Com::into_raw);
            GuestPtr::new(block.addr()).write(from);
            with_value(raw(block))
        }
        Plan::SafeArray => {
            let copy = oleaut32::<SafeArrayCopy>(c"SafeArrayCopy").ok_or(hr::STG_E_INVALIDPARAMETER)?;
            let mut new = GuestPtr::null();
            check(copy.call((pointer(v), GuestPtr::of(&mut new))))?;
            with_value(new.arg())
        }
        Plan::Vector { .. } if v.data == 0 || count(v) == 0 => with_data(0),
        Plan::Vector { size, each } => {
            let len = u64::from(count(v)).checked_mul(size).ok_or(hr::E_OUTOFMEMORY)?;
            // An element that is not copied yet owns nothing.
            let block = CoTaskBlock::new_zeroed(len.max(1)).ok_or(hr::E_OUTOFMEMORY)?;
            let new = with_data(raw(block));
            copy_elements(v, &new.v, size, each, depth)?;
            new
        }
    })
}

/// Copy the elements of vector `from` over the zeroed ones of `to`.
fn copy_elements(from: &PropVariant, to: &PropVariant, size: u64, each: Element, depth: u32) -> Result<(), u32> {
    /// Each element as `copy` gives it.
    fn all<T: ptr::Pod>(from: &PropVariant, to: &PropVariant, copy: impl Fn(T) -> Result<T, u32>) -> Result<(), u32> {
        let to = counted(to);
        counted(from).iter().enumerate().try_for_each(|(i, element)| {
            to.set(i, copy(element)?);
            Ok(())
        })
    }
    let vt = from.vt & !pv::VT_VECTOR;
    match each {
        Element::Nothing => {
            ptr::copy(wide(to.data), wide(from.data), u64::from(count(from)) * size);
            Ok(())
        }
        Element::Bstr => all(from, to, bstr_copy),
        Element::CoTask => all(from, to, |p| string_copy(p, vt).map(|p| GuestPtr::new(wide(p)))),
        Element::Blob => all(from, to, |b: BstrBlob| {
            let data = block_copy(GuestSlice::new(b.data, b.len as usize))?;
            Ok(BstrBlob { data: GuestPtr::new(wide(data)), ..b })
        }),
        Element::ClipData => all(from, to, |clip| clip_copy(&clip)),
        Element::PropVariant => all(from, to, |v| copy_of(&v, depth + 1)),
    }
}

/// The program's copy of `v`.
fn copy_of(v: &PropVariant, depth: u32) -> Result<PropVariant, u32> {
    let plan = pv::plan(v.vt).ok_or_else(|| pv::not_copied(v.vt))?;
    if depth > MAX_DEPTH {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    deep_copy(v, plan, depth).map(Copied::into_inner)
}

/// `HRESULT PropVariantCopy(PROPVARIANT *pvarDest, const PROPVARIANT
/// *pvarSrc)` (D907, D1487): Learn's deep copy. The value is copied as
/// `PropVariantClear` would free it: strings, BSTRs (up to their first NUL),
/// CLSIDs, blobs, CLIPDATA, versioned streams and vectors are copied,
/// interfaces get a reference (`AddRef`), a SAFEARRAY goes through
/// oleaut32's `SafeArrayCopy`, a `VT_BYREF` value is copied as the pointer.
/// `pvarDest` is not cleared first (Learn: it is overwritten), and after a
/// failure it is as it was (native run D9). A type `PropVariantClear` refuses is
/// [`pv::not_copied`]'s answer, out of memory `E_OUTOFMEMORY`.
#[unsafe(no_mangle)]
pub extern "system" fn PropVariantCopy(to: GuestPtr<PropVariant>, from: GuestPtr<PropVariant>) -> u32 {
    // A pointer that faults does so before anything is copied.
    to.probe_write();
    match copy_of(&from.read(), 0) {
        Ok(copy) => {
            to.write(copy);
            hr::S_OK
        }
        Err(e) => e,
    }
}
