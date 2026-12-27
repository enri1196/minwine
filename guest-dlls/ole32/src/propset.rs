//! Property sets: `IPropertyStorage` over a stream or a storage, and
//! `IPropertySetStorage`'s methods over any `IStorage` (D1318). The format
//! is `ole_core::propset`'s.
//!
//! An open set is kept in memory. It is written back at `Commit` and, unless
//! it is transacted, when it is released; with `PROPSETFLAG_UNBUFFERED` after
//! every change.

use com::guid::{
    IID_IENUMSTATPROPSETSTG, IID_IENUMSTATPROPSTG, IID_IPROPERTYSETSTORAGE, IID_IPROPERTYSTORAGE, IID_ISTORAGE,
    IID_ISTREAM,
};
use com::hr;
use guest_common::field;
use guest_common::object::{self, Answer, Class, Com, FALSE, Item, OK, create as object, read_guid, received};
use guest_common::ptr::Arg64;
use guest_common::{interface, invoke};
use nt_types::Ptr;
use nt_types::abi::{
    Guid, IEnumVtbl, IPropertySetStorageVtbl, IPropertyStorageVtbl, IStorageVtbl, IStreamVtbl, PropSpec,
    StatPropSetStg, StatPropStg, StatStg,
};
use ole_core::doc;
use ole_core::names::{self, FMTID_DOC_SUMMARY, FMTID_USER_DEFINED};
use ole_core::propset::{
    CP_UNICODE, Dictionary, PID_BEHAVIOR, PID_CODEPAGE, PID_DICTIONARY, PID_FIRST_USABLE, PID_ILLEGAL, PID_LOCALE,
    PID_MAX_READONLY, Section, Set, UNSUPPORTED, Value, is_usable, vt,
};

use core::cell::RefCell;

use crate::base::{self, HEAP, Vector, give, push, task_text, text, with_nul};
use crate::imports::{self as k, CoTaskBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, Monitor, addr_of};
use crate::stamps::{CHANGE, read_rest};
use crate::storage::write_all;
use crate::variant::{self, Elements, NoElements, System};

const NONSIMPLE: u32 = 1;
const ANSI: u32 = 2;
const UNBUFFERED: u32 = 4;
const CASE_SENSITIVE: u32 = 8;

const PRSPEC_LPWSTR: u32 = 0;
const PRSPEC_PROPID: u32 = 1;

/// The most bytes of a property set. Learn (`WriteMultiple`) says 1 MB; run
/// r2 shows that a value of 1.5 MB is taken and one of 2 MB is not. That the
/// limit is 2 MB with everything is inferred.
const MAX_SET: usize = 2 << 20;

/// The stream of a set in a storage of its own ([MS-OLEPS] 2.25).
const CONTENTS: &str = "CONTENTS";

type PropSet = Set<ProcessHeap>;

fn named(name: &str) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    name.encode_utf16().chain([0]).try_for_each(|c| push(&mut v, c))?;
    Ok(v)
}

/// The name of the element a property's stream or storage is in.
pub fn element_name(id: u32) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    "prop".encode_utf16().try_for_each(|c| push(&mut v, c))?;
    let mut div = 1_000_000_000;
    while div > 0 {
        let d = id / div;
        if d != 0 || div == 1 {
            push(&mut v, u16::from(b'0') + (d % 10) as u16)?;
        }
        div /= 10;
    }
    Ok(v)
}

fn is_storage(t: u16) -> bool {
    matches!(t, vt::STORAGE | vt::STORED_OBJECT)
}

/// An element made, and what the one it replaces is called now.
type Made = (Vector<u16>, Option<Vector<u16>>);

/// Elements made in a storage by a call that may yet fail. What had the name
/// of one waits under another name, and gets its own back with
/// [`Making::undo`]. An element that is open has no other name (Learn,
/// `RenameElement`): it is replaced at once.
struct Making<'a> {
    storage: &'a Com,
    made: RefCell<Vector<Made>>,
}

impl<'a> Making<'a> {
    fn new(storage: &'a Com) -> Self {
        Making { storage, made: RefCell::new(Vector::new_in(HEAP)) }
    }

    fn rename(&self, from: &[u16], to: &[u16]) -> Result<(), u32> {
        let (from, to) = (from.as_ptr() as u64, to.as_ptr() as u64);
        invoke!(self.storage.addr(), IStorageVtbl.rename_element(from, to)).map(|_| ())
    }

    fn destroy(&self, name: &[u16]) {
        // Of what is not there, or of no use whether this works or not.
        let _ = invoke!(self.storage.addr(), IStorageVtbl.destroy_element(name.as_ptr() as u64));
    }

    /// Give the old element `name` another name.
    fn put_aside(&self, name: &[u16]) -> Result<Option<Vector<u16>>, u32> {
        for i in 0..10u16 {
            let mut other = named("~replaced0")?;
            let at = other.len() - 2;
            other[at] += i;
            match self.rename(name, &other) {
                Ok(()) => return Ok(Some(other)),
                // Windows' storages say that the name is taken with the same
                // error as that the element is open (run r1).
                Err(hr::STG_E_ACCESSDENIED | hr::STG_E_FILEALREADYEXISTS) => {}
                Err(_) => break,
            }
        }
        Ok(None)
    }

