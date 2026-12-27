//! SAFEARRAYs (D321, run r5's safearray family; D1320).
//!
//! A descriptor (`SafeArray`: `cDims`, `fFeatures`, `cbElements`,
//! `cLocks`, `pvData`, then the bounds, the last dimension first) is
//! preceded by 16 bytes that hold the `VARTYPE` (at -4) or the IID (at -16)
//! (`SafeArrayPrefix`, D693), or the `IRecordInfo` right before it
//! (`SafeArrayRecordPrefix`, Learn). `SafeArrayCreateVector` puts the data in
//! the same block; otherwise it is a block of its own.
//!
//! A program may make descriptors itself, and change those it gets: every
//! size is checked where memory is allocated, and an index against its bound.

use core::mem::size_of;

use com::hr;
use com::variant::vt;
use guest_common::field;
use guest_common::object::{self, Answer, OK, code};
use guest_common::ptr::{self, GuestPtr, read_ptr, write_ptr, write_u32};
use nt_types::abi::{IRecordInfoVtbl, SafeArray, SafeArrayBound, SafeArrayPrefix, SafeArrayRecordPrefix, Variant};

use crate::bstr;
use crate::imports::HeapBlock;
use crate::variant;
use nt_types::{Ptr, narrow, wide};

/// Memory that is not this DLL's: on the stack, static or in a structure.
const FADF_FOREIGN: u16 = 0x1 | 0x2 | 0x4;
const FADF_FIXEDSIZE: u16 = 0x10;
const FADF_RECORD: u16 = 0x20;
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

/// The element size and type flags of `t`; the size of a type without
/// elements of its own is 0. A record's size is its `IRecordInfo`'s to say.
fn layout(t: u16) -> (u32, u16) {
    match t {
        vt::BSTR => (POINTER, FADF_BSTR | FADF_HAVEVARTYPE),
        vt::UNKNOWN => (POINTER, FADF_UNKNOWN | FADF_HAVEIID),
        vt::DISPATCH => (POINTER, FADF_DISPATCH | FADF_HAVEIID),
        vt::VARIANT => (size_of::<Variant>() as u32, FADF_VARIANT | FADF_HAVEVARTYPE),
        vt::RECORD => (0, FADF_RECORD),
        vt::DECIMAL => (16, FADF_HAVEVARTYPE),
        VT_INT_PTR | VT_UINT_PTR => (POINTER, FADF_HAVEVARTYPE),
        vt::EMPTY | vt::NULL => (0, FADF_HAVEVARTYPE),
        _ => (com::variant::scalar_size(t).map_or(0, |n| n as u32), FADF_HAVEVARTYPE),
    }
}

const VT_INT_PTR: u16 = 37;
const VT_UINT_PTR: u16 = 38;

/// What an element owns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    Text,
    Object,
    Variant,
    /// The array's `IRecordInfo`, which clears and copies records.
    Record(u64),
}

impl Kind {
    /// Free what the element at `at` owns, and leave nothing in it. An element
    /// that owns nothing is only read: memory that the program never wrote is
    /// no memory yet, and an array can have gigabytes of it.
    fn clear(self, at: u64) {
        match self {
            Kind::Plain => {}
            Kind::Text | Kind::Object => {
                let p = read_ptr(at);
                if p == 0 {
                    return;
                }
                write_ptr(at, 0);
                match self {
                    Kind::Text => bstr::free(p),
                    _ => {
                        object::release(p);
                    }
                }
            }
            Kind::Variant => {
                if variant::vt_of(at) != vt::EMPTY {
                    variant::VariantClear(narrow(at));
                }
            }
            Kind::Record(info) => {
                let _ = guest_common::invoke!(info, IRecordInfoVtbl.record_clear(at));
            }
        }
    }

