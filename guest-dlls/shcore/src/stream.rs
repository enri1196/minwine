//! `IStream` over memory, a file and a registry value (M11, D1324).
//!
//! A stream is a position in a [`Store`], which its clones share under a lock.
//! A registry value is read whole when it is opened and written whole by
//! `Commit` and by the last `Release`.

use com::guid::{IID_ISEQUENTIALSTREAM, IID_ISTREAM, IID_IUNKNOWN};
use com::hr;
use guest_common::field;
use guest_common::ptr::{self, Arg64, GuestFn, GuestPtr, GuestSlice, addr_of, vtbl};
use nt_types::abi::{FileTime, ISequentialStreamVtbl, IStreamVtbl, IUnknownVtbl, Overlapped, StatStg};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};
use shell::stgm;

use crate::imports::{self as k, CoTaskBlock, LocalBlock};

const E_FAIL: u32 = 0x8000_4005;
const STG_E_ACCESSDENIED: u32 = 0x8003_0005;
const STG_E_INVALIDFLAG: u32 = 0x8003_00FF;
const STG_E_MEDIUMFULL: u32 = 0x8003_0070;
const STGTY_STREAM: u32 = 2;
const STATFLAG_NONAME: u32 = 1;
const ERROR_HANDLE_EOF: u32 = 38;
const REG_BINARY: u32 = 3;
/// The most bytes that memory and a registry value hold here.
const MOST: u64 = 0x7FFF_FFFF;

const MEMORY: u32 = 0;
const FILE: u32 = 1;
const VALUE: u32 = 2;

/// What streams share: zeroed local memory, freed with the last of them. All
/// but `refs` belongs to `lock`'s holder.
#[repr(C)]
struct Store {
    refs: u32,
    /// [`MEMORY`], [`FILE`] or [`VALUE`].
    kind: u32,
    /// An `SRWLOCK`.
    lock: u64,
    /// `STGM_*`.
    mode: u32,
    /// Whether the value differs from the registry's.
    dirty: u32,
    /// The bytes, or the file's handle.
    data: u64,
    size: u64,
    room: u64,
    /// The file's path or the value's name.
    name: u64,
    key: u64,
}

/// An `IStream`: zeroed local memory. The program holds its address.
#[repr(C)]
struct Stream {
    /// The vtable, pointer-sized.
    vt: u64,
    refs: u32,
    _pad: u32,
    store: u64,
    position: u64,
}

static VTBL: IStreamMethods = IStreamMethods {
    query_interface,
    add_ref,
    release,
    read,
    write,
    seek,
    set_size,
    copy_to,
    commit,
    revert,
    lock_region,
    unlock_region: lock_region,
    stat,
    clone,
};

/// `IStreamVtbl` with the methods' types.
#[repr(C)]
struct IStreamMethods {
    query_interface: extern "system" fn(Ptr, Ptr, Ptr) -> u32,
    add_ref: extern "system" fn(Ptr) -> u32,
    release: extern "system" fn(Ptr) -> u32,
    read: extern "system" fn(Ptr, Ptr, u32, Ptr) -> u32,
    write: extern "system" fn(Ptr, Ptr, u32, Ptr) -> u32,
    seek: extern "system" fn(Ptr, u64, u32, Ptr) -> u32,
    set_size: extern "system" fn(Ptr, u64) -> u32,
    copy_to: extern "system" fn(Ptr, Ptr, u64, Ptr, Ptr) -> u32,
    commit: extern "system" fn(Ptr, u32) -> u32,
    revert: extern "system" fn(Ptr) -> u32,
    lock_region: extern "system" fn(Ptr, u64, u64, u32) -> u32,
    unlock_region: extern "system" fn(Ptr, u64, u64, u32) -> u32,
    stat: extern "system" fn(Ptr, Ptr, u32) -> u32,
    clone: extern "system" fn(Ptr, Ptr) -> u32,
}
const _: () = assert!(size_of::<IStreamMethods>() == size_of::<IStreamVtbl>());

fn last_error() -> u32 {
    hr::from_win32(ptr::last_error())
}

/// Bytes between a store and the program's memory, which is touched only
/// without the lock: a fault there leaves the function without unlocking.
struct Between {
    few: [u8; 512],
    many: Option<LocalBlock>,
}

