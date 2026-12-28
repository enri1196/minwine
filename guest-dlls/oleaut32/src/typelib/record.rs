//! `IRecordInfo`: a record that a library describes, as a value (D1321).

use automation::typelib::{Place, kind};
use com::hr;
use com::variant::vt;
use guest_common::interface;
use guest_common::object::{self, Class, Com, OK, Shared, code, create, read_guid};
use guest_common::ptr::{self, GuestPtr, addr_of, read_ptr, read_u32, start_of, start_of_mut, write_ptr, write_u32};
use nt_types::abi::{DispParams, Guid, IDispatchVtbl, IRecordInfoVtbl, SafeArrayBound, Variant};
use nt_types::{Ptr, narrow, wide};

use super::real::{self, Kind, Real};
use super::{Info, as_com, desc, load, own_info, there, wanted};
use crate::base::{HEAP, Vector, copied, push, text};
use crate::bstr::Bstr;
use crate::convert::How;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::old::{self, ptr_value, record_info, vt_of};
use crate::safearray::{SafeArrayCreateEx, SafeArrayDestroy, SafeArrayPtrOfIndex};
use crate::variant::{Held, VariantClear};

const IID_IRECORDINFO: [u8; 16] = com::guid::ole(0x2F);
const INVOKE_PROPERTYPUT: u32 = 4;
const INVOKE_PROPERTYPUTREF: u32 = 8;
/// How many records may be in each other, and how many fields all have.
const DEEPEST: u32 = 16;
const MOST_FIELDS: u32 = 1 << 16;

struct Field {
    name: Vector<u16>,
    offset: u32,
    real: Real,
    /// The size of one element.
    size: u32,
    /// Of a field that is a record itself.
    inner: Option<Shared<Rec>>,
}

/// A record's description.
pub struct Rec {
    info: Shared<Info>,
    guid: [u8; 16],
    name: Vector<u16>,
    size: u32,
    fields: Vector<Field>,
}

impl Class for Rec {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [RecVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IRECORDINFO).then_some(0)
    }
}

/// `IRecordInfo` of a type.
pub fn of(i: &Shared<Info>) -> Result<Shared<Rec>, u32> {
    described(i, 0, &mut { MOST_FIELDS })
}

/// `left` is how many fields there may still be: a few records in each other,
/// each twice in the next, would have more than there is memory for.
fn described(i: &Shared<Info>, depth: u32, left: &mut u32) -> Result<Shared<Rec>, u32> {
    if depth > DEEPEST {
        return Err(hr::TYPE_E_CIRCULARTYPE);
    }
    let (guid, name, size, vars) = i.read(|_, t| {
        match t.kind {
            kind::RECORD => {}
            _ => return Err(hr::TYPE_E_UNSUPFORMAT),
        }
        // Its offsets are not those that a record has here.
        if t.other_width {
            return Err(hr::TYPE_E_UNSUPFORMAT);
        }
        let mut vars = Vector::new_in(HEAP);
        for v in &t.vars {
            let Place::At(offset) = v.place else { continue };
            push(&mut vars, (copied(v.name.as_deref().unwrap_or(&[]))?, offset, real::copy(&v.shape)?))?;
        }
        Ok((t.guid, copied(&t.name)?, t.size, vars))
    })?;
    let mut fields = Vector::new_in(HEAP);
    for (name, offset, shape) in vars {
        *left = left.checked_sub(1).ok_or(hr::TYPE_E_SIZETOOBIG)?;
        // What no VARIANT holds cannot be in a record of automation's.
        let real =
            real::real(i, shape).map_err(|e| if e == hr::DISP_E_BADVARTYPE { hr::TYPE_E_UNSUPFORMAT } else { e })?;
        let inner = match &real.kind {
            Kind::Record(r) if !real.byref && !real.array => Some(described(r, depth + 1, left)?),
            _ => None,
        };
        let one = match &inner {
            Some(r) => r.size,
            None if real.byref || real.array => size_of::<Ptr>() as u32,
            None => real.kind.size()?,
        };
        let end = one.checked_mul(real.times).and_then(|n| n.checked_add(offset));
        if end.is_none_or(|n| n > size) {
            return Err(hr::TYPE_E_INVDATAREAD);
        }
        push(&mut fields, Field { name, offset, real, size: one, inner })?;
    }
    create(Rec { info: i.clone(), guid, name, size, fields })
}