    /// The new stream or storage `name`, which ends in a NUL.
    fn create(&self, name: &[u16], is_storage: bool, mode: u32) -> Result<Com, u32> {
        self.made.borrow_mut().try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        let own = base::copied(name)?;
        let old = if mode & doc::STGM_CREATE != 0 { self.put_aside(name)? } else { None };
        let (z, s) = (name.as_ptr() as u64, self.storage.addr());
        let r = received(|p| {
            if is_storage {
                invoke!(s, IStorageVtbl.create_storage(z, mode, 0u32, 0u32, p))
            } else {
                invoke!(s, IStorageVtbl.create_stream(z, mode, 0u32, 0u32, p))
            }
        });
        match (&r, old) {
            (Ok(_), old) => self.made.borrow_mut().push((own, old)),
            (Err(_), Some(old)) => {
                let _ = self.rename(&old, name);
            }
            _ => {}
        }
        r
    }

    /// The call failed: the storage has what it had.
    fn undo(self) {
        while let Some((name, old)) = self.made.borrow_mut().pop() {
            self.destroy(&name);
            if let Some(old) = old {
                let _ = self.rename(&old, &name);
            }
        }
    }

    fn done(self) {
        self.made.borrow().iter().filter_map(|(_, old)| old.as_ref()).for_each(|old| self.destroy(old));
    }

    /// End with what `r` says.
    fn end<R>(self, r: Result<R, u32>) -> Result<R, u32> {
        if r.is_ok() {
            self.done()
        } else {
            self.undo()
        }
        r
    }
}

/// The streams and storages of a set, in its storage.
struct Beside<'a> {
    storage: &'a Com,
    /// Where a value is written.
    making: Option<&'a Making<'a>>,
    /// The property whose value is read or written.
    id: u32,
    mode: u32,
}

impl Elements for Beside<'_> {
    fn keep(&self, t: u16, from: u64) -> Result<Vector<u16>, u32> {
        let name = element_name(self.id)?;
        let making = self.making.ok_or(hr::STG_E_PROPSETMISMATCHED)?;
        let to = making.create(&with_nul(&name)?, is_storage(t), CHANGE | doc::STGM_CREATE)?;
        if from != 0 {
            if is_storage(t) {
                invoke!(from, IStorageVtbl.copy_to(0u32, 0u64, 0u64, &to))?;
            } else {
                invoke!(from, IStreamVtbl.copy_to(&to, Arg64(u64::MAX), 0u64, 0u64))?;
            }
        }
        Ok(name)
    }

    fn open(&self, t: u16, name: &[u16]) -> Result<Com, u32> {
        let z = with_nul(name)?;
        let (z, s) = (z.as_ptr() as u64, self.storage.addr());
        if is_storage(t) {
            received(|p| invoke!(s, IStorageVtbl.open_storage(z, 0u64, self.mode, 0u64, 0u32, p)))
        } else {
            received(|p| invoke!(s, IStorageVtbl.open_stream(z, 0u64, self.mode, 0u32, p)))
        }
    }
}

/// An open set.
#[derive(Debug)]
struct State {
    set: PropSet,
    /// Which of the stream's sets is open.
    at: usize,
    stream: Com,
    dirty: bool,
}

impl State {
    fn section(&self) -> &Section<ProcessHeap> {
        &self.set.sections[self.at]
    }

    fn save(&mut self) -> Result<(), u32> {
        store(&self.stream, &self.set.write(&HEAP, &System)?)?;
        self.dirty = false;
        Ok(())
    }
}

/// Make `b` all that `stream` holds. A failure leaves what it held, as far
/// as that can be written back over itself.
fn store(stream: &Com, b: &[u8]) -> Result<(), u32> {
    let s = stream.addr();
    let start = || invoke!(s, IStreamVtbl.seek(Arg64(0), 0u32, 0u64));
    let size = |n: usize| invoke!(s, IStreamVtbl.set_size(Arg64(n as u64)));
    start()?;
    let old = read_rest(s)?;
    // The room first: without it nothing has been changed.
    if b.len() > old.len() {
        size(b.len())?;
    }
    let write = |b: &[u8]| start().and_then(|_| write_all(s, b));
    let r = write(b).and_then(|_| if b.len() < old.len() { size(b.len()) } else { OK });
    if r.is_err() {
        let _ = write(&old).and_then(|_| size(old.len()));
    }
    r.map(|_| ())
}

#[derive(Debug)]
struct Sheet {
    fmtid: [u8; 16],
    flags: u32,
    mode: u32,
    /// The storage a set with `PROPSETFLAG_NONSIMPLE` has.
    storage: Option<Com>,
    state: Monitor<State>,
}

impl Class for Sheet {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [SheetVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IPROPERTYSTORAGE).then_some(0)
    }
    fn end(&self) {
        if self.mode & doc::STGM_TRANSACTED == 0 {
            // A failure here has nobody to tell.
            let _ = self.state.with(|s| if s.dirty { s.save() } else { Ok(()) });
        }
    }
}

/// A property a program names.
enum Spec {
    Id(u32),
    Name(Vector<u16>),
}