    /// Put a copy of the `size` bytes at `from` in the place of the element at
    /// `at`, which is cleared.
    fn assign(self, at: u64, from: u64, size: u64) -> Answer {
        match self {
            Kind::Plain => ptr::copy(at, from, size),
            Kind::Text => {
                let s = read_ptr(from);
                let new = bstr::dup(s);
                if s != 0 && new == 0 {
                    return Err(hr::E_OUTOFMEMORY);
                }
                let old = read_ptr(at);
                write_ptr(at, new);
                bstr::free(old);
            }
            Kind::Object => {
                let (new, old) = (read_ptr(from), read_ptr(at));
                if new != 0 {
                    object::add_ref(new);
                }
                write_ptr(at, new);
                if old != 0 {
                    object::release(old);
                }
            }
            Kind::Variant => return object::check(variant::VariantCopy(narrow(at), narrow(from))),
            Kind::Record(info) => return guest_common::invoke!(info, IRecordInfoVtbl.record_copy(from, at)),
        }
        OK
    }
}

/// The array whose descriptor is at an address.
#[derive(Clone, Copy)]
struct Array(u64);

impl Array {
    /// The program's array; NULL is `E_INVALIDARG`.
    fn of(psa: Ptr) -> Result<Array, u32> {
        if psa == 0 { Err(hr::E_INVALIDARG) } else { Ok(Array(wide(psa))) }
    }

    fn at(self) -> GuestPtr<SafeArray> {
        GuestPtr::new(self.0)
    }

    fn prefix(self) -> GuestPtr<SafeArrayPrefix> {
        GuestPtr::new(self.0 - PRE)
    }

    /// Where the array of records has its `IRecordInfo`.
    fn info(self) -> GuestPtr<Ptr> {
        field!(GuestPtr::<SafeArrayRecordPrefix>::new(self.0 - PRE), SafeArrayRecordPrefix.info)
    }

    fn dims(self) -> u32 {
        u32::from(field!(self.at(), SafeArray.dims).read())
    }

    fn features(self) -> u16 {
        field!(self.at(), SafeArray.features).read()
    }

    fn has(self, flags: u16) -> bool {
        self.features() & flags != 0
    }

    fn element_size(self) -> u64 {
        field!(self.at(), SafeArray.element_size).read().into()
    }

    fn data(self) -> u64 {
        wide(field!(self.at(), SafeArray.data).read())
    }

    fn set_data(self, data: u64) {
        field!(self.at(), SafeArray.data).write(narrow(data));
    }

    /// Bound `i` as stored: the last dimension is stored first.
    fn stored(self, i: u32) -> GuestPtr<SafeArrayBound> {
        field!(self.at(), SafeArray.bounds).cast::<SafeArrayBound>().add(i as usize)
    }

    fn locks(self) -> GuestPtr<u32> {
        field!(self.at(), SafeArray.locks)
    }

    fn unlocked(self) -> Answer {
        if self.locks().read() == 0 { OK } else { Err(hr::DISP_E_ARRAYISLOCKED) }
    }

    fn lock(self) -> Answer {
        let n = self.locks().read().checked_add(1).ok_or(hr::E_UNEXPECTED)?;
        self.locks().write(n);
        OK
    }

    /// `E_UNEXPECTED` when not locked (run r5).
    fn unlock(self) -> Answer {
        let n = self.locks().read().checked_sub(1).ok_or(hr::E_UNEXPECTED)?;
        self.locks().write(n);
        OK
    }

    /// Run `f` with the array locked: what an element's object or record does
    /// as it is released or copied cannot free the array.
    fn locked<T>(self, f: impl FnOnce() -> Result<T, u32>) -> Result<T, u32> {
        self.lock()?;
        let r = f();
        // The program may have unlocked it itself.
        let _ = self.unlock();
        r
    }

    /// The elements in all dimensions from the stored `first` on; `None` for
    /// more than there can be.
    fn count(self, first: u32) -> Option<u64> {
        (first..self.dims()).try_fold(1u64, |n, i| n.checked_mul(self.stored(i).read().elements.into()))
    }

    /// The bytes of all elements.
    fn bytes(self) -> Result<u64, u32> {
        self.count(0).and_then(|n| fits(n, self.element_size())).ok_or(hr::E_OUTOFMEMORY)
    }

    fn kind(self) -> Kind {
        let f = self.features();
        if f & FADF_BSTR != 0 {
            Kind::Text
        } else if f & (FADF_UNKNOWN | FADF_DISPATCH) != 0 {
            Kind::Object
        } else if f & FADF_VARIANT != 0 {
            Kind::Variant
        } else if f & FADF_RECORD != 0 && self.info().read() != 0 {
            Kind::Record(wide(self.info().read()))
        } else {
            Kind::Plain
        }
    }