// ------------------------------------------------------------ values in a record

impl Field {
    fn at(&self, record: u64) -> u64 {
        record + u64::from(self.offset)
    }

    fn elements(&self, record: u64) -> impl Iterator<Item = u64> {
        let (at, size) = (self.at(record), u64::from(self.size));
        (0..u64::from(self.real.times)).map(move |i| at + i * size)
    }

    /// Whether the field owns something: a pointer to a value is not known to.
    fn owns(&self) -> bool {
        self.real.array
            || !self.real.byref && !matches!(self.real.kind, Kind::Value(t) if !matches!(t, vt::BSTR | vt::VARIANT))
    }

    /// Release what one element has.
    fn clear(&self, at: u64) -> Result<(), u32> {
        // Nothing is read only: an array of many records that were never
        // written must not take memory as it goes.
        if !self.owns() || self.real.byref || ptr::is_zero(at, self.size.into()) {
            return Ok(());
        }
        if let Some(r) = &self.inner {
            return r.clear(at);
        }
        if let Kind::Value(vt::VARIANT) = self.real.kind
            && !self.real.array
        {
            return object::check(VariantClear(GuestPtr::new(at))).map(drop);
        }
        let p = read_ptr(at);
        if self.real.array {
            object::check(SafeArrayDestroy(GuestPtr::new(p)))?;
        } else if let Kind::Object(..) = self.real.kind {
            drop(Com::from_raw(p));
        } else {
            old::free(p);
        }
        write_ptr(at, 0);
        Ok(())
    }

    /// A VARIANT that refers to one element.
    fn refer(&self, at: u64) -> Held {
        match &self.inner {
            Some(r) => {
                // It has no reference of its own: Learn says that the caller
                // frees nothing.
                Held::record_reference(GuestPtr::new(at), GuestPtr::new(r.head(0)))
            }
            None if self.real.byref => Held::bits(self.real.vartype(), read_ptr(at)),
            None => Held::bits(self.real.vartype() | vt::BYREF, at),
        }
    }

    /// A copy of one element.
    fn copy(&self, at: u64) -> Result<Held, u32> {
        match &self.inner {
            Some(r) => Ok(Held::record_of(r.duplicate(at)?, r.interface(0))),
            None if self.real.byref && read_ptr(at) == 0 => Ok(Held::new()),
            None => Held::copy_of(self.refer(at).addr()),
        }
    }

    /// Give `v`, which has the field's type, to one element.
    fn fill(&self, at: u64, mut v: Held) -> Result<(), u32> {
        self.clear(at)?;
        let a = v.addr();
        match (&self.inner, &self.real.kind) {
            (Some(r), _) => {
                // The record moves out of its block, which goes empty.
                let from = ptr_value(a);
                ptr::copy(at, from, r.size.into());
                ptr::fill(from, r.size.into(), 0);
                return Ok(());
            }
            (None, Kind::Value(vt::VARIANT)) if !self.real.array => {
                v.give_to(at);
                return Ok(());
            }
            (None, Kind::Value(vt::DECIMAL)) if !self.real.array => {
                ptr::copy(at, a, 16);
                ptr::write_u16(at, 0);
            }
            _ => {
                ptr::copy(at, guest_common::field!(GuestPtr::<Variant>::new(a), Variant.value).addr(), self.size.into())
            }
        }
        core::mem::forget(v);
        Ok(())
    }