/// The `n` PROPSPECs at `p`.
fn specs(n: u32, p: u64) -> Result<Vector<Spec>, u32> {
    // Run r1, for `ReadMultiple`; that the other methods and the other lists
    // answer the same is inferred.
    if p == 0 && n != 0 {
        return Err(hr::E_INVALIDARG);
    }
    let mut v = Vector::new_in(HEAP);
    for i in 0..u64::from(n) {
        let s = GuestPtr::<PropSpec>::new(p + i * size_of::<PropSpec>() as u64).read();
        push(
            &mut v,
            match s.kind {
                PRSPEC_PROPID => Spec::Id(s.value as u32),
                PRSPEC_LPWSTR if s.value != 0 => Spec::Name(text(nt_types::wide(s.value))?),
                _ => return Err(hr::STG_E_INVALIDPARAMETER),
            },
        )?;
    }
    Ok(v)
}

/// A name may be longer than the 255 units Learn allows (run r1: 259).
fn good_name(n: &[u16]) -> Result<(), u32> {
    if n.is_empty() { Err(hr::STG_E_INVALIDPARAMETER) } else { Ok(()) }
}

/// The number from which a property with a new name gets its own
/// (`propidNameFirst`; the errors of runs r1 and r2). The read-only numbers are
/// refused (that all of them are is inferred), those above them are not.
fn first_number(first: u32) -> Result<u32, u32> {
    match first {
        PID_LOCALE..=PID_MAX_READONLY => Err(UNSUPPORTED),
        PID_FIRST_USABLE.. => Ok(first),
        _ => Err(hr::STG_E_INVALIDPARAMETER),
    }
}

/// The value of property `id`, the special ones' too.
fn value(s: &Section<ProcessHeap>, id: u32) -> Option<Value<ProcessHeap>> {
    match id {
        PID_CODEPAGE => Some(Value::u32(vt::I2, u32::from(s.codepage))),
        PID_LOCALE => s.locale.map(|l| Value::u32(vt::UI4, l)),
        PID_BEHAVIOR => (s.behavior != 0).then(|| Value::u32(vt::UI4, s.behavior)),
        PID_DICTIONARY => None,
        _ => s.get(id).cloned(),
    }
}

/// A special property's new value (Learn, `WriteMultiple`): only while the
/// set has nothing else.
fn set_special(s: &mut Section<ProcessHeap>, id: u32, v: &Value<ProcessHeap>) -> Result<(), u32> {
    let bad = Err(hr::STG_E_INVALIDPARAMETER);
    let Value::Fixed(t, b) = v else { return bad };
    let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if !s.is_empty() {
        return bad;
    }
    match (id, *t) {
        (PID_CODEPAGE, vt::I2) => s.codepage = n as u16,
        (PID_LOCALE, vt::UI4) => s.locale = Some(n),
        (PID_BEHAVIOR, vt::UI4) if n <= 1 => s.behavior = n,
        _ => return bad,
    }
    Ok(())
}

impl Sheet {
    fn with<R>(&self, f: impl FnOnce(&mut State) -> Result<R, u32>) -> Result<R, u32> {
        self.state.with(f).unwrap_or(Err(hr::STG_E_ACCESSDENIED))
    }