impl Between {
    fn new(size: u32) -> Result<Between, u32> {
        let mut b = Between { few: [0; 512], many: None };
        if size as usize > b.few.len() {
            b.many = Some(LocalBlock::new(u64::from(size)).ok_or(hr::E_OUTOFMEMORY)?);
        }
        Ok(b)
    }

    fn addr(&mut self) -> u64 {
        self.many.as_ref().map_or(self.few.as_mut_ptr() as u64, |b| b.addr())
    }
}

/// The store of a stream, locked. Its holder touches no memory of the
/// program's ([`Between`]).
struct Held(GuestPtr<Store>);

impl Held {
    fn new(store: u64) -> Held {
        let p = GuestPtr::<Store>::new(store);
        k::AcquireSRWLockExclusive(field!(p, Store.lock).addr());
        Held(p)
    }

    fn kind(&self) -> u32 {
        field!(self.0, Store.kind).read()
    }

    fn mode(&self) -> u32 {
        field!(self.0, Store.mode).read()
    }

    fn data(&self) -> u64 {
        field!(self.0, Store.data).read()
    }

    fn size(&self) -> Result<u64, u32> {
        if self.kind() != FILE {
            return Ok(field!(self.0, Store.size).read());
        }
        let mut size = 0u64;
        if k::GetFileSizeEx(self.data(), addr_of(&mut size)) == 0 { Err(last_error()) } else { Ok(size) }
    }

    /// Give memory room for `size` bytes, the new ones 0.
    fn resize(&self, size: u64) -> Result<(), u32> {
        let (old, room) = (field!(self.0, Store.size).read(), field!(self.0, Store.room).read());
        if size > MOST {
            return Err(STG_E_MEDIUMFULL);
        }
        if size > room {
            let room = size.max((2 * room).clamp(64, MOST));
            let b = LocalBlock::new(room).ok_or(hr::E_OUTOFMEMORY)?;
            ptr::copy(b.addr(), self.data(), old);
            drop(LocalBlock::from_raw(self.data()));
            field!(self.0, Store.data).write(b.into_raw());
            field!(self.0, Store.room).write(room);
        }
        if size > old {
            ptr::fill(self.data() + old, size - old, 0);
        }
        field!(self.0, Store.size).write(size);
        field!(self.0, Store.dirty).write(1);
        Ok(())
    }

    /// What a file holds goes to `to`, where a bad address is an error; the
    /// rest to `between`.
    fn read(&self, at: u64, to: u64, count: u32, between: &mut Option<Between>) -> Result<u32, u32> {
        if !stgm::reads(self.mode()) {
            return Err(STG_E_ACCESSDENIED);
        }
        if self.kind() != FILE {
            let n = self.size()?.saturating_sub(at).min(u64::from(count));
            let between = between.insert(Between::new(n as u32)?);
            ptr::copy(between.addr(), self.data() + at.min(MOST), n);
            return Ok(n as u32);
        }
        let (mut place, mut n) = (overlapped(at), 0u32);
        match k::ReadFile(self.data(), to, count, addr_of(&mut n), addr_of(&mut place)) {
            0 if ptr::last_error() == ERROR_HANDLE_EOF => Ok(0),
            0 => Err(last_error()),
            _ => Ok(n),
        }
    }

    fn write(&self, at: u64, from: u64, count: u32) -> Result<u32, u32> {
        if !stgm::writes(self.mode()) {
            return Err(STG_E_ACCESSDENIED);
        }
        if count == 0 {
            return Ok(0);
        }
        if self.kind() != FILE {
            let end = at.saturating_add(u64::from(count));
            if end > self.size()? {
                self.resize(end)?;
            }
            ptr::copy(self.data() + at, from, u64::from(count));
            field!(self.0, Store.dirty).write(1);
            return Ok(count);
        }
        let (mut place, mut n) = (overlapped(at), 0u32);
        match k::WriteFile(self.data(), from, count, addr_of(&mut n), addr_of(&mut place)) {
            0 => Err(last_error()),
            _ => Ok(n),
        }
    }