    /// Whether the VARIANT at `v` has the field's type as it is.
    fn fits(&self, v: u64) -> Result<bool, u32> {
        let t = self.real.vartype();
        match &self.inner {
            Some(r) if vt_of(v) == vt::RECORD => {
                let theirs = record_info(v);
                Ok(theirs != 0 && ptr_value(v) != 0 && r.matches(theirs)?)
            }
            _ => Ok(vt_of(v) == t),
        }
    }

    /// The value of the program's VARIANT at `v` as the field's type.
    fn wants(&self, v: u64) -> Result<Held, u32> {
        let t = self.real.vartype();
        let mut held = Held::copy_of(v)?;
        let from = vt_of(held.addr());
        if t == vt::VARIANT {
            return Ok(held);
        }
        if self.real.byref || self.real.array || self.inner.is_some() || from & vt::ARRAY != 0 {
            return if self.fits(held.addr())? { Ok(held) } else { Err(hr::DISP_E_TYPEMISMATCH) };
        }
        if let Kind::Object(to, iid) = &self.real.kind {
            let p = match (from, ptr_value(held.addr())) {
                (vt::DISPATCH | vt::UNKNOWN, 0) => 0,
                (vt::DISPATCH | vt::UNKNOWN, p) => {
                    object::query(p, iid).map_err(|_| hr::DISP_E_TYPEMISMATCH)?.into_raw()
                }
                _ => return Err(hr::DISP_E_TYPEMISMATCH),
            };
            return Ok(Held::bits(*to, p));
        }
        held.changed(&How { lcid: USER_LOCALE, flags: 0, words: false }, t)
    }

    /// The field that is an array, as a `SAFEARRAY` of copies. Its first
    /// dimension is C's last, so that the elements lie in it as in the record:
    /// inferred, from run 52106714478, where the first dimension of a
    /// `[3][5]` did not end at 2 and [2, 4] and [1, 0] were not C's.
    fn as_array(&self, record: u64) -> Result<Held, u32> {
        let bounds = &self.real.bounds;
        let mut b = Vector::new_in(HEAP);
        for &(elements, lbound) in bounds.iter().rev() {
            push(&mut b, SafeArrayBound { elements, lbound })?;
        }
        let t = self.real.vartype();
        if self.real.byref || self.real.array {
            return Err(hr::DISP_E_BADVARTYPE);
        }
        let extra = self.inner.as_ref().map_or(GuestPtr::null(), |r| GuestPtr::new(r.head(0)));
        let array = SafeArrayCreateEx(t, b.len() as u32, start_of(&b), extra);
        if array.is_null() {
            return Err(hr::E_OUTOFMEMORY);
        }
        let held = Held::bits(t | vt::ARRAY, array.addr());
        for (n, from) in self.elements(record).enumerate() {
            let mut at = Vector::new_in(HEAP);
            let mut rest = n as u32;
            for &(count, low) in bounds.iter().rev() {
                push(&mut at, low.wrapping_add((rest % count.max(1)) as i32))?;
                rest /= count.max(1);
            }
            let mut to: Ptr = 0;
            object::check(SafeArrayPtrOfIndex(array, start_of_mut(&mut at), GuestPtr::of(&mut to).cast()))?;
            self.fill(wide(to), self.copy(from)?)?;
        }
        Ok(held)
    }
}

/// `LOCALE_USER_DEFAULT`.
const USER_LOCALE: u32 = 0x400;

impl Rec {
    fn field(&self, name: u64) -> Result<&Field, u32> {
        let name = text(there(name)?)?;
        let lcid = self.info.lib.read(|l| l.lcid);
        self.fields.iter().find(|f| super::same(lcid, &f.name, &name)).ok_or(hr::TYPE_E_FIELDNOTFOUND)
    }

    fn clear(&self, record: u64) -> Result<(), u32> {
        for f in &self.fields {
            if f.owns() {
                f.elements(record).try_for_each(|at| f.clear(at))?;
            }
        }
        Ok(())
    }