    /// Change the open set by `f`; a failure leaves it as it was.
    fn change<R>(&self, f: impl FnOnce(&mut Section<ProcessHeap>) -> Result<R, u32>) -> Result<R, u32> {
        if self.mode & 3 == doc::STGM_READ {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        self.with(|s| {
            let mut set = s.set.clone();
            let r = f(&mut set.sections[s.at])?;
            // What cannot be written is refused here, not at the release.
            let b = set.write(&HEAP, &System)?;
            if b.len() > MAX_SET {
                return Err(hr::STG_E_MEDIUMFULL);
            }
            let now = self.flags & UNBUFFERED != 0;
            if now {
                store(&s.stream, &b)?;
            }
            (s.set, s.dirty) = (set, !now);
            Ok(r)
        })
    }

    fn put(&self, id: u32, var: u64, making: Option<&Making>) -> Result<Value<ProcessHeap>, u32> {
        match making {
            Some(m) => variant::value_of(var, &Beside { storage: m.storage, making, id, mode: 0 }, 0),
            None => variant::value_of(var, &NoElements, 0),
        }
    }

    /// Remove the element of a value that is no longer there.
    fn forget(&self, old: Option<Value<ProcessHeap>>) {
        if let (Some(Value::Element(_, _, name)), Some(s)) = (old, &self.storage)
            && let Ok(z) = with_nul(&name)
        {
            // The value is gone whether this works or not.
            let _ = invoke!(s.addr(), IStorageVtbl.destroy_element(z.as_ptr() as u64));
        }
    }
}

interface! {
    SheetVt: IPropertyStorageVtbl for Sheet[0] {
        fn read_multiple(s, n: u32, spec: P, out: P) {
            if out == 0 && n != 0 {
                return Err(hr::E_INVALIDARG);
            }
            let spec = specs(n, spec)?;
            variant::blank(out, u64::from(n));
            let mut some = false;
            for (i, p) in spec.iter().enumerate() {
                let found = s.with(|s| {
                    let c = s.section();
                    let id = match p {
                        Spec::Id(id) => Some(*id),
                        Spec::Name(n) => c.id_of(n),
                    };
                    Ok(id.and_then(|id| Some((id, value(c, id)?))))
                })?;
                let Some((id, v)) = found else { continue };
                let to = out + i as u64 * variant::SIZE;
                let r = match &s.storage {
                    Some(storage) => {
                        let mode = s.mode & 3 | doc::STGM_SHARE_EXCLUSIVE;
                        variant::give(&v, to, &Beside { storage, making: None, id, mode })
                    }
                    None => variant::give(&v, to, &NoElements),
                };
                if let Err(e) = r {
                    variant::FreePropVariantArray(i as u32, nt_types::narrow(out));
                    return Err(e);
                }
                some = true;
            }
            if some || n == 0 { OK } else { FALSE }
        }

        fn write_multiple(s, n: u32, spec: P, vars: P, first: u32) {
            if vars == 0 && n != 0 {
                return Err(hr::E_INVALIDARG);
            }
            if s.mode & 3 == doc::STGM_READ {
                return Err(hr::STG_E_ACCESSDENIED);
            }
            let spec = specs(n, spec)?;
            // The numbers first: a stream's element is named by it.
            let ids = s.with(|s| {
                let mut c = s.section().clone();
                let mut ids = Vector::new_in(HEAP);
                for p in &spec {
                    let id = match p {
                        Spec::Id(id) => *id,
                        Spec::Name(n) => match c.id_of(n) {
                            Some(id) => id,
                            None => {
                                good_name(n)?;
                                // From PID_ILLEGAL on there is no number: the
                                // value is passed over, as one for that number
                                // is (run r2 finds nothing under the name).
                                let id = match first_number(first)? {
                                    PID_ILLEGAL => PID_ILLEGAL,
                                    first => c.free_id(first).ok_or(hr::STG_E_INVALIDPARAMETER)?,
                                };
                                c.set_name(&HEAP, id, n)?;
                                id
                            }
                        },
                    };
                    push(&mut ids, id)?;
                }
                Ok(ids)
            })?;
            let making = s.storage.as_ref().map(Making::new);
            let mut old = Vector::new_in(HEAP);
            let mut write = || {
                let mut values = Vector::new_in(HEAP);
                for (i, &id) in ids.iter().enumerate() {
                    if id != PID_ILLEGAL {
                        push(&mut values, (i, id, s.put(id, vars + i as u64 * variant::SIZE, making.as_ref())?))?;
                    }
                }
                s.change(|c| {
                for (i, id, v) in values {
                    if !is_usable(id) {
                        set_special(c, id, &v)?;
                        continue;
                    }
                    if let Spec::Name(n) = &spec[i]
                        && c.id_of(n).is_none()
                    {
                        c.set_name(&HEAP, id, n)?;
                    }
                    let same = matches!(v, Value::Element(..));
                    if let Some(o) = c.remove(id)
                        && !same
                    {
                        push(&mut old, o)?;
                    }
                    c.set(id, v)?;
                }
                Ok(())
                })
            };
            let r = write();
            match making {
                Some(m) => m.end(r),
                None => r,
            }?;
            old.into_iter().for_each(|o| s.forget(Some(o)));
            OK
        }

        fn delete_multiple(s, n: u32, spec: P) {
            let spec = specs(n, spec)?;
            let mut old = Vector::new_in(HEAP);
            s.change(|c| {
                for p in &spec {
                    let id = match p {
                        Spec::Id(id) => *id,
                        Spec::Name(n) => match c.id_of(n) {
                            Some(id) => id,
                            None => continue,
                        },
                    };
                    if !is_usable(id) {
                        return Err(hr::STG_E_INVALIDPARAMETER);
                    }
                    if let Some(o) = c.remove(id) {
                        push(&mut old, o)?;
                    }
                }
                Ok(())
            })?;
            old.into_iter().for_each(|o| s.forget(Some(o)));
            OK
        }

        fn read_property_names(s, n: u32, ids: P, out: P) {
            if n != 0 && (ids == 0 || out == 0) {
                return Err(hr::E_INVALIDARG);
            }
            let out = base::array::<Ptr>(out, n as usize);
            out.fill(0);
            let mut some = false;
            let ids = base::array::<u32>(ids, n as usize);
            for i in 0..n as usize {
                let id = ids.get(i);
                let name = s.with(|s| s.section().name_of(id).map(base::copied).transpose())?;
                let Some(name) = name else { continue };
                match task_text(&name) {
                    Ok(p) => out.set(i, nt_types::narrow(p)),
                    Err(e) => {
                        for j in 0..i {
                            drop(CoTaskBlock::from_raw(nt_types::wide(out.get(j))));
                            out.set(j, 0);
                        }
                        return Err(e);
                    }
                }
                some = true;
            }
            if some || n == 0 { OK } else { FALSE }
        }

        fn write_property_names(s, n: u32, ids: P, from: P) {
            if n != 0 && (ids == 0 || from == 0) {
                return Err(hr::E_INVALIDARG);
            }
            let mut list = Vector::new_in(HEAP);
            let (ids, from) = (base::array::<u32>(ids, n as usize), base::array::<Ptr>(from, n as usize));
            for i in 0..n as usize {
                let p = nt_types::wide(from.get(i));
                let id = ids.get(i);
                if p == 0 || !is_usable(id) {
                    return Err(hr::STG_E_INVALIDPARAMETER);
                }
                let name = text(p)?;
                good_name(&name)?;
                push(&mut list, (id, name))?;
            }
            s.change(|c| list.iter().try_for_each(|(id, name)| c.set_name(&HEAP, *id, name)))?;
            OK
        }

        fn delete_property_names(s, n: u32, ids: P) {
            if n != 0 && ids == 0 {
                return Err(hr::E_INVALIDARG);
            }
            let mut list = Vector::new_in(HEAP);
            for id in base::array::<u32>(ids, n as usize).iter() {
                push(&mut list, id)?;
            }
            s.change(|c| {
                // The dictionary's number stands for all of it.
                let all = list[..] == [PID_DICTIONARY];
                c.names.retain(|(id, _)| !all && !list.contains(id));
                Ok(())
            })?;
            OK
        }

        fn commit(s, flags: u32) {
            if s.mode & 3 == doc::STGM_READ {
                return Err(hr::STG_E_ACCESSDENIED);
            }
            s.with(|t| {
                if t.dirty {
                    t.save()?;
                }
                invoke!(t.stream.addr(), IStreamVtbl.commit(flags))
            })?;
            if let Some(storage) = &s.storage {
                invoke!(storage.addr(), IStorageVtbl.commit(flags))?;
            }
            OK
        }

        fn revert(s) {
            let (Some(storage), true) = (&s.storage, s.mode & doc::STGM_TRANSACTED != 0) else {
                // Without a transaction there is nothing to undo.
                return OK;
            };
            s.with(|t| {
                invoke!(storage.addr(), IStorageVtbl.revert())?;
                // Reverting has ended the old stream.
                t.stream = contents(storage, s.mode & 3 | doc::STGM_SHARE_EXCLUSIVE)?;
                (t.set, t.at) = load(&t.stream, &s.fmtid)?;
                t.dirty = false;
                Ok(())
            })?;
            OK
        }

        fn enumerate(s, out: P) {
            if out == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            ptr::write_ptr(out, 0);
            let rows = s.with(|s| {
                let c = s.section();
                let mut v = Vector::new_in(HEAP);
                for p in &c.properties {
                    let name = c.name_of(p.id).map(base::copied).transpose()?;
                    push(&mut v, Row { id: p.id, vt: p.value.vt(), name })?;
                }
                Ok(v)
            })?;
            give(base::enumerate(rows), out)
        }

        fn set_times(s, created: P, accessed: P, modified: P) {
            if s.mode & 3 == doc::STGM_READ {
                return Err(hr::STG_E_ACCESSDENIED);
            }
            // Streams have no times: a simple set keeps none (Learn: "if
            // supported by the underlying storage").
            if let Some(storage) = &s.storage {
                invoke!(storage.addr(), IStorageVtbl.set_element_times(0u64, created, accessed, modified))?;
            }
            OK
        }

        fn set_class(s, clsid: P) {
            if clsid == 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            if s.mode & 3 == doc::STGM_READ {
                return Err(hr::STG_E_ACCESSDENIED);
            }
            let c = read_guid(clsid);
            s.with(|s| {
                (s.set.clsid, s.dirty) = (c, true);
                Ok(())
            })?;
            if let Some(storage) = &s.storage {
                invoke!(storage.addr(), IStorageVtbl.set_class(clsid))?;
            }
            OK
        }

        fn stat(s, out: P) {
            if out == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let (clsid, os_version, codepage, stream) =
                s.with(|s| Ok((s.set.clsid, s.set.os_version, s.section().codepage, s.stream.clone())))?;
            let mut st = StatStg::default();
            let to = addr_of(&mut st);
            match &s.storage {
                Some(storage) => invoke!(storage.addr(), IStorageVtbl.stat(to, 1u32))?,
                None => invoke!(stream.addr(), IStreamVtbl.stat(to, 1u32))?,
            };
            let ansi = if codepage == CP_UNICODE { 0 } else { ANSI };
            GuestPtr::<StatPropSetStg>::new(out).write(StatPropSetStg {
                fmtid: Guid::from_bytes(s.fmtid),
                clsid: Guid::from_bytes(clsid),
                flags: s.flags & (NONSIMPLE | CASE_SENSITIVE) | ansi,
                mtime: st.mtime,
                ctime: st.ctime,
                atime: st.atime,
                os_version,
            });
            OK
        }
    }
}

// ------------------------------------------------------------ enumerators

#[derive(Clone, Debug)]
struct Row {
    id: u32,
    vt: u16,
    name: Option<Vector<u16>>,
}

impl Item for Row {
    const IID: [u8; 16] = IID_IENUMSTATPROPSTG;
    const SIZE: usize = size_of::<StatPropStg>();
    const BAD: u32 = hr::STG_E_INVALIDPARAMETER;
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        let name = nt_types::narrow(self.name.as_deref().map_or(Ok(0), task_text)?);
        GuestPtr::<StatPropStg>::new(at).write(StatPropStg {
            name,
            propid: self.id,
            vt: self.vt,
            ..Default::default()
        });
        Ok(())
    }
    fn undo(at: u64) {
        drop(CoTaskBlock::from_raw(nt_types::wide(field!(GuestPtr::<StatPropStg>::new(at), StatPropStg.name).read())));
    }
}

