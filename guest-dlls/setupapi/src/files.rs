//! The files INF files and cabinets are read from and copied to.

use alloc::vec::Vec;

use guest_common::handle::{FileHandle, Handle};
use nt_types::abi::{FileTime, VsFixedFileInfo};

use crate::error::{Error, done};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{GuestPtr, start_of, start_of_mut};
use crate::units::{self, Units, ascii, z};

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const NORMAL: u32 = 0x80;
/// Read-only, hidden, system and archive: what a cabinet can say of a file.
const FROM_A_CABINET: u32 = 0x27;

/// An open file, closed at its end.
struct File(FileHandle);

impl File {
    fn open(name: &[u16], access: u32, how: u32) -> Result<File, Error> {
        const SHARE_READ: u32 = 1;
        let share = if access == GENERIC_READ { SHARE_READ } else { 0 };
        let name = z(name)?;
        let h = k::CreateFileW(start_of(&name), access, share, GuestPtr::null(), how, NORMAL, Handle::NULL);
        if h == FileHandle::INVALID { Err(Error::last()) } else { Ok(File(h)) }
    }
}

impl Drop for File {
    fn drop(&mut self) {
        k::CloseHandle(self.0.into());
    }
}

/// All of a file.
pub fn read(name: &[u16]) -> Result<Vec<u8, ProcessHeap>, Error> {
    let file = File::open(name, GENERIC_READ, OPEN_EXISTING)?;
    let mut size = 0u64;
    done(k::GetFileSizeEx(file.0, GuestPtr::of(&mut size)))?;
    let mut bytes = Vec::new_in(ProcessHeap::new());
    let size = u32::try_from(size).map_err(|_| Error::NotEnoughMemory)?;
    bytes.try_reserve_exact(size as usize).map_err(|_| Error::NotEnoughMemory)?;
    bytes.resize(size as usize, 0);
    let mut n = 0;
    done(k::ReadFile(file.0, start_of_mut(&mut bytes), size, GuestPtr::of(&mut n), GuestPtr::null()))?;
    bytes.truncate(n as usize);
    Ok(bytes)
}

/// Write a cabinet's file, with its local date and time and its attributes.
pub fn write(name: &[u16], bytes: &[u8], date: u16, time: u16, attributes: u16) -> Result<(), Error> {
    let file = File::open(name, GENERIC_WRITE, CREATE_ALWAYS)?;
    let mut n = 0;
    let len = bytes.len() as u32;
    done(k::WriteFile(file.0, start_of(bytes), len, GuestPtr::of(&mut n), GuestPtr::null()))?;
    let (mut local, mut utc) = (FileTime::default(), FileTime::default());
    // A date that is none leaves the file with today's.
    if k::DosDateTimeToFileTime(date, time, GuestPtr::of(&mut local)) != 0
        && k::LocalFileTimeToFileTime(GuestPtr::of(&mut local), GuestPtr::of(&mut utc)) != 0
    {
        k::SetFileTime(file.0, GuestPtr::null(), GuestPtr::null(), GuestPtr::of(&mut utc));
    }
    drop(file);
    match u32::from(attributes) & FROM_A_CABINET {
        0 => Ok(()),
        some => done(k::SetFileAttributesW(start_of(&z(name)?), some)),
    }
}

/// A file of ours in the user's temporary folder, deleted at its end.
pub struct Temporary(Units);

impl Temporary {
    /// An empty one.
    pub fn new() -> Result<Temporary, Error> {
        /// `MAX_PATH`, the room `GetTempFileName` writes to.
        const ROOM: usize = 260;
        let folder = z(&filled(|to, room| k::GetTempPathW(room, to))?)?;
        let prefix = z(&ascii("STP")?)?;
        let mut name = [0u16; ROOM];
        if k::GetTempFileNameW(start_of(&folder), start_of(&prefix), 0, start_of_mut(&mut name)) == 0 {
            return Err(Error::last());
        }
        let len = name.iter().position(|&u| u == 0).unwrap_or(ROOM);
        units::join(&[&name[..len]]).map(Temporary)
    }

    pub fn name(&self) -> &[u16] {
        &self.0
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Ok(name) = z(&self.0) {
            // A cabinet's file may be read-only.
            k::SetFileAttributesW(start_of(&name), NORMAL);
            k::DeleteFileW(start_of(&name));
        }
    }
}

/// Is there a file or folder of this name?
pub fn exists(name: &[u16]) -> Result<bool, Error> {
    Ok(k::GetFileAttributesW(start_of(&z(name)?)) != u32::MAX)
}

/// Make the folder that `name` is in, and those it is in.
pub fn make_folder_of(name: &[u16]) -> Result<(), Error> {
    let Some(end) = name.iter().rposition(|&u| u == crate::text::BACKSLASH) else { return Ok(()) };
    let folder = &name[..end];
    if folder.len() <= 2 || exists(folder)? {
        return Ok(());
    }
    make_folder_of(folder)?;
    done(k::CreateDirectoryW(start_of(&z(folder)?), GuestPtr::null()))
}

/// The version in a file's fixed version information.
pub fn version(name: &[u16]) -> Result<Option<u64>, Error> {
    let name = z(name)?;
    let len = k::GetFileVersionInfoSizeW(start_of(&name), GuestPtr::null());
    if len == 0 {
        return Ok(None);
    }
    let mut block = Vec::new_in(ProcessHeap::new());
    block.try_reserve_exact(len as usize).map_err(|_| Error::NotEnoughMemory)?;
    block.resize(len as usize, 0u8);
    let root = z(&ascii("\\")?)?;
    let (mut at, mut n) = (GuestPtr::<VsFixedFileInfo>::null(), 0u32);
    if k::GetFileVersionInfoW(start_of(&name), 0, len, start_of_mut(&mut block)) == 0
        || k::VerQueryValueW(start_of(&block), start_of(&root), GuestPtr::of(&mut at), GuestPtr::of(&mut n)) == 0
        || (n as usize) < size_of::<VsFixedFileInfo>()
    {
        return Ok(None);
    }
    let info = at.read();
    Ok(Some(u64::from(info.file_version_ms) << 32 | u64::from(info.file_version_ls)))
}

/// What a function that fills a buffer and answers its length says, called once
/// for the length and once for the text.
pub fn filled(f: impl Fn(GuestPtr<u16>, u32) -> u32) -> Result<Units, Error> {
    let room = f(GuestPtr::null(), 0);
    let mut out = units::empty();
    out.try_reserve_exact(room as usize + 1).map_err(|_| Error::NotEnoughMemory)?;
    out.resize(room as usize + 1, 0);
    let n = f(start_of_mut(&mut out), room + 1);
    if n == 0 || n > room {
        return Err(Error::last());
    }
    out.truncate(n as usize);
    Ok(out)
}

pub fn system_folder() -> Result<Units, Error> {
    filled(k::GetSystemDirectoryW)
}

pub fn windows_folder() -> Result<Units, Error> {
    filled(k::GetSystemWindowsDirectoryW)
}

/// An absolute path for `name`.
pub fn full(name: &[u16]) -> Result<Units, Error> {
    let name = z(name)?;
    filled(|to, room| k::GetFullPathNameW(start_of(&name), room, to, GuestPtr::null()))
}
