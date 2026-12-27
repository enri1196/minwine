//! `IStorage` and `IStream` over compound files, and the functions that
//! make and open them (D1318). What may be opened how, transactions and
//! the file format are `ole_core`'s; this is the interfaces.

use com::guid::{
    IID_IENUMSTATSTG, IID_IPROPERTYSETSTORAGE, IID_IROOTSTORAGE, IID_ISEQUENTIALSTREAM, IID_ISTORAGE, IID_ISTREAM,
};
use com::hr;
use guest_common::object::{self, Class, Com, FALSE, Item, OK, Shared, create, read_guid, received};
use guest_common::{interface, invoke};
use nt_types::Ptr;
use nt_types::abi::{
    FileTime, Guid, IPropertySetStorageVtbl, IRootStorageVtbl, ISequentialStreamVtbl, IStorageVtbl, IStreamVtbl,
    StatStg, StgOptions,
};
use ole_core::Bytes;
use ole_core::cfb::{self, Kind, Make};
use ole_core::doc::{self, Doc, ROOT, Stat};
use ole_core::names::Name;

use crate::base::{self, HEAP, Vector, give, is_ours, push, task_text, text};
use crate::imports::{CoTaskBlock, ProcessHeap};
use crate::ptr::{self, GuestPtr, Monitor, addr_of};
use crate::source::{self, Disk, How, Others, Program, Source};
use crate::{counted, propset};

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
counted!(Document);

/// An open storage or stream: the document's until the last interface on it
/// is released.
#[derive(Debug)]
pub struct Element {
    file: Shared<Document>,
    id: usize,
}
counted!(Element, |e| {
    // A failure here has nobody to tell (Learn, `IStorage::Commit`).
    let _ = e.file.doc.with(|d| d.release(e.id));
});

impl Element {
    /// Run `f` on the document and this element's number. A call from
    /// within the program's own `ILockBytes` is refused.
    fn with<R>(&self, f: impl FnOnce(&mut Core, usize) -> Result<R, u32>) -> Result<R, u32> {
        self.file.doc.with(|d| f(d, self.id)).unwrap_or(Err(hr::STG_E_ACCESSDENIED))
    }

    fn another(&self, id: usize) -> Result<Shared<Element>, u32> {
        create(Element { file: self.file.clone(), id }).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)
    }
}

fn file_time(t: u64) -> FileTime {
    FileTime { low_date_time: t as u32, high_date_time: (t >> 32) as u32 }
}

/// The time at `p`; `None` for NULL.
fn time_at(p: u64) -> Option<u64> {
    (p != 0).then(|| {
        let t = GuestPtr::<FileTime>::new(p).read();
        u64::from(t.high_date_time) << 32 | u64::from(t.low_date_time)
    })
}

/// The program's `STATSTG` for `st`; its name is the program's to free.
fn stat_stg(st: &Stat, name: Option<&[u16]>) -> Result<StatStg, u32> {
    let m = &st.meta;
    Ok(StatStg {
        name: nt_types::narrow(name.map_or(Ok(0), task_text).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?),
        kind: if m.kind == Kind::Stream { STGTY_STREAM } else { STGTY_STORAGE },
        size: st.size,
        mtime: file_time(m.mtime),
        ctime: file_time(m.ctime),
        mode: st.mode,
        clsid: Guid::from_bytes(m.clsid),
        state_bits: m.state,
        ..Default::default()
    })
}

