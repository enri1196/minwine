//! SAFEARRAYs (D321, run r5's safearray family; D1320, D1489).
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
//!
//! An array is locked while one of its elements is read, copied or replaced: a
//! `SafeArrayRedim` on another thread cannot take its memory away meanwhile.
//! What the program passed is touched before, a string or an object with it, so
//! that a bad address leaves nothing locked; Windows leaves its lock (native run
//! D24). Elements that are cleared are cleared without a lock, as on
//! Windows (native run D12).

use core::mem::size_of;

use com::hr;
use com::variant::vt;
use guest_common::com::{BStr, Com, Guid, IDispatch, IRecordInfo, IUnknown, Identified};
use guest_common::field;
use guest_common::object::{self, Answer, OK, code};
use guest_common::ptr::{self, GuestPtr, GuestSlice, start_of_mut};
use nt_types::abi::{SafeArray, SafeArrayBound, SafeArrayPrefix, SafeArrayRecordPrefix, Variant};
use nt_types::{Ptr, narrow, wide};

use crate::base::touch;
use crate::bstr::{self, Bstr};
use crate::imports::HeapBlock;
use crate::variant::{self, Held};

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

/// An array cannot be locked more often than this (native run D12).
const MOST_LOCKS: u32 = 0xFFFF;

/// The prefix's bytes before the descriptor (D693).
const PRE: u64 = size_of::<SafeArrayPrefix>() as u64;

/// A pointer element's size.
const POINTER: u32 = size_of::<Ptr>() as u32;

const VT_INT_PTR: u16 = 37;
const VT_UINT_PTR: u16 = 38;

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

// ------------------------------------------------------------ elements

/// What an element owns.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Plain,
    Text,
    Object,
    Variant,
    /// The array's `IRecordInfo`, which clears and copies records.
    Record(GuestPtr<IRecordInfo>),
}

/// Take what a pointer element has, and leave nothing there.
fn take<T>(at: GuestPtr<GuestPtr<T>>) -> GuestPtr<T> {
    let p = at.read_once();
    at.write(GuestPtr::null());
    p
}

impl Kind {
    /// Whether the element at `at` has something to free. One that is empty is only
    /// read: memory that the program never wrote is no memory yet, and an array can
    /// have gigabytes of it.
    fn owns(self, at: GuestPtr<u8>) -> bool {
        match self {
            Kind::Plain => false,
            Kind::Text | Kind::Object => !at.cast::<GuestPtr<u8>>().read().is_null(),
            Kind::Variant => field!(at.cast::<Variant>(), Variant.vt).read() != vt::EMPTY,
            Kind::Record(_) => true,
        }
    }

    /// Free what the element at `at` owns. There is nothing in it any more when
    /// an object's own code runs.
    fn clear(self, at: GuestPtr<u8>) {
        match self {
            Kind::Plain => {}
            Kind::Text => drop(Bstr::from_raw(take(at.cast()))),
            Kind::Object => drop(Com::<IUnknown>::from_raw(take(at.cast()))),
            Kind::Variant => {
                variant::VariantClear(at.cast());
            }
            Kind::Record(info) => {
                info.record_clear(at.cast());
            }
        }
    }

    /// Put a copy of the element at `from` in the place of the one at `at`,
    /// which is cleared then. A NULL string stays one, but in a VARIANT (native
    /// run D11).
    fn assign(self, at: GuestPtr<u8>, from: GuestPtr<u8>, size: u64) -> Answer {
        match self {
            Kind::Plain => ptr::copy(at.addr(), from.addr(), size),
            Kind::Text => {
                let (at, s) = (at.cast::<GuestPtr<BStr>>(), from.cast::<GuestPtr<BStr>>().read_once());
                let new = if s.is_null() { None } else { Some(Bstr::copy(s)?) };
                let old = at.read_once();
                at.write(new.map_or(GuestPtr::null(), Bstr::into_raw));
                drop(Bstr::from_raw(old));
            }
            Kind::Object => {
                let (at, from) = (at.cast::<GuestPtr<IUnknown>>(), from.cast::<GuestPtr<IUnknown>>());
                let new = Com::of(from.read_once());
                let old = at.read_once();
                at.write(new.map_or(GuestPtr::null(), Com::into_raw));
                drop(Com::from_raw(old));
            }
            Kind::Variant => return object::check(variant::VariantCopy(at.cast(), from.cast())),
            Kind::Record(info) => return object::check(info.record_copy(from.cast(), at.cast())),
        }
        OK
    }

    /// Give the program a copy of the element at `from`. What it had at `out` is
    /// not released, but for a record.
    fn give(self, out: GuestPtr<u8>, from: GuestPtr<u8>, size: u64) -> Answer {
        match self {
            // A NULL string comes out as an empty one (native run D11).
            Kind::Text => {
                out.cast::<GuestPtr<BStr>>().write(GuestPtr::null());
                Bstr::copy(from.cast::<GuestPtr<BStr>>().read_once())?.give(out.cast());
            }
            Kind::Object => {
                out.cast::<GuestPtr<IUnknown>>().write(GuestPtr::null());
                if let Some(object) = Com::<IUnknown>::of(from.cast::<GuestPtr<IUnknown>>().read_once()) {
                    object.give(out.cast());
                }
            }
            Kind::Variant => {
                variant::VariantInit(out.cast());
                Held::copy_element(from.cast())?.give(out.cast());
            }
            Kind::Plain | Kind::Record(_) => return self.assign(out, from, size),
        }
        OK
    }

