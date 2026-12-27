//! Where a compound file's bytes are (D1318, D1482): a file, or the
//! program's `ILockBytes`.
//!
//! Those who have the same bytes open take turns with locks on the bytes a
//! compound file keeps unused for that ([MS-CFB] 2.6.1 calls it the range
//! lock sector): one is held while a state is saved, and shared while it is
//! read whole; the other is shared for as long as an opening with
//! `STGM_PRIORITY` lasts, and a save waits for its end. Who may have a file
//! open at once is what run r1 shows for each pair of modes (D1403): a file
//! opened for itself alone still lets others read it with `CreateFile`, and
//! another storage on it is refused by a lock. Which bytes Windows locks is
//! not documented, so that these are minwine's own.

use com::hr;
use guest_common::com::{Com, ILockBytes};
use guest_common::handle::FileHandle;
use guest_common::object::check;
use nt_types::abi::{Overlapped, StatStg};
use ole_core::Bytes;
use ole_core::cfb::RANGE_LOCK;

use crate::base::{Vector, Wide, copied, place, taken, text};
use crate::imports::{self as k, CoTaskBlock};
use crate::ptr::{GuestPtr, start_of, start_of_mut};

pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

/// `CreateFile`'s dispositions.
pub const CREATE_NEW: u32 = 1;
pub const OPEN_EXISTING: u32 = 3;

/// The byte a save has to itself, and the one `STGM_PRIORITY` holds.
const SAVING: u64 = RANGE_LOCK;
const PRIORITY: u64 = RANGE_LOCK + 1;
/// The byte every opening holds as long as it lasts: shared, or alone when it
/// denies the others to read. It is past the end of any file, so that nobody
/// needs to write there.
const READERS: u64 = 1 << 62;

/// `LockFileEx`'s flags.
const LOCKFILE_FAIL_IMMEDIATELY: u32 = 1;
const LOCKFILE_EXCLUSIVE_LOCK: u32 = 2;
/// `LOCKTYPE`.
const LOCK_ONLYONCE: u32 = 4;

/// The `STG_E_*` of a Win32 error: the errors MS-DOS had keep their number
/// in the storage facility, the rest is an `HRESULT` of Win32's own.
pub fn stg_error(e: u32) -> u32 {
    match e {
        0 => hr::STG_E_UNKNOWN,
        // ERROR_FILE_EXISTS and ERROR_ALREADY_EXISTS.
        80 | 183 => hr::STG_E_FILEALREADYEXISTS,
        // ERROR_NOT_ENOUGH_MEMORY and ERROR_OUTOFMEMORY.
        8 | 14 => hr::STG_E_INSUFFICIENTMEMORY,
        // ERROR_HANDLE_DISK_FULL and ERROR_DISK_FULL.
        39 | 112 => hr::STG_E_MEDIUMFULL,
        // ERROR_INVALID_NAME.
        123 => hr::STG_E_INVALIDNAME,
        2 | 3 | 5 | 6 | 19 | 29 | 30 | 32 | 33 => hr::STG_E_INVALIDFUNCTION - 1 + e,
        _ => hr::from_win32(e),
    }
}

fn last() -> u32 {
    stg_error(k::GetLastError())
}

/// A file of this value's own, closed with it.
#[derive(Debug)]
struct Opened(FileHandle);

impl Drop for Opened {
    fn drop(&mut self) {
        k::CloseHandle(self.0.into());
    }
}

/// An open file and its full path.
#[derive(Debug)]
pub struct Disk {
    file: Opened,
    pub path: Vector<u16>,
    /// Others may have the file open too.
    shared: bool,
    locked: bool,
}

/// Who else may have a storage in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Others {
    /// This is no opening of a storage: a look at the file.
    Any,
    Readers,
    Nobody,
}

/// How [`Disk::open`] opens.
#[derive(Clone, Copy, Debug)]
pub struct How {
    pub others: Others,
    pub access: u32,
    pub share: u32,
    pub disposition: u32,
    pub delete: bool,
    pub unbuffered: bool,
}