fn check_stat(out: u64, flag: u32) -> Result<(), u32> {
    if out == 0 {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    if flag > STATFLAG_NONAME { Err(hr::STG_E_INVALIDFLAG) } else { Ok(()) }
}

/// Call `f` with parts of a buffer of up to `n` bytes: where each begins,
/// and its bytes. The program's memory is not touched while the document is
/// locked, so a bad address in it leaves nothing locked. `f` answers how
/// many bytes it did, fewer than asked at the end.
fn parts(n: u64, mut f: impl FnMut(u64, &mut [u8]) -> Result<usize, u32>) -> Result<u64, u32> {
    const SMALL: usize = 512;
    const BIG: u64 = 1 << 16;
    let mut small = [0u8; SMALL];
    let mut big = Vector::new_in(HEAP);
    if n > SMALL as u64 {
        big = base::zeroed(n.min(BIG) as usize).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    }
    let mut done = 0;
    while done < n {
        let buf = if big.is_empty() { &mut small[..] } else { &mut big[..] };
        let want = (n - done).min(buf.len() as u64) as usize;
        let got = f(done, &mut buf[..want])?;
        done += got as u64;
        if got < want {
            break;
        }
    }
    Ok(done)
}

// ------------------------------------------------------------ IStream

#[derive(Debug)]
struct Stream {
    el: Shared<Element>,
    at: Monitor<u64>,
}

impl Class for Stream {
    type Heads = [Ptr; 1];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 1] {
        [StreamVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        (*iid == IID_ISTREAM || *iid == IID_ISEQUENTIALSTREAM).then_some(0)
    }
}

impl Stream {
    fn at(&self) -> u64 {
        self.at.with(|a| *a).unwrap_or(0)
    }
    fn move_to(&self, to: u64) {
        self.at.with(|a| *a = to);
    }
}

fn new_stream(el: Shared<Element>, at: u64) -> Result<Com, u32> {
    let s = create(Stream { el, at: Monitor::new(at) }).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    Ok(s.into_interface(0))
}

interface! {
    StreamVt: IStreamVtbl for Stream[0] {
        fn read = sequential.read(s, buf: P, n: u32, got: P) {
            if got != 0 {
                ptr::write_u32(got, 0);
            }
            if buf == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let from = s.at();
            s.el.with(|d, id| d.check(id))?;
            let done = parts(u64::from(n), |at, part| {
                let n = s.el.with(|d, id| d.read(id, from + at, part))?;
                ptr::copy(buf + at, part.as_ptr() as u64, n as u64);
                Ok(n)
            })?;
            s.move_to(from + done);
            if got != 0 {
                ptr::write_u32(got, done as u32);
            }
            OK
        }
        fn write = sequential.write(s, buf: P, n: u32, put: P) {
            if put != 0 {
                ptr::write_u32(put, 0);
            }
            if buf == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let from = s.at();
            let mut done = 0;
            // The empty write too says whether the stream may be written.
            s.el.with(|d, id| d.write(id, from, &[]))?;
            let r = parts(u64::from(n), |at, part| {
                ptr::copy(part.as_mut_ptr() as u64, buf + at, part.len() as u64);
                let to = from.checked_add(at).ok_or(hr::STG_E_MEDIUMFULL)?;
                s.el.with(|d, id| d.write(id, to, part))?;
                done = at + part.len() as u64;
                Ok(part.len())
            });
            s.move_to(from + done);
            if put != 0 {
                ptr::write_u32(put, done as u32);
            }
            r?;
            OK
        }
        fn seek(s, by: u64, origin: u32, new: P) {
            let from = match origin {
                0 => 0,
                1 => s.at(),
                2 => s.el.with(|d, id| d.size(id))?,
                _ => return Err(hr::STG_E_INVALIDFUNCTION),
            };
            s.el.with(|d, id| d.check(id))?;
            // From the start the distance is unsigned, else signed (Learn).
            let to = if origin == 0 { Some(by) } else { from.checked_add_signed(by as i64) };
            let to = to.ok_or(hr::STG_E_INVALIDFUNCTION)?;
            s.move_to(to);
            if new != 0 {
                ptr::write_u64(new, to);
            }
            OK
        }
        fn set_size(s, size: u64) {
            s.el.with(|d, id| d.set_size(id, size))?;
            OK
        }
        fn copy_to(s, to: P, n: u64, read: P, written: P) {
            if to == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let from = s.at();
            s.el.with(|d, id| d.check(id))?;
            let mut put = 0;
            let done = parts(n, |at, part| {
                let n = s.el.with(|d, id| d.read(id, from + at, part))?;
                if n != 0 {
                    // Each write is where the last one ended, also when
                    // `to` is another pointer to this stream.
                    s.move_to(from + at + n as u64);
                    put += write_all(to, &part[..n])?;
                }
                Ok(n)
            })?;
            for (out, v) in [(read, done), (written, put)] {
                if out != 0 {
                    ptr::write_u64(out, v);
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
        fn lock_region(s, _at: u64, _n: u64, _kind: u32) {
            Err(hr::STG_E_INVALIDFUNCTION)
        }
        fn unlock_region(s, _at: u64, _n: u64, _kind: u32) {
            Err(hr::STG_E_INVALIDFUNCTION)
        }
        fn stat(s, out: P, flag: u32) {
            check_stat(out, flag)?;
            let st = s.el.with(|d, id| d.stat(id))?;
            let st = stat_stg(&st, (flag == 0).then_some(st.meta.name.units()))?;
            GuestPtr::<StatStg>::new(out).write(st);
            OK
        }
        fn clone(s, out: P) {
            if out == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            ptr::write_ptr(out, 0);
            s.el.with(|d, id| d.check(id))?;
            give(new_stream(s.el.clone(), s.at()), out)
        }
    }
}

/// `to->Write(data)`, all of it.
pub fn write_all(to: u64, data: &[u8]) -> Result<u64, u32> {
    let mut put = 0u32;
    if data.is_empty() {
        return Ok(0);
    }
    invoke!(to, ISequentialStreamVtbl.write(data.as_ptr() as u64, data.len() as u32, addr_of(&mut put)))?;
    if (put as usize) < data.len() { Err(hr::STG_E_MEDIUMFULL) } else { Ok(u64::from(put)) }
}

// ------------------------------------------------------------ IEnumSTATSTG

/// What an enumerator gives of an element.
#[derive(Clone, Copy, Debug)]
struct Entry(Stat);

impl Item for Entry {
    const IID: [u8; 16] = IID_IENUMSTATSTG;
    const SIZE: usize = size_of::<StatStg>();
    const BAD: u32 = hr::STG_E_INVALIDPARAMETER;
    type Heap = ProcessHeap;
    fn give(&self, at: u64) -> Result<(), u32> {
        GuestPtr::<StatStg>::new(at).write(stat_stg(&self.0, Some(self.0.meta.name.units()))?);
        Ok(())
    }
    fn undo(at: u64) {
        drop(CoTaskBlock::from_raw(nt_types::wide(GuestPtr::<StatStg>::new(at).read().name)));
    }
}

// ------------------------------------------------------------ IStorage

#[derive(Debug)]
struct Storage {
    el: Shared<Element>,
}

impl Class for Storage {
    type Heads = [Ptr; 3];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 3] {
        [StorageVt::vtable(), SetsVt::vtable(), RootVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_ISTORAGE => Some(0),
            // Not over a simple-mode file (Learn, `StgCreateStorageEx`).
            IID_IPROPERTYSETSTORAGE if !self.el.file.simple => Some(1),
            IID_IROOTSTORAGE if self.el.id == ROOT => {
                self.el.with(|d, _| Ok(d.bytes().is_file())).is_ok_and(|f| f).then_some(2)
            }
            _ => None,
        }
    }
}

fn new_storage(el: Shared<Element>) -> Result<Com, u32> {
    Ok(create(Storage { el }).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?.into_interface(0))
}

/// The element's name at `p`: NULL is `STG_E_INVALIDNAME`.
fn name_at(p: u64) -> Result<Vector<u16>, u32> {
    if p == 0 {
        return Err(hr::STG_E_INVALIDNAME);
    }
    // One unit more than a name has is enough to refuse it.
    let mut v = Vector::new_in(HEAP);
    for c in base::array::<u16>(p, ole_core::names::MAX_NAME + 1).iter().take_while(|&c| c != 0) {
        push(&mut v, c)?;
    }
    Ok(v)
}

/// Check the out-parameter and clear it.
fn cleared(out: u64) -> Result<(), u32> {
    if out == 0 {
        return Err(hr::STG_E_INVALIDPOINTER);
    }
    ptr::write_ptr(out, 0);
    Ok(())
}

/// The names at `snb`: addresses of texts up to a NULL.
fn excluded(snb: u64) -> Result<Vector<Name>, u32> {
    let mut v = Vector::new_in(HEAP);
    if snb != 0 {
        let mut at = snb;
        loop {
            let p = ptr::read_ptr(at);
            if p == 0 {
                break;
            }
            // What is no name excludes nothing.
            if let Some(n) = Name::raw(&name_at(p)?) {
                push(&mut v, n)?;
            }
            at += size_of::<Ptr>() as u64;
        }
    }
    Ok(v)
}

impl Storage {
    /// What a file opened with `STGM_SIMPLE` does not do.
    fn full(&self) -> Result<(), u32> {
        if self.el.file.simple { Err(hr::STG_E_INVALIDFUNCTION) } else { Ok(()) }
    }

    fn make(&self, name: u64, mode: u32, kind: Kind) -> Result<(Shared<Element>, bool), u32> {
        let name = name_at(name)?;
        let (id, converted) = self.el.with(|d, i| d.create(i, &name, mode, kind, base::now()))?;
        Ok((self.el.another(id)?, converted))
    }

    fn open(&self, name: u64, mode: u32, kind: Kind) -> Result<Shared<Element>, u32> {
        let name = name_at(name)?;
        let id = self.el.with(|d, i| d.open(i, &name, mode, kind))?;
        self.el.another(id)
    }
}

interface! {
    StorageVt: IStorageVtbl for Storage[0] {
        fn create_stream(s, name: P, mode: u32, r1: u32, r2: u32, out: P) {
            cleared(out)?;
            if r1 != 0 || r2 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            // A simple-mode file is new: there is nothing to replace (run r1).
            if s.el.file.simple && mode & doc::STGM_CREATE != 0 {
                return Err(hr::STG_E_INVALIDFLAG);
            }
            let (el, _) = s.make(name, mode, Kind::Stream)?;
            give(new_stream(el, 0), out)
        }
        fn open_stream(s, name: P, r1: P, mode: u32, r2: u32, out: P) {
            cleared(out)?;
            if r1 != 0 || r2 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            give(s.open(name, mode, Kind::Stream).and_then(|el| new_stream(el, 0)), out)
        }
        fn create_storage(s, name: P, mode: u32, r1: u32, r2: u32, out: P) {
            cleared(out)?;
            if r1 != 0 || r2 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            let (el, converted) = s.make(name, mode, Kind::Storage)?;
            give(new_storage(el), out)?;
            Ok(if converted { hr::STG_S_CONVERTED } else { 0 })
        }
        fn open_storage(s, name: P, priority: P, mode: u32, exclude: P, reserved: u32, out: P) {
            cleared(out)?;
            if priority != 0 || exclude != 0 || reserved != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            give(s.open(name, mode, Kind::Storage).and_then(new_storage), out)
        }
        fn copy_to(s, n: u32, iids: P, exclude: P, to: P) {
            if to == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            s.full()?;
            let mut what = What { storages: true, streams: true };
            for i in 0..if iids == 0 { 0 } else { u64::from(n) } {
                match read_guid(iids + 16 * i) {
                    IID_ISTORAGE => what.storages = false,
                    IID_ISTREAM => what.streams = false,
                    _ => {}
                }
            }
            let exclude = excluded(if what.storages { exclude } else { 0 })?;
            s.el.with(|d, i| d.check(i))?;
            if is_ours(to, StorageVt::vtable()) {
                let other = object::at::<Storage, 0>(nt_types::narrow(to));
                let same = other.el.file.head(0) == s.el.file.head(0);
                // Not into a part of itself, without the storages neither
                // (native run r2).
                let below = |d: &mut Core, i| Ok(other.el.id == i || d.is_within(other.el.id, i));
                if same && s.el.with(below)? {
                    return Err(hr::STG_E_ACCESSDENIED);
                }
            }
            copy_storage(&s.el, Com::of(to).ok_or(hr::STG_E_INVALIDPOINTER)?, what, &exclude)?;
            OK
        }
        fn move_element_to(s, name: P, to: P, new: P, flags: u32) {
            if to == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            if flags > STGMOVE_COPY {
                return Err(hr::STG_E_INVALIDFLAG);
            }
            s.full()?;
            let (from, new) = (name_at(name)?, name_at(new)?);
            let (old, new) = (Name::new(&from)?, Name::new(&new)?);
            if old == new && object::same_object(to, s.head(0)) {
                return Err(hr::STG_E_ACCESSDENIED);
            }
            let id = s.el.with(|d, i| {
                if d.is_element_open(i, &old)? { Err(hr::STG_E_ACCESSDENIED) } else { d.peek(i, &old) }
            })?;
            let el = s.el.another(id)?;
            let st = s.el.with(|d, _| d.stat(id))?;
            let named = base::with_nul(new.units())?;
            let named = named.as_ptr() as u64;
            // It is new, or this fails.
            let r = if st.meta.kind == Kind::Stream {
                let made = received(|p| invoke!(to, IStorageVtbl.create_stream(named, COPY_MODE, 0u32, 0u32, p)))?;
                copy_stream(&el, made.addr())
            } else {
                let made = received(|p| invoke!(to, IStorageVtbl.create_storage(named, COPY_MODE, 0u32, 0u32, p)))?;
                copy_storage(&el, made, What { storages: true, streams: true }, &[])
            };
            drop(el);
            if let Err(e) = r {
                // Half a copy is of no use to anybody.
                let _ = invoke!(to, IStorageVtbl.destroy_element(named));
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
        fn enum_elements(s, r1: u32, r2: P, r3: u32, out: P) {
            cleared(out)?;
            if r1 != 0 || r2 != 0 || r3 != 0 {
                return Err(hr::STG_E_INVALIDPARAMETER);
            }
            s.full()?;
            give(base::enumerate(entries(&s.el)?), out)
        }
        fn destroy_element(s, name: P) {
            s.full()?;
            let name = name_at(name)?;
            s.el.with(|d, i| d.destroy(i, &name, base::now()))?;
            OK
        }
        fn rename_element(s, old: P, new: P) {
            s.full()?;
            let (old, new) = (name_at(old)?, name_at(new)?);
            s.el.with(|d, i| d.rename(i, &old, &new, base::now()))?;
            OK
        }
        fn set_element_times(s, name: P, created: P, accessed: P, modified: P) {
            let (c, a, m) = (time_at(created), time_at(accessed), time_at(modified));
            if name != 0 {
                s.full()?;
                let name = name_at(name)?;
                s.el.with(|d, i| d.set_times(i, Some(&name), c, m))?;
                return OK;
            }
            s.el.with(|d, i| {
                d.set_times(i, None, c, m)?;
                // The root's times are its file's.
                if i == ROOT { d.bytes().set_times([c, a, m]) } else { Ok(()) }
            })?;
            OK
        }
        fn set_class(s, clsid: P) {
            if clsid == 0 {
                return Err(hr::STG_E_INVALIDPOINTER);
            }
            let clsid = read_guid(clsid);
            s.el.with(|d, i| d.set_class(i, clsid))?;
            OK
        }
        fn set_state_bits(s, bits: u32, mask: u32) {
            s.full()?;
            s.el.with(|d, i| d.set_state(i, bits, mask))?;
            OK
        }
        fn stat(s, out: P, flag: u32) {
            check_stat(out, flag)?;
            let (st, root, times) = s.el.with(|d, i| {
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
            GuestPtr::<StatStg>::new(out).write(st);
            OK
        }
    }
}

interface! {
    RootVt: IRootStorageVtbl for Storage[2] {
        fn switch_to_file(s, name: P) {
            let mode = s.el.with(|d, i| d.mode(i))?;
            let (name, disposition) = if name == 0 {
                // A temporary file with a name of its own (Learn).
                (source::temporary()?, source::OPEN_EXISTING)
            } else {
                (text(name)?, source::CREATE_NEW)
            };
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

interface! {
    SetsVt: IPropertySetStorageVtbl for Storage[1] {
        fn create(s, fmtid: P, clsid: P, flags: u32, mode: u32, out: P) {
            propset::create(s.head(0), fmtid, clsid, flags, mode, out)
        }
        fn open(s, fmtid: P, mode: u32, out: P) {
            propset::open(s.head(0), fmtid, mode, out)
        }
        fn delete(s, fmtid: P) {
            propset::delete(s.head(0), fmtid)
        }
        fn enumerate(s, out: P) {
            propset::enumerate(s.head(0), out)
        }
    }
}

// ------------------------------------------------------------ copies

#[derive(Clone, Copy, Debug)]
struct What {
    storages: bool,
    streams: bool,
}

/// What storage `el` holds now.
fn entries(el: &Element) -> Result<Vector<Entry>, u32> {
    let mut v = Vector::new_in(HEAP);
    while let Some(st) = el.with(|d, i| d.nth(i, v.len()))? {
        push(&mut v, Entry(st)).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
    }
    Ok(v)
}

/// All of stream `el` into the stream `to`.
fn copy_stream(el: &Element, to: u64) -> Result<(), u32> {
    parts(u64::MAX, |at, part| {
        let n = el.with(|d, i| d.read(i, at, part))?;
        write_all(to, &part[..n])?;
        Ok(n)
    })?;
    Ok(())
}

/// A storage being copied. Its destination stays open until all below it is
/// copied: closing it would revert what was made there.
struct Copying {
    from: Shared<Element>,
    to: Com,
    left: Vector<Entry>,
}

impl Copying {
    fn new(from: Shared<Element>, to: Com) -> Result<Self, u32> {
        let st = from.with(|d, i| d.stat(i))?;
        let mut clsid = st.meta.clsid;
        invoke!(to.addr(), IStorageVtbl.set_class(addr_of(&mut clsid)))?;
        invoke!(to.addr(), IStorageVtbl.set_state_bits(st.meta.state, u32::MAX))?;
        let mut left = entries(&from)?;
        left.reverse();
        Ok(Copying { from, to, left })
    }
}

/// The contents of storage `el` into `to`, through its public methods
/// (Learn, `IStorage::CopyTo`); `exclude` names elements of `el` itself.
/// What is in progress is on the heap: a damaged file may nest deeply.
fn copy_storage(el: &Shared<Element>, to: Com, what: What, exclude: &[Name]) -> Result<(), u32> {
    let mut open = Vector::new_in(HEAP);
    push(&mut open, Copying::new(el.clone(), to)?)?;
    while let Some(c) = open.last_mut() {
        let Some(Entry(e)) = c.left.pop() else {
            open.pop();
            continue;
        };
        let (name, to) = (e.meta.name, c.to.addr());
        let stream = e.meta.kind == Kind::Stream;
        let child = c.from.another(c.from.with(|d, i| d.peek(i, &name))?)?;
        let top = open.len() == 1;
        if !(if stream { what.streams } else { what.storages }) || top && exclude.contains(&name) {
            continue;
        }
        let named = base::with_nul(name.units())?;
        let named = named.as_ptr() as u64;
        if stream {
            let mode = COPY_MODE | doc::STGM_CREATE;
            let made = received(|p| invoke!(to, IStorageVtbl.create_stream(named, mode, 0u32, 0u32, p)))?;
            copy_stream(&child, made.addr())?;
            continue;
        }
        // An old storage of the name keeps what it has.
        let made = match received(|p| invoke!(to, IStorageVtbl.create_storage(named, COPY_MODE, 0u32, 0u32, p))) {
            Err(hr::STG_E_FILEALREADYEXISTS) => {
                received(|p| invoke!(to, IStorageVtbl.open_storage(named, 0u64, COPY_MODE, 0u64, 0u32, p)))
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
fn root(file: cfb::File<Source, ProcessHeap>, mode: u32) -> Result<Com, u32> {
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
fn root_of_new(source: Source, mode: u32, new: bool, big: bool) -> Result<Com, u32> {
    let transacted = mode & doc::STGM_TRANSACTED != 0;
    let convert = !new && mode & doc::STGM_CONVERT != 0;
    let save = new || !transacted;
    let copy = transacted && (is_shared(mode) || convert);
    root(cfb::File::make(source, HEAP, Make { big, copy, convert, save, now: base::now() })?, mode)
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

fn make_file(name: u64, mode: u32, big: bool, unbuffered: bool, out: u64) -> object::Answer {
    cleared(out)?;
    doc::check_root(mode, true)?;
    let given = if name == 0 { None } else { Some(text(name)?) };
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
    made?.give(out);
    Ok(if converts { hr::STG_S_CONVERTED } else { 0 })
}

fn open_file(name: &[u16], mode: u32, exclude: u64, unbuffered: bool, out: u64) -> object::Answer {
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
    let disk = Disk::open(name, how)?;
    if mode & doc::STGM_PRIORITY != 0 {
        disk.keep()?;
    }
    open_source(Source::Disk(disk), mode, exclude, out)
}

/// The file's root storage, for a mode of a bind context's: without any
/// sharing, which a direct opening must have, it gets the strictest that
/// fits (inferred).
pub fn open_storage(name: &[u16], mode: u32) -> Result<Com, u32> {
    let writes = mode & 3 != doc::STGM_READ;
    let share = match mode & (0x70 | doc::STGM_TRANSACTED) {
        0 if writes => doc::STGM_SHARE_EXCLUSIVE,
        0 => doc::STGM_SHARE_DENY_WRITE,
        _ => 0,
    };
    open_storage_as_told(name, mode | share)
}

/// `StgOpenStorage` for a mode that must be right as it is.
pub fn open_storage_as_told(name: &[u16], mode: u32) -> Result<Com, u32> {
    doc::check_root(mode, false)?;
    received(|p| open_file(name, mode, 0, false, p))
}

/// The root storage of what is in `source`. A transacted opening that lets
/// others write works on a copy: it begins with what the file is now. So does
/// a reader beside a single writer, which has no lock that would keep it
/// waiting (D1403).
fn open_source(source: Source, mode: u32, exclude: u64, out: u64) -> object::Answer {
    let names = excluded(exclude)?;
    let copy = mode & (doc::STGM_TRANSACTED | doc::STGM_DIRECT_SWMR) != 0 && is_shared(mode);
    let file = if copy { cfb::File::open_copy(source, HEAP) } else { cfb::File::open(source, HEAP) };
    let made = root(file?, mode)?;
    let s = object::at::<Storage, 0>(nt_types::narrow(made.addr()));
    for n in &names {
        s.el.with(|d, i| d.empty(i, n.units()))?;
    }
    made.give(out);
    OK
}

/// `HRESULT StgCreateDocfile(const WCHAR *pwcsName, DWORD grfMode, DWORD
/// reserved, IStorage **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreateDocfile(name: Ptr, mode: u32, reserved: u32, out: Ptr) -> u32 {
    let (name, out) = (nt_types::wide(name), nt_types::wide(out));
    if reserved != 0 {
        return hr::STG_E_INVALIDPARAMETER;
    }
    object::code(make_file(name, mode, false, false, out))
}

/// `HRESULT StgOpenStorage(const WCHAR *pwcsName, IStorage *pstgPriority,
/// DWORD grfMode, SNB snbExclude, DWORD reserved, IStorage **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenStorage(
    name: Ptr,
    priority: Ptr,
    mode: u32,
    exclude: Ptr,
    reserved: u32,
    out: Ptr,
) -> u32 {
    let (name, priority, exclude) = (nt_types::wide(name), nt_types::wide(priority), nt_types::wide(exclude));
    let out = nt_types::wide(out);
    let open = || {
        cleared(out)?;
        if reserved != 0 {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        doc::check_root(mode, false)?;
        let path = if priority != 0 {
            // The new storage takes the place of the old one, which is
            // released once its file's name is known (Learn's own example).
            let mut st = StatStg::default();
            invoke!(priority, IStorageVtbl.stat(addr_of(&mut st), 0u32))?;
            let owned = CoTaskBlock::from_raw(nt_types::wide(st.name)).ok_or(hr::STG_E_INVALIDPARAMETER)?;
            let path = text(owned.addr())?;
            object::release(priority);
            path
        } else if name == 0 {
            return Err(hr::STG_E_INVALIDNAME);
        } else {
            text(name)?
        };
        open_file(&path, mode, exclude, false, out)
    };
    object::code(open())
}

/// The options at `p` for a new (`create`) or an old file: whether it has
/// big sectors.
fn options(p: u64, format: u32, mode: u32, create: bool) -> Result<bool, u32> {
    if p == 0 {
        return Ok(false);
    }
    if format != STGFMT_DOCFILE {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let o = GuestPtr::<StgOptions>::new(p).read();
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

/// Give interface `riid` of the storage `make` puts at its argument.
fn as_interface(riid: u64, out: u64, make: impl FnOnce(u64) -> object::Answer) -> object::Answer {
    cleared(out)?;
    if riid == 0 {
        return Err(hr::STG_E_INVALIDPARAMETER);
    }
    let mut made: Ptr = 0;
    let r = make(addr_of(&mut made))?;
    let made = Com::from_raw(nt_types::wide(made)).ok_or(hr::STG_E_UNKNOWN)?;
    made.query(&read_guid(riid))?.give(out);
    Ok(r)
}

/// `HRESULT StgCreateStorageEx(const WCHAR *pwcsName, DWORD grfMode, DWORD
/// stgfmt, DWORD grfAttrs, STGOPTIONS *pStgOptions, PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, REFIID riid, void **ppObjectOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreateStorageEx(
    name: Ptr,
    mode: u32,
    format: u32,
    attributes: u32,
    opts: Ptr,
    security: Ptr,
    riid: Ptr,
    out: Ptr,
) -> u32 {
    let (name, opts, riid, out) =
        (nt_types::wide(name), nt_types::wide(opts), nt_types::wide(riid), nt_types::wide(out));
    object::code(as_interface(riid, out, |at| {
        if security != 0 {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        check_format(format, attributes, false)?;
        let big = options(opts, format, mode, true)?;
        make_file(name, mode, big, attributes & FILE_FLAG_NO_BUFFERING != 0, at)
    }))
}

/// `HRESULT StgOpenStorageEx(const WCHAR *pwcsName, DWORD grfMode, DWORD
/// stgfmt, DWORD grfAttrs, STGOPTIONS *pStgOptions, PSECURITY_DESCRIPTOR
/// pSecurityDescriptor, REFIID riid, void **ppObjectOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenStorageEx(
    name: Ptr,
    mode: u32,
    format: u32,
    attributes: u32,
    opts: Ptr,
    security: Ptr,
    riid: Ptr,
    out: Ptr,
) -> u32 {
    let (name, opts, riid, out) =
        (nt_types::wide(name), nt_types::wide(opts), nt_types::wide(riid), nt_types::wide(out));
    object::code(as_interface(riid, out, |at| {
        if security != 0 {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        check_format(format, attributes, true)?;
        options(opts, format, mode, false)?;
        doc::check_root(mode, false)?;
        if name == 0 {
            return Err(hr::STG_E_INVALIDNAME);
        }
        open_file(&text(name)?, mode, 0, attributes & FILE_FLAG_NO_BUFFERING != 0, at)
    }))
}

/// `HRESULT StgCreateDocfileOnILockBytes(ILockBytes *plkbyt, DWORD grfMode,
/// DWORD reserved, IStorage **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgCreateDocfileOnILockBytes(bytes: Ptr, mode: u32, reserved: u32, out: Ptr) -> u32 {
    let (bytes, out) = (nt_types::wide(bytes), nt_types::wide(out));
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
    object::code(make())
}

/// `HRESULT StgOpenStorageOnILockBytes(ILockBytes *plkbyt, IStorage
/// *pstgPriority, DWORD grfMode, SNB snbExclude, DWORD reserved, IStorage
/// **ppstgOpen)`
#[unsafe(no_mangle)]
pub extern "system" fn StgOpenStorageOnILockBytes(
    bytes: Ptr,
    priority: Ptr,
    mode: u32,
    exclude: Ptr,
    reserved: u32,
    out: Ptr,
) -> u32 {
    let (bytes, priority, exclude) = (nt_types::wide(bytes), nt_types::wide(priority), nt_types::wide(exclude));
    let out = nt_types::wide(out);
    let open = || {
        cleared(out)?;
        let mode = mode & !doc::STGM_SIMPLE;
        if reserved != 0 {
            return Err(hr::STG_E_INVALIDPARAMETER);
        }
        doc::check_root(mode, false)?;
        let bytes = Com::of(bytes).ok_or(hr::STG_E_INVALIDPOINTER)?;
        let source = Source::Program(Program::new(bytes, is_shared(mode)));
        if priority != 0 {
            object::release(priority);
        }
        open_source(source, mode, exclude, out)
    };
    object::code(open())
}

pub fn is_storage(b: &mut dyn Bytes) -> object::Answer {
    let mut first = [0u8; 8];
    let n = b.read_at(0, &mut first)?;
    if n == 8 && cfb::is_compound(&first) { OK } else { FALSE }
}

/// `HRESULT StgIsStorageFile(const WCHAR *pwcsName)`
#[unsafe(no_mangle)]
pub extern "system" fn StgIsStorageFile(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let look = || {
        if name == 0 {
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
    object::code(look())
}

/// `HRESULT StgIsStorageILockBytes(ILockBytes *plkbyt)`
#[unsafe(no_mangle)]
pub extern "system" fn StgIsStorageILockBytes(bytes: Ptr) -> u32 {
    let Some(b) = Com::of(nt_types::wide(bytes)) else { return hr::STG_E_INVALIDPOINTER };
    let mut b = Program::new(b, false);
    // Only a file is one by its first 8 bytes alone (run r1). A byte array
    // needs more than 9 and no more than 76 (run r2): the header without its
    // list of sectors, which is inferred.
    let mut header = [0u8; 76];
    match b.read_at(0, &mut header) {
        Ok(76) => object::code(is_storage(&mut b)),
        Ok(_) => hr::S_FALSE,
        Err(e) => e,
    }
}

/// `HRESULT StgSetTimes(const WCHAR *lpszName, const FILETIME *pctime, const
/// FILETIME *patime, const FILETIME *pmtime)`
#[unsafe(no_mangle)]
pub extern "system" fn StgSetTimes(name: Ptr, created: Ptr, accessed: Ptr, modified: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let set = || {
        if name == 0 {
            return Err(hr::STG_E_INVALIDNAME);
        }
        let t = [created, accessed, modified].map(|p| time_at(nt_types::wide(p)));
        source::set_file_times(&text(name)?, t)?;
        OK
    };
    object::code(set())
}