    /// One more reference to the description of the records, for as long as one
    /// of them is copied (native run D12).
    fn kept(self) -> Option<Com<IRecordInfo>> {
        if let Kind::Record(info) = self { Com::of(info) } else { None }
    }
}

// ------------------------------------------------------------ descriptors

/// The array that a pointer of the program's is to; never NULL.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Array(GuestPtr<SafeArray>);

/// A lock of an array, which is given back when it drops.
#[must_use]
struct Locked(Array);

impl Drop for Locked {
    fn drop(&mut self) {
        // The program may have unlocked it itself.
        let _ = self.0.unlock();
    }
}

impl Array {
    /// The program's array; NULL is `E_INVALIDARG`.
    pub fn of(psa: GuestPtr<SafeArray>) -> Result<Array, u32> {
        if psa.is_null() { Err(hr::E_INVALIDARG) } else { Ok(Array(psa)) }
    }

    /// What is before the descriptor.
    fn prefix(self) -> GuestPtr<SafeArrayPrefix> {
        GuestPtr::new(self.0.addr() - PRE)
    }

    /// Where the array of records has its `IRecordInfo`.
    fn info(self) -> GuestPtr<GuestPtr<IRecordInfo>> {
        field!(self.prefix().cast::<SafeArrayRecordPrefix>(), SafeArrayRecordPrefix.info).cast()
    }

    fn dims(self) -> u32 {
        field!(self.0, SafeArray.dims).read().into()
    }

    fn features(self) -> u16 {
        field!(self.0, SafeArray.features).read()
    }

    fn has(self, flags: u16) -> bool {
        self.features() & flags != 0
    }

    fn element_size(self) -> u64 {
        field!(self.0, SafeArray.element_size).read().into()
    }

    fn data(self) -> GuestPtr<u8> {
        GuestPtr::new(wide(field!(self.0, SafeArray.data).read()))
    }

    fn set_data(self, data: GuestPtr<u8>) {
        field!(self.0, SafeArray.data).write(narrow(data.addr()));
    }

    /// Bound `i` as stored: the last dimension is stored first.
    fn stored(self, i: u32) -> GuestPtr<SafeArrayBound> {
        field!(self.0, SafeArray.bounds).cast::<SafeArrayBound>().add(i as usize)
    }

    fn locks(self) -> GuestPtr<u32> {
        field!(self.0, SafeArray.locks)
    }

    /// `DISP_E_ARRAYISLOCKED` for an array that is locked.
    pub fn unlocked(self) -> Result<(), u32> {
        if ptr::load_u32(self.locks().addr()) == 0 { Ok(()) } else { Err(hr::DISP_E_ARRAYISLOCKED) }
    }

    /// Change the number of locks in one step, so that no thread's is lost.
    fn count_locks(self, change: impl Fn(u32) -> Option<u32>) -> Result<(), u32> {
        let at = self.locks().addr();
        loop {
            let old = ptr::load_u32(at);
            if ptr::cas_u32(at, old, change(old).ok_or(hr::E_UNEXPECTED)?) {
                return Ok(());
            }
        }
    }

    fn lock(self) -> Result<(), u32> {
        self.count_locks(|n| (n < MOST_LOCKS).then(|| n + 1))
    }

    /// `E_UNEXPECTED` when not locked (run r5).
    fn unlock(self) -> Result<(), u32> {
        self.count_locks(|n| n.checked_sub(1))
    }