    /// Whether the data is in the descriptor's own block.
    fn inline(self) -> bool {
        self.has(FADF_CREATEVECTOR) && self.data() == self.0 + SafeArray::descriptor_size(self.dims())
    }

    /// Clear the elements from `from` on.
    fn clear(self, from: u64) {
        let (kind, data, size) = (self.kind(), self.data(), self.element_size());
        if data == 0 || kind == Kind::Plain {
            return;
        }
        for i in from..self.count(0).unwrap_or(0) {
            kind.clear(data + i * size);
        }
    }

    /// Copy every element of an array of the same shape. Where both are zero
    /// nothing is written, as in [`Kind::clear`]; a record's own copier is
    /// asked for each one.
    fn copy_from(self, from: Array) -> Answer {
        let (kind, size) = (self.kind(), self.element_size());
        if kind == Kind::Plain {
            copy_changed(self.data(), from.data(), self.bytes()?);
            return OK;
        }
        let nothing = |at| !matches!(kind, Kind::Record(_)) && ptr::is_zero(at, size);
        for i in 0..self.count(0).unwrap_or(0) {
            let (to, from) = (self.data() + i * size, from.data() + i * size);
            if !(nothing(from) && nothing(to)) {
                kind.assign(to, from, size)?;
            }
        }
        OK
    }

    /// Data for the elements the bounds say, all bytes zero.
    fn allocate(self) -> Answer {
        let block = HeapBlock::new_zeroed(self.bytes()?.max(1)).ok_or(hr::E_OUTOFMEMORY)?;
        // The array's, until `free_data`.
        self.set_data(block.into_raw());
        OK
    }

    fn free_data(self) {
        let data = self.data();
        if data == 0 {
            return;
        }
        // Memory that stays is left zeroed.
        if self.inline() || self.has(FADF_FOREIGN) {
            if let Ok(n) = self.bytes() {
                in_steps(n, |at, n| {
                    if !ptr::is_zero(data + at, n) {
                        ptr::fill(data + at, n, 0);
                    }
                });
            }
            return;
        }
        self.set_data(0);
        drop(HeapBlock::from_raw(data));
    }

    fn set_info(self, info: u64) {
        if info != 0 {
            object::add_ref(info);
        }
        let old = wide(self.info().read());
        self.info().write(narrow(info));
        if old != 0 {
            object::release(old);
        }
    }

    /// The address of the element at the caller's indices (the first index is
    /// the first dimension, which varies fastest).
    fn element(self, indices: Ptr) -> Result<u64, u32> {
        let given = GuestPtr::<i32>::new(wide(indices));
        let n = self.dims();
        let (mut off, mut stride) = (0u64, 1u64);
        for i in 0..n {
            let b = self.stored(n - 1 - i).read();
            let rel = i64::from(given.add(i as usize).read()) - i64::from(b.lbound);
            let rel = u64::try_from(rel).ok().filter(|&r| r < b.elements.into()).ok_or(hr::DISP_E_BADINDEX)?;
            off = off.wrapping_add(rel.wrapping_mul(stride));
            stride = stride.wrapping_mul(b.elements.into());
        }
        Ok(self.data().wrapping_add(off.wrapping_mul(self.element_size())))
    }

    /// The type of the elements.
    fn vartype(self) -> Option<u16> {
        let f = self.features();
        if f & FADF_HAVEVARTYPE != 0 {
            Some(field!(self.prefix(), SafeArrayPrefix.vartype).read() as u16)
        } else if f & FADF_RECORD != 0 {
            Some(vt::RECORD)
        } else if f & FADF_DISPATCH != 0 {
            Some(vt::DISPATCH)
        } else if f & FADF_UNKNOWN != 0 {
            Some(vt::UNKNOWN)
        } else {
            None
        }
    }
}

/// Do something for `n` bytes, a page at a time.
fn in_steps(n: u64, f: impl Fn(u64, u64)) {
    const PAGE: u64 = 0x1000;
    (0..n.div_ceil(PAGE)).for_each(|i| f(i * PAGE, PAGE.min(n - i * PAGE)));
}

