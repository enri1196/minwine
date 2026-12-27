//! Property sets: `IPropertyStorage` over a stream or a storage, and
//! `IPropertySetStorage`'s methods over any `IStorage` (D1318). The format
//! is `ole_core::propset`'s.
//!
//! An open set is kept in memory. It is written back at `Commit` and, unless
//! it is transacted, when it is released; with `PROPSETFLAG_UNBUFFERED` after
//! every change.
//!
//! The set is behind one lock, which no code of the program's runs under. Its
//! stream and storage can be the program's own: a call that writes to them holds
//! `busy` meanwhile, so that no other one changes the set (D1482). The set can
//! still be read then, also by the program's stream itself.

use com::hr;
use guest_common::com::{
    Com, Guid, IEnumSTATPROPSETSTG, IEnumSTATPROPSTG, IPropertySetStorage, IPropertyStorage, IStorage, IStream,
    IUnknown, Identified, Interface, received,
};
use guest_common::object::{Answer, Class, FALSE, Item, OK, Shared, check, code, create as object, inner_vtable};
use guest_common::{class, implement};
use nt_types::Ptr;
use nt_types::abi::{self, FileTime, PropSpec, PropVariant, StatPropSetStg, StatPropStg, StatStg};
use ole_core::doc;
use ole_core::names::{self, FMTID_DOC_SUMMARY, FMTID_USER_DEFINED};
use ole_core::path::same_text;
use ole_core::propset::{
    CP_UNICODE, Dictionary, PID_BEHAVIOR, PID_CODEPAGE, PID_DICTIONARY, PID_FIRST_USABLE, PID_ILLEGAL, PID_LOCALE,
    PID_MAX_READONLY, Section, Set, UNSUPPORTED, Value, is_usable, vt,
};

use core::cell::RefCell;

use crate::base::{self, HEAP, Vector, Wide, give, handed, place, push, taken, task_text, text};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::ptr::{GuestPtr, GuestSlice, Monitor};
use crate::source::stat_name;
use crate::stamps::{CHANGE, go_to, open_stream, read_rest};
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

const STATFLAG_NONAME: u32 = 1;

type PropSet = Set<ProcessHeap>;
type Val = Value<ProcessHeap>;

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
struct Made {
    name: Wide,
    old: Option<Wide>,
}

/// Elements made in a storage by a call that may yet fail. What had the name
/// of one waits under another name, and gets its own back with
/// [`Making::undo`]. An element that is open has no other name (Learn,
/// `RenameElement`): it is replaced at once.
struct Making<'a> {
    storage: &'a Com<IStorage>,
    made: RefCell<Vector<Made>>,
}

impl<'a> Making<'a> {
    fn new(storage: &'a Com<IStorage>) -> Self {
        Making { storage, made: RefCell::new(Vector::new_in(HEAP)) }
    }

    fn rename(&self, from: &Wide, to: &Wide) -> Result<(), u32> {
        check(self.storage.ptr().rename_element(from.ptr(), to.ptr())).map(|_| ())
    }

    fn destroy(&self, name: &Wide) {
        // Of what is not there, or of no use whether this works or not.
        let _ = self.storage.ptr().destroy_element(name.ptr());
    }