    /// Copy a record to another place, whose record is released first. When a
    /// field cannot be copied, all are empty (Learn).
    fn copy(&self, from: u64, to: u64) -> Result<(), u32> {
        let nothing = |at| ptr::is_zero(at, self.size.into());
        if from == to || nothing(from) && nothing(to) {
            return Ok(());
        }
        self.clear(to)?;
        ptr::copy(to, from, self.size.into());
        // Nothing there is the copy's own yet.
        for f in self.fields.iter().filter(|f| f.owns() && !f.real.byref) {
            ptr::fill(f.at(to), u64::from(f.size) * u64::from(f.real.times), 0);
        }
        for f in self.fields.iter().filter(|f| f.owns() && !f.real.byref) {
            for (a, b) in f.elements(from).zip(f.elements(to)) {
                let copied = match &f.inner {
                    Some(r) => r.copy(a, b),
                    None => f.copy(a).and_then(|v| f.fill(b, v)),
                };
                if let Err(e) = copied {
                    let _ = self.clear(to);
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    /// Room for a record, all 0.
    pub fn make(&self) -> Result<u64, u32> {
        Ok(HeapBlock::new_zeroed(self.size.max(1).into()).ok_or(hr::E_OUTOFMEMORY)?.into_raw())
    }

    fn duplicate(&self, from: u64) -> Result<u64, u32> {
        let new = self.make()?;
        match self.copy(from, new) {
            Ok(()) => Ok(new),
            Err(e) => {
                desc::free(new);
                Err(e)
            }
        }
    }

    /// Whether the program's `IRecordInfo` is of the same record: its GUID, or
    /// without one its name and size (inferred). Such a record is only there
    /// as a field of another.
    pub fn matches(&self, other: u64) -> Result<bool, u32> {
        let mut guid = [0u8; 16];
        guest_common::invoke!(other, IRecordInfoVtbl.get_guid(addr_of(&mut guid)))?;
        if guid != self.guid || guid != [0; 16] {
            return Ok(guid == self.guid);
        }
        let mut size = 0u32;
        guest_common::invoke!(other, IRecordInfoVtbl.get_size(addr_of(&mut size)))?;
        let mut name: Ptr = 0;
        guest_common::invoke!(other, IRecordInfoVtbl.get_name(addr_of(&mut name)))?;
        let name = Bstr::take(wide(name));
        let theirs = match &name {
            Some(n) => crate::base::units(n.addr(), old::byte_len(n.addr()) as usize / 2)?,
            None => Vector::new_in(HEAP),
        };
        Ok(size == self.size && theirs == self.name)
    }

    /// `PutField` and `PutFieldNoCopy` by Learn's rules.
    fn put(&self, flags: u32, record: u64, name: u64, v: u64, copy: bool) -> Result<(), u32> {
        if !matches!(flags, INVOKE_PROPERTYPUT | INVOKE_PROPERTYPUTREF) || record == 0 || v == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let f = self.field(name)?;
        // An array as a whole has no rules.
        if !f.real.bounds.is_empty() {
            return Err(hr::DISP_E_TYPEMISMATCH);
        }
        // Learn has the usual conversions for PUTREF; Windows takes nothing but
        // an object, in either method (run 52106714478).
        if flags == INVOKE_PROPERTYPUTREF {
            let object = match &f.real.kind {
                Kind::Object(..) => !f.real.array,
                Kind::Value(vt::VARIANT) => !f.real.array && matches!(vt_of(v), vt::DISPATCH | vt::UNKNOWN),
                _ => false,
            };
            if !object {
                return Err(hr::E_INVALIDARG);
            }
        }
        let at = f.at(record);
        if !copy {
            // Its value goes to the field as it is.
            if f.real.vartype() != vt::VARIANT && !f.fits(v)? {
                return Err(hr::DISP_E_TYPEMISMATCH);
            }
            // It stays the program's when there is no room for it.
            f.clear(at)?;
            let theirs = GuestPtr::<Variant>::new(v).read();
            let mut own = Held::new();
            GuestPtr::<Variant>::new(own.addr()).write(theirs);
            return f.fill(at, own);
        }
        if flags == INVOKE_PROPERTYPUT {
            if let Kind::Object(to, _) = f.real.kind {
                // The value goes to the default property of the object there.
                let object = read_ptr(at);
                if to != vt::DISPATCH {
                    return Err(hr::E_INVALIDARG);
                }
                if object == 0 {
                    return Err(hr::TYPE_E_INVALIDSTATE);
                }
                return put_default(object, v);
            }
            let mut held = Held::copy_of(v)?;
            if f.real.vartype() == vt::VARIANT && vt_of(held.addr()) == vt::DISPATCH {
                let value = crate::dispatch::default_value(
                    GuestPtr::new(ptr_value(held.addr())),
                    USER_LOCALE,
                    crate::dispatch::mismatch,
                )?;
                return f.fill(at, value);
            }
        }
        f.fill(at, f.wants(v)?)
    }
}

/// Put the VARIANT at `v` to the object's default property.
fn put_default(object: u64, v: u64) -> Result<(), u32> {
    const DISPATCH_PROPERTYPUT: u16 = 4;
    let (mut id, mut none) = (-3i32, [0u8; 16]);
    let mut params = DispParams { args: narrow(v), named: narrow(addr_of(&mut id)), arg_count: 1, named_count: 1 };
    guest_common::invoke!(
        object,
        IDispatchVtbl.invoke(
            crate::dispatch::DISPID_VALUE,
            addr_of(&mut none),
            USER_LOCALE,
            DISPATCH_PROPERTYPUT,
            addr_of(&mut params),
            0u64,
            0u64,
            0u64
        )
    )
    .map(drop)
}

interface! {
    /// `IRecordInfo`.
    RecVt: IRecordInfoVtbl for Rec[0] {
        fn record_init(s, new: P) {
            ptr::fill(there(new)?, s.size.into(), 0);
            OK
        }
        fn record_clear(s, record: P) {
            s.clear(there(record)?)?;
            OK
        }
        fn record_copy(s, from: P, to: P) {
            s.copy(there(from)?, there(to)?)?;
            OK
        }
        fn get_guid(s, out: P) {
            GuestPtr::<Guid>::new(there(out)?).write(desc::guid(&s.guid));
            OK
        }
        fn get_name(s, out: P) {
            let out = wanted(out)?;
            write_ptr(out, Bstr::new(&s.name)?.into_addr());
            OK
        }
        fn get_size(s, out: P) {
            write_u32(there(out)?, s.size);
            OK
        }
        fn get_type_info(s, out: P) {
            let out = wanted(out)?;
            as_com(s.info.clone()).give(out);
            OK
        }
        fn get_field(s, record: P, name: P, out: P) {
            let (record, out) = (there(record)?, there(out)?);
            let f = s.field(name)?;
            object::check(VariantClear(GuestPtr::new(out)))?;
            let v = if f.real.bounds.is_empty() { f.copy(f.at(record))? } else { f.as_array(record)? };
            v.give_to(out);
            OK
        }
        fn get_field_no_copy(s, record: P, name: P, out: P, data: P) {
            let (record, out, data) = (there(record)?, there(out)?, there(data)?);
            let f = s.field(name)?;
            object::check(VariantClear(GuestPtr::new(out)))?;
            // Of an array the first element; what follows it is the program's
            // to find. Only there `data` is the field's address, as its name
            // says ("CArray"): inferred, from two fields that are none, where
            // Windows gave something else (run 52106714478).
            f.refer(f.at(record)).give_to(out);
            write_ptr(data, if f.real.bounds.is_empty() { 0 } else { f.at(record) });
            OK
        }
        fn put_field(s, flags: u32, record: P, name: P, v: P) {
            s.put(flags, record, name, v, true)?;
            OK
        }
        fn put_field_no_copy(s, flags: u32, record: P, name: P, v: P) {
            s.put(flags, record, name, v, false)?;
            OK
        }
        fn get_field_names(s, count: P, names: P) {
            let count = there(count)?;
            let all = s.fields.len() as u32;
            if names == 0 {
                write_u32(count, all);
                return OK;
            }
            let n = read_u32(count).min(all);
            let to = GuestPtr::<Ptr>::new(names);
            for (i, f) in s.fields.iter().take(n as usize).enumerate() {
                match Bstr::new(&f.name) {
                    Ok(b) => to.add(i).write(narrow(b.into_addr())),
                    Err(e) => {
                        (0..i).for_each(|i| old::free(wide(to.add(i).read())));
                        write_u32(count, 0);
                        return Err(e);
                    }
                }
            }
            write_u32(count, n);
            OK
        }
        fn is_matching_type(s, other: P) {
            Ok((other != 0 && s.matches(other)?).into())
        }
        fn record_create(s) -> P { s.make().unwrap_or(0) }
        fn record_create_copy(s, from: P, out: P) {
            let (from, out) = (there(from)?, wanted(out)?);
            write_ptr(out, s.duplicate(from)?);
            OK
        }
        fn record_destroy(s, record: P) {
            let record = there(record)?;
            s.clear(record)?;
            desc::free(record);
            OK
        }
    }
}

// ------------------------------------------------------------ exports

/// The record that a type is, through the names it has.
fn record_type(mut i: Shared<Info>) -> Result<Shared<Info>, u32> {
    use automation::typelib::Leaf;
    for _ in 0..DEEPEST {
        let next = i.read(|_, t| {
            Ok(match (t.kind, &t.alias) {
                (kind::ALIAS, Some(s)) if s.layers.is_empty() => match s.leaf {
                    Leaf::Ref(to) => Some(to),
                    Leaf::Simple(_) => None,
                },
                _ => None,
            })
        })?;
        match next {
            Some(to) => i = i.follow(to, false)?,
            None => return Ok(i),
        }
    }
    Err(hr::TYPE_E_CIRCULARTYPE)
}

/// Windows describes no record without a GUID to programs (run 52106714478).
fn hand_out(i: Shared<Info>, out: u64) -> object::Answer {
    let i = record_type(i)?;
    if !i.read(|_, t| Ok(t.kind == kind::RECORD && t.guid != [0; 16]))? {
        return Err(hr::E_INVALIDARG);
    }
    of(&i)?.into_interface(0).give(out);
    OK
}

/// `HRESULT GetRecordInfoFromTypeInfo(ITypeInfo *pTypeInfo, IRecordInfo
/// **ppRecInfo)`
pub extern "system" fn GetRecordInfoFromTypeInfo(info: Ptr, out: Ptr) -> u32 {
    code((|| {
        let out = wanted(wide(out))?;
        hand_out(own_info(there(wide(info))?).ok_or(hr::TYPE_E_UNSUPFORMAT)?, out)
    })())
}

/// `HRESULT GetRecordInfoFromGuids(REFGUID rGuidTypeLib, ULONG uVerMajor,
/// ULONG uVerMinor, LCID lcid, REFGUID rGuidTypeInfo, IRecordInfo
/// **ppRecInfo)`
pub extern "system" fn GetRecordInfoFromGuids(lib: Ptr, major: u32, minor: u32, lcid: u32, guid: Ptr, out: Ptr) -> u32 {
    code((|| {
        let out = wanted(wide(out))?;
        let (lib, guid) = (read_guid(there(wide(lib))?), read_guid(there(wide(guid))?));
        let version = |n: u32| u16::try_from(n).map_err(|_| hr::TYPE_E_LIBNOTREGISTERED);
        let lib = load::own_registered(&lib, [version(major)?, version(minor)?], lcid)?;
        let i = lib.read(|l| l.types.iter().position(|t| t.guid == guid)).ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?;
        hand_out(super::info(&lib, i)?, out)
    })())
}