/// One set in an enumeration of them.
#[derive(Clone, Copy, Debug)]
struct Listed(StatPropSetStg);

impl Item for Listed {
    const IID: [u8; 16] = IID_IENUMSTATPROPSETSTG;
    const SIZE: usize = size_of::<StatPropSetStg>();
    const BAD: u32 = hr::STG_E_INVALIDPARAMETER;
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        GuestPtr::<StatPropSetStg>::new(at).write(self.0);
        Ok(())
    }
    fn undo(_at: u64) {}
}

// ------------------------------------------------------------ opening

fn contents(storage: &Com, mode: u32) -> Result<Com, u32> {
    let name = named(CONTENTS)?;
    received(|p| invoke!(storage.addr(), IStorageVtbl.open_stream(name.as_ptr() as u64, 0u64, mode, 0u32, p)))
}

fn load(stream: &Com, fmtid: &[u8; 16]) -> Result<(PropSet, usize), u32> {
    invoke!(stream.addr(), IStreamVtbl.seek(Arg64(0), 0u32, 0u64))?;
    let set = Set::parse(&HEAP, &System, &read_rest(stream.addr())?)?;
    let at = set.section(fmtid).ok_or(hr::STG_E_FILENOTFOUND)?;
    Ok((set, at))
}

fn sheet(fmtid: [u8; 16], flags: u32, mode: u32, storage: Option<Com>, state: State) -> Result<Com, u32> {
    let s = object(Sheet { fmtid, flags, mode, storage, state: Monitor::new(state) })?;
    Ok(s.into_interface(0))
}