pub fn full_path(name: &[u16]) -> Result<Vector<u16>, u32> {
    let name = Wide::of(name)?;
    let mut n = 260u32;
    loop {
        let mut buf = copied(&[0u16; 0])?;
        buf.try_reserve(n as usize).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        buf.resize(n as usize, 0);
        let got = k::GetFullPathNameW(name.ptr(), n, start_of_mut(&mut buf), GuestPtr::null());
        if got == 0 {
            return Err(last());
        }
        if got < n {
            buf.truncate(got as usize);
            return Ok(buf);
        }
        n = got + 1;
    }
}

/// A new name for a temporary file, in the user's directory for them.
pub fn temporary() -> Result<Vector<u16>, u32> {
    let mut dir = [0u16; 262];
    let n = k::GetTempPathW(262, start_of_mut(&mut dir));
    if n == 0 || n > 261 {
        return Err(hr::STG_E_PATHNOTFOUND);
    }
    let mut name = [0u16; 262];
    let prefix = Wide::from_str("~DF")?;
    if k::GetTempFileNameW(start_of(&dir), prefix.ptr(), 0, start_of_mut(&mut name)) == 0 {
        return Err(last());
    }
    text(start_of(&name))
}

impl Disk {
    pub fn open(name: &[u16], how: How) -> Result<Disk, u32> {
        let path = full_path(name)?;
        let named = Wide::of(&path)?;
        let delete = if how.delete { FILE_FLAG_DELETE_ON_CLOSE } else { 0 };
        let direct = if how.unbuffered { FILE_FLAG_NO_BUFFERING } else { 0 };
        let flags = FILE_ATTRIBUTE_NORMAL | delete | direct;
        let file = k::CreateFileW(
            named.ptr(),
            how.access,
            how.share,
            GuestPtr::null(),
            how.disposition,
            flags,
            FileHandle::NULL,
        );
        if file.is_invalid() {
            return Err(last());
        }
        let d = Disk { file: Opened(file), path, shared: how.others == Others::Readers, locked: false };
        let alone = if how.others == Others::Nobody { LOCKFILE_EXCLUSIVE_LOCK } else { 0 };
        if how.others != Others::Any
            && let Err(e) = d.lock_byte(READERS, alone | LOCKFILE_FAIL_IMMEDIATELY)
        {
            // Of the openings that are alone, one to read says it as a file
            // that is open does (run r1).
            let reads = alone != 0 && how.access & GENERIC_WRITE == 0;
            return Err(if reads && e == hr::STG_E_LOCKVIOLATION { hr::STG_E_SHAREVIOLATION } else { e });
        }
        Ok(d)
    }

    fn lock_byte(&self, at: u64, flags: u32) -> Result<(), u32> {
        let mut o = place_in_file(at);
        if k::LockFileEx(self.file.0, flags, 0, 1, 0, GuestPtr::of(&mut o)) == 0 { Err(last()) } else { Ok(()) }
    }

    fn unlock_byte(&self, at: u64) {
        let mut o = place_in_file(at);
        k::UnlockFileEx(self.file.0, 0, 1, 0, GuestPtr::of(&mut o));
    }

    /// For `STGM_PRIORITY`: nobody saves to the file until it is closed.
    pub fn keep(&self) -> Result<(), u32> {
        self.lock_byte(PRIORITY, 0)
    }

    fn seek(&self, to: u64) -> Result<(), u32> {
        if k::SetFilePointerEx(self.file.0, to, GuestPtr::null(), 0) == 0 { Err(last()) } else { Ok(()) }
    }

    /// The file's times: created, accessed, written.
    pub fn times(&self) -> [u64; 3] {
        let mut t = [0u64; 3];
        let at = start_of_mut(&mut t);
        k::GetFileTime(self.file.0, at, at.add(1), at.add(2));
        t
    }

    /// `SetFileTime`, a `None` left as it is.
    pub fn set_times(&self, t: [Option<u64>; 3]) -> Result<(), u32> {
        let mut v = t.map(Option::unwrap_or_default);
        let at = start_of_mut(&mut v);
        let place = |i: usize| if t[i].is_some() { at.add(i) } else { GuestPtr::null() };
        if k::SetFileTime(self.file.0, place(0), place(1), place(2)) == 0 { Err(last()) } else { Ok(()) }
    }
}