    /// Lock it for as long as the answer is there: what an element's object or
    /// record does as it is copied cannot free the array.
    fn hold(self) -> Result<Locked, u32> {
        self.lock()?;
        Ok(Locked(self))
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
            return Kind::Text;
        }
        if f & (FADF_UNKNOWN | FADF_DISPATCH) != 0 {
            return Kind::Object;
        }
        if f & FADF_VARIANT != 0 {
            return Kind::Variant;
        }
        if f & FADF_RECORD == 0 {
            return Kind::Plain;
        }
        self.info().read().non_null().map_or(Kind::Plain, Kind::Record)
    }

    /// Whether the data is in the descriptor's own block.
    fn inline(self) -> bool {
        self.has(FADF_CREATEVECTOR) && self.data().addr() == self.0.addr() + SafeArray::descriptor_size(self.dims())
    }

    /// The elements from `from` on: how many there are, if there is data, and where.
    fn elements(self, from: u64) -> impl Iterator<Item = GuestPtr<u8>> {
        let (data, size) = (self.data(), self.element_size());
        let n = if data.is_null() { 0 } else { self.count(0).unwrap_or(0) };
        (from..n).map(move |i| data.add((i * size) as usize))
    }

    /// Clear the elements from `from` on. Behind each that had something the array
    /// is looked at again: the program's code may have changed it.
    fn clear(self, mut from: u64) {
        let kind = self.kind();
        if kind == Kind::Plain {
            return;
        }
        while let Some((i, at)) = self.elements(from).enumerate().find(|&(_, at)| kind.owns(at)) {
            kind.clear(at);
            from += i as u64 + 1;
        }
    }

    /// Copy every element of an array of the same shape; both are locked. Where
    /// both are zero nothing is written, as in [`Kind::clear`]; a record's own
    /// copier is asked for each one.
    fn copy_from(self, from: Array) -> Answer {
        let (kind, size) = (self.kind(), self.element_size());
        if kind == Kind::Plain {
            copy_changed(self.data(), from.data(), self.bytes()?);
            return OK;
        }
        let nothing = |at: GuestPtr<u8>| !matches!(kind, Kind::Record(_)) && ptr::is_zero(at.addr(), size);
        for (to, from) in self.elements(0).zip(from.elements(0)) {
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
        self.set_data(GuestPtr::new(block.into_raw()));
        OK
    }

    fn free_data(self) {
        let data = self.data();
        if data.is_null() {
            return;
        }
        // Memory that stays is left zeroed.
        if self.inline() || self.has(FADF_FOREIGN) {
            if let Ok(n) = self.bytes() {
                in_steps(n, |at, n| {
                    let at = data.addr() + at;
                    if !ptr::is_zero(at, n) {
                        ptr::fill(at, n, 0);
                    }
                });
            }
            return;
        }
        self.set_data(GuestPtr::null());
        drop(HeapBlock::from_raw(data.addr()));
    }

    /// The new description's `AddRef` comes first: it may be the old one.
    fn set_info(self, info: GuestPtr<IRecordInfo>) {
        let new = Com::of(info);
        let old = self.info().read();
        self.info().write(new.map_or(GuestPtr::null(), Com::into_raw));
        drop(Com::from_raw(old));
    }

    /// The element at the program's indices (the first index is the first
    /// dimension, which varies fastest); an array without data has none
    /// (`E_INVALIDARG`, native run D12).
    fn element(self, indices: GuestPtr<i32>) -> Result<GuestPtr<u8>, u32> {
        let n = self.dims();
        let (mut off, mut stride) = (0u64, 1u64);
        for i in 0..n {
            let b = self.stored(n - 1 - i).read();
            let rel = i64::from(indices.add(i as usize).read()) - i64::from(b.lbound);
            let rel = u64::try_from(rel).ok().filter(|&r| r < b.elements.into()).ok_or(hr::DISP_E_BADINDEX)?;
            off = off.wrapping_add(rel.wrapping_mul(stride));
            stride = stride.wrapping_mul(b.elements.into());
        }
        let data = self.data();
        if data.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        Ok(data.add(off.wrapping_mul(self.element_size()) as usize))
    }

    /// Read the program's indices: a bad address faults here, while nothing is
    /// locked.
    fn touch_indices(self, indices: GuestPtr<i32>) -> Result<(), u32> {
        if indices.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        if let Some(last) = self.dims().checked_sub(1) {
            _ = (indices.read_once(), indices.add(last as usize).read_once());
        }
        Ok(())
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

    fn free_descriptor(self) {
        let features = self.features();
        if features & FADF_RECORD != 0 {
            self.set_info(GuestPtr::null());
        }
        if features & FADF_FOREIGN == 0 {
            drop(HeapBlock::from_raw(self.prefix().addr()));
        }
    }
}

/// Do something for `n` bytes, a page at a time.
fn in_steps(n: u64, f: impl Fn(u64, u64)) {
    const PAGE: u64 = 0x1000;
    (0..n.div_ceil(PAGE)).for_each(|i| f(i * PAGE, PAGE.min(n - i * PAGE)));
}

/// Copy `n` bytes to a block of zeros: the zeros among them are there already.
fn copy_to_new(to: &HeapBlock, from: GuestPtr<u8>, n: u64) {
    in_steps(n, |at, n| {
        let from = from.addr() + at;
        if !ptr::is_zero(from, n) {
            ptr::copy(to.addr() + at, from, n);
        }
    });
}

/// Copy `n` bytes that do not overlap, but for zeros on zeros.
fn copy_changed(to: GuestPtr<u8>, from: GuestPtr<u8>, n: u64) {
    in_steps(n, |at, n| {
        let (to, from) = (to.addr() + at, from.addr() + at);
        if !(ptr::is_zero(from, n) && ptr::is_zero(to, n)) {
            ptr::copy(to, from, n);
        }
    });
}

/// `n` elements of `size` bytes, if a process can have so many.
fn fits(n: u64, size: u64) -> Option<u64> {
    n.checked_mul(size).filter(|&b| b < isize::MAX as u64 - 0x1000)
}

// ------------------------------------------------------------ new arrays

/// What `pvExtra` is, by the type of the elements. It is read before there is an
/// array, which a bad address would lose.
enum Extra {
    None,
    /// `VT_RECORD`'s description.
    Info(GuestPtr<IRecordInfo>),
    /// The interface of `VT_UNKNOWN`'s and `VT_DISPATCH`'s elements.
    Interface(Guid),
}

impl Extra {
    /// `E_INVALIDARG` for records without a description.
    fn of(t: u16, p: GuestPtr<u8>) -> Result<Extra, u32> {
        match t {
            vt::RECORD if p.is_null() => Err(hr::E_INVALIDARG),
            vt::RECORD => Ok(Extra::Info(p.cast())),
            vt::UNKNOWN | vt::DISPATCH if !p.is_null() => Ok(Extra::Interface(p.cast::<Guid>().read())),
            _ => Ok(Extra::None),
        }
    }
}

/// An array this DLL makes, freed again unless it is handed over.
#[derive(Debug)]
pub struct New(Array);

impl New {
    /// A descriptor with `extra` bytes behind it, all zero but its dimensions.
    fn descriptor(dims: u32, extra: u64) -> Result<New, u32> {
        let n = u16::try_from(dims).ok().filter(|&n| n != 0).ok_or(hr::E_INVALIDARG)?;
        let size = PRE + SafeArray::descriptor_size(dims) + extra;
        let block = HeapBlock::new_zeroed(size).ok_or(hr::E_OUTOFMEMORY)?;
        let a = Array(GuestPtr::new(block.into_raw() + PRE));
        field!(a.0, SafeArray.dims).write(n);
        Ok(New(a))
    }

    /// A descriptor of an array of `t`, with room for `count` elements of a
    /// size known from `t` behind it.
    fn typed(t: u16, dims: u32, extra: &Extra, count: u64) -> Result<New, u32> {
        let (mut size, flags) = layout(t);
        if let Extra::Info(info) = extra {
            object::check(info.get_size(GuestPtr::of(&mut size)))?;
        }
        let new = New::descriptor(dims, fits(count, size.into()).ok_or(hr::E_OUTOFMEMORY)?)?;
        let a = new.0;
        field!(a.0, SafeArray.features).write(flags);
        field!(a.0, SafeArray.element_size).write(size);
        match (t, extra) {
            (_, Extra::Info(info)) => a.set_info(*info),
            (_, Extra::Interface(iid)) => a.prefix().write(SafeArrayPrefix::of_iid(*iid)),
            (vt::DISPATCH, _) => a.prefix().write(SafeArrayPrefix::of_iid(IDispatch::IID)),
            (vt::UNKNOWN, _) => a.prefix().write(SafeArrayPrefix::of_iid(IUnknown::IID)),
            (vt::RECORD, _) => {}
            _ => field!(a.prefix(), SafeArrayPrefix.vartype).write(t.into()),
        }
        Ok(new)
    }

    /// [`New::typed`], for elements that have a size.
    fn sized(t: u16, dims: u32, extra: GuestPtr<u8>, count: u64) -> Result<New, u32> {
        let new = New::typed(t, dims, &Extra::of(t, extra)?, count)?;
        if new.0.element_size() == 0 { Err(hr::E_INVALIDARG) } else { Ok(new) }
    }

    /// An array with data of its own, whose bounds are the program's.
    fn with_bounds(t: u16, bounds: GuestSlice<SafeArrayBound>, extra: GuestPtr<u8>) -> Result<New, u32> {
        let n = u16::try_from(bounds.len()).map_err(|_| hr::E_INVALIDARG)?.into();
        // Before there is a descriptor that a bad address would lose.
        (0..bounds.len()).for_each(|i| _ = bounds.ptr().add(i).read_once());
        let new = New::sized(t, n, extra, 0)?;
        for (i, b) in bounds.iter().enumerate() {
            new.0.stored(n - 1 - i as u32).write(b);
        }
        new.0.allocate()?;
        Ok(new)
    }

    /// A vector, whose data is in the descriptor's block.
    fn vector(t: u16, lbound: i32, elements: u32, extra: GuestPtr<u8>) -> Result<New, u32> {
        let new = New::sized(t, 1, extra, elements.into())?;
        let a = new.0;
        a.stored(0).write(SafeArrayBound { elements, lbound });
        field!(a.0, SafeArray.features).write(a.features() | FADF_CREATEVECTOR);
        a.set_data(a.0.cast::<u8>().add(SafeArray::descriptor_size(1) as usize));
        Ok(new)
    }

    pub fn into_raw(self) -> GuestPtr<SafeArray> {
        core::mem::ManuallyDrop::new(self).0.0
    }

    /// Give it to the program, in its out-parameter.
    fn give(self, out: GuestPtr<GuestPtr<SafeArray>>) -> Answer {
        out.write(self.into_raw());
        OK
    }
}

impl Drop for New {
    fn drop(&mut self) {
        self.0.clear(0);
        self.0.free_data();
        self.0.free_descriptor();
    }
}

/// How the elements of a C array lie, for `IRecordInfo::GetFieldNoCopy` (native run
/// D29): a descriptor without data, and a place that has its address. A program may put
/// the address of the elements in it, which stay theirs.
pub struct Shape {
    array: New,
    place: HeapBlock,
}

impl Shape {
    /// `bounds` has the first dimension first; `info` is the description of elements that
    /// are records.
    pub fn new(t: u16, bounds: &[SafeArrayBound], info: Option<GuestPtr<IRecordInfo>>) -> Result<Shape, u32> {
        /// What else an array says of its elements, this one does not.
        const SAID: u16 = FADF_RECORD | FADF_BSTR | FADF_UNKNOWN | FADF_DISPATCH;
        let n = bounds.len() as u32;
        let array = New::typed(t, n, &info.map_or(Extra::None, Extra::Info), 0)?;
        let a = array.0;
        field!(a.0, SafeArray.features).write(a.features() & SAID);
        for (i, b) in (1..).zip(bounds) {
            a.stored(n - i).write(*b);
        }
        let place = HeapBlock::new_zeroed(POINTER.into()).ok_or(hr::E_OUTOFMEMORY)?;
        let shape = Shape { array, place };
        shape.place().write(a.0);
        Ok(shape)
    }

    /// Where the descriptor's address is.
    pub fn place(&self) -> GuestPtr<GuestPtr<SafeArray>> {
        GuestPtr::new(self.place.addr())
    }
}

impl Drop for Shape {
    fn drop(&mut self) {
        self.array.0.set_data(GuestPtr::null());
    }
}

/// What a function that returns an array gives: NULL without one.
fn handed(new: Result<New, u32>) -> GuestPtr<SafeArray> {
    new.map_or(GuestPtr::null(), New::into_raw)
}

/// `SAFEARRAY *SafeArrayCreateEx(VARTYPE vt, UINT cDims, SAFEARRAYBOUND
/// *rgsabound, PVOID pvExtra)`
pub extern "system" fn SafeArrayCreateEx(
    t: u16,
    n: u32,
    bounds: GuestPtr<SafeArrayBound>,
    extra: GuestPtr<u8>,
) -> GuestPtr<SafeArray> {
    if bounds.is_null() {
        return GuestPtr::null();
    }
    handed(New::with_bounds(t, GuestSlice::new(bounds, n as usize), extra))
}

/// `SAFEARRAY *SafeArrayCreate(VARTYPE vt, UINT cDims, SAFEARRAYBOUND *rgsabound)`
pub extern "system" fn SafeArrayCreate(t: u16, n: u32, bounds: GuestPtr<SafeArrayBound>) -> GuestPtr<SafeArray> {
    SafeArrayCreateEx(t, n, bounds, GuestPtr::null())
}

/// `SAFEARRAY *SafeArrayCreateVectorEx(VARTYPE vt, LONG lLbound, ULONG cElements, PVOID pvExtra)`
pub extern "system" fn SafeArrayCreateVectorEx(
    t: u16,
    lbound: i32,
    elements: u32,
    extra: GuestPtr<u8>,
) -> GuestPtr<SafeArray> {
    handed(New::vector(t, lbound, elements, extra))
}

/// `SAFEARRAY *SafeArrayCreateVector(VARTYPE vt, LONG lLbound, ULONG cElements)`
pub extern "system" fn SafeArrayCreateVector(t: u16, lbound: i32, elements: u32) -> GuestPtr<SafeArray> {
    SafeArrayCreateVectorEx(t, lbound, elements, GuestPtr::null())
}

/// Clear the program's out-parameter; NULL is `E_INVALIDARG`.
fn cleared<T>(out: GuestPtr<GuestPtr<T>>) -> Result<(), u32> {
    if out.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    out.write(GuestPtr::null());
    Ok(())
}

/// `HRESULT SafeArrayAllocDescriptor(UINT cDims, SAFEARRAY **ppsaOut)`: the
/// caller sets the size of an element and the bounds.
pub extern "system" fn SafeArrayAllocDescriptor(dims: u32, out: GuestPtr<GuestPtr<SafeArray>>) -> u32 {
    code((|| {
        cleared(out)?;
        New::descriptor(dims, 0)?.give(out)
    })())
}

/// `HRESULT SafeArrayAllocDescriptorEx(VARTYPE vt, UINT cDims, SAFEARRAY
/// **ppsaOut)`: the size of an element is the caller's to set here too (native
/// run r2, `m11_b_p15_arrays`).
pub extern "system" fn SafeArrayAllocDescriptorEx(t: u16, dims: u32, out: GuestPtr<GuestPtr<SafeArray>>) -> u32 {
    code((|| {
        cleared(out)?;
        let new = New::typed(t, dims, &Extra::None, 0)?;
        field!(new.0.0, SafeArray.element_size).write(0);
        new.give(out)
    })())
}

/// `HRESULT SafeArrayAllocData(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayAllocData(psa: GuestPtr<SafeArray>) -> u32 {
    code(Array::of(psa).and_then(Array::allocate))
}