/// Copy `n` bytes to a block of zeros: the zeros among them are there already.
fn copy_to_new(to: u64, from: u64, n: u64) {
    in_steps(n, |at, n| {
        if !ptr::is_zero(from + at, n) {
            ptr::copy(to + at, from + at, n);
        }
    });
}

/// Copy `n` bytes that do not overlap, but for zeros on zeros.
fn copy_changed(to: u64, from: u64, n: u64) {
    in_steps(n, |at, n| {
        if !(ptr::is_zero(from + at, n) && ptr::is_zero(to + at, n)) {
            ptr::copy(to + at, from + at, n);
        }
    });
}

/// `n` elements of `size` bytes, if a process can have so many.
fn fits(n: u64, size: u64) -> Option<u64> {
    n.checked_mul(size).filter(|&b| b < isize::MAX as u64 - 0x1000)
}

/// An array this DLL makes, freed again unless it is handed over.
struct New(Array);

impl New {
    /// A descriptor with `extra` bytes behind it, all zero but its dimensions.
    fn descriptor(dims: u32, extra: u64) -> Result<New, u32> {
        let n = u16::try_from(dims).ok().filter(|&n| n != 0).ok_or(hr::E_INVALIDARG)?;
        let size = PRE + SafeArray::descriptor_size(dims) + extra;
        let block = HeapBlock::new_zeroed(size).ok_or(hr::E_OUTOFMEMORY)?;
        let a = Array(block.into_raw() + PRE);
        field!(a.at(), SafeArray.dims).write(n);
        Ok(New(a))
    }

    /// A descriptor of an array of `t`, with room for `count` elements of a
    /// size known from `t` behind it.
    fn typed(t: u16, dims: u32, info: u64, count: u64) -> Result<New, u32> {
        let (mut size, flags) = layout(t);
        if t == vt::RECORD && info != 0 {
            guest_common::invoke!(info, IRecordInfoVtbl.get_size(ptr::addr_of(&mut size)))?;
        }
        let new = New::descriptor(dims, fits(count, size.into()).ok_or(hr::E_OUTOFMEMORY)?)?;
        let a = new.0;
        field!(a.at(), SafeArray.features).write(flags);
        field!(a.at(), SafeArray.element_size).write(size);
        match t {
            vt::RECORD => a.set_info(info),
            vt::DISPATCH => a.prefix().write(SafeArrayPrefix::of_iid(IID_IDISPATCH)),
            vt::UNKNOWN => a.prefix().write(SafeArrayPrefix::of_iid(IID_IUNKNOWN)),
            t => field!(a.prefix(), SafeArrayPrefix.vartype).write(t.into()),
        }
        Ok(new)
    }

    fn into_raw(self) -> u64 {
        core::mem::ManuallyDrop::new(self).0.0
    }
}

impl Drop for New {
    fn drop(&mut self) {
        self.0.clear(0);
        self.0.free_data();
        free_descriptor(self.0);
    }
}

fn free_descriptor(a: Array) {
    if a.has(FADF_RECORD) {
        a.set_info(0);
    }
    if !a.has(FADF_FOREIGN) {
        drop(HeapBlock::from_raw(a.0 - PRE));
    }
}

/// What `pvExtra` says besides `t`: a record's `IRecordInfo`, without which
/// there is no array, or the IID of an interface.
fn with_extra(t: u16, extra: Ptr, make: impl FnOnce(u64) -> Result<New, u32>) -> Result<New, u32> {
    let extra = wide(extra);
    if t == vt::RECORD && extra == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let new = make(if t == vt::RECORD { extra } else { 0 })?;
    if extra != 0 && matches!(t, vt::UNKNOWN | vt::DISPATCH) {
        let iid = GuestPtr::<[u8; 16]>::new(extra).read();
        new.0.prefix().write(SafeArrayPrefix::of_iid(iid));
    }
    if new.0.element_size() == 0 {
        return Err(hr::E_INVALIDARG);
    }
    Ok(new)
}

/// The HRESULT of what has no other answer.
fn done(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(hr::S_OK)
}

