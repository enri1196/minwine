//! `IStorage` and `IStream` over compound files, and the functions that
//! make and open them (D1318, D1482). What may be opened how, transactions and
//! the file format are `ole_core`'s; this is the interfaces.
//!
//! Under a storage can be the program's own `ILockBytes`, so what looks into
//! the document can call the program. A method reads the program's arguments
//! and looks at its buffers by the caller's reference alone; it takes one of
//! its own before the document does anything with its bytes. So a bad pointer
//! crashes with nothing held, and the object outlives what the program does.

use core::sync::atomic::{AtomicU64, Ordering};

use com::hr;
use guest_common::com::{
    Com, Guid, IEnumSTATSTG, ILockBytes, IPropertySetStorage, IPropertyStorage, IRootStorage, ISequentialStream,
    IStorage, IStream, IUnknown, Identified, iid, received, stream_seek,
};
use guest_common::object::{self, Answer, Class, FALSE, Implements, Item, OK, Shared, Table, check, code, create};
use guest_common::{class, implement};
use nt_types::Ptr;
use nt_types::abi::{self, FileTime, SecurityDescriptor, StatStg, StgOptions};
use ole_core::Bytes;
use ole_core::cfb::{self, Kind, Make};
use ole_core::doc::{self, Doc, ROOT, Stat};
use ole_core::names::Name;

use crate::base::{
    self, HEAP, Vector, Wide, file_time, give, handed, parts, place, probe, push, task_text, text, touch, touch_units,
};
use crate::imports::ProcessHeap;
use crate::propset;
use crate::ptr::{GuestPtr, GuestSlice, Monitor, read_bytes_into, start_of};
use crate::source::{self, Disk, How, Others, Program, Source, stat_name};

const STGTY_STORAGE: u32 = 1;
const STGTY_STREAM: u32 = 2;
const STATFLAG_NONAME: u32 = 1;
const STGMOVE_COPY: u32 = 1;

/// The mode a copy opens an element of the destination with.
const COPY_MODE: u32 = doc::STGM_READWRITE | doc::STGM_SHARE_EXCLUSIVE;

type Core = Doc<Source, ProcessHeap>;

/// An open compound file.
#[derive(Debug)]
pub struct Document {
    doc: Monitor<Core>,
    /// `STGM_SIMPLE`: only streams, one after the other.
    simple: bool,
}

class! { Document in ProcessHeap { IUnknown } }

/// An open storage or stream: the document's until the last interface on it
/// is released.
#[derive(Debug)]
pub struct Element {
    file: Shared<Document>,
    id: usize,
}

class! { Element in ProcessHeap { IUnknown }
    fn end(&self) {
        // A failure here has nobody to tell (Learn, `IStorage::Commit`).
        let _ = self.file.doc.with(|d| d.release(self.id));
    }
}

impl Element {
    /// Run `f` on the document and this element's number. A call from
    /// within the program's own `ILockBytes` is refused.
    fn with<R>(&self, f: impl FnOnce(&mut Core, usize) -> Result<R, u32>) -> Result<R, u32> {
        self.file.doc.with(|d| f(d, self.id)).unwrap_or(Err(hr::STG_E_ACCESSDENIED))
    }

    fn check(&self) -> Result<(), u32> {
        self.with(|d, id| d.check(id))
    }

    fn another(&self, id: usize) -> Result<Shared<Element>, u32> {
        create(Element { file: self.file.clone(), id }).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)
    }

    fn is_of(&self, file: &Shared<Document>) -> bool {
        self.file.as_ptr::<IUnknown>() == file.as_ptr::<IUnknown>()
    }
}

/// The time at `p`; `None` for NULL.
fn time_at(p: GuestPtr<FileTime>) -> Option<u64> {
    (!p.is_null()).then(|| {
        let t = p.read();
        u64::from(t.high_date_time) << 32 | u64::from(t.low_date_time)
    })
}

/// The program's `STATSTG` for `st`; its name is the program's to free.
fn stat_stg(st: &Stat, name: Option<&[u16]>) -> Result<StatStg, u32> {
    let m = &st.meta;
    let name = name.map(task_text).transpose().map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    Ok(StatStg {
        name: name.map_or(GuestPtr::null(), handed::<u16>).arg(),
        kind: if m.kind == Kind::Stream { STGTY_STREAM } else { STGTY_STORAGE },
        size: st.size,
        mtime: file_time(m.mtime),
        ctime: file_time(m.ctime),
        mode: st.mode,
        clsid: abi::Guid::from_bytes(m.clsid),
        state_bits: m.state,
        ..Default::default()
    })
}

fn check_stat(out: GuestPtr<StatStg>, flag: u32) -> Result<(), u32> {
    if out.is_null() {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    if flag > STATFLAG_NONAME {
        return Err(hr::STG_E_INVALIDFLAG);
    }
    // A crash at the end would keep the name's block.
    out.probe_write();
    Ok(())
}

// ------------------------------------------------------------ IStream

struct Stream {
    el: Shared<Element>,
    /// The position. Two calls never have the same part of the stream (native
    /// run D6, 52162518846): a read passes over what it read only if nobody
    /// else has, and a write takes its place before it writes.
    at: AtomicU64,
}

class! { Stream in ProcessHeap { IStream } }

impl Stream {
    fn at(&self) -> u64 {
        self.at.load(Ordering::Acquire)
    }

    /// Go from `from` to `to`; false when another call has moved on since.
    fn pass(&self, from: u64, to: u64) -> bool {
        self.at.compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire).is_ok()
    }

    /// The next `n` bytes, for this call alone: where they begin.
    fn claim(&self, n: u64) -> Result<u64, u32> {
        self.at
            .try_update(Ordering::AcqRel, Ordering::Acquire, |at| at.checked_add(n))
            .map_err(|_| hr::STG_E_MEDIUMFULL)
    }
}