// ------------------------------------------------------------ whole arrays

/// `HRESULT SafeArrayDestroyData(SAFEARRAY *psa)`: the elements are cleared
/// and their memory freed; memory on the stack, static, in a structure or in
/// the descriptor's block is zeroed (static memory in `m11_waves_open_probe`,
/// the rest inferred). `S_OK` for NULL (both native run r2).
pub extern "system" fn SafeArrayDestroyData(psa: GuestPtr<SafeArray>) -> u32 {
    let Ok(a) = Array::of(psa) else { return hr::S_OK };
    code(a.unlocked().and_then(|()| {
        a.clear(0);
        a.free_data();
        OK
    }))
}

/// `HRESULT SafeArrayDestroyDescriptor(SAFEARRAY *psa)`: nothing for NULL,
/// as `SafeArrayDestroy` does (native run r2).
pub extern "system" fn SafeArrayDestroyDescriptor(psa: GuestPtr<SafeArray>) -> u32 {
    let Ok(a) = Array::of(psa) else { return hr::S_OK };
    code(a.unlocked().and_then(|()| {
        a.free_descriptor();
        OK
    }))
}

/// `HRESULT SafeArrayDestroy(SAFEARRAY *psa)`: `S_OK` for NULL (run r5).
pub extern "system" fn SafeArrayDestroy(psa: GuestPtr<SafeArray>) -> u32 {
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
pub extern "system" fn SafeArrayRedim(psa: GuestPtr<SafeArray>, bound: GuestPtr<SafeArrayBound>) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if bound.is_null() || a.dims() == 0 {
            return Err(hr::E_INVALIDARG);
        }
        a.unlocked()?;
        if a.has(FADF_FIXEDSIZE) {
            return Err(hr::DISP_E_ARRAYISLOCKED);
        }
        let new = bound.read_once();
        let slice = a.count(1).ok_or(hr::E_OUTOFMEMORY)?;
        let elements = slice.checked_mul(new.elements.into()).ok_or(hr::E_OUTOFMEMORY)?;
        let bytes = fits(elements, a.element_size()).ok_or(hr::E_OUTOFMEMORY)?;
        let old = a.bytes()?;
        let data = a.data();
        if !data.is_null() && bytes < old {
            // What is behind the new end is not looked at again: more elements
            // get a new block.
            a.clear(elements);
        } else if !data.is_null() && bytes > old {
            if a.has(FADF_FOREIGN) {
                return Err(hr::DISP_E_ARRAYISLOCKED);
            }
            let block = HeapBlock::new_zeroed(bytes).ok_or(hr::E_OUTOFMEMORY)?;
            copy_to_new(&block, data, old);
            let inline = a.inline();
            a.set_data(GuestPtr::new(block.into_raw()));
            if !inline {
                drop(HeapBlock::from_raw(data.addr()));
            }
        }
        a.stored(0).write(new);
        OK
    }))
}