    /// Give the old element `name` another name.
    fn put_aside(&self, name: &Wide) -> Result<Option<Wide>, u32> {
        for i in 0..10u16 {
            let mut other = [0u16; 10];
            "~replaced".encode_utf16().chain([u16::from(b'0') + i]).zip(&mut other).for_each(|(c, o)| *o = c);
            let other = Wide::of(&other)?;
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

    /// Make element `name` with `new`, in place of what has the name if `mode`
    /// says so.
    fn create<I: Interface>(
        &self,
        name: &Wide,
        mode: u32,
        new: impl FnOnce(GuestPtr<IStorage>, GuestPtr<u16>, GuestPtr<GuestPtr<I>>) -> u32,
    ) -> Result<Com<I>, u32> {
        self.made.borrow_mut().try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        let own = Wide::of(name.units())?;
        let old = if mode & doc::STGM_CREATE != 0 { self.put_aside(name)? } else { None };
        let r = received(|out| new(self.storage.ptr(), name.ptr(), out));
        match (&r, old) {
            (Ok(_), old) => self.made.borrow_mut().push(Made { name: own, old }),
            (Err(_), Some(old)) => {
                let _ = self.rename(&old, name);
            }
            _ => {}
        }
        r
    }

    fn create_stream(&self, name: &Wide, mode: u32) -> Result<Com<IStream>, u32> {
        self.create(name, mode, |storage, name, out| storage.create_stream(name, mode, 0, 0, out))
    }

    fn create_storage(&self, name: &Wide, mode: u32) -> Result<Com<IStorage>, u32> {
        self.create(name, mode, |storage, name, out| storage.create_storage(name, mode, 0, 0, out))
    }

    /// The call failed: the storage has what it had.
    fn undo(self) {
        while let Some(Made { name, old }) = self.made.borrow_mut().pop() {
            self.destroy(&name);
            if let Some(old) = old {
                let _ = self.rename(&old, &name);
            }
        }
    }

    fn done(self) {
        self.made.borrow().iter().filter_map(|made| made.old.as_ref()).for_each(|old| self.destroy(old));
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

/// A set's streams and storages, to be read.
struct Beside<'a> {
    storage: &'a Com<IStorage>,
    mode: u32,
}

impl Elements for Beside<'_> {
    fn keep(&self, _t: u16, _from: GuestPtr<IUnknown>) -> Result<Vector<u16>, u32> {
        Err(hr::STG_E_PROPSETMISMATCHED)
    }

    fn open(&self, t: u16, name: &[u16]) -> Result<Com<IUnknown>, u32> {
        let (storage, name) = (self.storage.ptr(), Wide::of(name)?);
        if is_storage(t) {
            let none = GuestPtr::null();
            let opened: Result<Com<IStorage>, u32> =
                received(|out| storage.open_storage(name.ptr(), none, self.mode, GuestPtr::null(), 0, out));
            opened.map(Com::into_base)
        } else {
            open_stream(storage, &name, self.mode).map(|s| s.into_base().into_base())
        }
    }
}

/// The program's streams and storages, to be copied once its memory has been
/// read: of one value, which has one at most.
struct Later(RefCell<Option<Waiting>>);

/// A stream or storage of the program's, and of which type its value is.
#[derive(Clone, Copy)]
struct Waiting {
    t: u16,
    from: GuestPtr<IUnknown>,
}

impl Elements for Later {
    fn keep(&self, t: u16, from: GuestPtr<IUnknown>) -> Result<Vector<u16>, u32> {
        *self.0.borrow_mut() = Some(Waiting { t, from });
        Ok(Vector::new_in(HEAP))
    }
    fn open(&self, _t: u16, _name: &[u16]) -> Result<Com<IUnknown>, u32> {
        Err(hr::STG_E_PROPSETMISMATCHED)
    }
}

/// The value of property `id`, whose copy goes into the set's storage.
fn keep(making: &Making, id: u32, what: Waiting) -> Result<Vector<u16>, u32> {
    let name = element_name(id)?;
    let (own, mode) = (Wide::of(&name)?, CHANGE | doc::STGM_CREATE);
    let null = GuestPtr::null;
    if is_storage(what.t) {
        let to = making.create_storage(&own, mode)?;
        if !what.from.is_null() {
            check(what.from.cast::<IStorage>().copy_to(0, GuestPtr::null(), GuestPtr::null(), to.ptr()))?;
        }
    } else {
        let to = making.create_stream(&own, mode)?;
        if !what.from.is_null() {
            check(what.from.cast::<IStream>().copy_to(to.ptr(), u64::MAX, null(), null()))?;
        }
    }
    Ok(name)
}

/// An interface pointer of the program's that several calls of ours use: its
/// `AddRef` is called when it comes and its `Release` when the last of them is
/// done, never under a lock.
struct Kept<I: Interface>(Com<I>);

impl<I: Interface + 'static> Class for Kept<I> {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [inner_vtable::<Self>()]
    }
    fn find(&self, _iid: &Guid) -> Option<usize> {
        None
    }
}

impl<I: Interface + 'static> Kept<I> {
    fn new(p: Com<I>) -> Result<Shared<Kept<I>>, u32> {
        object(Kept(p))
    }

    fn ptr(&self) -> GuestPtr<I> {
        self.0.ptr()
    }
}

/// An open set.
struct State {
    set: PropSet,
    /// Which of the stream's sets is open.
    at: usize,
    stream: Shared<Kept<IStream>>,
    dirty: bool,
    /// The numbers and names of properties that calls are about to write.
    reserved: Vector<(u32, Vector<u16>)>,
}

impl State {
    fn section(&self) -> &Section<ProcessHeap> {
        &self.set.sections[self.at]
    }

    /// The number of the property with this name, also of one that is being
    /// written.
    fn id_of(&self, name: &[u16]) -> Option<u32> {
        let c = self.section();
        let same = |n: &[u16]| if c.behavior == 1 { n == name } else { same_text(n, name) };
        c.id_of(name).or_else(|| self.reserved.iter().find(|(_, n)| same(n)).map(|(id, _)| *id))
    }

    /// The lowest number from `first` on that nothing has.
    fn free_id(&self, first: u32) -> Option<u32> {
        let mut id = self.section().free_id(first)?;
        while self.reserved.iter().any(|(r, _)| *r == id) {
            id = self.section().free_id(id + 1)?;
        }
        Some(id)
    }
}

/// Make `b` all that `stream` holds. A failure leaves what it held, as far
/// as that can be written back over itself.
fn store(stream: GuestPtr<IStream>, b: &[u8]) -> Result<(), u32> {
    let size = |n: usize| check(stream.set_size(n as u64));
    go_to(stream, 0)?;
    let old = read_rest(stream)?;
    // The room first: without it nothing has been changed.
    if b.len() > old.len() {
        size(b.len())?;
    }
    let write = |b: &[u8]| go_to(stream, 0).and_then(|()| write_all(stream.base(), b));
    let r = write(b).and_then(|_| if b.len() < old.len() { size(b.len()) } else { OK });
    if r.is_err() {
        let _ = write(&old).and_then(|_| size(old.len()));
    }
    r.map(|_| ())
}

struct Sheet {
    fmtid: Guid,
    flags: u32,
    mode: u32,
    /// The storage a set with `PROPSETFLAG_NONSIMPLE` has.
    storage: Option<Com<IStorage>>,
    state: RwLock<State>,
    /// Held by the call that changes the set or its stream.
    busy: Monitor<()>,
}

class! { Sheet in ProcessHeap { IPropertyStorage }
    fn end(&self) {
        if self.mode & doc::STGM_TRANSACTED == 0 {
            // A failure here has nobody to tell.
            let _ = self.changing(|| self.save());
        }
    }
}

/// A property a program names.
enum Spec {
    Id(u32),
    Name(Vector<u16>),
}