fn pointer(new: Result<New, u32>) -> u64 {
    new.map_or(0, New::into_raw)
}

/// `SAFEARRAY *SafeArrayCreateEx(VARTYPE vt, UINT cDims, SAFEARRAYBOUND
/// *rgsabound, PVOID pvExtra)`
pub extern "system" fn SafeArrayCreateEx(t: u16, n: u32, bounds: Ptr, extra: Ptr) -> u64 {
    if bounds == 0 {
        return 0;
    }
    let given = GuestPtr::<SafeArrayBound>::new(wide(bounds));
    pointer(with_extra(t, extra, |info| {
        let new = New::typed(t, n, info, 0)?;
        for i in 0..n {
            new.0.stored(n - 1 - i).write(given.add(i as usize).read());
        }
        new.0.allocate()?;
        Ok(new)
    }))
}

/// `SAFEARRAY *SafeArrayCreate(VARTYPE vt, UINT cDims, SAFEARRAYBOUND *rgsabound)`
pub extern "system" fn SafeArrayCreate(t: u16, n: u32, bounds: Ptr) -> u64 {
    SafeArrayCreateEx(t, n, bounds, 0)
}

/// `SAFEARRAY *SafeArrayCreateVectorEx(VARTYPE vt, LONG lLbound, ULONG cElements, PVOID pvExtra)`
pub extern "system" fn SafeArrayCreateVectorEx(t: u16, lbound: i32, elements: u32, extra: Ptr) -> u64 {
    pointer(with_extra(t, extra, |info| {
        let new = New::typed(t, 1, info, elements.into())?;
        let a = new.0;
        a.stored(0).write(SafeArrayBound { elements, lbound });
        field!(a.at(), SafeArray.features).write(a.features() | FADF_CREATEVECTOR);
        a.set_data(a.0 + SafeArray::descriptor_size(1));
        Ok(new)
    }))
}

/// `SAFEARRAY *SafeArrayCreateVector(VARTYPE vt, LONG lLbound, ULONG cElements)`
pub extern "system" fn SafeArrayCreateVector(t: u16, lbound: i32, elements: u32) -> u64 {
    SafeArrayCreateVectorEx(t, lbound, elements, 0)
}

fn give(out: Ptr, new: Result<New, u32>) -> u32 {
    done(new.map(|n| write_ptr(wide(out), n.into_raw())))
}

/// `HRESULT SafeArrayAllocDescriptor(UINT cDims, SAFEARRAY **ppsaOut)`: the
/// caller sets the size of an element and the bounds.
pub extern "system" fn SafeArrayAllocDescriptor(dims: u32, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(wide(out), 0);
    give(out, New::descriptor(dims, 0))
}

/// `HRESULT SafeArrayAllocDescriptorEx(VARTYPE vt, UINT cDims, SAFEARRAY
/// **ppsaOut)`: the size of an element is the caller's to set here too (native
/// run r2, `m11_b_p15_arrays`).
pub extern "system" fn SafeArrayAllocDescriptorEx(t: u16, dims: u32, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(wide(out), 0);
    give(out, New::typed(t, dims, 0, 0).inspect(|n| field!(n.0.at(), SafeArray.element_size).write(0)))
}

/// `HRESULT SafeArrayAllocData(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayAllocData(psa: Ptr) -> u32 {
    code(Array::of(psa).and_then(Array::allocate))
}

/// `HRESULT SafeArrayDestroyData(SAFEARRAY *psa)`: the elements are cleared
/// and their memory freed; memory on the stack, static, in a structure or in
/// the descriptor's block is zeroed (static memory in `m11_waves_open_probe`,
/// the rest inferred). `S_OK` for NULL (both native run r2).
pub extern "system" fn SafeArrayDestroyData(psa: Ptr) -> u32 {
    if psa == 0 {
        return hr::S_OK;
    }
    code(Array::of(psa).and_then(|a| {
        a.unlocked()?;
        a.locked(|| {
            a.clear(0);
            OK
        })?;
        a.free_data();
        OK
    }))
}