/// `HRESULT SafeArrayCopyData(SAFEARRAY *psaSource, SAFEARRAY *psaTarget)`:
/// for arrays of the same shape and size of element, else `E_INVALIDARG`
/// (inferred).
pub extern "system" fn SafeArrayCopyData(from: GuestPtr<SafeArray>, to: GuestPtr<SafeArray>) -> u32 {
    code((|| {
        let (from, to) = (Array::of(from)?, Array::of(to)?);
        let _source = from.hold()?;
        let _target = to.hold()?;
        let (dims, kind) = (from.dims(), core::mem::discriminant(&from.kind()));
        let same = |i| from.stored(i).read().elements == to.stored(i).read().elements;
        if dims != to.dims()
            || from.element_size() != to.element_size()
            || kind != core::mem::discriminant(&to.kind())
            || !(0..dims).all(same)
            || from.data().is_null()
            || to.data().is_null()
        {
            return Err(hr::E_INVALIDARG);
        }
        if from == to { OK } else { to.copy_from(from) }
    })())
}

/// A copy of the program's array, deep for elements that own something; none
/// for NULL. An array without data has a copy without data: Windows' own
/// crashes (native run D12). What the prefix is, is asked once: another thread
/// cannot make an interface's id a description.
pub fn copy(psa: GuestPtr<SafeArray>) -> Result<Option<New>, u32> {
    let Ok(from) = Array::of(psa) else { return Ok(None) };
    // The reference is the copy's, taken before the array is locked (native
    // run D12).
    let features = from.features();
    let records = features & FADF_RECORD != 0;
    let info = if records { Com::of(from.info().read()) } else { None };
    let _source = from.hold()?;
    let dims = from.dims();
    let new = New::descriptor(dims, 0)?;
    let a = new.0;
    let own = FADF_FOREIGN | FADF_FIXEDSIZE | FADF_CREATEVECTOR;
    field!(a.0, SafeArray.element_size).write(from.element_size() as u32);
    if records {
        a.info().write(info.map_or(GuestPtr::null(), Com::into_raw));
    } else if features & (FADF_HAVEIID | FADF_HAVEVARTYPE) != 0 {
        a.prefix().write(from.prefix().read());
    }
    field!(a.0, SafeArray.features).write(features & !own);
    (0..dims).for_each(|i| a.stored(i).write(from.stored(i).read()));
    if !from.data().is_null() {
        a.allocate()?;
        a.copy_from(from)?;
    }
    Ok(Some(new))
}

