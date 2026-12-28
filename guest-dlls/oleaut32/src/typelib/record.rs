//! `IRecordInfo`: a record that a library describes, as a value (D1321).

use automation::typelib::{Leaf, Place, kind};
use com::hr;
use com::variant::vt;
use guest_common::com::{BStr, Com, Guid, IDispatch, IRecordInfo, ITypeInfo, IUnknown, Record, guid_at};
use guest_common::object::{Answer, OK, Shared, check, code, create};
use guest_common::ptr::{self, GuestPtr, start_of, start_of_mut};
use guest_common::{class, implement};
use nt_types::Ptr;
use nt_types::abi::{Decimal, DispParams, SafeArrayBound, Variant};

use super::real::{self, Kind, Real, Shown, Use};
use super::{Info, as_com, find_type, load, own_info, same, text, there, wanted};
use crate::base::{HEAP, Vector, copied, push, touch};
use crate::bstr::{self, Bstr};
use crate::convert::How;
use crate::dispatch::{self, DISPID_VALUE};
use crate::imports::{HeapBlock, ProcessHeap};
use crate::safearray::{SafeArrayCreateEx, SafeArrayPtrOfIndex, Shape};
use crate::variant::{Arms, Held, can_go, followed, has_room, replace, with_bits};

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
    /// Of a field that is a C array.
    shape: Option<Shape>,
}

/// A record's description.
pub struct Rec {
    info: Shared<Info>,
    guid: Guid,
    name: Vector<u16>,
    size: u32,
    fields: Vector<Field>,
    /// The bytes that no field owns something with: from where, and how many.
    plain: Vector<(u32, u32)>,
}

class! { Rec in ProcessHeap { IRecordInfo } }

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
    let (guid, name, size, vars) = i.read(|l, t| {
        // The offsets of another width are not those that a record has here.
        if t.kind != kind::RECORD || !l.is_here(t) {
            return Err(hr::TYPE_E_UNSUPFORMAT);
        }
        let mut vars = Vector::new_in(HEAP);
        for v in &t.vars {
            let Place::At(offset) = v.place else { continue };
            push(&mut vars, (copied(v.name.as_deref().unwrap_or(&[]))?, offset, Shown::of(l, &v.shape)?))?;
        }
        Ok((t.guid, copied(&t.name)?, t.size, vars))
    })?;
    let mut fields = Vector::new_in(HEAP);
    for (name, offset, shown) in vars {
        *left = left.checked_sub(1).ok_or(hr::TYPE_E_SIZETOOBIG)?;
        // What no VARIANT holds cannot be in a record of automation's.
        let bad = |e| if e == hr::DISP_E_BADVARTYPE { hr::TYPE_E_UNSUPFORMAT } else { e };
        let real = real::real(i, shown, Use::Field).map_err(bad)?;
        // Nor a pointer to a value (native run D27).
        if real.byref {
            return Err(hr::TYPE_E_UNSUPFORMAT);
        }
        if let Kind::Record(r) = &real.kind {
            is_describable(r)?;
        }
        let inner = match &real.kind {
            Kind::Record(r) if !real.array => Some(described(r, depth + 1, left)?),
            _ => None,
        };
        let one = match &inner {
            Some(r) => r.size,
            None if real.array => size_of::<Ptr>() as u32,
            None => real.kind.size()?,
        };
        let end = one.checked_mul(real.times).and_then(|n| n.checked_add(offset));
        if end.is_none_or(|n| n > size) {
            return Err(hr::TYPE_E_INVDATAREAD);
        }
        let shape = match real.bounds.is_empty() || real.array {
            true => None,
            false => Some(Shape::new(real.vartype(), &dimensions(&real)?, inner.as_ref().map(|r| r.as_ptr()))?),
        };
        push(&mut fields, Field { name, offset, real, size: one, inner, shape })?;
    }
    let plain = plain(&fields, size)?;
    create(Rec { info: i.clone(), guid, name, size, fields, plain })
}