/// Open the set in `stream`, which `storage` holds if the set is nonsimple.
fn opened(fmtid: [u8; 16], flags: u32, mode: u32, storage: Option<Com>, stream: Com) -> Result<Com, u32> {
    let (set, at) = load(&stream, &fmtid)?;
    let flags = flags | if set.sections[at].behavior == 1 { CASE_SENSITIVE } else { 0 };
    sheet(fmtid, flags, mode, storage, State { set, at, stream, dirty: false })
}

/// `dwOSVersion`: Win32, and the system's own version, whatever the program's
/// manifest makes of it (run r1).
fn os_version() -> u32 {
    let (mut major, mut minor, mut build) = (0u32, 0u32, 0u32);
    k::RtlGetNtVersionNumbers(addr_of(&mut major), addr_of(&mut minor), addr_of(&mut build));
    2 << 16 | (minor & 0xFF) << 8 | major & 0xFF
}

/// Make the empty set `fmtid` in `stream`; `old` is what the stream has when
/// the set goes beside another.
fn made(
    fmtid: [u8; 16],
    clsid: u64,
    flags: u32,
    mode: u32,
    (storage, stream): (Option<Com>, Com),
    old: Option<PropSet>,
) -> Result<Com, u32> {
    let clsid = if clsid == 0 { [0; 16] } else { read_guid(clsid) };
    let cp = if flags & ANSI != 0 { k::GetACP() as u16 } else { CP_UNICODE };
    let section = |fmtid| {
        let mut s = Section::new(&HEAP, fmtid, cp, Some(k::GetUserDefaultLCID()));
        s.behavior = u32::from(flags & CASE_SENSITIVE != 0);
        if fmtid == FMTID_USER_DEFINED {
            s.dictionary = Dictionary::First;
        }
        s
    };
    let mut set = match old {
        Some(s) => s,
        None => {
            let mut set = Set::new(&HEAP, clsid, os_version());
            if fmtid == FMTID_USER_DEFINED {
                push(&mut set.sections, section(FMTID_DOC_SUMMARY))?;
            }
            set
        }
    };
    set.sections.retain(|s| s.fmtid != fmtid);
    push(&mut set.sections, section(fmtid))?;
    let at = set.sections.len() - 1;
    if let Some(s) = &storage {
        let mut c = clsid;
        invoke!(s.addr(), IStorageVtbl.set_class(addr_of(&mut c)))?;
    }
    let mut state = State { set, at, stream, dirty: true };
    // A transacted set is only there once it is committed.
    if mode & doc::STGM_TRANSACTED == 0 {
        state.save()?;
    }
    sheet(fmtid, flags, mode, storage, state)
}