/// The program's `n` PROPSPECs at `p`, each read once.
fn specs(n: u32, p: GuestPtr<PropSpec>) -> Result<Vector<Spec>, u32> {
    // Run r1, for `ReadMultiple`; that the other methods and the other lists
    // answer the same is inferred.
    if p.is_null() && n != 0 {
        return Err(hr::E_INVALIDARG);
    }
    let mut v = Vector::new_in(HEAP);
    for s in GuestSlice::new(p, n as usize).iter() {
        push(
            &mut v,
            match s.kind {
                PRSPEC_PROPID => Spec::Id(nt_types::wide(s.value) as u32),
                PRSPEC_LPWSTR if s.value != 0 => Spec::Name(text(GuestPtr::new(nt_types::wide(s.value)))?),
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
fn value(s: &Section<ProcessHeap>, id: u32) -> Option<Val> {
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
fn set_special(s: &mut Section<ProcessHeap>, id: u32, v: &Val) -> Result<(), u32> {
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

/// The numbers of the properties a call writes, which no other call gives to
/// another name until this is dropped.
struct Reserved<'a> {
    sheet: &'a Sheet,
    ids: Vector<u32>,
    /// Which of them had to be reserved.
    new: Vector<u32>,
}

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        let mut state = self.sheet.state.write();
        for id in &self.new {
            // Another call that writes the same name has one of its own.
            if let Some(i) = state.reserved.iter().position(|(r, _)| r == id) {
                state.reserved.swap_remove(i);
            }
        }
    }
}

/// The program's value for the property that a PROPSPEC names.
struct Written {
    /// Which of the PROPSPECs.
    spec: usize,
    value: Val,
    element: Option<Waiting>,
}

impl Sheet {
    /// Run `f` while no other call changes the set. A call from within the
    /// program's own stream or storage is refused.
    fn changing<R>(&self, f: impl FnOnce() -> Result<R, u32>) -> Result<R, u32> {
        self.busy.with(|()| f()).unwrap_or(Err(hr::STG_E_ACCESSDENIED))
    }

    fn writable(&self) -> Result<(), u32> {
        if self.mode & 3 == doc::STGM_READ { Err(hr::STG_E_ACCESSDENIED) } else { Ok(()) }
    }

    fn stream(&self) -> Shared<Kept<IStream>> {
        let state = self.state.read();
        state.stream.clone()
    }

    /// Write the set back if it has changed. By a call that is `changing`.
    fn save(&self) -> Result<(), u32> {
        let (stream, b) = {
            let state = self.state.read();
            if !state.dirty {
                return Ok(());
            }
            (state.stream.clone(), state.set.write(&HEAP, &System)?)
        };
        store(stream.ptr(), &b)?;
        let mut state = self.state.write();
        state.dirty = false;
        Ok(())
    }

    /// Change the open set by `f`; a failure leaves it as it was.
    fn change<R>(&self, f: impl FnOnce(&mut Section<ProcessHeap>) -> Result<R, u32>) -> Result<R, u32> {
        self.writable()?;
        self.changing(|| {
            let (mut set, at, stream) = {
                let state = self.state.read();
                (state.set.clone(), state.at, state.stream.clone())
            };
            let r = f(&mut set.sections[at])?;
            // What cannot be written is refused here, not at the release.
            let b = set.write(&HEAP, &System)?;
            if b.len() > MAX_SET {
                return Err(hr::STG_E_MEDIUMFULL);
            }
            let now = self.flags & UNBUFFERED != 0;
            if now {
                store(stream.ptr(), &b)?;
            }
            let mut state = self.state.write();
            (state.set, state.dirty) = (set, !now);
            Ok(r)
        })
    }

    /// The numbers of the properties `specs` names; a new name gets the next
    /// free one from `first` on. Two calls at once give two names two numbers
    /// (native run D6, 52162518846), and one name one.
    fn reserve(&self, specs: &[Spec], first: u32) -> Result<Reserved<'_>, u32> {
        let mut all = Reserved { sheet: self, ids: Vector::new_in(HEAP), new: Vector::new_in(HEAP) };
        for spec in specs {
            let id = match spec {
                Spec::Id(id) => *id,
                Spec::Name(name) => self.id_for(name, first, &mut all.new)?,
            };
            push(&mut all.ids, id)?;
        }
        Ok(all)
    }

    fn id_for(&self, name: &[u16], first: u32, new: &mut Vector<u32>) -> Result<u32, u32> {
        let own = base::copied(name)?;
        new.try_reserve(1).map_err(|_| hr::E_OUTOFMEMORY)?;
        let mut state = self.state.write();
        if let Some(id) = state.section().id_of(name) {
            return Ok(id);
        }
        good_name(name)?;
        let id = match state.id_of(name) {
            Some(id) => id,
            // From PID_ILLEGAL on there is no number: the value is passed
            // over, as one for that number is (run r2 finds nothing under the
            // name).
            None => match first_number(first)? {
                PID_ILLEGAL => return Ok(PID_ILLEGAL),
                first => state.free_id(first).ok_or(hr::STG_E_INVALIDPARAMETER)?,
            },
        };
        push(&mut state.reserved, (id, own))?;
        new.push(id);
        Ok(id)
    }

    /// Remove the element of a value that is no longer there.
    fn forget(&self, old: Val) {
        if let (Value::Element(_, _, name), Some(storage)) = (old, &self.storage)
            && let Ok(name) = Wide::of(&name)
        {
            // The value is gone whether this works or not.
            let _ = storage.ptr().destroy_element(name.ptr());
        }
    }
}

implement! {
    IPropertyStorage for Sheet {
        fn read_multiple(s: Uncounted, n: u32, spec: GuestPtr<PropSpec>, out: GuestPtr<PropVariant>) {
            if out.is_null() && n != 0 {
                return Err(hr::E_INVALIDARG);
            }
            let spec = specs(n, spec)?;
            GuestSlice::new(out, n as usize).fill(PropVariant::default());

            let s = s.shared();
            let mut some = false;
            for (i, p) in spec.iter().enumerate() {
                let found = {
                    let state = s.state.read();
                    let c = state.section();
                    let id = match p {
                        Spec::Id(id) => Some(*id),
                        Spec::Name(n) => c.id_of(n),
                    };
                    id.and_then(|id| value(c, id))
                };
                let Some(v) = found else { continue };
                let to = out.add(i);
                let r = match &s.storage {
                    Some(storage) => {
                        let mode = s.mode & 3 | doc::STGM_SHARE_EXCLUSIVE;
                        variant::give(&v, to, &Beside { storage, mode })
                    }
                    None => variant::give(&v, to, &NoElements),
                };
                if let Err(e) = r {
                    variant::FreePropVariantArray(i as u32, out);
                    return Err(e);
                }
                some = true;
            }
            if some || n == 0 { OK } else { FALSE }
        }

        fn write_multiple(
            s: Uncounted, n: u32, spec: GuestPtr<PropSpec>, vars: GuestPtr<PropVariant>, first: u32,
        ) {
            if vars.is_null() && n != 0 {
                return Err(hr::E_INVALIDARG);
            }
            s.writable()?;
            let spec = specs(n, spec)?;
            // What cannot have a number is refused before the values are looked
            // at.
            let ids = {
                let mut all = s.reserve(&spec, first)?;
                core::mem::replace(&mut all.ids, Vector::new_in(HEAP))
            };
            let mut written = Vector::new_in(HEAP);
            for (i, id) in ids.into_iter().enumerate() {
                if id == PID_ILLEGAL {
                    continue;
                }
                let later = Later(RefCell::new(None));
                let places: &dyn Elements = if s.storage.is_some() { &later } else { &NoElements };
                let value = variant::value_of(vars.add(i), places, 0)?;
                push(&mut written, Written { spec: i, value, element: later.0.into_inner() })?;
            }

            // The numbers first: a stream's element is named by it.
            let s = s.shared();
            let all = s.reserve(&spec, first)?;
            let making = s.storage.as_ref().map(Making::new);
            let mut old = Vector::new_in(HEAP);
            let write = || {
                for w in &mut written {
                    let id = all.ids[w.spec];
                    if let (Some(what), Value::Element(_, _, name), Some(making)) = (w.element, &mut w.value, &making) {
                        *name = keep(making, id, what)?;
                    }
                }
                s.change(|c| {
                    for Written { spec: i, value: v, .. } in written {
                        let id = all.ids[i];
                        if id == PID_ILLEGAL {
                            continue;
                        }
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
            old.into_iter().for_each(|o| s.forget(o));
            OK
        }

        fn delete_multiple(s: Uncounted, n: u32, spec: GuestPtr<PropSpec>) {
            let spec = specs(n, spec)?;
            let s = s.shared();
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
            old.into_iter().for_each(|o| s.forget(o));
            OK
        }

        fn read_property_names(s: Uncounted, n: u32, ids: GuestPtr<u32>, out: GuestPtr<GuestPtr<u16>>) {
            if n != 0 && (ids.is_null() || out.is_null()) {
                return Err(hr::E_INVALIDARG);
            }
            let (ids, out) = (GuestSlice::new(ids, n as usize), GuestSlice::new(out, n as usize));
            out.fill(GuestPtr::null());
            let mut some = false;
            for (i, id) in ids.iter().enumerate() {
                let name = {
                    let state = s.state.read();
                    state.section().name_of(id).map(task_text).transpose()
                };
                match name {
                    Ok(None) => continue,
                    Ok(Some(name)) => out.set(i, handed(name)),
                    Err(e) => {
                        for j in 0..i {
                            drop(taken(out.get(j)));
                            out.set(j, GuestPtr::null());
                        }
                        return Err(e);
                    }
                }
                some = true;
            }
            if some || n == 0 { OK } else { FALSE }
        }

        fn write_property_names(s: Uncounted, n: u32, ids: GuestPtr<u32>, from: GuestPtr<GuestPtr<u16>>) {
            if n != 0 && (ids.is_null() || from.is_null()) {
                return Err(hr::E_INVALIDARG);
            }
            let mut list = Vector::new_in(HEAP);
            let (ids, from) = (GuestSlice::new(ids, n as usize), GuestSlice::new(from, n as usize));
            for (id, p) in ids.iter().zip(from.iter()) {
                if p.is_null() || !is_usable(id) {
                    return Err(hr::STG_E_INVALIDPARAMETER);
                }
                let name = text(p)?;
                good_name(&name)?;
                push(&mut list, (id, name))?;
            }
            s.shared().change(|c| list.iter().try_for_each(|(id, name)| c.set_name(&HEAP, *id, name)))?;
            OK
        }

        fn delete_property_names(s: Uncounted, n: u32, ids: GuestPtr<u32>) {
            if n != 0 && ids.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            let mut list = Vector::new_in(HEAP);
            for id in GuestSlice::new(ids, n as usize).iter() {
                push(&mut list, id)?;
            }
            s.shared().change(|c| {
                // The dictionary's number stands for all of it.
                let all = list[..] == [PID_DICTIONARY];
                c.names.retain(|(id, _)| !all && !list.contains(id));
                Ok(())
            })?;
            OK
        }

        fn commit(s, flags: u32) {
            s.writable()?;
            s.changing(|| {
                s.save()?;
                check(s.stream().ptr().commit(flags))
            })?;
            if let Some(storage) = &s.storage {
                check(storage.ptr().commit(flags))?;
            }
            OK
        }

        fn revert(s) {
            let (Some(storage), true) = (&s.storage, s.mode & doc::STGM_TRANSACTED != 0) else {
                // Without a transaction there is nothing to undo.
                return OK;
            };
            let _old = s.changing(|| {
                check(storage.ptr().revert())?;
                // Reverting has ended the old stream.
                let stream = contents(storage.ptr(), s.mode & 3 | doc::STGM_SHARE_EXCLUSIVE)?;
                let (set, at) = load(stream.ptr(), &s.fmtid)?;
                let stream = Kept::new(stream)?;
                let mut state = s.state.write();
                (state.set, state.at, state.dirty) = (set, at, false);
                Ok(core::mem::replace(&mut state.stream, stream))
            })?;
            OK
        }

        fn enumerate(s: Uncounted, out: GuestPtr<GuestPtr<IEnumSTATPROPSTG>>) {
            if out.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            out.write(GuestPtr::null());
            let mut rows = Vector::new_in(HEAP);
            {
                let state = s.state.read();
                let c = state.section();
                for p in &c.properties {
                    let name = c.name_of(p.id).map(base::copied).transpose()?;
                    push(&mut rows, Row { id: p.id, vt: p.value.vt(), name })?;
                }
            }
            give(base::enumerate(rows), out)
        }

        fn set_times(
            s, created: GuestPtr<FileTime>, accessed: GuestPtr<FileTime>, modified: GuestPtr<FileTime>,
        ) {
            s.writable()?;
            // Streams have no times: a simple set keeps none (Learn: "if
            // supported by the underlying storage").
            if let Some(storage) = &s.storage {
                check(storage.ptr().set_element_times(GuestPtr::null(), created, accessed, modified))?;
            }
            OK
        }

        fn set_class(s: Uncounted, clsid: GuestPtr<Guid>) {
            if clsid.is_null() {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.writable()?;
            let mut c = clsid.read();
            let s = s.shared();
            s.changing(|| {
                let mut state = s.state.write();
                (state.set.clsid, state.dirty) = (c, true);
                Ok(())
            })?;
            if let Some(storage) = &s.storage {
                check(storage.ptr().set_class(GuestPtr::of(&mut c)))?;
            }
            OK
        }

        fn stat(s: Uncounted, out: GuestPtr<StatPropSetStg>) {
            if out.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let (clsid, os_version, codepage) = {
                let state = s.state.read();
                (state.set.clsid, state.set.os_version, state.section().codepage)
            };
            let mut st = StatStg::default();
            {
                let (s, to) = (s.shared(), GuestPtr::of(&mut st));
                check(match &s.storage {
                    Some(storage) => storage.ptr().stat(to, STATFLAG_NONAME),
                    None => s.stream().ptr().stat(to, STATFLAG_NONAME),
                })?;
            }
            let ansi = if codepage == CP_UNICODE { 0 } else { ANSI };
            out.write(StatPropSetStg {
                fmtid: abi::Guid::from_bytes(s.fmtid),
                clsid: abi::Guid::from_bytes(clsid),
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

#[derive(Debug)]
struct Row {
    id: u32,
    vt: u16,
    name: Option<Vector<u16>>,
}

impl Item for Row {
    type Enumerates = IEnumSTATPROPSTG;
    const BAD: u32 = hr::STG_E_INVALIDPARAMETER;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<StatPropStg, u32> {
        let name = self.name.as_deref().map(task_text).transpose()?;
        let name = name.map_or(GuestPtr::null(), handed::<u16>).arg();
        Ok(StatPropStg { name, propid: self.id, vt: self.vt, ..Default::default() })
    }
    fn undo(row: StatPropStg) {
        drop(taken::<u16>(GuestPtr::new(nt_types::wide(row.name))));
    }
}

/// One set in an enumeration of them.
#[derive(Clone, Copy, Debug)]
struct Listed(StatPropSetStg);

impl Item for Listed {
    type Enumerates = IEnumSTATPROPSETSTG;
    const BAD: u32 = hr::STG_E_INVALIDPARAMETER;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<StatPropSetStg, u32> {
        Ok(self.0)
    }
    fn undo(_set: StatPropSetStg) {}
}

// ------------------------------------------------------------ opening

fn contents(storage: GuestPtr<IStorage>, mode: u32) -> Result<Com<IStream>, u32> {
    open_stream(storage, &Wide::from_str(CONTENTS)?, mode)
}

/// The new stream of a nonsimple set in `storage`.
fn new_contents(storage: GuestPtr<IStorage>) -> Result<Com<IStream>, u32> {
    let name = Wide::from_str(CONTENTS)?;
    received(|out| storage.create_stream(name.ptr(), CHANGE | doc::STGM_CREATE, 0, 0, out))
}

fn load(stream: GuestPtr<IStream>, fmtid: &Guid) -> Result<(PropSet, usize), u32> {
    go_to(stream, 0)?;
    let set = Set::parse(&HEAP, &System, &read_rest(stream)?)?;
    let at = set.section(fmtid).ok_or(hr::STG_E_FILENOTFOUND)?;
    Ok((set, at))
}

/// Where a set is: its stream, and the storage around it if it is nonsimple.
struct Place {
    storage: Option<Com<IStorage>>,
    stream: Com<IStream>,
}

impl Place {
    fn simple(stream: Com<IStream>) -> Place {
        Place { storage: None, stream }
    }
}

/// How a set is opened.
#[derive(Clone, Copy)]
struct Way {
    fmtid: Guid,
    flags: u32,
    mode: u32,
}

/// The set number `at` of `set`, open.
fn sheet(way: Way, place: Place, set: PropSet, at: usize, dirty: bool) -> Result<Com<IPropertyStorage>, u32> {
    let Way { fmtid, flags, mode } = way;
    let state = State { set, at, stream: Kept::new(place.stream)?, dirty, reserved: Vector::new_in(HEAP) };
    let (state, busy) = (RwLock::new(state), Monitor::new(()));
    object(Sheet { fmtid, flags, mode, storage: place.storage, state, busy }).map(Shared::into_com)
}

/// Open the set in `place`.
fn opened(way: Way, place: Place) -> Result<Com<IPropertyStorage>, u32> {
    let (set, at) = load(place.stream.ptr(), &way.fmtid)?;
    let flags = way.flags | if set.sections[at].behavior == 1 { CASE_SENSITIVE } else { 0 };
    sheet(Way { flags, ..way }, place, set, at, false)
}

/// `dwOSVersion`: Win32, and the system's own version, whatever the program's
/// manifest makes of it (run r1).
fn os_version() -> u32 {
    let (mut major, mut minor, mut build) = (0u32, 0u32, 0u32);
    k::RtlGetNtVersionNumbers(GuestPtr::of(&mut major), GuestPtr::of(&mut minor), GuestPtr::of(&mut build));
    2 << 16 | (minor & 0xFF) << 8 | major & 0xFF
}

/// Make an empty set in `place`; `old` is what the stream has when the set
/// goes beside another.
fn made(way: Way, clsid: Guid, place: Place, old: Option<PropSet>) -> Result<Com<IPropertyStorage>, u32> {
    let Way { fmtid, flags, mode } = way;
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
    if let Some(storage) = &place.storage {
        let mut c = clsid;
        check(storage.ptr().set_class(GuestPtr::of(&mut c)))?;
    }
    // A transacted set is only there once it is committed.
    let dirty = mode & doc::STGM_TRANSACTED != 0;
    if !dirty {
        store(place.stream.ptr(), &set.write(&HEAP, &System)?)?;
    }
    sheet(way, place, set, at, dirty)
}

/// The class at `clsid`, NULL's `CLSID_NULL`.
fn class_at(clsid: GuestPtr<Guid>) -> Guid {
    if clsid.is_null() { Guid::default() } else { clsid.read() }
}

/// The name of the element that set `fmtid` is in.
fn name_of_set(fmtid: &Guid) -> Result<Wide, u32> {
    Wide::of(names::from_fmtid(fmtid).units())
}

/// `IPropertySetStorage::Create` in `storage`.
pub fn create(
    storage: GuestPtr<IStorage>,
    fmtid: GuestPtr<Guid>,
    clsid: GuestPtr<Guid>,
    flags: u32,
    mode: u32,
    out: GuestPtr<GuestPtr<IPropertyStorage>>,
) -> Answer {
    if out.is_null() {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    out.write(GuestPtr::null());
    if fmtid.is_null() {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    // A set is read to be written, and one that cannot be written cannot be
    // made (Learn; the error is run r1's).
    if mode & 3 != doc::STGM_READWRITE || mode & doc::STGM_DELETEONRELEASE != 0 {
        return Err(hr::STG_E_INVALIDFLAG);
    }
    let (fmtid, clsid) = (fmtid.read(), class_at(clsid));
    let parent = Com::of(storage).ok_or(hr::STG_E_INVALIDPOINTER)?;
    give(new_set(&parent, Way { fmtid, flags, mode }, clsid), out)
}

fn new_set(parent: &Com<IStorage>, way: Way, clsid: Guid) -> Result<Com<IPropertyStorage>, u32> {
    let Way { fmtid, flags, mode } = way;
    // That the set exists already comes before a flag nobody knows (run r1):
    // the flags are looked at when the element is there.
    let known = || if flags & !(NONSIMPLE | ANSI | CASE_SENSITIVE) != 0 { Err(hr::STG_E_INVALIDFLAG) } else { Ok(()) };
    let name = name_of_set(&fmtid)?;
    if flags & NONSIMPLE != 0 {
        if fmtid == FMTID_USER_DEFINED {
            return Err(hr::STG_E_INVALIDFLAG);
        }
        let making = Making::new(parent);
        let r = making.create_storage(&name, mode).and_then(|storage| {
            known()?;
            let stream = new_contents(storage.ptr())?;
            made(way, clsid, Place { storage: Some(storage), stream }, None)
        });
        return making.end(r);
    }
    // A simple set may be asked for as a transacted one (run r1); that it is
    // a direct one all the same, its stream having no transactions, is
    // inferred.
    let mode = mode & !doc::STGM_TRANSACTED;
    let way = Way { mode, ..way };
    if fmtid == FMTID_USER_DEFINED {
        // The second set of the document summary's stream.
        match open_stream(parent.ptr(), &name, mode & !doc::STGM_CREATE) {
            Err(hr::STG_E_FILENOTFOUND) => {}
            Err(e) => return Err(e),
            Ok(stream) => {
                let old = Set::parse(&HEAP, &System, &read_rest(stream.ptr())?)?;
                if old.section(&fmtid).is_some() && mode & doc::STGM_CREATE == 0 {
                    return Err(hr::STG_E_FILEALREADYEXISTS);
                }
                known()?;
                return made(way, clsid, Place::simple(stream), Some(old));
            }
        }
    }
    let making = Making::new(parent);
    let r = making.create_stream(&name, mode).and_then(|stream| {
        known()?;
        made(way, clsid, Place::simple(stream), None)
    });
    making.end(r)
}

/// `IPropertySetStorage::Open`.
pub fn open(
    storage: GuestPtr<IStorage>,
    fmtid: GuestPtr<Guid>,
    mode: u32,
    out: GuestPtr<GuestPtr<IPropertyStorage>>,
) -> Answer {
    if out.is_null() {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    out.write(GuestPtr::null());
    if fmtid.is_null() {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    if mode & 3 == doc::STGM_WRITE {
        // Not supported (Learn); the error is run r1's.
        return Err(hr::STG_E_ACCESSDENIED);
    }
    let fmtid = fmtid.read();
    let parent = Com::of(storage).ok_or(hr::STG_E_INVALIDPOINTER)?;
    give(open_set(&parent, fmtid, mode), out)
}

fn open_set(parent: &Com<IStorage>, fmtid: Guid, mode: u32) -> Result<Com<IPropertyStorage>, u32> {
    let name = name_of_set(&fmtid)?;
    // As in `new_set`.
    let direct = mode & !doc::STGM_TRANSACTED;
    match open_stream(parent.ptr(), &name, direct) {
        Err(hr::STG_E_FILENOTFOUND) => {}
        r => return opened(Way { fmtid, flags: 0, mode: direct }, Place::simple(r?)),
    }
    let null = GuestPtr::null();
    let storage: Com<IStorage> =
        received(|out| parent.ptr().open_storage(name.ptr(), null, mode, GuestPtr::null(), 0, out))?;
    let stream = contents(storage.ptr(), mode & 3 | doc::STGM_SHARE_EXCLUSIVE)?;
    opened(Way { fmtid, flags: NONSIMPLE, mode }, Place { storage: Some(storage), stream })
}

/// `IPropertySetStorage::Delete`.
pub fn delete(storage: GuestPtr<IStorage>, fmtid: GuestPtr<Guid>) -> Answer {
    if fmtid.is_null() {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let fmtid = fmtid.read();
    let name = name_of_set(&fmtid)?;
    if fmtid != FMTID_USER_DEFINED {
        return check(storage.destroy_element(name.ptr()));
    }
    let stream = open_stream(storage, &name, CHANGE)?;
    let (mut set, at) = load(stream.ptr(), &fmtid)?;
    set.sections.remove(at);
    store(stream.ptr(), &set.write(&HEAP, &System)?)?;
    OK
}

/// `IPropertySetStorage::Enum`: the elements whose names are a property
/// set's. The user-defined properties, which are no element, are not listed.
pub fn enumerate(storage: GuestPtr<IStorage>, out: GuestPtr<GuestPtr<IEnumSTATPROPSETSTG>>) -> Answer {
    if out.is_null() {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    out.write(GuestPtr::null());
    give(sets_in(storage).and_then(base::enumerate), out)
}

fn sets_in(storage: GuestPtr<IStorage>) -> Result<Vector<Listed>, u32> {
    let list = received(|out| storage.enum_elements(0, GuestPtr::null(), 0, out))?;
    let mut v = Vector::new_in(HEAP);
    while let Some(st) = list.ptr().next_one()? {
        let Some(name) = stat_name(&st) else { continue };
        let Ok(fmtid) = names::to_fmtid(&text(place(&name))?) else { continue };
        let storage = st.kind == 1;
        push(
            &mut v,
            Listed(StatPropSetStg {
                fmtid: abi::Guid::from_bytes(fmtid),
                clsid: st.clsid,
                flags: if storage { NONSIMPLE } else { 0 },
                mtime: st.mtime,
                ctime: st.ctime,
                atime: st.atime,
                os_version: os_version(),
            }),
        )?;
    }
    Ok(v)
}

// ------------------------------------------------------------ the functions

/// `IPropertySetStorage` over a program's `IStorage`.
struct Sets {
    storage: Com<IStorage>,
}

class! { Sets in ProcessHeap { IPropertySetStorage } }

implement! {
    IPropertySetStorage for Sets {
        fn create(
            s: Uncounted, fmtid: GuestPtr<Guid>, clsid: GuestPtr<Guid>, flags: u32, mode: u32,
            out: GuestPtr<GuestPtr<IPropertyStorage>>,
        ) {
            crate::propset::create(s.storage.ptr(), fmtid, clsid, flags, mode, out)
        }
        fn open(s: Uncounted, fmtid: GuestPtr<Guid>, mode: u32, out: GuestPtr<GuestPtr<IPropertyStorage>>) {
            crate::propset::open(s.storage.ptr(), fmtid, mode, out)
        }
        fn delete(s, fmtid: GuestPtr<Guid>) {
            crate::propset::delete(s.storage.ptr(), fmtid)
        }
        fn enumerate(s, out: GuestPtr<GuestPtr<IEnumSTATPROPSETSTG>>) {
            crate::propset::enumerate(s.storage.ptr(), out)
        }
    }
}

/// `HRESULT StgCreatePropSetStg(IStorage *pStorage, DWORD dwReserved,
/// IPropertySetStorage **ppPropSetStg)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreatePropSetStg(
    storage: GuestPtr<IStorage>,
    reserved: u32,
    out: GuestPtr<GuestPtr<IPropertySetStorage>>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    if reserved != 0 {
        return hr::E_INVALIDARG;
    }
    let Some(storage) = Com::of(storage) else { return hr::E_INVALIDARG };
    code(give(object(Sets { storage }).map(Shared::into_com), out))
}

/// What `StgCreatePropStg` and `StgOpenPropStg` are given: an object with
/// `IStorage` for a nonsimple set, or with `IStream`; and the set's identifier.
fn given<I: Identified>(unk: GuestPtr<IUnknown>, fmtid: GuestPtr<Guid>) -> Result<(Com<I>, Guid), u32> {
    let fmtid = fmtid.read();
    Ok((unk.query()?, fmtid))
}

/// Check the arguments of the two, and clear the out-parameter.
fn check_given(
    unk: GuestPtr<IUnknown>,
    fmtid: GuestPtr<Guid>,
    flags: u32,
    out: GuestPtr<GuestPtr<IPropertyStorage>>,
) -> Result<(), u32> {
    if out.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    out.write(GuestPtr::null());
    if unk.is_null() || fmtid.is_null() {
        return Err(hr::E_INVALIDARG);
    }
    if flags & !(NONSIMPLE | ANSI | UNBUFFERED | CASE_SENSITIVE) != 0 {
        return Err(hr::STG_E_INVALIDFLAG);
    }
    Ok(())
}

/// `HRESULT StgCreatePropStg(IUnknown *pUnk, REFFMTID fmtid, const CLSID
/// *pclsid, DWORD grfFlags, DWORD dwReserved, IPropertyStorage **ppPropStg)`.
/// Nobody looks at `dwReserved` (run r1 for `StgOpenPropStg`; inferred here).
#[unsafe(no_mangle)]
pub extern "system" fn StgCreatePropStg(
    unk: GuestPtr<IUnknown>,
    fmtid: GuestPtr<Guid>,
    clsid: GuestPtr<Guid>,
    flags: u32,
    _reserved: u32,
    out: GuestPtr<GuestPtr<IPropertyStorage>>,
) -> u32 {
    let make = || {
        check_given(unk, fmtid, flags, out)?;
        let clsid = class_at(clsid);
        let (place, fmtid) = if flags & NONSIMPLE == 0 {
            let (stream, fmtid) = given(unk, fmtid)?;
            (Place::simple(stream), fmtid)
        } else {
            let (storage, fmtid) = given::<IStorage>(unk, fmtid)?;
            let stream = new_contents(storage.ptr())?;
            (Place { storage: Some(storage), stream }, fmtid)
        };
        give(made(Way { fmtid, flags, mode: CHANGE }, clsid, place, None), out)
    };
    code(make())
}

/// `HRESULT StgOpenPropStg(IUnknown *pUnk, REFFMTID fmtid, DWORD grfFlags,
/// DWORD dwReserved, IPropertyStorage **ppPropStg)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenPropStg(
    unk: GuestPtr<IUnknown>,
    fmtid: GuestPtr<Guid>,
    flags: u32,
    _reserved: u32,
    out: GuestPtr<GuestPtr<IPropertyStorage>>,
) -> u32 {
    let open = || {
        check_given(unk, fmtid, flags, out)?;
        let (place, fmtid) = if flags & NONSIMPLE == 0 {
            let (stream, fmtid) = given(unk, fmtid)?;
            (Place::simple(stream), fmtid)
        } else {
            let (storage, fmtid) = given::<IStorage>(unk, fmtid)?;
            let stream = match contents(storage.ptr(), CHANGE) {
                Err(hr::STG_E_ACCESSDENIED) => contents(storage.ptr(), doc::STGM_READ | doc::STGM_SHARE_EXCLUSIVE),
                r => r,
            }?;
            (Place { storage: Some(storage), stream }, fmtid)
        };
        give(opened(Way { fmtid, flags, mode: CHANGE }, place), out)
    };
    code(open())
}

/// `HRESULT FmtIdToPropStgName(const FMTID *pfmtid, LPOLESTR oszName)`
#[unsafe(no_mangle)]
pub extern "system" fn FmtIdToPropStgName(fmtid: GuestPtr<Guid>, name: GuestPtr<u16>) -> u32 {
    if fmtid.is_null() || name.is_null() {
        return hr::E_INVALIDARG;
    }
    let n = names::from_fmtid(&fmtid.read());
    GuestSlice::new(name, n.units().len()).copy_from(n.units());
    name.add(n.units().len()).write(0);
    hr::S_OK
}

/// `HRESULT PropStgNameToFmtId(const LPOLESTR oszName, FMTID *pfmtid)`
#[unsafe(no_mangle)]
pub extern "system" fn PropStgNameToFmtId(name: GuestPtr<u16>, fmtid: GuestPtr<Guid>) -> u32 {
    if fmtid.is_null() {
        return hr::E_INVALIDARG;
    }
    if name.is_null() {
        return hr::STG_E_INVALIDNAME;
    }
    // What is no set's name is no error (run r1); that it gives the zero
    // identifier is inferred.
    let f = match text(name) {
        Ok(n) => names::to_fmtid(&n).unwrap_or_default(),
        Err(e) => return e,
    };
    fmtid.write(f);
    hr::S_OK
}