/// Windows describes no union, and no record without a GUID to programs: not itself
/// (run 52106714478), nor in another or as the elements of a field that is an array
/// (native run D28).
fn is_describable(i: &Shared<Info>) -> Result<(), u32> {
    i.read(|_, t| match t.kind {
        kind::RECORD if t.guid == [0; 16] => Err(hr::E_INVALIDARG),
        kind::RECORD => Ok(()),
        _ => Err(hr::TYPE_E_UNSUPFORMAT),
    })
}

/// The dimensions of a C array as a `SAFEARRAY`'s. Its first one is C's last, so that
/// the elements lie in it as in the record (native run D28).
fn dimensions(real: &Real) -> Result<Vector<SafeArrayBound>, u32> {
    let mut all = Vector::new_in(HEAP);
    for &(elements, lbound) in real.bounds.iter().rev() {
        push(&mut all, SafeArrayBound { elements, lbound })?;
    }
    Ok(all)
}

/// What is between the fields that own something.
fn plain(fields: &[Field], size: u32) -> Result<Vector<(u32, u32)>, u32> {
    let mut owned = Vector::new_in(HEAP);
    for f in fields.iter().filter(|f| f.owns()) {
        push(&mut owned, (f.offset, f.size * f.real.times))?;
    }
    owned.sort_unstable();
    let (mut plain, mut at) = (Vector::new_in(HEAP), 0);
    for (from, n) in owned {
        if from > at {
            push(&mut plain, (at, from - at))?;
        }
        at = at.max(from + n);
    }
    if size > at {
        push(&mut plain, (at, size - at))?;
    }
    Ok(plain)
}

// ------------------------------------------------------------ values in a record

/// `n` bytes into a record.
fn within(record: GuestPtr<Record>, n: u32) -> GuestPtr<u8> {
    record.cast::<u8>().add(n as usize)
}

impl Field {
    fn elements(&self, record: GuestPtr<Record>) -> impl Iterator<Item = GuestPtr<u8>> {
        let (at, size) = (within(record, self.offset), self.size as usize);
        (0..self.real.times as usize).map(move |i| at.add(i * size))
    }

    fn owns(&self) -> bool {
        self.real.array || !matches!(self.real.kind, Kind::Value(t) if !matches!(t, vt::BSTR | vt::VARIANT))
    }

    fn is_variant(&self) -> bool {
        !self.real.array && matches!(self.real.kind, Kind::Value(vt::VARIANT))
    }

    /// Take what one element has out of it: the element is empty before anything is
    /// released, as the program's code finds it then (native run D11). It keeps an
    /// array that is locked. The fields of a record in it are cleared one by one.
    fn take(&self, at: GuestPtr<u8>) -> Result<Held, u32> {
        // Nothing is read only: an array of many records that were never
        // written must not take memory as it goes.
        if !self.owns() || ptr::is_zero(at.addr(), self.size.into()) {
            return Ok(Held::new());
        }
        if let Some(r) = &self.inner {
            return r.clear(at.cast()).map(|()| Held::new());
        }
        if self.is_variant() {
            return Held::take(at.cast());
        }
        let place = at.cast::<GuestPtr<u8>>();
        let old = with_bits(self.real.vartype(), place.read_once().addr());
        can_go(&old)?;
        place.write(GuestPtr::null());
        Ok(Held::owning(old))
    }

    /// Give `v`, which has the field's type, to an element that has nothing.
    fn store(&self, at: GuestPtr<u8>, v: Held) {
        if let Some(r) = &self.inner {
            // The record moves out of its block, which goes empty.
            let from = v.value().pointer::<Record>().addr();
            ptr::copy(at.addr(), from, r.size.into());
            ptr::fill(from, r.size.into(), 0);
            return;
        }
        if self.is_variant() {
            return v.give(at.cast());
        }
        let v = v.forgotten();
        // As one value: another thread may look.
        match self.size {
            1 => at.write(v.value as u8),
            2 => at.cast().write(v.value as u16),
            4 => at.cast().write(v.value as u32),
            16 => at.cast::<Decimal>().write(v.decimal()),
            _ => at.cast().write(v.value),
        }
    }