/// `IPropertySetStorage::Create` in the `IStorage` at `s`.
pub fn create(s: u64, fmtid: u64, clsid: u64, flags: u32, mode: u32, out: u64) -> Answer {
    if out == 0 {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    ptr::write_ptr(out, 0);
    if fmtid == 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    // A set is read to be written, and one that cannot be written cannot be
    // made (Learn; the error is run r1's).
    if mode & 3 != doc::STGM_READWRITE || mode & doc::STGM_DELETEONRELEASE != 0 {
        return Err(hr::STG_E_INVALIDFLAG);
    }
    // That the set exists already comes before a flag nobody knows (run r1):
    // the flags are looked at when the element is there.
    let known = || if flags & !(NONSIMPLE | ANSI | CASE_SENSITIVE) != 0 { Err(hr::STG_E_INVALIDFLAG) } else { Ok(()) };
    let fmtid = read_guid(fmtid);
    let name = with_nul(names::from_fmtid(&fmtid).units())?;
    let z = name.as_ptr() as u64;
    let parent = Com::of(s).ok_or(hr::STG_E_INVALIDPOINTER)?;
    if flags & NONSIMPLE != 0 {
        if fmtid == FMTID_USER_DEFINED {
            return Err(hr::STG_E_INVALIDFLAG);
        }
        let making = Making::new(&parent);
        let make = || {
            let storage = making.create(&name, true, mode)?;
            known()?;
            let n = named(CONTENTS)?;
            let inner = CHANGE | doc::STGM_CREATE;
            let stream = received(|p| {
                invoke!(storage.addr(), IStorageVtbl.create_stream(n.as_ptr() as u64, inner, 0u32, 0u32, p))
            })?;
            made(fmtid, clsid, flags, mode, (Some(storage), stream), None)
        };
        let r = make();
        return give(making.end(r), out);
    }
    // A simple set may be asked for as a transacted one (run r1); that it is
    // a direct one all the same, its stream having no transactions, is
    // inferred.
    let mode = mode & !doc::STGM_TRANSACTED;
    if fmtid == FMTID_USER_DEFINED {
        // The second set of the document summary's stream.
        match received(|p| invoke!(s, IStorageVtbl.open_stream(z, 0u64, mode & !doc::STGM_CREATE, 0u32, p))) {
            Err(hr::STG_E_FILENOTFOUND) => {}
            Err(e) => return Err(e),
            Ok(stream) => {
                let old = Set::parse(&HEAP, &System, &read_rest(stream.addr())?)?;
                if old.section(&fmtid).is_some() && mode & doc::STGM_CREATE == 0 {
                    return Err(hr::STG_E_FILEALREADYEXISTS);
                }
                known()?;
                return give(made(fmtid, clsid, flags, mode, (None, stream), Some(old)), out);
            }
        }
    }
    let making = Making::new(&parent);
    let r = making.create(&name, false, mode).and_then(|stream| {
        known()?;
        made(fmtid, clsid, flags, mode, (None, stream), None)
    });
    give(making.end(r), out)
}

/// `IPropertySetStorage::Open`.
pub fn open(s: u64, fmtid: u64, mode: u32, out: u64) -> Answer {
    if out == 0 {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    ptr::write_ptr(out, 0);
    if fmtid == 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    if mode & 3 == doc::STGM_WRITE {
        // Not supported (Learn); the error is run r1's.
        return Err(hr::STG_E_ACCESSDENIED);
    }
    let fmtid = read_guid(fmtid);
    let name = with_nul(names::from_fmtid(&fmtid).units())?;
    let z = name.as_ptr() as u64;
    // As in `create`.
    let direct = mode & !doc::STGM_TRANSACTED;
    match received(|p| invoke!(s, IStorageVtbl.open_stream(z, 0u64, direct, 0u32, p))) {
        Err(hr::STG_E_FILENOTFOUND) => {}
        r => return give(opened(fmtid, 0, direct, None, r?), out),
    }
    let storage = received(|p| invoke!(s, IStorageVtbl.open_storage(z, 0u64, mode, 0u64, 0u32, p)))?;
    let stream = contents(&storage, mode & 3 | doc::STGM_SHARE_EXCLUSIVE)?;
    give(opened(fmtid, NONSIMPLE, mode, Some(storage), stream), out)
}

/// `IPropertySetStorage::Delete`.
pub fn delete(s: u64, fmtid: u64) -> Answer {
    if fmtid == 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let fmtid = read_guid(fmtid);
    let name = with_nul(names::from_fmtid(&fmtid).units())?;
    let z = name.as_ptr() as u64;
    if fmtid != FMTID_USER_DEFINED {
        return invoke!(s, IStorageVtbl.destroy_element(z));
    }
    let stream = received(|p| invoke!(s, IStorageVtbl.open_stream(z, 0u64, CHANGE, 0u32, p)))?;
    let (mut set, at) = load(&stream, &fmtid)?;
    set.sections.remove(at);
    State { set, at: 0, stream, dirty: true }.save()?;
    OK
}

/// `IPropertySetStorage::Enum`: the elements whose names are a property
/// set's. The user-defined properties, which are no element, are not listed.
pub fn enumerate(s: u64, out: u64) -> Answer {
    if out == 0 {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    ptr::write_ptr(out, 0);
    let list = received(|p| invoke!(s, IStorageVtbl.enum_elements(0u32, 0u64, 0u32, p)))?;
    let mut v = Vector::new_in(HEAP);
    loop {
        let (mut st, mut got) = (StatStg::default(), 0u32);
        if invoke!(list.addr(), IEnumVtbl.next(1u32, addr_of(&mut st), addr_of(&mut got)))? != 0 || got == 0 {
            break;
        }
        let Some(name) = CoTaskBlock::from_raw(nt_types::wide(st.name)) else { continue };
        let Ok(fmtid) = names::to_fmtid(&text(name.addr())?) else { continue };
        let storage = st.kind == 1;
        push(
            &mut v,
            Listed(StatPropSetStg {
                fmtid: Guid::from_bytes(fmtid),
                clsid: st.clsid,
                flags: if storage { NONSIMPLE } else { 0 },
                mtime: st.mtime,
                ctime: st.ctime,
                atime: st.atime,
                os_version: os_version(),
            }),
        )?;
    }
    give(base::enumerate(v), out)
}

// ------------------------------------------------------------ the functions

/// `IPropertySetStorage` over a program's `IStorage`.
#[derive(Debug)]
struct Sets {
    storage: Com,
}

impl Class for Sets {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [SetsVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_IPROPERTYSETSTORAGE).then_some(0)
    }
}

interface! {
    SetsVt: IPropertySetStorageVtbl for Sets[0] {
        fn create(s, fmtid: P, clsid: P, flags: u32, mode: u32, out: P) {
            create(s.storage.addr(), fmtid, clsid, flags, mode, out)
        }
        fn open(s, fmtid: P, mode: u32, out: P) {
            open(s.storage.addr(), fmtid, mode, out)
        }
        fn delete(s, fmtid: P) {
            delete(s.storage.addr(), fmtid)
        }
        fn enumerate(s, out: P) {
            enumerate(s.storage.addr(), out)
        }
    }
}

/// `HRESULT StgCreatePropSetStg(IStorage *pStorage, DWORD dwReserved,
/// IPropertySetStorage **ppPropSetStg)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreatePropSetStg(storage: Ptr, reserved: u32, out: Ptr) -> u32 {
    let (storage, out) = (nt_types::wide(storage), nt_types::wide(out));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    let Some(storage) = Com::of(storage).filter(|_| reserved == 0) else { return hr::E_INVALIDARG };
    object::code(give(object(Sets { storage }).map(|s| s.into_interface(0)), out))
}

/// What `StgCreatePropStg` and `StgOpenPropStg` are given: the storage of a
/// nonsimple set, or the stream.
fn given(unk: u64, fmtid: u64, flags: u32, out: u64) -> Result<Com, u32> {
    if out == 0 {
        return Err(hr::E_INVALIDARG);
    }
    ptr::write_ptr(out, 0);
    if unk == 0 || fmtid == 0 {
        return Err(hr::E_INVALIDARG);
    }
    if flags & !(NONSIMPLE | ANSI | UNBUFFERED | CASE_SENSITIVE) != 0 {
        return Err(hr::STG_E_INVALIDFLAG);
    }
    object::query(unk, if flags & NONSIMPLE != 0 { &IID_ISTORAGE } else { &IID_ISTREAM })
}

/// `HRESULT StgCreatePropStg(IUnknown *pUnk, REFFMTID fmtid, const CLSID
/// *pclsid, DWORD grfFlags, DWORD dwReserved, IPropertyStorage **ppPropStg)`.
/// Nobody looks at `dwReserved` (run r1 for `StgOpenPropStg`; inferred here).
#[unsafe(no_mangle)]
pub extern "system" fn StgCreatePropStg(unk: Ptr, fmtid: Ptr, clsid: Ptr, flags: u32, _reserved: u32, out: Ptr) -> u32 {
    let (fmtid, clsid, out) = (nt_types::wide(fmtid), nt_types::wide(clsid), nt_types::wide(out));
    let make = || {
        let place = given(nt_types::wide(unk), fmtid, flags, out)?;
        let place = if flags & NONSIMPLE == 0 {
            (None, place)
        } else {
            let (n, mode) = (named(CONTENTS)?, CHANGE | doc::STGM_CREATE);
            let stream = received(|p| {
                invoke!(place.addr(), IStorageVtbl.create_stream(n.as_ptr() as u64, mode, 0u32, 0u32, p))
            })?;
            (Some(place), stream)
        };
        give(made(read_guid(fmtid), clsid, flags, CHANGE, place, None), out)
    };
    object::code(make())
}

/// `HRESULT StgOpenPropStg(IUnknown *pUnk, REFFMTID fmtid, DWORD grfFlags,
/// DWORD dwReserved, IPropertyStorage **ppPropStg)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenPropStg(unk: Ptr, fmtid: Ptr, flags: u32, _reserved: u32, out: Ptr) -> u32 {
    let (fmtid, out) = (nt_types::wide(fmtid), nt_types::wide(out));
    let open = || {
        let place = given(nt_types::wide(unk), fmtid, flags, out)?;
        let (storage, stream) = if flags & NONSIMPLE == 0 {
            (None, place)
        } else {
            let stream = match contents(&place, CHANGE) {
                Err(hr::STG_E_ACCESSDENIED) => contents(&place, doc::STGM_READ | doc::STGM_SHARE_EXCLUSIVE),
                r => r,
            }?;
            (Some(place), stream)
        };
        give(opened(read_guid(fmtid), flags, CHANGE, storage, stream), out)
    };
    object::code(open())
}