    fn set_size(&self, size: u64) -> Result<(), u32> {
        const FILE_END_OF_FILE_INFO: u32 = 6;
        if !stgm::writes(self.mode()) {
            return Err(STG_E_ACCESSDENIED);
        }
        if self.kind() != FILE {
            return self.resize(size);
        }
        let mut size = size;
        match k::SetFileInformationByHandle(self.data(), FILE_END_OF_FILE_INFO, addr_of(&mut size), 8) {
            0 => Err(last_error()),
            _ => Ok(()),
        }
    }

    /// Write the registry value when it changed.
    fn save(&self) -> u32 {
        if self.kind() != VALUE || field!(self.0, Store.dirty).read() == 0 {
            return hr::S_OK;
        }
        let (key, name) = (field!(self.0, Store.key).read(), field!(self.0, Store.name).read());
        let r = k::RegSetValueExW(key, name, 0, REG_BINARY, self.data(), field!(self.0, Store.size).read() as u32);
        if r == 0 {
            field!(self.0, Store.dirty).write(0);
        }
        hr::from_win32(r)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        k::ReleaseSRWLockExclusive(field!(self.0, Store.lock).addr());
    }
}

fn overlapped(at: u64) -> Overlapped {
    Overlapped { offset: at as u32, offset_high: (at >> 32) as u32, ..Default::default() }
}

/// Drop a stream's part in the store.
fn leave(store: u64) {
    let p = GuestPtr::<Store>::new(store);
    if ptr::fetch_add_u32(field!(p, Store.refs).addr(), u32::MAX) != 1 {
        return;
    }
    if hr_failed(Held::new(store).save()) {
        guest_common::log::log(&[b"shcore: a registry stream could not write its value on Release"]);
    }
    let (kind, data) = (field!(p, Store.kind).read(), field!(p, Store.data).read());
    if kind == FILE {
        k::CloseHandle(data);
    } else {
        drop(LocalBlock::from_raw(data));
    }
    let key = field!(p, Store.key).read();
    if key != 0 {
        k::RegCloseKey(key);
    }
    drop(LocalBlock::from_raw(field!(p, Store.name).read()));
    drop(LocalBlock::from_raw(store));
}

fn hr_failed(r: u32) -> bool {
    r & 0x8000_0000 != 0
}

/// A stream over `store`, whose reference it takes.
fn over(store: u64, position: u64) -> Option<u64> {
    let b = LocalBlock::new_zeroed(size_of::<Stream>() as u64)?;
    let s = GuestPtr::<Stream>::new(b.addr());
    field!(s, Stream.vt).write(&VTBL as *const IStreamMethods as u64);
    field!(s, Stream.refs).write(1);
    field!(s, Stream.store).write(store);
    field!(s, Stream.position).write(position);
    Some(b.into_raw())
}

fn stream(this: Ptr) -> GuestPtr<Stream> {
    GuestPtr::new(wide(this))
}

fn store_of(this: Ptr) -> u64 {
    field!(stream(this), Stream.store).read()
}

fn put_count(at: Ptr, n: u32) {
    if at != 0 {
        ptr::write_u32(wide(at), n);
    }
}

extern "system" fn query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let id = GuestPtr::<[u8; 16]>::new(wide(iid)).read();
    let known = [IID_IUNKNOWN, IID_ISEQUENTIALSTREAM, IID_ISTREAM].contains(&id);
    ptr::write_ptr(wide(out), if known { wide(this) } else { 0 });
    if !known {
        return hr::E_NOINTERFACE;
    }
    add_ref(this);
    hr::S_OK
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    ptr::fetch_add_u32(field!(stream(this), Stream.refs).addr(), 1) + 1
}

extern "system" fn release(this: Ptr) -> u32 {
    let n = ptr::fetch_add_u32(field!(stream(this), Stream.refs).addr(), u32::MAX).wrapping_sub(1);
    if n == 0 {
        leave(store_of(this));
        drop(LocalBlock::from_raw(wide(this)));
    }
    n
}

/// `S_FALSE` when fewer bytes than asked for were left (Learn, for
/// `SHCreateMemStream` and `ISequentialStream::Read`).
extern "system" fn read(this: Ptr, to: Ptr, count: u32, got: Ptr) -> u32 {
    let mut between = None;
    let r = {
        let held = Held::new(store_of(this));
        let place = field!(stream(this), Stream.position);
        let r = held.read(place.read(), wide(to), count, &mut between);
        place.write(place.read() + u64::from(r.unwrap_or(0)));
        r
    };
    match r {
        Ok(n) => {
            if let Some(b) = &mut between {
                ptr::copy(wide(to), b.addr(), u64::from(n));
            }
            put_count(got, n);
            if n < count { hr::S_FALSE } else { hr::S_OK }
        }
        Err(e) => {
            put_count(got, 0);
            e
        }
    }
}