    /// Give `v` to an element. What was there goes when `v` is in its place.
    fn fill(&self, at: GuestPtr<u8>, v: Held) -> Result<(), u32> {
        let old = self.take(at)?;
        self.store(at, v);
        drop(old);
        Ok(())
    }

    /// A VARIANT that refers to one element.
    fn refer(&self, at: GuestPtr<u8>) -> Held {
        match &self.inner {
            // It has no reference of its own: Learn says that the caller frees
            // nothing.
            Some(r) => Held::record_reference(at.cast(), r.as_ptr()),
            None => Held::bits(self.real.vartype() | vt::BYREF, at.addr()),
        }
    }

    /// A copy of one element.
    fn copy(&self, at: GuestPtr<u8>) -> Result<Held, u32> {
        if let Some(r) = &self.inner {
            return Ok(Held::record(r.duplicate(at.cast())?, r.as_com()));
        }
        // A VARIANT that is a reference stays one (native run D26).
        if self.is_variant() {
            return Held::copy_element(at.cast());
        }
        // A text that is none (native run D11).
        let text = matches!(self.real.kind, Kind::Value(vt::BSTR)) && !self.real.array;
        if text && at.cast::<GuestPtr<u8>>().read_once().is_null() {
            return Ok(Held::bits(vt::BSTR, 0));
        }
        Held::copy_value(*self.refer(at).value())
    }

    /// Whether `v` has the field's type as it is.
    fn fits(&self, v: &Variant) -> Result<bool, u32> {
        match &self.inner {
            Some(r) if v.vt == vt::RECORD => {
                let theirs = v.description();
                Ok(!theirs.is_null() && !v.pointer::<Record>().is_null() && r.matches(theirs)?)
            }
            _ => Ok(v.vt == self.real.vartype()),
        }
    }

    /// What a program gives instead of a copy: of a reference it is what that refers
    /// to, as it is there (native runs D26 and D27).
    fn given(&self, v: Variant) -> Result<Variant, u32> {
        if !self.is_variant() && self.fits(&v)? {
            return Ok(v);
        }
        let v = followed(v)?;
        if self.is_variant() || self.fits(&v)? { Ok(v) } else { Err(self.mismatch()) }
    }

    /// What Windows says of a value of another type (native runs D28 and D29).
    fn mismatch(&self) -> u32 {
        if self.real.array || self.inner.is_some() { hr::E_INVALIDARG } else { hr::DISP_E_TYPEMISMATCH }
    }

    /// A copy of the field. An array that is none is an empty one then (native run
    /// D28).
    fn get(&self, record: GuestPtr<Record>) -> Result<Held, u32> {
        if !self.real.bounds.is_empty() {
            return self.as_array(record);
        }
        let at = within(record, self.offset);
        if !self.real.array || !at.cast::<GuestPtr<u8>>().read_once().is_null() {
            return self.copy(at);
        }
        let description = match &self.real.kind {
            Kind::Record(r) => Some(of(r)?),
            _ => None,
        };
        self.new_array(self.real.kind.vartype(), &[SafeArrayBound { elements: 0, lbound: 0 }], description.as_ref())
    }

    /// An array of elements of type `t`.
    fn new_array(&self, t: u16, bounds: &[SafeArrayBound], of: Option<&Shared<Rec>>) -> Result<Held, u32> {
        let description = of.map_or(GuestPtr::null(), |r| r.as_ptr::<IRecordInfo>());
        let array = SafeArrayCreateEx(t, bounds.len() as u32, start_of(bounds), description.cast());
        if array.is_null() { Err(hr::E_OUTOFMEMORY) } else { Ok(Held::array(t, array)) }
    }