/// `HRESULT FmtIdToPropStgName(const FMTID *pfmtid, LPOLESTR oszName)`
#[unsafe(no_mangle)]
pub extern "system" fn FmtIdToPropStgName(fmtid: Ptr, name: Ptr) -> u32 {
    let (fmtid, name) = (nt_types::wide(fmtid), nt_types::wide(name));
    if fmtid == 0 || name == 0 {
        return hr::E_INVALIDARG;
    }
    let n = names::from_fmtid(&read_guid(fmtid));
    let to = base::array::<u16>(name, n.units().len() + 1);
    n.units().iter().chain(&[0]).enumerate().for_each(|(i, c)| to.set(i, *c));
    hr::S_OK
}

/// `HRESULT PropStgNameToFmtId(const LPOLESTR oszName, FMTID *pfmtid)`
#[unsafe(no_mangle)]
pub extern "system" fn PropStgNameToFmtId(name: Ptr, fmtid: Ptr) -> u32 {
    let (name, fmtid) = (nt_types::wide(name), nt_types::wide(fmtid));
    if fmtid == 0 {
        return hr::E_INVALIDARG;
    }
    if name == 0 {
        return hr::STG_E_INVALIDNAME;
    }
    // What is no set's name is no error (run r1); that it gives the zero
    // identifier is inferred.
    let f = match text(name) {
        Ok(n) => names::to_fmtid(&n).unwrap_or_default(),
        Err(e) => return e,
    };
    object::write_guid(fmtid, &f);
    hr::S_OK
}