/// `HRESULT SafeArrayDestroyDescriptor(SAFEARRAY *psa)`: nothing for NULL,
/// as `SafeArrayDestroy` does (native run r2).
pub extern "system" fn SafeArrayDestroyDescriptor(psa: Ptr) -> u32 {
    let Ok(a) = Array::of(psa) else { return hr::S_OK };
    done(a.unlocked().map(|_| free_descriptor(a)))
}

/// `HRESULT SafeArrayDestroy(SAFEARRAY *psa)`: `S_OK` for NULL (run r5).
pub extern "system" fn SafeArrayDestroy(psa: Ptr) -> u32 {
    if psa == 0 {
        return hr::S_OK;
    }
    match SafeArrayDestroyData(psa) {
        hr::S_OK => SafeArrayDestroyDescriptor(psa),
        e => e,
    }
}

/// `HRESULT SafeArrayRedim(SAFEARRAY *psa, SAFEARRAYBOUND *psaboundNew)`: a
/// new bound for the last dimension, which varies slowest, so that every
/// element that stays keeps its place in the data. An array of a fixed size is
/// `DISP_E_ARRAYISLOCKED` (native run r2, `redim` of `m11_waves_open_probe`).
/// So is one in memory that is not this DLL's, which has no room for more:
/// Windows takes that for its heap's and ends the process.
pub extern "system" fn SafeArrayRedim(psa: Ptr, bound: Ptr) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if bound == 0 || a.dims() == 0 {
            return Err(hr::E_INVALIDARG);
        }
        a.unlocked()?;
        if a.has(FADF_FIXEDSIZE) {
            return Err(hr::DISP_E_ARRAYISLOCKED);
        }
        let new = GuestPtr::<SafeArrayBound>::new(wide(bound)).read();
        let slice = a.count(1).ok_or(hr::E_OUTOFMEMORY)?;
        let elements = slice.checked_mul(new.elements.into());
        let bytes = elements.and_then(|n| fits(n, a.element_size())).ok_or(hr::E_OUTOFMEMORY)?;
        let old = a.bytes()?;
        let (data, last) = (a.data(), a.stored(0));
        if data == 0 || bytes == old {
        } else if bytes < old {
            a.locked(|| {
                a.clear(bytes / a.element_size());
                OK
            })?;
            // What is behind the new end is not looked at again: more elements
            // get a new block.
        } else if a.has(FADF_FOREIGN) {
            return Err(hr::DISP_E_ARRAYISLOCKED);
        } else {
            let block = HeapBlock::new_zeroed(bytes).ok_or(hr::E_OUTOFMEMORY)?;
            copy_to_new(block.addr(), data, old);
            if !a.inline() {
                drop(HeapBlock::from_raw(data));
            }
            a.set_data(block.into_raw());
        }
        last.write(new);
        OK
    }))
}

/// `HRESULT SafeArrayCopyData(SAFEARRAY *psaSource, SAFEARRAY *psaTarget)`:
/// for arrays of the same shape and size of element, else `E_INVALIDARG`
/// (inferred).
pub extern "system" fn SafeArrayCopyData(from: Ptr, to: Ptr) -> u32 {
    code(Array::of(from).and_then(|from| {
        let to = Array::of(to)?;
        let same = |i| from.stored(i).read().elements == to.stored(i).read().elements;
        let owns = |a: Array| core::mem::discriminant(&a.kind());
        if from.dims() != to.dims()
            || from.element_size() != to.element_size()
            || owns(from) != owns(to)
            || !(0..from.dims()).all(same)
            || from.data() == 0
            || to.data() == 0
        {
            return Err(hr::E_INVALIDARG);
        }
        if from.0 == to.0 {
            return OK;
        }
        from.locked(|| to.locked(|| to.copy_from(from)))
    }))
}