/// Write the program's bytes at the stream's place.
fn put(store: u64, stream: GuestPtr<Stream>, from: u64, count: u32) -> Result<u32, u32> {
    // Neither of the two ever changes.
    let p = GuestPtr::<Store>::new(store);
    let in_memory = field!(p, Store.kind).read() != FILE && stgm::writes(field!(p, Store.mode).read());
    if in_memory && u64::from(count) > MOST {
        return Err(STG_E_MEDIUMFULL);
    }
    let mut between = Between::new(if in_memory { count } else { 0 })?;
    let mut from = from;
    if in_memory {
        ptr::copy(between.addr(), from, u64::from(count));
        from = between.addr();
    }
    let held = Held::new(store);
    let place = field!(stream, Stream.position);
    let n = held.write(place.read(), from, count)?;
    place.write(place.read() + u64::from(n));
    Ok(n)
}

extern "system" fn write(this: Ptr, from: Ptr, count: u32, done: Ptr) -> u32 {
    let r = put(store_of(this), stream(this), wide(from), count);
    match r {
        Ok(n) => {
            put_count(done, n);
            if n < count { STG_E_MEDIUMFULL } else { hr::S_OK }
        }
        Err(e) => {
            put_count(done, 0);
            e
        }
    }
}

extern "system" fn seek(this: Ptr, by: u64, origin: u32, out: Ptr) -> u32 {
    let (to, now) = {
        let held = Held::new(store_of(this));
        let place = field!(stream(this), Stream.position);
        let size = match held.size() {
            Ok(n) => n,
            Err(e) => return e,
        };
        let to = stgm::seek(place.read(), size, by as i64, origin);
        if let Some(p) = to {
            place.write(p);
        }
        (to, place.read())
    };
    if out != 0 {
        ptr::write_u64(wide(out), now);
    }
    if to.is_some() { hr::S_OK } else { hr::STG_E_SEEKERROR }
}

extern "system" fn set_size(this: Ptr, size: u64) -> u32 {
    Held::new(store_of(this)).set_size(size).err().unwrap_or(hr::S_OK)
}

/// By parts, without the lock while the other stream writes: it may be a clone.
extern "system" fn copy_to(this: Ptr, to: Ptr, count: u64, got: Ptr, done: Ptr) -> u32 {
    let mut buffer = [0u8; 4096];
    let (mut left, mut taken, mut put, mut r) = (count, 0u64, 0u64, hr::S_OK);
    while left != 0 && r == hr::S_OK {
        let (part, mut n, mut m) = (left.min(buffer.len() as u64) as u32, 0u32, 0u32);
        let at = buffer.as_mut_ptr() as u64;
        let s = read(this, narrow(at), part, narrow(addr_of(&mut n)));
        if hr_failed(s) {
            r = s;
        } else if n != 0 {
            taken += u64::from(n);
            r = stream_write(wide(to), at, n, &mut m);
            put += u64::from(m);
        }
        if n < part {
            break;
        }
        left -= u64::from(n);
    }
    for (at, n) in [(got, taken), (done, put)] {
        if at != 0 {
            ptr::write_u64(wide(at), n);
        }
    }
    r
}

/// Changes go to a file at once, and to the registry here.
extern "system" fn commit(this: Ptr, _flags: u32) -> u32 {
    Held::new(store_of(this)).save()
}

/// Nothing to take back: the streams are direct ones.
extern "system" fn revert(_this: Ptr) -> u32 {
    hr::S_OK
}

/// "Locking is not supported at all" (Learn).
extern "system" fn lock_region(_this: Ptr, _at: u64, _count: u64, _kind: u32) -> u32 {
    hr::STG_E_INVALIDFUNCTION
}