/// `HRESULT SafeArrayCopy(SAFEARRAY *psa, SAFEARRAY **ppsaOut)`: NULL for NULL.
pub extern "system" fn SafeArrayCopy(psa: GuestPtr<SafeArray>, out: GuestPtr<GuestPtr<SafeArray>>) -> u32 {
    code((|| {
        cleared(out)?;
        copy(psa)?.map_or(OK, |new| new.give(out))
    })())
}

// ------------------------------------------------------------ one element

/// `HRESULT SafeArrayPutElement(SAFEARRAY *psa, LONG *rgIndices, void *pv)`:
/// `pv` is a string or object itself, and points at any other element.
pub extern "system" fn SafeArrayPutElement(
    psa: GuestPtr<SafeArray>,
    indices: GuestPtr<i32>,
    value: GuestPtr<u8>,
) -> u32 {
    code(Array::of(psa).and_then(|a| {
        a.touch_indices(indices)?;
        let (kind, mut given) = (a.kind(), value);
        let from = match kind {
            Kind::Text => {
                bstr::look_at_text(value.cast());
                GuestPtr::of(&mut given).cast()
            }
            Kind::Object => {
                variant::look_at_object(value.cast());
                GuestPtr::of(&mut given).cast()
            }
            _ if value.is_null() => return Err(hr::E_INVALIDARG),
            _ => {
                let last = value.add((a.element_size().max(1) - 1) as usize);
                _ = (value.read_once(), last.read_once());
                if kind == Kind::Variant {
                    variant::look_at_value(value.cast());
                }
                value
            }
        };
        let _info = kind.kept();
        let _array = a.hold()?;
        kind.assign(a.element(indices)?, from, a.element_size())
    }))
}