    /// The program's value `v` as the field's type.
    fn wants(&self, v: Variant) -> Result<Held, u32> {
        let t = self.real.vartype();
        let held = Held::copy_value(v)?;
        if t == vt::VARIANT {
            return Ok(held);
        }
        if self.real.array || self.inner.is_some() || held.vt() & vt::ARRAY != 0 {
            return if self.fits(held.value())? { Ok(held) } else { Err(self.mismatch()) };
        }
        if let Kind::Object(to, iid) = &self.real.kind {
            if !matches!(held.vt(), vt::DISPATCH | vt::UNKNOWN) {
                return Err(hr::DISP_E_TYPEMISMATCH);
            }
            let p = held.value().pointer::<IUnknown>().non_null().map(|p| p.query_as(iid)).transpose();
            return Ok(Held::object(*to, p.map_err(|_| hr::DISP_E_TYPEMISMATCH)?));
        }
        held.changed(&How { lcid: USER_LOCALE, flags: 0, words: false }, t)
    }

    /// The field that is an array, as a `SAFEARRAY` of copies.
    fn as_array(&self, record: GuestPtr<Record>) -> Result<Held, u32> {
        let bounds = dimensions(&self.real)?;
        let t = self.real.vartype();
        if self.real.array {
            return Err(hr::DISP_E_BADVARTYPE);
        }
        let held = self.new_array(t, &bounds, self.inner.as_ref())?;
        let array = held.value().pointer();
        for (n, from) in self.elements(record).enumerate() {
            let mut at = Vector::new_in(HEAP);
            let mut rest = n as u32;
            for b in &bounds {
                push(&mut at, b.lbound.wrapping_add((rest % b.elements.max(1)) as i32))?;
                rest /= b.elements.max(1);
            }
            let mut to = GuestPtr::null();
            check(SafeArrayPtrOfIndex(array, start_of_mut(&mut at), GuestPtr::of(&mut to)))?;
            self.fill(to, self.copy(from)?)?;
        }
        Ok(held)
    }
}

/// `LOCALE_USER_DEFAULT`.
const USER_LOCALE: u32 = 0x400;

impl Rec {
    fn field(&self, name: GuestPtr<u16>) -> Result<&Field, u32> {
        let name = text(name)?;
        let lcid = self.info.lib.read(|l| l.lcid);
        self.fields.iter().find(|f| same(lcid, &f.name, &name)).ok_or(hr::TYPE_E_FIELDNOTFOUND)
    }

    /// The program's record. A bad address is found here, before anything has a
    /// reference that a crash would lose.
    fn there(&self, record: GuestPtr<Record>) -> Result<GuestPtr<Record>, u32> {
        let record = there(record)?;
        if let Some(last) = self.size.checked_sub(1) {
            _ = (within(record, 0).read_once(), within(record, last).read_once());
        }
        Ok(record)
    }

    fn clear(&self, record: GuestPtr<Record>) -> Result<(), u32> {
        let mut owned = self.fields.iter().filter(|f| f.owns());
        owned.try_for_each(|f| f.elements(record).try_for_each(|at| f.take(at).map(drop)))
    }