/// The name is the path that the file was opened with (inferred); a stream
/// without a file has none.
extern "system" fn stat(this: Ptr, out: Ptr, flags: u32) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let held = Held::new(store_of(this));
    let size = match held.size() {
        Ok(n) => n,
        Err(e) => return e,
    };
    let mut s = StatStg { kind: STGTY_STREAM, size, mode: held.mode(), ..Default::default() };
    if held.kind() == FILE {
        let mut times = [FileTime::default(); 3];
        let at = times.as_mut_ptr() as u64;
        let each = size_of::<FileTime>() as u64;
        if k::GetFileTime(held.data(), at, at + each, at + 2 * each) == 0 {
            return last_error();
        }
        [s.ctime, s.atime, s.mtime] = times;
        if flags & STATFLAG_NONAME == 0 {
            let Some(name) = task_text(field!(held.0, Store.name).read()) else { return hr::E_OUTOFMEMORY };
            s.name = narrow(name);
        }
    }
    drop(held);
    GuestPtr::<StatStg>::new(wide(out)).write(s);
    hr::S_OK
}

/// Another stream of the same bytes. One in memory starts at its end, not at the
/// place of its original as `IStream::Clone`'s page has it: run 52106714478
/// reads nothing from a fresh clone, and what it writes and copies there is
/// after the six bytes (the exact place is inferred).
extern "system" fn clone(this: Ptr, out: Ptr) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    let store = store_of(this);
    let position = {
        let held = Held::new(store);
        if held.kind() == MEMORY {
            field!(held.0, Store.size).read()
        } else {
            field!(stream(this), Stream.position).read()
        }
    };
    let refs = field!(GuestPtr::<Store>::new(store), Store.refs).addr();
    ptr::fetch_add_u32(refs, 1);
    let new = over(store, position);
    if new.is_none() {
        ptr::fetch_add_u32(refs, u32::MAX);
    }
    ptr::write_ptr(wide(out), new.unwrap_or(0));
    if new.is_some() { hr::S_OK } else { hr::E_OUTOFMEMORY }
}

/// UTF-16 text in COM's task memory.
pub fn task_text(text: u64) -> Option<u64> {
    let bytes = 2 * (ptr::wcslen(text) as u64 + 1);
    let b = CoTaskBlock::new(bytes)?;
    ptr::copy(b.addr(), text, bytes);
    Some(b.into_raw())
}

/// UTF-16 text in local memory.
fn local_text(text: u64) -> Option<LocalBlock> {
    let bytes = 2 * (ptr::wcslen(text) as u64 + 1);
    let b = LocalBlock::new(bytes)?;
    ptr::copy(b.addr(), text, bytes);
    Some(b)
}

/// A store, not yet anyone's, and its first stream.
struct New {
    kind: u32,
    mode: u32,
    data: u64,
    size: u64,
    name: u64,
    key: u64,
}

impl New {
    /// Whether it could be made or not, what it names is taken care of.
    fn stream(self) -> Option<u64> {
        let block = LocalBlock::new_zeroed(size_of::<Store>() as u64).map(LocalBlock::into_raw);
        let Some(store) = block else {
            if self.kind == FILE {
                k::CloseHandle(self.data);
            } else {
                drop(LocalBlock::from_raw(self.data));
            }
            if self.key != 0 {
                k::RegCloseKey(self.key);
            }
            drop(LocalBlock::from_raw(self.name));
            return None;
        };
        let p = GuestPtr::<Store>::new(store);
        field!(p, Store.refs).write(1);
        field!(p, Store.kind).write(self.kind);
        field!(p, Store.mode).write(self.mode);
        field!(p, Store.data).write(self.data);
        field!(p, Store.size).write(self.size);
        field!(p, Store.room).write(self.size);
        field!(p, Store.name).write(self.name);
        field!(p, Store.key).write(self.key);
        let s = over(store, 0);
        if s.is_none() {
            leave(store);
        }
        s
    }
}

/// A stream in memory with a copy of `size` bytes at `from`, for reading alone
/// unless `mode` says more.
pub fn memory(from: u64, size: u32, mode: u32) -> Option<u64> {
    let b = LocalBlock::new(u64::from(size.max(1)))?;
    ptr::copy(b.addr(), from, u64::from(size));
    New { kind: MEMORY, mode, data: b.into_raw(), size: u64::from(size), name: 0, key: 0 }.stream()
}