fn new_stream(el: Shared<Element>, at: u64) -> Result<Com<IStream>, u32> {
    let s = create(Stream { el, at: AtomicU64::new(at) }).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    Ok(s.into_com())
}

implement! {
    IStream for Stream {
        ISequentialStream {
            fn read_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>) {
                if !read.is_null() {
                    read.write(0);
                }
                if data.is_null() {
                    return Err(hr::STG_E_INVALIDPOINTER);
                }
                // The sizes are known without a look at the file.
                let left = s.el.with(|d, id| d.size(id))?.saturating_sub(s.at());
                probe(GuestSlice::new(data, left.min(len.into()) as usize));

                let done = {
                    let s = s.shared();
                    loop {
                        let from = s.at();
                        let done = parts(len.into(), |done, part| {
                            let n = s.el.with(|d, id| d.read(id, from.saturating_add(done), part))?;
                            GuestSlice::new(data.add(done as usize), n).copy_from(&part[..n]);
                            Ok(n)
                        })?;
                        // Another call can have read or written these
                        // meanwhile: then this one's are the next ones.
                        if s.pass(from, from.saturating_add(done)) {
                            break done;
                        }
                    }
                };
                if !read.is_null() {
                    read.write(done as u32);
                }
                OK
            }
            fn write_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, written: GuestPtr<u32>) {
                if !written.is_null() {
                    written.write(0);
                }
                if data.is_null() {
                    return Err(hr::STG_E_INVALIDPOINTER);
                }
                touch(GuestSlice::new(data, len as usize));

                let mut done = 0;
                let answer = {
                    let s = s.shared();
                    // The empty write too says whether the stream may be written.
                    s.el.with(|d, id| d.write(id, s.at(), &[]))?;
                    let from = s.claim(len.into())?;
                    let answer = parts(len.into(), |at, part| {
                        read_bytes_into(data.add(at as usize), part);
                        s.el.with(|d, id| d.write(id, from + at, part))?;
                        done = at + part.len() as u64;
                        Ok(part.len())
                    });
                    if done < len.into() {
                        s.pass(from + u64::from(len), from + done);
                    }
                    answer
                };
                if !written.is_null() {
                    written.write(done as u32);
                }
                answer?;
                OK
            }
        }
        IStream {
            fn seek(s: Uncounted, distance: i64, origin: u32, to: GuestPtr<u64>) {
                let size = match origin {
                    stream_seek::SET | stream_seek::CUR => 0,
                    stream_seek::END => s.el.with(|d, id| d.size(id))?,
                    _ => return Err(hr::STG_E_INVALIDFUNCTION),
                };
                s.el.check()?;
                let mut new = 0;
                let moved = s.at.try_update(Ordering::AcqRel, Ordering::Acquire, |at| {
                    new = match origin {
                        // From the start the distance is unsigned, else
                        // signed (Learn).
                        stream_seek::SET => distance as u64,
                        stream_seek::CUR => at.checked_add_signed(distance)?,
                        _ => size.checked_add_signed(distance)?,
                    };
                    Some(new)
                });
                moved.map_err(|_| hr::STG_E_INVALIDFUNCTION)?;
                if !to.is_null() {
                    to.write(new);
                }
                OK
            }
            fn set_size(s, size: u64) {
                s.el.with(|d, id| d.set_size(id, size))?;
                OK
            }
            /// As if the bytes were read into memory and then written (Learn),
            /// so `to` can be this stream: what is written comes after what is
            /// read then.
            fn copy_to(s: Uncounted, to: GuestPtr<IStream>, len: u64, read: GuestPtr<u64>, written: GuestPtr<u64>) {
                if to.is_null() {
                    return Err(hr::STG_E_INVALIDPOINTER);
                }
                for out in [read, written] {
                    if !out.is_null() {
                        out.probe_write();
                    }
                }
                let (done, put) = {
                    let s = s.shared();
                    // Whether the stream may be read, also at its end.
                    s.el.with(|d, id| if len == 0 { d.check(id) } else { d.read(id, 0, &mut []).map(|_| ()) })?;
                    let (mut from, mut room);
                    loop {
                        from = s.at();
                        room = s.el.with(|d, id| d.size(id))?.saturating_sub(from).min(len);
                        if s.pass(from, from + room) {
                            break;
                        }
                    }
                    let (mut done, mut put) = (0, 0);
                    let copied = parts(room, |at, part| {
                        let n = s.el.with(|d, id| d.read(id, from + at, part))?;
                        put += write_all(to.base(), &part[..n])?;
                        done = at + n as u64;
                        Ok(n)
                    });
                    if done < room {
                        s.pass(from + room, from + done);
                    }
                    (copied?, put)
                };
                for (out, n) in [(read, done), (written, put)] {
                    if !out.is_null() {
                        out.write(n);
                    }
                }
                OK
            }
            fn commit(s, flags: u32) {
                s.el.with(|d, id| d.commit(id, flags))?;
                OK
            }
            fn revert(s) {
                s.el.with(|d, id| d.revert(id))?;
                OK
            }
            fn lock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
                Err(hr::STG_E_INVALIDFUNCTION)
            }
            fn unlock_region(s: Uncounted, _at: u64, _len: u64, _kind: u32) {
                Err(hr::STG_E_INVALIDFUNCTION)
            }
            fn stat(s: Uncounted, out: GuestPtr<StatStg>, flag: u32) {
                check_stat(out, flag)?;
                let st = s.el.with(|d, id| d.stat(id))?;
                out.write(stat_stg(&st, (flag == 0).then_some(st.meta.name.units()))?);
                OK
            }
            fn clone(s: Uncounted, out: GuestPtr<GuestPtr<IStream>>) {
                cleared(out)?;
                s.el.check()?;
                give(new_stream(s.el.clone(), s.at()), out)
            }
        }
    }
}