/// `HRESULT SafeArrayCopy(SAFEARRAY *psa, SAFEARRAY **ppsaOut)`: deep for
/// elements that own something; NULL for NULL.
pub extern "system" fn SafeArrayCopy(psa: Ptr, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(wide(out), 0);
    let Ok(from) = Array::of(psa) else { return hr::S_OK };
    give(
        out,
        New::descriptor(from.dims(), 0).and_then(|new| {
            let a = new.0;
            let own = FADF_FOREIGN | FADF_FIXEDSIZE | FADF_CREATEVECTOR;
            field!(a.at(), SafeArray.element_size).write(from.element_size() as u32);
            if from.has(FADF_RECORD) {
                a.set_info(wide(from.info().read()));
            } else if from.has(FADF_HAVEIID | FADF_HAVEVARTYPE) {
                a.prefix().write(from.prefix().read());
            }
            field!(a.at(), SafeArray.features).write(from.features() & !own);
            for i in 0..from.dims() {
                a.stored(i).write(from.stored(i).read());
            }
            if from.data() != 0 {
                a.allocate()?;
                from.locked(|| a.copy_from(from))?;
            }
            Ok(new)
        }),
    )
}

/// `HRESULT SafeArrayPutElement(SAFEARRAY *psa, LONG *rgIndices, void *pv)`:
/// `pv` is a string or object itself, and points at any other element.
pub extern "system" fn SafeArrayPutElement(psa: Ptr, indices: Ptr, pv: Ptr) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if indices == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let (at, kind, mut given) = (a.element(indices)?, a.kind(), pv);
        let from = match kind {
            Kind::Text | Kind::Object => ptr::addr_of(&mut given),
            _ if pv == 0 => return Err(hr::E_INVALIDARG),
            _ => wide(pv),
        };
        a.locked(|| kind.assign(at, from, a.element_size()))
    }))
}

/// `HRESULT SafeArrayGetElement(SAFEARRAY *psa, LONG *rgIndices, void *pv)`:
/// what `pv` held is not released, but for a record.
pub extern "system" fn SafeArrayGetElement(psa: Ptr, indices: Ptr, pv: Ptr) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if indices == 0 || pv == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let (at, kind, pv) = (a.element(indices)?, a.kind(), wide(pv));
        match kind {
            Kind::Text | Kind::Object => write_ptr(pv, 0),
            Kind::Variant => variant::VariantInit(narrow(pv)),
            Kind::Plain | Kind::Record(_) => {}
        }
        a.locked(|| kind.assign(pv, at, a.element_size()))
    }))
}

/// `HRESULT SafeArrayPtrOfIndex(SAFEARRAY *psa, LONG *rgIndices, void
/// **ppvData)`: the element's address.
pub extern "system" fn SafeArrayPtrOfIndex(psa: Ptr, indices: Ptr, out: Ptr) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if indices == 0 || out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        write_ptr(wide(out), a.element(indices)?);
        OK
    }))
}

/// `UINT SafeArrayGetDim(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayGetDim(psa: Ptr) -> u32 {
    Array::of(psa).map_or(0, Array::dims)
}

/// `UINT SafeArrayGetElemsize(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayGetElemsize(psa: Ptr) -> u32 {
    Array::of(psa).map_or(0, |a| a.element_size() as u32)
}

fn bound_of(psa: Ptr, n: u32, out: Ptr, upper: bool) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let i = a.dims().checked_sub(n).filter(|_| n != 0).ok_or(hr::DISP_E_BADINDEX)?;
        let b = a.stored(i).read();
        let v = if upper { b.lbound.wrapping_add(b.elements as i32).wrapping_sub(1) } else { b.lbound };
        write_u32(wide(out), v as u32);
        OK
    }))
}

/// `HRESULT SafeArrayGetLBound(SAFEARRAY *psa, UINT nDim, LONG *plLbound)`
pub extern "system" fn SafeArrayGetLBound(psa: Ptr, n: u32, out: Ptr) -> u32 {
    bound_of(psa, n, out, false)
}

/// `HRESULT SafeArrayGetUBound(SAFEARRAY *psa, UINT nDim, LONG *plUbound)`
pub extern "system" fn SafeArrayGetUBound(psa: Ptr, n: u32, out: Ptr) -> u32 {
    bound_of(psa, n, out, true)
}

/// `HRESULT SafeArrayGetVartype(SAFEARRAY *psa, VARTYPE *pvt)`
pub extern "system" fn SafeArrayGetVartype(psa: Ptr, out: Ptr) -> u32 {
    code(Array::of(psa).and_then(|a| {
        let t = a.vartype().filter(|_| out != 0).ok_or(hr::E_INVALIDARG)?;
        GuestPtr::<u16>::new(wide(out)).write(t);
        OK
    }))
}