/// A stream over the file `path` (UTF-16).
pub fn file(path: u64, mode: u32, attributes: u32, create: bool) -> Result<u64, u32> {
    if path == 0 {
        return Err(hr::E_INVALIDARG);
    }
    let how = stgm::open(mode, create, attributes).ok_or(STG_E_INVALIDFLAG)?;
    let name = local_text(path).ok_or(hr::E_OUTOFMEMORY)?;
    let h = k::CreateFileW(path, how.access, how.share, 0, how.disposition, how.flags, 0);
    if narrow_handle(h) == SPtr::MAX {
        return Err(last_error());
    }
    let new = New { kind: FILE, mode, data: h, size: 0, name: name.into_raw(), key: 0 };
    new.stream().ok_or(hr::E_OUTOFMEMORY)
}

fn narrow_handle(h: u64) -> SPtr {
    narrow(h)
}

/// Why a registry value has no stream.
pub enum NoValue {
    /// Its key is not a key.
    BadKey,
    Other,
}

/// A stream over the value `name` (UTF-16) below `key`. One for writing makes
/// the subkey, and starts empty unless it reads too (inferred).
pub fn value(key: u64, sub: u64, name: u64, mode: u32) -> Result<u64, NoValue> {
    const KEY_READ: u32 = 0x2_0019;
    const KEY_READ_WRITE: u32 = 0x2_001F;
    const ERROR_INVALID_HANDLE: u32 = 6;
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    let (reads, writes) = (stgm::reads(mode), stgm::writes(mode));
    let mut opened: SPtr = 0;
    let out = addr_of(&mut opened);
    let r = if writes && sub != 0 {
        k::RegCreateKeyExW(key, sub, 0, 0, 0, KEY_READ_WRITE, 0, out, 0)
    } else if writes || mode & 3 == 0 {
        k::RegOpenKeyExW(key, sub, 0, if writes { KEY_READ_WRITE } else { KEY_READ }, out)
    } else {
        return Err(NoValue::Other);
    };
    match r {
        0 => {}
        ERROR_INVALID_HANDLE => return Err(NoValue::BadKey),
        _ => return Err(NoValue::Other),
    }
    let mut new = New { kind: VALUE, mode, data: 0, size: 0, name: 0, key: wide_s(opened) };
    let loaded = (|| {
        if name != 0 {
            new.name = local_text(name)?.into_raw();
        }
        if !reads {
            return Some(());
        }
        // Again when another writer makes it longer in between.
        loop {
            let mut size = 0u32;
            match k::RegQueryValueExW(new.key, name, 0, 0, 0, addr_of(&mut size)) {
                0 => {}
                ERROR_FILE_NOT_FOUND if writes => return Some(()),
                _ => return None,
            }
            let b = LocalBlock::new(u64::from(size.max(1)))?;
            let had = size;
            if k::RegQueryValueExW(new.key, name, 0, 0, b.addr(), addr_of(&mut size)) == 0 && size <= had {
                new.data = b.into_raw();
                new.size = u64::from(size);
                return Some(());
            }
        }
    })();
    if loaded.is_none() {
        new.kind = MEMORY;
        k::RegCloseKey(new.key);
        drop(LocalBlock::from_raw(new.name));
        return Err(NoValue::Other);
    }
    new.stream().ok_or(NoValue::Other)
}

// ------------------------------------------------- a program's own IStream

/// `ISequentialStream::Read` of any stream.
pub fn stream_read(s: u64, to: u64, count: u32, got: &mut u32) -> u32 {
    type Method = extern "system" fn(Ptr, Ptr, u32, Ptr) -> u32;
    let f = field!(vtbl::<ISequentialStreamVtbl>(s), ISequentialStreamVtbl.read).read();
    GuestFn::<Method>::new(wide(f)).call((narrow(s), narrow(to), count, narrow(addr_of(got))))
}

/// `ISequentialStream::Write` of any stream.
pub fn stream_write(s: u64, from: u64, count: u32, done: &mut u32) -> u32 {
    type Method = extern "system" fn(Ptr, Ptr, u32, Ptr) -> u32;
    let f = field!(vtbl::<ISequentialStreamVtbl>(s), ISequentialStreamVtbl.write).read();
    GuestFn::<Method>::new(wide(f)).call((narrow(s), narrow(from), count, narrow(addr_of(done))))
}