/// Byte `at` of a file, as the functions that lock one take it.
fn place_in_file(at: u64) -> Overlapped {
    Overlapped { offset: at as u32, offset_high: (at >> 32) as u32, ..Default::default() }
}

impl Bytes for Disk {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, u32> {
        self.seek(at)?;
        let mut done = 0;
        while done < buf.len() {
            let n = (buf.len() - done).min(1 << 30) as u32;
            let mut got = 0u32;
            let to = start_of_mut(&mut buf[done..]);
            if k::ReadFile(self.file.0, to, n, GuestPtr::of(&mut got), GuestPtr::null()) == 0 {
                return Err(last());
            }
            if got == 0 {
                break;
            }
            done += got as usize;
        }
        Ok(done)
    }

    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        self.seek(at)?;
        for part in data.chunks(1 << 30) {
            let mut put = 0u32;
            let n = part.len() as u32;
            if k::WriteFile(self.file.0, start_of(part), n, GuestPtr::of(&mut put), GuestPtr::null()) == 0 {
                return Err(last());
            }
            if put != n {
                return Err(hr::STG_E_MEDIUMFULL);
            }
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, u32> {
        let mut n = 0u64;
        if k::GetFileSizeEx(self.file.0, GuestPtr::of(&mut n)) == 0 { Err(last()) } else { Ok(n) }
    }

    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        self.seek(size)?;
        if k::SetEndOfFile(self.file.0) == 0 { Err(last()) } else { Ok(()) }
    }

    fn flush(&mut self) -> Result<(), u32> {
        if k::FlushFileBuffers(self.file.0) == 0 { Err(last()) } else { Ok(()) }
    }

    fn lock(&mut self, alone: bool) -> Result<(), u32> {
        if !self.shared {
            return Ok(());
        }
        // A save waits for the end of the priority openings, as Windows' does
        // (run r1), and lets the others read until then.
        if alone {
            self.lock_byte(PRIORITY, LOCKFILE_EXCLUSIVE_LOCK)?;
        }
        if let Err(e) = self.lock_byte(SAVING, if alone { LOCKFILE_EXCLUSIVE_LOCK } else { 0 }) {
            if alone {
                self.unlock_byte(PRIORITY);
            }
            return Err(e);
        }
        self.locked = alone;
        Ok(())
    }

    fn unlock(&mut self) {
        if self.shared {
            if core::mem::take(&mut self.locked) {
                self.unlock_byte(PRIORITY);
            }
            self.unlock_byte(SAVING);
        }
    }
}

/// The name in a `STATSTG` that a method filled in: it is ole32's to free.
pub fn stat_name(st: &StatStg) -> Option<CoTaskBlock> {
    taken::<u16>(GuestPtr::new(nt_types::wide(st.name)))
}

/// The program's `ILockBytes`.
#[derive(Debug)]
pub struct Program {
    bytes: Com<ILockBytes>,
    /// Others may have a storage in it too.
    shared: bool,
    locked: bool,
}

impl Drop for Program {
    fn drop(&mut self) {
        self.unlock();
    }
}

impl Program {
    pub fn new(bytes: Com<ILockBytes>, shared: bool) -> Self {
        Program { bytes, shared, locked: false }
    }

    fn stat(&self, flag: u32) -> Result<StatStg, u32> {
        let mut st = StatStg::default();
        check(self.bytes.ptr().stat(GuestPtr::of(&mut st), flag))?;
        Ok(st)
    }
}

impl Bytes for Program {
    /// Only when the byte array says it can (Learn, `ILockBytes`: what one
    /// without locks holds is not kept from others).
    fn lock(&mut self, _alone: bool) -> Result<(), u32> {
        if !self.shared || self.stat(1)?.locks_supported & LOCK_ONLYONCE == 0 {
            return Ok(());
        }
        match check(self.bytes.ptr().lock_region(SAVING, 1, LOCK_ONLYONCE)) {
            Ok(_) => self.locked = true,
            Err(hr::STG_E_LOCKVIOLATION) => return Err(hr::STG_E_LOCKVIOLATION),
            Err(_) => {}
        }
        Ok(())
    }