/// `HRESULT SafeArrayGetElement(SAFEARRAY *psa, LONG *rgIndices, void *pv)`:
/// what `pv` held is not released, but for a record.
pub extern "system" fn SafeArrayGetElement(psa: GuestPtr<SafeArray>, indices: GuestPtr<i32>, out: GuestPtr<u8>) -> u32 {
    code(Array::of(psa).and_then(|a| {
        a.touch_indices(indices)?;
        if out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        touch(out);
        touch(out.add((a.element_size().max(1) - 1) as usize));
        let kind = a.kind();
        let _info = kind.kept();
        let _array = a.hold()?;
        kind.give(out, a.element(indices)?, a.element_size())
    }))
}

/// `HRESULT SafeArrayPtrOfIndex(SAFEARRAY *psa, LONG *rgIndices, void
/// **ppvData)`: the element's address.
pub extern "system" fn SafeArrayPtrOfIndex(
    psa: GuestPtr<SafeArray>,
    indices: GuestPtr<i32>,
    out: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if indices.is_null() || out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        out.write(a.element(indices)?);
        OK
    }))
}

// ------------------------------------------------------------ what a descriptor says

/// `UINT SafeArrayGetDim(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayGetDim(psa: GuestPtr<SafeArray>) -> u32 {
    Array::of(psa).map_or(0, Array::dims)
}

/// `UINT SafeArrayGetElemsize(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayGetElemsize(psa: GuestPtr<SafeArray>) -> u32 {
    Array::of(psa).map_or(0, |a| a.element_size() as u32)
}

/// Give the program what `f` says of the bound of dimension `n`, from 1 on.
fn give_bound(psa: GuestPtr<SafeArray>, n: u32, out: GuestPtr<i32>, f: impl FnOnce(SafeArrayBound) -> i32) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let i = a.dims().checked_sub(n).filter(|_| n != 0).ok_or(hr::DISP_E_BADINDEX)?;
        out.write(f(a.stored(i).read()));
        OK
    }))
}

/// `HRESULT SafeArrayGetLBound(SAFEARRAY *psa, UINT nDim, LONG *plLbound)`
pub extern "system" fn SafeArrayGetLBound(psa: GuestPtr<SafeArray>, n: u32, out: GuestPtr<i32>) -> u32 {
    give_bound(psa, n, out, |b| b.lbound)
}

/// `HRESULT SafeArrayGetUBound(SAFEARRAY *psa, UINT nDim, LONG *plUbound)`
pub extern "system" fn SafeArrayGetUBound(psa: GuestPtr<SafeArray>, n: u32, out: GuestPtr<i32>) -> u32 {
    give_bound(psa, n, out, |b| b.lbound.wrapping_add(b.elements as i32).wrapping_sub(1))
}

/// `HRESULT SafeArrayGetVartype(SAFEARRAY *psa, VARTYPE *pvt)`
pub extern "system" fn SafeArrayGetVartype(psa: GuestPtr<SafeArray>, out: GuestPtr<u16>) -> u32 {
    code(Array::of(psa).and_then(|a| {
        out.write(a.vartype().filter(|_| !out.is_null()).ok_or(hr::E_INVALIDARG)?);
        OK
    }))
}