/// `to->Write(data)`, all of it.
pub fn write_all(to: GuestPtr<ISequentialStream>, data: &[u8]) -> Result<u64, u32> {
    let mut put = 0u32;
    if data.is_empty() {
        return Ok(0);
    }
    check(to.write_bytes(start_of(data), data.len() as u32, GuestPtr::of(&mut put)))?;
    if (put as usize) < data.len() { Err(hr::STG_E_MEDIUMFULL) } else { Ok(data.len() as u64) }
}

// ------------------------------------------------------------ IEnumSTATSTG

/// What an enumerator gives of an element.
#[derive(Clone, Copy, Debug)]
struct Entry(Stat);

impl Item for Entry {
    type Enumerates = IEnumSTATSTG;
    const BAD: u32 = hr::STG_E_INVALIDPARAMETER;
    type Heap = ProcessHeap;
    fn give(&self) -> Result<StatStg, u32> {
        stat_stg(&self.0, Some(self.0.meta.name.units()))
    }
    fn undo(st: StatStg) {
        drop(stat_name(&st));
    }
}

// ------------------------------------------------------------ IStorage

struct Storage {
    el: Shared<Element>,
}

/// Its interfaces depend on the file, so that `class!` cannot list them.
impl Class for Storage {
    type Heads = [Ptr; 3];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 3] {
        [
            <Storage as Table<IStorage>>::vtable(),
            <Storage as Table<IPropertySetStorage>>::vtable(),
            <Storage as Table<IRootStorage>>::vtable(),
        ]
    }
    fn find(&self, iid: &Guid) -> Option<usize> {
        if IStorage::is(iid) {
            return Some(<Storage as Implements<IStorage>>::PLACE);
        }
        // Not over a simple-mode file (Learn, `StgCreateStorageEx`).
        if IPropertySetStorage::is(iid) && !self.el.file.simple {
            return Some(<Storage as Implements<IPropertySetStorage>>::PLACE);
        }
        let in_file = || self.el.id == ROOT && self.el.with(|d, _| Ok(d.bytes().is_file())) == Ok(true);
        (IRootStorage::is(iid) && in_file()).then_some(<Storage as Implements<IRootStorage>>::PLACE)
    }
}

impl Implements<IStorage> for Storage {
    const PLACE: usize = 0;
}
impl Implements<IPropertySetStorage> for Storage {
    const PLACE: usize = 1;
}
impl Implements<IRootStorage> for Storage {
    const PLACE: usize = 2;
}

fn new_storage(el: Shared<Element>) -> Result<Shared<Storage>, u32> {
    create(Storage { el }).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)
}

/// One unit more than a name has is enough to refuse it.
const LONG_NAME: usize = ole_core::names::MAX_NAME + 1;

/// A bad name faults here (`base::touch_units`).
fn touch_name(p: GuestPtr<u16>) {
    if !p.is_null() {
        touch_units(p, LONG_NAME);
    }
}

/// The element's name at `p`: NULL is `STG_E_INVALIDNAME`.
fn name_at(p: GuestPtr<u16>) -> Result<Vector<u16>, u32> {
    if p.is_null() {
        return Err(hr::STG_E_INVALIDNAME);
    }
    touch_name(p);
    let mut v = Vector::new_in(HEAP);
    for c in GuestSlice::new(p, LONG_NAME).iter().take_while(|&c| c != 0) {
        push(&mut v, c)?;
    }
    Ok(v)
}