    /// Copy a record to another place, whose record is released first. When a
    /// field cannot be copied, all are empty (Learn).
    fn copy(&self, from: GuestPtr<Record>, to: GuestPtr<Record>) -> Result<(), u32> {
        let nothing = |at: GuestPtr<Record>| ptr::is_zero(at.addr(), self.size.into());
        if from == to || nothing(from) && nothing(to) {
            return Ok(());
        }
        self.clear(to)?;
        // Never what is owned: the copy's is its own.
        for &(at, n) in &self.plain {
            ptr::copy(within(to, at).addr(), within(from, at).addr(), n.into());
        }
        for f in self.fields.iter().filter(|f| f.owns()) {
            for (a, b) in f.elements(from).zip(f.elements(to)) {
                let copied = match &f.inner {
                    Some(r) => r.copy(a.cast(), b.cast()),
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
    pub fn make(&self) -> Result<HeapBlock, u32> {
        HeapBlock::new_zeroed(self.size.max(1).into()).ok_or(hr::E_OUTOFMEMORY)
    }

    fn duplicate(&self, from: GuestPtr<Record>) -> Result<HeapBlock, u32> {
        let new = self.make()?;
        self.copy(from, GuestPtr::new(new.addr()))?;
        Ok(new)
    }

    /// Whether the program's `IRecordInfo` is of the same record: its GUID, or
    /// without one its name and size (inferred). Such a record is only there
    /// as a field of another.
    pub fn matches(&self, other: GuestPtr<IRecordInfo>) -> Result<bool, u32> {
        let mut guid = [0u8; 16];
        check(other.get_guid(GuestPtr::of(&mut guid)))?;
        if guid != self.guid || guid != [0; 16] {
            return Ok(guid == self.guid);
        }
        let mut size = 0u32;
        check(other.get_size(GuestPtr::of(&mut size)))?;
        let mut name = GuestPtr::null();
        check(other.get_name(GuestPtr::of(&mut name)))?;
        let name = Bstr::from_raw(name);
        let units = bstr::units(name.as_ref().map_or(GuestPtr::null(), Bstr::ptr));
        Ok(size == self.size && units.iter().eq(self.name.iter().copied()))
    }

    /// `PutField` and `PutFieldNoCopy` by Learn's rules. The program's VARIANT is
    /// read once: its code runs before the value is in the field.
    fn put(
        &self,
        flags: u32,
        record: GuestPtr<Record>,
        name: GuestPtr<u16>,
        v: Variant,
        copy: bool,
    ) -> Result<(), u32> {
        if !matches!(flags, INVOKE_PROPERTYPUT | INVOKE_PROPERTYPUTREF) {
            return Err(hr::E_INVALIDARG);
        }
        let f = self.field(name)?;
        // No C array can be put (native run D29), nor a record that nobody describes.
        if !f.real.bounds.is_empty() || v.vt == vt::RECORD && v.description().is_null() {
            return Err(hr::E_INVALIDARG);
        }
        // Learn has the usual conversions for PUTREF; Windows takes nothing but
        // an object, in either method (run 52106714478).
        if flags == INVOKE_PROPERTYPUTREF {
            let object = match &f.real.kind {
                Kind::Object(..) => !f.real.array,
                Kind::Value(vt::VARIANT) => !f.real.array && matches!(v.vt & !vt::BYREF, vt::DISPATCH | vt::UNKNOWN),
                _ => false,
            };
            if !object {
                return Err(hr::E_INVALIDARG);
            }
        }
        let at = within(record, f.offset);
        // There is nothing to give in a plain value, which is converted in either
        // method (native run D28).
        if !copy && f.owns() {
            let v = f.given(v)?;
            // It stays the program's when there is no room for it.
            let old = f.take(at)?;
            f.store(at, Held::owning(v));
            drop(old);
            return Ok(());
        }
        if flags == INVOKE_PROPERTYPUT {
            // The value goes to the default property of the object there. One that has
            // no such thing is put as by reference (native run D26).
            if let Kind::Object(vt::DISPATCH, _) = f.real.kind
                && !f.real.array
            {
                // Its code may put another object in the field.
                let object = Com::of(at.cast::<GuestPtr<IDispatch>>().read_once());
                return put_default(object.ok_or(hr::TYPE_E_INVALIDSTATE)?.ptr(), v);
            }
            // Of an object it is the value that is put (native run D29).
            if f.is_variant() || matches!(f.real.kind, Kind::Object(..)) && !f.real.array {
                let mut held = Held::copy_value(v)?;
                let object = held.value().pointer::<IDispatch>();
                if held.vt() == vt::DISPATCH && !object.is_null() {
                    held = dispatch::default_value(object, USER_LOCALE, dispatch::mismatch)?;
                }
                return f.fill(at, f.wants(*held.value())?);
            }
        }
        f.fill(at, f.wants(v)?)
    }
}

/// Put `v` to the object's default property.
fn put_default(object: GuestPtr<IDispatch>, mut v: Variant) -> Result<(), u32> {
    const DISPATCH_PROPERTYPUT: u16 = 4;
    let mut id = super::invoke::PROPERTYPUT;
    let mut params = DispParams {
        args: GuestPtr::of(&mut v).arg(),
        named: GuestPtr::of(&mut id).arg(),
        arg_count: 1,
        named_count: 1,
    };
    let answer = object.invoke(
        DISPID_VALUE,
        guid_at(&[0; 16]),
        USER_LOCALE,
        DISPATCH_PROPERTYPUT,
        GuestPtr::of(&mut params),
        GuestPtr::null(),
        GuestPtr::null(),
        GuestPtr::null(),
    );
    check(answer).map(drop)
}

implement! {
    /// `IRecordInfo`.
    IRecordInfo for Rec {
        fn record_init(s: Uncounted, new: GuestPtr<Record>) {
            ptr::fill(there(new)?.addr(), s.size.into(), 0);
            OK
        }
        fn record_clear(s: Uncounted, record: GuestPtr<Record>) {
            let record = s.there(record)?;
            // What is released is the program's, and may be `s`.
            let s = s.shared();
            s.clear(record)?;
            OK
        }
        fn record_copy(s: Uncounted, from: GuestPtr<Record>, to: GuestPtr<Record>) {
            let (from, to) = (s.there(from)?, s.there(to)?);
            let s = s.shared();
            s.copy(from, to)?;
            OK
        }
        fn get_guid(s: Uncounted, out: GuestPtr<Guid>) {
            there(out)?.write(s.guid);
            OK
        }
        fn get_name(s: Uncounted, out: GuestPtr<GuestPtr<BStr>>) {
            wanted(out)?;
            Bstr::new(&s.name)?.give(out);
            OK
        }
        fn get_size(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(s.size);
            OK
        }
        fn get_type_info(s: Uncounted, out: GuestPtr<GuestPtr<ITypeInfo>>) {
            wanted(out)?;
            as_com(s.info.clone()).give(out);
            OK
        }
        fn get_field(s: Uncounted, record: GuestPtr<Record>, name: GuestPtr<u16>, out: GuestPtr<Variant>) {
            let (record, out) = (s.there(record)?, there(out)?);
            let f = s.field(name)?;
            has_room(out)?;
            // What is copied and released is the program's, and may be `s`.
            let _held = s.shared();
            let v = f.get(record)?;
            replace(out, v)
        }
        fn get_field_no_copy(
            s: Uncounted, record: GuestPtr<Record>, name: GuestPtr<u16>, out: GuestPtr<Variant>,
            data: GuestPtr<GuestPtr<Record>>,
        ) {
            let (record, out, data) = (there(record)?, there(out)?, there(data)?);
            let f = s.field(name)?;
            has_room(out)?;
            touch(data);
            let at = within(record, f.offset);
            // Of a C array it is how its elements lie, and `data` says where (native
            // run D29).
            let (v, first) = match &f.shape {
                Some(s) => (Held::bits(f.real.vartype() | vt::ARRAY | vt::BYREF, s.place().addr()), at),
                None if !f.real.bounds.is_empty() => return Err(hr::DISP_E_BADVARTYPE),
                None => (f.refer(at), GuestPtr::null()),
            };
            data.write(first.cast());
            // What `out` had is released now: `s` is not used after this.
            replace(out, v)
        }
        fn put_field(
            s: Uncounted, flags: u32, record: GuestPtr<Record>, name: GuestPtr<u16>, v: GuestPtr<Variant>,
        ) {
            let (record, v) = (s.there(record)?, there(v)?.read_once());
            let s = s.shared();
            s.put(flags, record, name, v, true)?;
            OK
        }
        fn put_field_no_copy(
            s: Uncounted, flags: u32, record: GuestPtr<Record>, name: GuestPtr<u16>, v: GuestPtr<Variant>,
        ) {
            let (record, v) = (s.there(record)?, there(v)?.read_once());
            let s = s.shared();
            s.put(flags, record, name, v, false)?;
            OK
        }
        fn get_field_names(s: Uncounted, count: GuestPtr<u32>, names: GuestPtr<GuestPtr<BStr>>) {
            let count = there(count)?;
            let all = s.fields.len() as u32;
            if names.is_null() {
                count.write(all);
                return OK;
            }
            let n = count.read().min(all);
            touch(count);
            (0..n as usize).for_each(|i| touch(names.add(i)));
            let mut made = Vector::new_in(HEAP);
            let done = s.fields.iter().take(n as usize).try_for_each(|f| push(&mut made, Bstr::new(&f.name)?));
            if let Err(e) = done {
                count.write(0);
                return Err(e);
            }
            made.into_iter().enumerate().for_each(|(i, b)| b.give(names.add(i)));
            count.write(n);
            OK
        }
        // A number, not an HRESULT: one that cannot be asked is not the same.
        fn is_matching_type(s, other: GuestPtr<IRecordInfo>) -> u32 {
            (!other.is_null() && s.matches(other).unwrap_or(false)).into()
        }
        fn record_create(s: Uncounted) -> GuestPtr<Record> {
            s.make().map_or(GuestPtr::null(), |b| GuestPtr::new(b.into_raw()))
        }
        fn record_create_copy(s: Uncounted, from: GuestPtr<Record>, out: GuestPtr<GuestPtr<Record>>) {
            let from = s.there(from)?;
            wanted(out)?;
            let s = s.shared();
            out.write(GuestPtr::new(s.duplicate(from)?.into_raw()));
            OK
        }
        fn record_destroy(s: Uncounted, record: GuestPtr<Record>) {
            let record = s.there(record)?;
            let s = s.shared();
            s.clear(record)?;
            drop(HeapBlock::from_raw(record.addr()));
            OK
        }
    }
}

// ------------------------------------------------------------ exports

/// The record that a type is, through the names it has.
fn record_type(mut i: Shared<Info>) -> Result<Shared<Info>, u32> {
    for _ in 0..DEEPEST {
        let next = i.read(|l, t| {
            Ok(match (t.kind, &t.alias) {
                (kind::ALIAS, Some(s)) if s.layers.is_empty() => match s.leaf {
                    Leaf::Ref(to) => Some(l.which(to)),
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
fn hand_out(i: Shared<Info>, out: GuestPtr<GuestPtr<IRecordInfo>>) -> Answer {
    let i = record_type(i)?;
    if !i.read(|_, t| Ok(t.kind == kind::RECORD && t.guid != [0; 16]))? {
        return Err(hr::E_INVALIDARG);
    }
    of(&i)?.into_com().give(out);
    OK
}

/// `HRESULT GetRecordInfoFromTypeInfo(ITypeInfo *pTypeInfo, IRecordInfo
/// **ppRecInfo)`
pub extern "system" fn GetRecordInfoFromTypeInfo(
    info: GuestPtr<ITypeInfo>,
    out: GuestPtr<GuestPtr<IRecordInfo>>,
) -> u32 {
    code((|| {
        wanted(out)?;
        hand_out(own_info(there(info)?).ok_or(hr::TYPE_E_UNSUPFORMAT)?, out)
    })())
}

/// `HRESULT GetRecordInfoFromGuids(REFGUID rGuidTypeLib, ULONG uVerMajor,
/// ULONG uVerMinor, LCID lcid, REFGUID rGuidTypeInfo, IRecordInfo
/// **ppRecInfo)`
pub extern "system" fn GetRecordInfoFromGuids(
    lib: GuestPtr<Guid>,
    major: u32,
    minor: u32,
    lcid: u32,
    guid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IRecordInfo>>,
) -> u32 {
    code((|| {
        wanted(out)?;
        let (lib, guid) = (there(lib)?.read(), there(guid)?.read());
        let version = |n: u32| u16::try_from(n).map_err(|_| hr::TYPE_E_LIBNOTREGISTERED);
        let lib = load::own_registered(&lib, [version(major)?, version(minor)?], lcid)?;
        let i = find_type(&lib, |l| l.types.iter().position(|t| t.guid == guid))?;
        hand_out(i.ok_or(hr::TYPE_E_ELEMENTNOTFOUND)?, out)
    })())
}