/// The array, if it has the flag.
fn having(psa: Ptr, flag: u16) -> Result<Array, u32> {
    Array::of(psa).and_then(|a| if a.has(flag) { Ok(a) } else { Err(hr::E_INVALIDARG) })
}

/// `HRESULT SafeArrayGetIID(SAFEARRAY *psa, GUID *pguid)`
pub extern "system" fn SafeArrayGetIID(psa: Ptr, out: Ptr) -> u32 {
    code(having(psa, FADF_HAVEIID).and_then(|a| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        GuestPtr::<[u8; 16]>::new(wide(out)).write(a.prefix().read().iid());
        OK
    }))
}

/// `HRESULT SafeArraySetIID(SAFEARRAY *psa, REFGUID guid)`
pub extern "system" fn SafeArraySetIID(psa: Ptr, iid: Ptr) -> u32 {
    code(having(psa, FADF_HAVEIID).and_then(|a| {
        if iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        a.prefix().write(SafeArrayPrefix::of_iid(GuestPtr::<[u8; 16]>::new(wide(iid)).read()));
        OK
    }))
}

/// `HRESULT SafeArrayGetRecordInfo(SAFEARRAY *psa, IRecordInfo **prinfo)`:
/// with a reference.
pub extern "system" fn SafeArrayGetRecordInfo(psa: Ptr, out: Ptr) -> u32 {
    code(having(psa, FADF_RECORD).and_then(|a| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let info = wide(a.info().read());
        if info != 0 {
            object::add_ref(info);
        }
        write_ptr(wide(out), info);
        OK
    }))
}

/// `HRESULT SafeArraySetRecordInfo(SAFEARRAY *psa, IRecordInfo *prinfo)`
pub extern "system" fn SafeArraySetRecordInfo(psa: Ptr, info: Ptr) -> u32 {
    done(having(psa, FADF_RECORD).map(|a| a.set_info(wide(info))))
}

/// `HRESULT SafeArrayLock(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayLock(psa: Ptr) -> u32 {
    code(Array::of(psa).and_then(Array::lock))
}

/// `HRESULT SafeArrayUnlock(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayUnlock(psa: Ptr) -> u32 {
    code(Array::of(psa).and_then(Array::unlock))
}

/// `HRESULT SafeArrayAccessData(SAFEARRAY *psa, void **ppvData)`
pub extern "system" fn SafeArrayAccessData(psa: Ptr, out: Ptr) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        a.lock()?;
        write_ptr(wide(out), a.data());
        OK
    }))
}

/// `HRESULT SafeArrayUnaccessData(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayUnaccessData(psa: Ptr) -> u32 {
    SafeArrayUnlock(psa)
}

/// `HRESULT VectorFromBstr(BSTR bstr, SAFEARRAY **ppsa)`: the string's bytes.
pub extern "system" fn VectorFromBstr(s: Ptr, out: Ptr) -> u32 {
    if s == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let (s, mut bound) = (wide(s), SafeArrayBound::default());
    bound.elements = bstr::byte_len(s);
    let psa = SafeArrayCreate(vt::UI1, 1, narrow(ptr::addr_of(&mut bound)));
    if psa != 0 {
        ptr::copy(Array(psa).data(), s, bound.elements.into());
    }
    write_ptr(wide(out), psa);
    if psa == 0 { hr::E_OUTOFMEMORY } else { hr::S_OK }
}

/// `HRESULT BstrFromVector(SAFEARRAY *psa, BSTR *pbstr)`: a string of the
/// vector's bytes.
pub extern "system" fn BstrFromVector(psa: Ptr, out: Ptr) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if out == 0 {
            return Err(hr::E_INVALIDARG);
        }
        write_ptr(wide(out), 0);
        if a.dims() != 1 || a.element_size() != 1 {
            return Err(hr::DISP_E_TYPEMISMATCH);
        }
        let n = if a.data() == 0 { 0 } else { a.bytes()? };
        let s = bstr::Bstr::take(bstr::make(a.data(), n, n)).ok_or(hr::E_OUTOFMEMORY)?;
        write_ptr(wide(out), s.into_raw());
        OK
    }))
}