/// Check the out-parameter and clear it.
fn cleared<I>(out: GuestPtr<GuestPtr<I>>) -> Result<(), u32> {
    if out.is_null() {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    out.write(GuestPtr::null());
    Ok(())
}

/// An `SNB`: pointers to names, with a NULL at the end.
type NameList = GuestPtr<GuestPtr<u16>>;

/// The names in the list, up to its NULL.
fn listed(names: NameList) -> impl Iterator<Item = GuestPtr<u16>> {
    let there = if names.is_null() { 0 } else { usize::MAX };
    (0..there).map(move |i| names.add(i).read()).take_while(|p| !p.is_null())
}

fn excluded(names: NameList) -> Result<Vector<Name>, u32> {
    listed(names).for_each(touch_name);
    let mut v = Vector::new_in(HEAP);
    for name in listed(names) {
        // What is no name excludes nothing.
        if let Some(n) = Name::raw(&name_at(name)?) {
            push(&mut v, n)?;
        }
    }
    Ok(v)
}

impl Storage {
    /// What a file opened with `STGM_SIMPLE` does not do.
    fn full(&self) -> Result<(), u32> {
        if self.el.file.simple { Err(hr::STG_E_INVALIDFUNCTION) } else { Ok(()) }
    }

    fn make(&self, name: &[u16], mode: u32, kind: Kind) -> Result<(Shared<Element>, bool), u32> {
        let (id, converted) = self.el.with(|d, i| d.create(i, name, mode, kind, base::now()))?;
        Ok((self.el.another(id)?, converted))
    }

    fn open(&self, name: &[u16], mode: u32, kind: Kind) -> Result<Shared<Element>, u32> {
        let id = self.el.with(|d, i| d.open(i, name, mode, kind))?;
        self.el.another(id)
    }
}

implement! {
    IStorage for Storage {
        fn create_stream(
            s: Uncounted, name: GuestPtr<u16>, mode: u32, r1: u32, r2: u32, out: GuestPtr<GuestPtr<IStream>>,
        ) {
            cleared(out)?;
            if r1 != 0 || r2 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            // A simple-mode file is new: there is nothing to replace (run r1).
            if s.el.file.simple && mode & doc::STGM_CREATE != 0 {
                return Err(hr::STG_E_INVALIDFLAG);
            }
            let name = name_at(name)?;
            let (el, _) = s.shared().make(&name, mode, Kind::Stream)?;
            give(new_stream(el, 0), out)
        }
        fn open_stream(
            s: Uncounted, name: GuestPtr<u16>, r1: GuestPtr<u8>, mode: u32, r2: u32, out: GuestPtr<GuestPtr<IStream>>,
        ) {
            cleared(out)?;
            if !r1.is_null() || r2 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            let name = name_at(name)?;
            give(s.shared().open(&name, mode, Kind::Stream).and_then(|el| new_stream(el, 0)), out)
        }
        fn create_storage(
            s: Uncounted, name: GuestPtr<u16>, mode: u32, r1: u32, r2: u32, out: GuestPtr<GuestPtr<IStorage>>,
        ) {
            cleared(out)?;
            if r1 != 0 || r2 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            let name = name_at(name)?;
            let (el, converted) = s.shared().make(&name, mode, Kind::Storage)?;
            give(new_storage(el).map(Shared::into_com), out)?;
            Ok(if converted { hr::STG_S_CONVERTED } else { 0 })
        }
        fn open_storage(
            s: Uncounted, name: GuestPtr<u16>, priority: GuestPtr<IStorage>, mode: u32, exclude: NameList, r1: u32,
            out: GuestPtr<GuestPtr<IStorage>>,
        ) {
            cleared(out)?;
            if !priority.is_null() || !exclude.is_null() || r1 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            let name = name_at(name)?;
            let made = s.shared().open(&name, mode, Kind::Storage).and_then(new_storage);
            give(made.map(Shared::into_com), out)
        }
        fn copy_to(
            s: Uncounted, count: u32, exclude_iids: GuestPtr<Guid>, exclude: NameList, to: GuestPtr<IStorage>,
        ) {
            if to.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            s.full()?;
            let mut what = What::ALL;
            let iids = GuestSlice::new(exclude_iids, if exclude_iids.is_null() { 0 } else { count as usize });
            for iid in iids.iter() {
                match iid {
                    iid::IID_ISTORAGE => what.storages = false,
                    iid::IID_ISTREAM => what.streams = false,
                    _ => {}
                }
            }
            let exclude = excluded(if what.storages { exclude } else { GuestPtr::null() })?;
            s.el.check()?;
            if let Some(other) = Shared::<Storage>::of_ptr(to)
                && other.el.is_of(&s.el.file)
            {
                // Not into a part of itself, without the storages neither
                // (native run r2).
                let id = other.el.id;
                if s.el.with(|d, i| Ok(id == i || d.is_within(id, i)))? {
                    return Err(hr::STG_E_ACCESSDENIED);
                }
            }
            let s = s.shared();
            copy_storage(&s.el, Com::of(to).ok_or(hr::STG_E_INVALIDPOINTER)?, what, &exclude)?;
            OK
        }
        fn move_element_to(
            s: Uncounted, name: GuestPtr<u16>, to: GuestPtr<IStorage>, new_name: GuestPtr<u16>, flags: u32,
        ) {
            if to.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            if flags > STGMOVE_COPY {
                return Err(hr::STG_E_INVALIDFLAG);
            }
            s.full()?;
            touch_name(new_name);
            let (from, new) = (name_at(name)?, name_at(new_name)?);
            let (old, new) = (Name::new(&from)?, Name::new(&new)?);
            let s = s.shared();
            if old == new && to.is_same_object(s.as_ptr::<IStorage>()) {
                return Err(hr::STG_E_ACCESSDENIED);
            }
            let id = s.el.with(|d, i| {
                if d.is_element_open(i, &old)? { Err(hr::STG_E_ACCESSDENIED) } else { d.peek(i, &old) }
            })?;
            let el = s.el.another(id)?;
            let st = s.el.with(|d, _| d.stat(id))?;
            let named = Wide::of(new.units())?;
            // It is new, or this fails.
            let r = if st.meta.kind == Kind::Stream {
                let made = received(|out| to.create_stream(named.ptr(), COPY_MODE, 0, 0, out))?;
                copy_stream(&el, &made)
            } else {
                let made = received(|out| to.create_storage(named.ptr(), COPY_MODE, 0, 0, out))?;
                copy_storage(&el, made, What::ALL, &[])
            };
            drop(el);
            if let Err(e) = r {
                // Half a copy is of no use to anybody.
                let _ = to.destroy_element(named.ptr());
                return Err(e);
            }
            if flags & STGMOVE_COPY == 0 {
                s.el.with(|d, i| d.destroy(i, old.units(), base::now()))?;
            }
            OK
        }
        fn commit(s, flags: u32) {
            s.el.with(|d, i| d.commit(i, flags))?;
            OK
        }
        fn revert(s) {
            s.full()?;
            s.el.with(|d, i| d.revert(i))?;
            OK
        }
        fn enum_elements(s: Uncounted, r1: u32, r2: GuestPtr<u8>, r3: u32, out: GuestPtr<GuestPtr<IEnumSTATSTG>>) {
            cleared(out)?;
            if r1 != 0 || !r2.is_null() || r3 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            let all = entries(&s.shared().el)?;
            give(base::enumerate(all), out)
        }
        fn destroy_element(s: Uncounted, name: GuestPtr<u16>) {
            s.full()?;
            let name = name_at(name)?;
            s.shared().el.with(|d, i| d.destroy(i, &name, base::now()))?;
            OK
        }
        fn rename_element(s: Uncounted, name: GuestPtr<u16>, new_name: GuestPtr<u16>) {
            s.full()?;
            touch_name(new_name);
            let (old, new) = (name_at(name)?, name_at(new_name)?);
            s.shared().el.with(|d, i| d.rename(i, &old, &new, base::now()))?;
            OK
        }
        fn set_element_times(
            s: Uncounted, name: GuestPtr<u16>, created: GuestPtr<FileTime>, accessed: GuestPtr<FileTime>,
            modified: GuestPtr<FileTime>,
        ) {
            let (c, a, m) = (time_at(created), time_at(accessed), time_at(modified));
            if !name.is_null() {
                s.full()?;
                let name = name_at(name)?;
                s.shared().el.with(|d, i| d.set_times(i, Some(&name), c, m))?;
                return OK;
            }
            s.shared().el.with(|d, i| {
                d.set_times(i, None, c, m)?;
                // The root's times are its file's.
                if i == ROOT { d.bytes().set_times([c, a, m]) } else { Ok(()) }
            })?;
            OK
        }
        fn set_class(s: Uncounted, clsid: GuestPtr<Guid>) {
            if clsid.is_null() {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let clsid = clsid.read();
            s.shared().el.with(|d, i| d.set_class(i, clsid))?;
            OK
        }
        fn set_state_bits(s, bits: u32, mask: u32) {
            s.full()?;
            s.el.with(|d, i| d.set_state(i, bits, mask))?;
            OK
        }
        fn stat(s: Uncounted, out: GuestPtr<StatStg>, flag: u32) {
            check_stat(out, flag)?;
            let (st, root, times) = s.shared().el.with(|d, i| {
                let st = d.stat(i)?;
                if i != ROOT {
                    return Ok((st, None, None));
                }
                let b = d.bytes();
                Ok((st, Some(if flag == 0 { b.name()? } else { None }), b.times()))
            })?;
            let name = match &root {
                Some(n) => n.as_deref(),
                None => (flag == 0).then_some(st.meta.name.units()),
            };
            let mut st = stat_stg(&st, name)?;
            if let Some([c, a, m]) = times {
                (st.ctime, st.atime, st.mtime) = (file_time(c), file_time(a), file_time(m));
            }
            out.write(st);
            OK
        }
    }
}

implement! {
    IRootStorage for Storage {
        fn switch_to_file(s: Uncounted, file: GuestPtr<u16>) {
            let mode = s.el.with(|d, i| d.mode(i))?;
            let (name, disposition) = if file.is_null() {
                // A temporary file with a name of its own (Learn).
                (source::temporary()?, source::OPEN_EXISTING)
            } else {
                (text(file)?, source::CREATE_NEW)
            };
            let s = s.shared();
            let access = source::GENERIC_READ | source::GENERIC_WRITE;
            let (share, others) = sharing(mode);
            let how = How { others, access, share, disposition, delete: false, unbuffered: false };
            let disk = Disk::open(&name, how)?;
            let path = base::copied(&disk.path)?;
            s.el.with(|d, _| d.switch_to(Source::Disk(disk))).inspect_err(|_| source::remove(&path))?;
            OK
        }
    }
}

implement! {
    IPropertySetStorage for Storage {
        fn create(
            s: Uncounted, fmtid: GuestPtr<Guid>, clsid: GuestPtr<Guid>, flags: u32, mode: u32,
            out: GuestPtr<GuestPtr<IPropertyStorage>>,
        ) {
            propset::create(s.as_ptr(), fmtid, clsid, flags, mode, out)
        }
        fn open(s: Uncounted, fmtid: GuestPtr<Guid>, mode: u32, out: GuestPtr<GuestPtr<IPropertyStorage>>) {
            propset::open(s.as_ptr(), fmtid, mode, out)
        }
        fn delete(s: Uncounted, fmtid: GuestPtr<Guid>) {
            propset::delete(s.as_ptr(), fmtid)
        }
        fn enumerate(s: Uncounted, out: GuestPtr<GuestPtr<guest_common::com::IEnumSTATPROPSETSTG>>) {
            propset::enumerate(s.as_ptr(), out)
        }
    }
}

// ------------------------------------------------------------ copies

#[derive(Clone, Copy, Debug)]
struct What {
    storages: bool,
    streams: bool,
}

impl What {
    const ALL: What = What { storages: true, streams: true };
}

/// What storage `el` holds now: all of one moment.
fn entries(el: &Element) -> Result<Vector<Entry>, u32> {
    el.with(|d, i| {
        let mut v = Vector::new_in(HEAP);
        while let Some(st) = d.nth(i, v.len())? {
            push(&mut v, Entry(st)).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        }
        Ok(v)
    })
}

/// All of stream `el` into the stream `to`.
fn copy_stream(el: &Element, to: &Com<IStream>) -> Result<(), u32> {
    parts(u64::MAX, |at, part| {
        let n = el.with(|d, i| d.read(i, at, part))?;
        write_all(to.ptr().base(), &part[..n])?;
        Ok(n)
    })?;
    Ok(())
}

/// A storage being copied. Its destination stays open until all below it is
/// copied: closing it would revert what was made there.
struct Copying {
    from: Shared<Element>,
    to: Com<IStorage>,
    left: Vector<Entry>,
}

impl Copying {
    fn new(from: Shared<Element>, to: Com<IStorage>) -> Result<Self, u32> {
        let st = from.with(|d, i| d.stat(i))?;
        let mut clsid = st.meta.clsid;
        check(to.ptr().set_class(GuestPtr::of(&mut clsid)))?;
        check(to.ptr().set_state_bits(st.meta.state, u32::MAX))?;
        let mut left = entries(&from)?;
        left.reverse();
        Ok(Copying { from, to, left })
    }
}

/// The contents of storage `el` into `to`, through its public methods
/// (Learn, `IStorage::CopyTo`); `exclude` names elements of `el` itself.
/// What is in progress is on the heap: a damaged file may nest deeply.
fn copy_storage(el: &Shared<Element>, to: Com<IStorage>, what: What, exclude: &[Name]) -> Result<(), u32> {
    let mut open = Vector::new_in(HEAP);
    push(&mut open, Copying::new(el.clone(), to)?)?;
    while let Some(c) = open.last_mut() {
        let Some(Entry(e)) = c.left.pop() else {
            open.pop();
            continue;
        };
        let (name, to) = (e.meta.name, c.to.ptr());
        let stream = e.meta.kind == Kind::Stream;
        let child = c.from.another(c.from.with(|d, i| d.peek(i, &name))?)?;
        let top = open.len() == 1;
        if !(if stream { what.streams } else { what.storages }) || top && exclude.contains(&name) {
            continue;
        }
        let named = Wide::of(name.units())?;
        if stream {
            let mode = COPY_MODE | doc::STGM_CREATE;
            let made = received(|out| to.create_stream(named.ptr(), mode, 0, 0, out))?;
            copy_stream(&child, &made)?;
            continue;
        }
        // An old storage of the name keeps what it has.
        let made = match received(|out| to.create_storage(named.ptr(), COPY_MODE, 0, 0, out)) {
            Err(hr::STG_E_FILEALREADYEXISTS) => {
                received(|out| to.open_storage(named.ptr(), GuestPtr::null(), COPY_MODE, GuestPtr::null(), 0, out))
            }
            other => other,
        }?;
        push(&mut open, Copying::new(child, made)?)?;
    }
    Ok(())
}

// ------------------------------------------------------------ files

fn grown(e: u32) -> u32 {
    if e == hr::E_OUTOFMEMORY { hr::STG_E_INSUFFICIENTMEMORY } else { e }
}

/// The root storage of the compound file `file`.
fn root(file: cfb::File<Source, ProcessHeap>, mode: u32) -> Result<Shared<Storage>, u32> {
    let doc = Monitor::new(Doc::new(file, HEAP, mode)?);
    let file = create(Document { doc, simple: mode & doc::STGM_SIMPLE != 0 }).map_err(grown)?;
    new_storage(create(Element { file, id: ROOT }).map_err(grown)?)
}

/// The root storage of a new compound file in `source`, in place of what is
/// there, or around it for `STGM_CONVERT`.
///
/// Direct: the file is there at once. Transacted: what is not `new` is not
/// altered before the first commit; what is gets a valid, empty storage, so
/// that a release without a commit leaves one.
fn root_of_new(source: Source, mode: u32, new: bool, big: bool) -> Result<Com<IStorage>, u32> {
    let transacted = mode & doc::STGM_TRANSACTED != 0;
    let convert = !new && mode & doc::STGM_CONVERT != 0;
    let save = new || !transacted;
    let copy = transacted && (is_shared(mode) || convert);
    let file = cfb::File::make(source, HEAP, Make { big, copy, convert, save, now: base::now() })?;
    root(file, mode).map(Shared::into_com)
}

/// The sharing a mode asks for: as `CreateFile`'s, which never denies
/// reading (run r1), and the other storages'. A transacted mode without any
/// is `STGM_SHARE_DENY_NONE` (Learn, `StgOpenStorage`).
fn sharing(mode: u32) -> (u32, Others) {
    const READ: u32 = 1;
    const WRITE: u32 = 2;
    match mode & 0x70 {
        doc::STGM_SHARE_EXCLUSIVE => (READ, Others::Nobody),
        doc::STGM_SHARE_DENY_WRITE => (READ, Others::Readers),
        doc::STGM_SHARE_DENY_READ => (READ | WRITE, Others::Nobody),
        _ => (READ | WRITE, Others::Readers),
    }
}

/// Whether others may write what is open in `mode`.
fn is_shared(mode: u32) -> bool {
    sharing(mode).0 & 2 != 0
}

/// A root storage, and the success code of what gave it.
type Made = (Com<IStorage>, u32);

fn make_file(name: GuestPtr<u16>, mode: u32, big: bool, unbuffered: bool) -> Result<Made, u32> {
    doc::check_root(mode, true)?;
    let given = if name.is_null() { None } else { Some(text(name)?) };
    let temporary = given.is_none();
    let name = given.map_or_else(source::temporary, Ok)?;
    let transacted = mode & doc::STGM_TRANSACTED != 0;
    let open = |disposition, access| {
        let ((share, others), delete) = (sharing(mode), mode & doc::STGM_DELETEONRELEASE != 0);
        Disk::open(&name, How { others, access, share, disposition, delete, unbuffered })
    };
    const ALL: u32 = source::GENERIC_READ | source::GENERIC_WRITE;
    let first = if temporary { source::OPEN_EXISTING } else { source::CREATE_NEW };
    let (mut disk, new) = match open(first, ALL) {
        Err(hr::STG_E_FILEALREADYEXISTS) if mode & (doc::STGM_CREATE | doc::STGM_CONVERT) != 0 => {
            // A direct creation destroys the old file first (Learn), once it
            // is known that nobody has it open; what is in a transacted one
            // is there until a commit.
            let writes = !transacted || mode & 3 != doc::STGM_READ;
            let mut disk = open(source::OPEN_EXISTING, if writes { ALL } else { source::GENERIC_READ })?;
            if !transacted && mode & doc::STGM_CONVERT == 0 {
                disk.set_size(0)?;
            }
            (disk, false)
        }
        r => (r?, true),
    };
    let converts = mode & doc::STGM_CONVERT != 0 && disk.size()? != 0;
    let path = base::copied(&disk.path)?;
    let made = root_of_new(Source::Disk(disk), mode, new, big);
    if new && made.is_err() {
        source::remove(&path);
    }
    Ok((made?, if converts { hr::STG_S_CONVERTED } else { 0 }))
}

fn open_file(name: &[u16], mode: u32, exclude: NameList, unbuffered: bool) -> Result<Com<IStorage>, u32> {
    let writes = mode & 3 != doc::STGM_READ;
    let (share, others) = sharing(mode);
    let how = How {
        others,
        access: source::GENERIC_READ | if writes { source::GENERIC_WRITE } else { 0 },
        share,
        disposition: source::OPEN_EXISTING,
        delete: false,
        unbuffered,
    };
    let exclude = excluded(exclude)?;
    let disk = Disk::open(name, how)?;
    if mode & doc::STGM_PRIORITY != 0 {
        disk.keep()?;
    }
    open_source(Source::Disk(disk), mode, &exclude)
}

/// The file's root storage, for a mode of a bind context's: without any
/// sharing, which a direct opening must have, it gets the strictest that
/// fits (inferred).
pub fn open_storage(name: &[u16], mode: u32) -> Result<Com<IStorage>, u32> {
    let writes = mode & 3 != doc::STGM_READ;
    let share = match mode & (0x70 | doc::STGM_TRANSACTED) {
        0 if writes => doc::STGM_SHARE_EXCLUSIVE,
        0 => doc::STGM_SHARE_DENY_WRITE,
        _ => 0,
    };
    open_storage_as_told(name, mode | share)
}

/// `StgOpenStorage` for a mode that must be right as it is.
pub fn open_storage_as_told(name: &[u16], mode: u32) -> Result<Com<IStorage>, u32> {
    doc::check_root(mode, false)?;
    open_file(name, mode, GuestPtr::null(), false)
}

/// The root storage of what is in `source`. A transacted opening that lets
/// others write works on a copy: it begins with what the file is now. So does
/// a reader beside a single writer, which has no lock that would keep it
/// waiting (D1403).
fn open_source(source: Source, mode: u32, exclude: &[Name]) -> Result<Com<IStorage>, u32> {
    let copy = mode & (doc::STGM_TRANSACTED | doc::STGM_DIRECT_SWMR) != 0 && is_shared(mode);
    let file = if copy { cfb::File::open_copy(source, HEAP) } else { cfb::File::open(source, HEAP) };
    let made = root(file?, mode)?;
    for n in exclude {
        made.el.with(|d, i| d.empty(i, n.units()))?;
    }
    Ok(made.into_com())
}

/// `HRESULT StgCreateDocfile(const WCHAR *pwcsName, DWORD grfMode, DWORD
/// reserved, IStorage **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreateDocfile(
    name: GuestPtr<u16>,
    mode: u32,
    reserved: u32,
    out: GuestPtr<GuestPtr<IStorage>>,
) -> u32 {
    if reserved != 0 {
        return hr::STG_E_INVALIDPARAMETER;
    }
    let make = || {
        cleared(out)?;
        let (made, answer) = make_file(name, mode, false, false)?;
        made.give(out);
        Ok(answer)
    };
    code(make())
}

/// `HRESULT StgOpenStorage(const WCHAR *pwcsName, IStorage *pstgPriority,
/// DWORD grfMode, SNB snbExclude, DWORD reserved, IStorage **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenStorage(
    name: GuestPtr<u16>,
    priority: GuestPtr<IStorage>,
    mode: u32,
    exclude: NameList,
    reserved: u32,
    out: GuestPtr<GuestPtr<IStorage>>,
) -> u32 {
    let open = || {
        cleared(out)?;
        if reserved != 0 {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        doc::check_root(mode, false)?;
        listed(exclude).for_each(touch_name);
        let path = if !priority.is_null() {
            // The new storage takes the place of the old one, which is
            // released once its file's name is known (Learn's own example),
            // whether the opening works or not (native run D6).
            let mut st = StatStg::default();
            check(priority.stat(GuestPtr::of(&mut st), 0))?;
            let path = text(place(&stat_name(&st).ok_or(hr::STG_E_INVALIDPARAMETER)?))?;
            drop(Com::from_raw(priority));
            path
        } else if name.is_null() {
            return Err(hr::STG_E_INVALIDNAME);
        } else {
            text(name)?
        };
        give(open_file(&path, mode, exclude, false), out)
    };
    code(open())
}

/// The options at `p` for a new (`create`) or an old file: whether it has
/// big sectors.
fn options(p: GuestPtr<StgOptions>, format: u32, mode: u32, create: bool) -> Result<bool, u32> {
    if p.is_null() {
        return Ok(false);
    }
    if format != STGFMT_DOCFILE {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let o = p.read();
    // Version 1 is without the template file, which only encrypted files use.
    if !(1..=2).contains(&o.version) || o.reserved != 0 || (o.version == 2 && o.template_file != 0) {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    match o.sector_size {
        // An old file says itself.
        _ if !create => Ok(false),
        512 => Ok(false),
        4096 if mode & doc::STGM_SIMPLE == 0 => Ok(true),
        _ => Err(hr::STG_E_INVALIDPARAMETER),
    }
}

const STGFMT_STORAGE: u32 = 0;
const STGFMT_FILE: u32 = 3;
const STGFMT_ANY: u32 = 4;
const STGFMT_DOCFILE: u32 = 5;
const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;

/// What `StgCreateStorageEx` and `StgOpenStorageEx` refuse of their format
/// and attributes.
fn check_format(format: u32, attributes: u32, any: bool) -> Result<(), u32> {
    let allowed = if format == STGFMT_DOCFILE { FILE_FLAG_NO_BUFFERING } else { 0 };
    match format {
        _ if attributes & !allowed != 0 => Err(hr::STG_E_INVALIDPARAMETER),
        STGFMT_STORAGE | STGFMT_DOCFILE => Ok(()),
        STGFMT_ANY if any => Ok(()),
        // Property sets of a file that is no compound file are in its
        // alternate streams, which minwine's files do not have.
        STGFMT_FILE => Err(hr::STG_E_INVALIDFUNCTION),
        _ => Err(hr::STG_E_INVALIDPARAMETER),
    }
}

/// Give interface `riid` of the storage that `make` makes. All that is known
/// of what `out` gets is that it is an interface.
fn as_interface(
    riid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
    make: impl FnOnce() -> Result<Made, u32>,
) -> Answer {
    cleared(out)?;
    if riid.is_null() {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let iid = riid.read();
    let (made, answer) = make()?;
    made.ptr().query_as(&iid)?.give(out);
    Ok(answer)
}

/// `HRESULT StgCreateStorageEx(const WCHAR *pwcsName, DWORD grfMode, DWORD
/// stgfmt, DWORD grfAttrs, STGOPTIONS *pStgOptions, PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, REFIID riid, void **ppObjectOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreateStorageEx(
    name: GuestPtr<u16>,
    mode: u32,
    format: u32,
    attributes: u32,
    opts: GuestPtr<StgOptions>,
    security: GuestPtr<SecurityDescriptor>,
    riid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code(as_interface(riid, out, || {
        if !security.is_null() {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        check_format(format, attributes, false)?;
        let big = options(opts, format, mode, true)?;
        make_file(name, mode, big, attributes & FILE_FLAG_NO_BUFFERING != 0)
    }))
}

/// `HRESULT StgOpenStorageEx(const WCHAR *pwcsName, DWORD grfMode, DWORD
/// stgfmt, DWORD grfAttrs, STGOPTIONS *pStgOptions, PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, REFIID riid, void **ppObjectOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenStorageEx(
    name: GuestPtr<u16>,
    mode: u32,
    format: u32,
    attributes: u32,
    opts: GuestPtr<StgOptions>,
    security: GuestPtr<SecurityDescriptor>,
    riid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code(as_interface(riid, out, || {
        if !security.is_null() {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        check_format(format, attributes, true)?;
        options(opts, format, mode, false)?;
        doc::check_root(mode, false)?;
        if name.is_null() {
            return Err(hr::STG_E_INVALIDNAME);
        }
        let unbuffered = attributes & FILE_FLAG_NO_BUFFERING != 0;
        Ok((open_file(&text(name)?, mode, GuestPtr::null(), unbuffered)?, 0))
    }))
}

/// `HRESULT StgCreateDocfileOnILockBytes(ILockBytes *plkbyt, DWORD grfMode,
/// DWORD reserved, IStorage **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreateDocfileOnILockBytes(
    bytes: GuestPtr<ILockBytes>,
    mode: u32,
    reserved: u32,
    out: GuestPtr<GuestPtr<IStorage>>,
) -> u32 {
    let make = || {
        cleared(out)?;
        let mode = mode & !doc::STGM_SIMPLE;
        if reserved != 0 {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        doc::check_root(mode, true)?;
        let bytes = Com::of(bytes).ok_or(hr::STG_E_INVALIDPOINTER)?;
        let mut array = Program::new(bytes, is_shared(mode));
        if mode & doc::STGM_DELETEONRELEASE != 0 {
            return Err(hr::STG_E_INVALIDFLAG);
        }
        // A byte array always "exists" (Learn): the mode must say what to
        // do with it.
        if mode & (doc::STGM_CREATE | doc::STGM_CONVERT) == 0 {
            return Err(hr::STG_E_FILEALREADYEXISTS);
        }
        if mode & doc::STGM_CONVERT == 0 && mode & doc::STGM_TRANSACTED == 0 {
            array.set_size(0)?;
        }
        let new = array.size()? == 0;
        root_of_new(Source::Program(array), mode, new, false)?.give(out);
        Ok(if mode & doc::STGM_CONVERT != 0 && !new { hr::STG_S_CONVERTED } else { 0 })
    };
    code(make())
}

/// `HRESULT StgOpenStorageOnILockBytes(ILockBytes *plkbyt, IStorage
/// *pstgPriority, DWORD grfMode, SNB snbExclude, DWORD reserved, IStorage
/// **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenStorageOnILockBytes(
    bytes: GuestPtr<ILockBytes>,
    priority: GuestPtr<IStorage>,
    mode: u32,
    exclude: NameList,
    reserved: u32,
    out: GuestPtr<GuestPtr<IStorage>>,
) -> u32 {
    let open = || {
        cleared(out)?;
        let mode = mode & !doc::STGM_SIMPLE;
        if reserved != 0 {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        doc::check_root(mode, false)?;
        if bytes.is_null() {
            return Err(hr::STG_E_INVALIDPOINTER);
        }
        let exclude = excluded(exclude)?;
        let bytes = Com::of(bytes).ok_or(hr::STG_E_INVALIDPOINTER)?;
        // The program's reference: the new storage takes the old one's place.
        drop(Com::from_raw(priority));
        give(open_source(Source::Program(Program::new(bytes, is_shared(mode))), mode, &exclude), out)
    };
    code(open())
}

pub fn is_storage(b: &mut dyn Bytes) -> Answer {
    let mut first = [0u8; 8];
    let n = b.read_at(0, &mut first)?;
    if n == 8 && cfb::is_compound(&first) { OK } else { FALSE }
}

/// `HRESULT StgIsStorageFile(const WCHAR *pwcsName)`
#[unsafe(no_mangle)]
pub extern "system" fn StgIsStorageFile(name: GuestPtr<u16>) -> u32 {
    let look = || {
        if name.is_null() {
            return Err(hr::STG_E_INVALIDNAME);
        }
        let how = How {
            others: Others::Any,
            access: source::GENERIC_READ,
            share: 7,
            disposition: source::OPEN_EXISTING,
            delete: false,
            unbuffered: false,
        };
        is_storage(&mut Disk::open(&text(name)?, how)?)
    };
    code(look())
}

/// `HRESULT StgIsStorageILockBytes(ILockBytes *plkbyt)`
#[unsafe(no_mangle)]
pub extern "system" fn StgIsStorageILockBytes(bytes: GuestPtr<ILockBytes>) -> u32 {
    let Some(b) = Com::of(bytes) else { return hr::STG_E_INVALIDPOINTER };
    let mut b = Program::new(b, false);
    // Only a file is one by its first 8 bytes alone (run r1). A byte array
    // needs more than 9 and no more than 76 (run r2): the header without its
    // list of sectors, which is inferred.
    let mut header = [0u8; 76];
    match b.read_at(0, &mut header) {
        Ok(76) => code(is_storage(&mut b)),
        Ok(_) => hr::S_FALSE,
        Err(e) => e,
    }
}

/// `HRESULT StgSetTimes(const WCHAR *lpszName, const FILETIME *pctime, const
/// FILETIME *patime, const FILETIME *pmtime)`
#[unsafe(no_mangle)]
pub extern "system" fn StgSetTimes(
    name: GuestPtr<u16>,
    created: GuestPtr<FileTime>,
    accessed: GuestPtr<FileTime>,
    modified: GuestPtr<FileTime>,
) -> u32 {
    let set = || {
        if name.is_null() {
            return Err(hr::STG_E_INVALIDNAME);
        }
        let t = [created, accessed, modified].map(time_at);
        source::set_file_times(&text(name)?, t)?;
        OK
    };
    object::code(set())
}