    fn unlock(&mut self) {
        if core::mem::take(&mut self.locked) {
            // It is the program's to say what a failure means.
            let _ = self.bytes.ptr().unlock_region(SAVING, 1, LOCK_ONLYONCE);
        }
    }

    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, u32> {
        let mut done = 0;
        while done < buf.len() {
            let n = (buf.len() - done).min(1 << 30) as u32;
            let mut got = 0u32;
            let to = start_of_mut(&mut buf[done..]);
            check(self.bytes.ptr().read_at(at + done as u64, to, n, GuestPtr::of(&mut got)))?;
            if got == 0 {
                break;
            }
            done += got.min(n) as usize;
        }
        Ok(done)
    }

    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        let mut done = 0;
        while done < data.len() {
            let n = (data.len() - done).min(1 << 30) as u32;
            let mut put = 0u32;
            let from = start_of(&data[done..]);
            check(self.bytes.ptr().write_at(at + done as u64, from, n, GuestPtr::of(&mut put)))?;
            if put == 0 {
                return Err(hr::STG_E_WRITEFAULT);
            }
            done += put.min(n) as usize;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, u32> {
        Ok(self.stat(1)?.size)
    }

    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        check(self.bytes.ptr().set_size(size)).map(|_| ())
    }

    fn flush(&mut self) -> Result<(), u32> {
        check(self.bytes.ptr().flush()).map(|_| ())
    }
}

/// The byte array of an open compound file.
#[derive(Debug)]
pub enum Source {
    Disk(Disk),
    Program(Program),
}

impl Source {
    fn get(&mut self) -> &mut dyn Bytes {
        match self {
            Source::Disk(d) => d,
            Source::Program(p) => p,
        }
    }

    fn disk(&self) -> Option<&Disk> {
        match self {
            Source::Disk(d) => Some(d),
            Source::Program(_) => None,
        }
    }

    pub fn is_file(&self) -> bool {
        self.disk().is_some()
    }

    /// The root storage's name: the file's path, or what the `ILockBytes`
    /// calls itself, if it does.
    pub fn name(&self) -> Result<Option<Vector<u16>>, u32> {
        if let Some(d) = self.disk() {
            return Ok(Some(copied(&d.path)?));
        }
        let Source::Program(p) = self else { return Ok(None) };
        stat_name(&p.stat(0)?).map(|name| text(place(&name))).transpose()
    }

    /// The times of the file: created, accessed, written.
    pub fn times(&self) -> Option<[u64; 3]> {
        self.disk().map(Disk::times)
    }

    pub fn set_times(&self, t: [Option<u64>; 3]) -> Result<(), u32> {
        self.disk().map_or(Ok(()), |d| d.set_times(t))
    }
}

impl Bytes for Source {
    fn read_at(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, u32> {
        self.get().read_at(at, buf)
    }
    fn write_at(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        self.get().write_at(at, data)
    }
    fn size(&mut self) -> Result<u64, u32> {
        self.get().size()
    }
    fn set_size(&mut self, size: u64) -> Result<(), u32> {
        self.get().set_size(size)
    }
    fn flush(&mut self) -> Result<(), u32> {
        self.get().flush()
    }
    fn lock(&mut self, alone: bool) -> Result<(), u32> {
        self.get().lock(alone)
    }
    fn unlock(&mut self) {
        self.get().unlock();
    }
}

/// Remove a file that could not be finished.
pub fn remove(path: &[u16]) {
    if let Ok(p) = Wide::of(path) {
        k::DeleteFileW(p.ptr());
    }
}

/// `StgSetTimes` on the file `name`.
pub fn set_file_times(name: &[u16], t: [Option<u64>; 3]) -> Result<(), u32> {
    // Writing attributes only: another opening does not stop it.
    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    let how = How {
        others: Others::Any,
        access: FILE_WRITE_ATTRIBUTES,
        share: 7,
        disposition: OPEN_EXISTING,
        delete: false,
        unbuffered: false,
    };
    Disk::open(name, how)?.set_times(t)
}