fn stream_seek(s: u64, by: u64, origin: u32) -> u32 {
    type Method = extern "system" fn(Ptr, Arg64, u32, Ptr) -> u32;
    let f = field!(vtbl::<IStreamVtbl>(s), IStreamVtbl.seek).read();
    GuestFn::<Method>::new(wide(f)).call((narrow(s), Arg64(by), origin, 0))
}

fn stream_stat(s: u64, out: &mut StatStg, flags: u32) -> u32 {
    type Method = extern "system" fn(Ptr, Ptr, u32) -> u32;
    let f = field!(vtbl::<IStreamVtbl>(s), IStreamVtbl.stat).read();
    GuestFn::<Method>::new(wide(f)).call((narrow(s), narrow(addr_of(out)), flags))
}

/// `IUnknown::AddRef` and `Release` of any object.
pub fn hold(object: u64) {
    let f = field!(vtbl::<IUnknownVtbl>(object), IUnknownVtbl.add_ref).read();
    GuestFn::<extern "system" fn(Ptr) -> u32>::new(wide(f)).call((narrow(object),));
}

pub fn let_go(object: u64) {
    let f = field!(vtbl::<IUnknownVtbl>(object), IUnknownVtbl.release).read();
    GuestFn::<extern "system" fn(Ptr) -> u32>::new(wide(f)).call((narrow(object),));
}

/// All `count` bytes, or `E_FAIL` (Learn).
fn read_all(s: u64, to: u64, count: u32) -> u32 {
    let mut n = 0;
    match stream_read(s, to, count, &mut n) {
        r if hr_failed(r) => r,
        _ if n != count => E_FAIL,
        _ => hr::S_OK,
    }
}

fn write_all(s: u64, from: u64, count: u32) -> u32 {
    let mut n = 0;
    match stream_write(s, from, count, &mut n) {
        r if hr_failed(r) => r,
        _ if n != count => E_FAIL,
        _ => hr::S_OK,
    }
}

guest_common::exports! {
    /// `HRESULT IStream_Read(IStream *pstm, void *pv, ULONG cb)`
    fn IStream_Read(s: Ptr, to: Ptr, count: u32) -> u32 {
        read_all(s, to, count)
    }
    /// `HRESULT IStream_Write(IStream *pstm, const void *pv, ULONG cb)`
    fn IStream_Write(s: Ptr, from: Ptr, count: u32) -> u32 {
        write_all(s, from, count)
    }
    /// `HRESULT IStream_Reset(IStream *pstm)`
    fn IStream_Reset(s: Ptr) -> u32 {
        stream_seek(s, 0, 0)
    }
    /// `HRESULT IStream_Size(IStream *pstm, ULARGE_INTEGER *pui)`
    fn IStream_Size(s: Ptr, out: Ptr) -> u32 {
        let mut stat = StatStg::default();
        let r = stream_stat(s, &mut stat, STATFLAG_NONAME);
        ptr::write_u64(out, if hr_failed(r) { 0 } else { stat.size });
        r
    }
    /// `HRESULT IStream_Copy(IStream *pstmFrom, IStream *pstmTo, DWORD cb)`: a
    /// source that ends early is `E_FAIL`, as in `IStream_Read` (inferred).
    fn IStream_Copy(from: Ptr, to: Ptr, count: u32) -> u32 {
        let mut buffer = [0u8; 4096];
        let at = buffer.as_mut_ptr() as u64;
        let mut left = count;
        while left != 0 {
            let part = left.min(buffer.len() as u32);
            let mut r = read_all(from, at, part);
            if r == hr::S_OK {
                r = write_all(to, at, part);
            }
            if r != hr::S_OK {
                return r;
            }
            left -= part;
        }
        hr::S_OK
    }
    /// `HRESULT IStream_WriteStr(IStream *pstm, PCWSTR psz)`. The form in the
    /// stream is inferred, for Learn gives none: the count of characters without
    /// the terminator as a DWORD, then the characters.
    fn IStream_WriteStr(s: Ptr, text: Ptr) -> u32 {
        let mut n = if text == 0 { 0 } else { ptr::wcslen(text) as u32 };
        match write_all(s, addr_of(&mut n), 4) {
            hr::S_OK => write_all(s, text, 2 * n),
            r => r,
        }
    }
    /// `HRESULT IStream_ReadStr(IStream *pstm, PWSTR *ppsz)`: what
    /// `IStream_WriteStr` wrote, in task memory (inferred).
    fn IStream_ReadStr(s: Ptr, out: Ptr) -> u32 {
        ptr::write_ptr(out, 0);
        let mut n = 0u32;
        let r = read_all(s, addr_of(&mut n), 4);
        if r != hr::S_OK {
            return r;
        }
        if u64::from(n) > MOST / 2 {
            return E_FAIL;
        }
        let Some(b) = CoTaskBlock::new(2 * (u64::from(n) + 1)) else { return hr::E_OUTOFMEMORY };
        let r = read_all(s, b.addr(), 2 * n);
        if r != hr::S_OK {
            return r;
        }
        GuestSlice::<u16>::new(GuestPtr::new(b.addr()), n as usize + 1).set(n as usize, 0);
        ptr::write_ptr(out, b.into_raw());
        hr::S_OK
    }
    /// `IStream *SHCreateMemStream(const BYTE *pInit, UINT cbInit)`: without
    /// `pInit` the count is not looked at (inferred; Learn wants 0).
    fn SHCreateMemStream(from: Ptr, count: u32) -> u64 {
        const STGM_READWRITE: u32 = 2;
        memory(from, if from == 0 { 0 } else { count }, STGM_READWRITE).unwrap_or(0)
    }
    /// `HRESULT SHCreateStreamOnFileEx(PCWSTR pszFile, DWORD grfMode, DWORD
    /// dwAttributes, BOOL fCreate, IStream *pstmTemplate, IStream **ppstm)`:
    /// `STGM_TRANSACTED` and `STGM_CONVERT` are `STG_E_INVALIDFLAG`.
    fn SHCreateStreamOnFileEx(
        path: Ptr, mode: u32, attributes: u32, create: u32, _template: Ptr, out: Ptr
    ) -> u32 {
        if out == 0 {
            return hr::E_INVALIDARG;
        }
        let r = file(path, mode, attributes, create != 0);
        ptr::write_ptr(out, *r.as_ref().unwrap_or(&0));
        r.err().unwrap_or(hr::S_OK)
    }
}