/// The array, if it has the flag and the program an address for what is before
/// the descriptor.
fn having<T>(psa: GuestPtr<SafeArray>, flag: u16, p: GuestPtr<T>) -> Result<Array, u32> {
    let a = Array::of(psa)?;
    if a.has(flag) && !p.is_null() { Ok(a) } else { Err(hr::E_INVALIDARG) }
}

/// `HRESULT SafeArrayGetIID(SAFEARRAY *psa, GUID *pguid)`
pub extern "system" fn SafeArrayGetIID(psa: GuestPtr<SafeArray>, out: GuestPtr<Guid>) -> u32 {
    code(having(psa, FADF_HAVEIID, out).and_then(|a| {
        out.write(a.prefix().read().iid());
        OK
    }))
}

/// `HRESULT SafeArraySetIID(SAFEARRAY *psa, REFGUID guid)`
pub extern "system" fn SafeArraySetIID(psa: GuestPtr<SafeArray>, iid: GuestPtr<Guid>) -> u32 {
    code(having(psa, FADF_HAVEIID, iid).and_then(|a| {
        a.prefix().write(SafeArrayPrefix::of_iid(iid.read()));
        OK
    }))
}

/// `HRESULT SafeArrayGetRecordInfo(SAFEARRAY *psa, IRecordInfo **prinfo)`:
/// with a reference.
pub extern "system" fn SafeArrayGetRecordInfo(psa: GuestPtr<SafeArray>, out: GuestPtr<GuestPtr<IRecordInfo>>) -> u32 {
    code(having(psa, FADF_RECORD, out).and_then(|a| {
        touch(out);
        out.write(Com::of(a.info().read()).map_or(GuestPtr::null(), Com::into_raw));
        OK
    }))
}

/// `HRESULT SafeArraySetRecordInfo(SAFEARRAY *psa, IRecordInfo *prinfo)`
pub extern "system" fn SafeArraySetRecordInfo(psa: GuestPtr<SafeArray>, info: GuestPtr<IRecordInfo>) -> u32 {
    code(having(psa, FADF_RECORD, psa).and_then(|a| {
        a.set_info(info);
        OK
    }))
}

// ------------------------------------------------------------ locks

fn done(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(hr::S_OK)
}

/// `HRESULT SafeArrayLock(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayLock(psa: GuestPtr<SafeArray>) -> u32 {
    done(Array::of(psa).and_then(Array::lock))
}

/// `HRESULT SafeArrayUnlock(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayUnlock(psa: GuestPtr<SafeArray>) -> u32 {
    done(Array::of(psa).and_then(Array::unlock))
}

/// `HRESULT SafeArrayAccessData(SAFEARRAY *psa, void **ppvData)`: an array
/// without data is locked too, and its data is NULL (native run D12).
pub extern "system" fn SafeArrayAccessData(psa: GuestPtr<SafeArray>, out: GuestPtr<GuestPtr<u8>>) -> u32 {
    code(Array::of(psa).and_then(|a| {
        if out.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        // The program does not unlock an array whose data it did not get.
        touch(out);
        a.lock()?;
        out.write(a.data());
        OK
    }))
}

/// `HRESULT SafeArrayUnaccessData(SAFEARRAY *psa)`
pub extern "system" fn SafeArrayUnaccessData(psa: GuestPtr<SafeArray>) -> u32 {
    SafeArrayUnlock(psa)
}

// ------------------------------------------------------------ strings and vectors

/// `HRESULT VectorFromBstr(BSTR bstr, SAFEARRAY **ppsa)`: the string's bytes.
pub extern "system" fn VectorFromBstr(s: GuestPtr<BStr>, out: GuestPtr<GuestPtr<SafeArray>>) -> u32 {
    if s.is_null() || out.is_null() {
        return hr::E_INVALIDARG;
    }
    code((|| {
        cleared(out)?;
        let s = bstr::bytes(s);
        let mut bound = [SafeArrayBound { elements: s.len() as u32, lbound: 0 }];
        let new = New::with_bounds(vt::UI1, GuestSlice::new(start_of_mut(&mut bound), bound.len()), GuestPtr::null())
            .map_err(|_| hr::E_OUTOFMEMORY)?;
        ptr::copy(new.0.data().addr(), s.ptr().addr(), s.len() as u64);
        new.give(out)
    })())
}

/// `HRESULT BstrFromVector(SAFEARRAY *psa, BSTR *pbstr)`: a string of the
/// vector's bytes.
pub extern "system" fn BstrFromVector(psa: GuestPtr<SafeArray>, out: GuestPtr<GuestPtr<BStr>>) -> u32 {
    code(Array::of(psa).and_then(|a| {
        cleared(out)?;
        let _array = a.hold()?;
        if a.dims() != 1 || a.element_size() != 1 {
            return Err(hr::DISP_E_TYPEMISMATCH);
        }
        let (data, n) = (a.data(), a.bytes()?);
        Bstr::of_bytes(GuestSlice::new(data, if data.is_null() { 0 } else { n as usize }))?.give(out);
        OK
    }))
}