guest_common::exports_aw! {
    /// `HRESULT SHCreateStreamOnFile(PCTSTR pszFile, DWORD grfMode, IStream
    /// **ppstm)`
    fn SHCreateStreamOnFileA/SHCreateStreamOnFileW(path: Ptr, mode: u32, out: Ptr; wide) -> u32 {
        if out == 0 {
            return hr::E_INVALIDARG;
        }
        ptr::write_ptr(out, 0);
        let Some((path, _w)) = crate::text::widened(path, wide) else { return hr::E_OUTOFMEMORY };
        match file(path, mode, 0, false) {
            Ok(s) => {
                ptr::write_ptr(out, s);
                hr::S_OK
            }
            Err(e) => e,
        }
    }
    /// `IStream *SHOpenRegStream2(HKEY hkey, PCTSTR pszSubkey, PCTSTR pszValue,
    /// DWORD grfMode)`
    fn SHOpenRegStream2A/SHOpenRegStream2W(key: SPtr, sub: Ptr, name: Ptr, mode: u32; wide) -> u64 {
        open_value(key, sub, name, mode, wide).unwrap_or(0)
    }
    /// `IStream *SHOpenRegStream(HKEY hkey, PCTSTR pszSubkey, PCTSTR pszValue,
    /// DWORD grfMode)`: an empty stream for reading where `SHOpenRegStream2` is
    /// NULL, but for a bad `hkey` (Learn).
    fn SHOpenRegStreamA/SHOpenRegStreamW(key: SPtr, sub: Ptr, name: Ptr, mode: u32; wide) -> u64 {
        match open_value(key, sub, name, mode, wide) {
            Ok(s) => s,
            Err(NoValue::BadKey) => 0,
            Err(NoValue::Other) => memory(0, 0, 0).unwrap_or(0),
        }
    }
}

fn open_value(key: u64, sub: u64, name: u64, mode: u32, wide: bool) -> Result<u64, NoValue> {
    let text = |p| crate::text::widened(p, wide).ok_or(NoValue::Other);
    let ((sub, _s), (name, _n)) = (text(sub)?, text(name)?);
    value(key, sub, name, mode)
}
