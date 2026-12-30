//! Paths and files.

use alloc::vec::Vec;

use guest_common::ptr::{GuestSlice, start_of, start_of_mut, wide_str};
use nt_types::abi::{VsFixedFileInfo, Win32FindDataW};

use crate::error::{E_OUTOFMEMORY, INSUFFICIENT_BUFFER, R, done, last};
use crate::imports::{self as k, ProcessHeap};
use crate::{FileHandle, GuestPtr, Handle};

/// UTF-16 text.
pub type Units = Vec<u16, ProcessHeap>;

pub fn empty<T>() -> Vec<T, ProcessHeap> {
    Vec::new_in(ProcessHeap::new())
}

pub fn push<T>(to: &mut Vec<T, ProcessHeap>, value: T) -> R<()> {
    to.try_reserve(1).map_err(|_| E_OUTOFMEMORY)?;
    to.push(value);
    Ok(())
}

pub fn append<T>(to: &mut Vec<T, ProcessHeap>, more: impl IntoIterator<Item = T>) -> R<()> {
    more.into_iter().try_for_each(|u| push(to, u))
}

pub fn copy(text: &[u16]) -> R<Units> {
    let mut out = empty();
    append(&mut out, text.iter().copied())?;
    Ok(out)
}

/// What the program wrote at `from`, to its NUL.
pub fn given(from: GuestPtr<u16>) -> R<Units> {
    let mut out = empty();
    append(&mut out, wide_str(from).iter())?;
    Ok(out)
}

/// Zeros to be filled in.
fn room<T: Copy + Default>(n: usize) -> R<Vec<T, ProcessHeap>> {
    let mut out = empty();
    out.try_reserve_exact(n).map_err(|_| E_OUTOFMEMORY)?;
    out.resize(n, T::default());
    Ok(out)
}

/// Give `text` in a buffer whose room in characters is at `units`, which gets
/// the characters it takes, the NUL among them.
pub fn give(text: &[u16], to: GuestPtr<u16>, units: GuestPtr<u32>) -> R<()> {
    let room = units.read() as usize;
    units.write(text.len() as u32 + 1);
    if to.is_null() || room <= text.len() {
        return Err(INSUFFICIENT_BUFFER);
    }
    GuestSlice::new(to, text.len()).copy_from(text);
    to.add(text.len()).write(0);
    Ok(())
}

/// A path being put together: always with its NUL.
pub struct Path(Units);

impl Path {
    pub fn windows() -> R<Path> {
        const LONGEST: usize = 260;
        let mut out = room(LONGEST)?;
        let n = k::GetSystemWindowsDirectoryW(start_of_mut(&mut out), LONGEST as u32) as usize;
        if n == 0 || n >= LONGEST {
            return Err(last());
        }
        out.truncate(n + 1);
        Ok(Path(out))
    }

    pub fn of(text: &[u16]) -> R<Path> {
        let mut out = copy(text)?;
        push(&mut out, 0)?;
        Ok(Path(out))
    }

    /// The path and more of it.
    pub fn with(&self, more: &str) -> R<Path> {
        let mut out = copy(self.get())?;
        append(&mut out, more.encode_utf16())?;
        push(&mut out, 0)?;
        Ok(Path(out))
    }

    /// `name` in the folder.
    pub fn child(&self, name: &[u16]) -> R<Path> {
        let mut out = copy(self.get())?;
        push(&mut out, u16::from(b'\\'))?;
        append(&mut out, name.iter().copied())?;
        push(&mut out, 0)?;
        Ok(Path(out))
    }

    pub fn get(&self) -> &[u16] {
        &self.0[..self.0.len() - 1]
    }

    pub fn at(&self) -> GuestPtr<u16> {
        start_of(&self.0)
    }

    pub fn exists(&self) -> bool {
        k::GetFileAttributesW(self.at()) != u32::MAX
    }

    /// Make the folder, in one that is there.
    pub fn make(&self) -> R<()> {
        if self.exists() { Ok(()) } else { done(k::CreateDirectoryW(self.at(), GuestPtr::null())) }
    }
}

/// A search for files, closed at its end.
struct Search(Handle);

impl Drop for Search {
    fn drop(&mut self) {
        k::FindClose(self.0);
    }
}

/// The folders in `folder`; none in one that is not there.
pub fn folders(folder: &Path) -> R<Vec<Units, ProcessHeap>> {
    const DIRECTORY: u32 = 0x10;
    let mut out = empty();
    let mut data = Win32FindDataW::default();
    let search = k::FindFirstFileW(folder.with(r"\*")?.at(), GuestPtr::of(&mut data));
    if search == Handle::INVALID {
        return Ok(out);
    }
    let search = Search(search);
    loop {
        let name = data.file_name.split(|&u| u == 0).next().unwrap_or_default();
        if data.file_attributes & DIRECTORY != 0 && name.iter().any(|&u| u != u16::from(b'.')) {
            push(&mut out, copy(name)?)?;
        }
        if k::FindNextFileW(search.0, GuestPtr::of(&mut data)) == 0 {
            return Ok(out);
        }
    }
}

/// An open file, closed at its end.
struct File(FileHandle);

impl File {
    fn open(path: &Path) -> R<File> {
        const GENERIC_READ: u32 = 0x8000_0000;
        const SHARE_READ_DELETE: u32 = 5;
        const OPEN_EXISTING: u32 = 3;
        let (none, how) = (GuestPtr::null(), OPEN_EXISTING);
        let h = k::CreateFileW(path.at(), GENERIC_READ, SHARE_READ_DELETE, none, how, 0, Handle::NULL);
        if h.is_invalid() { Err(last()) } else { Ok(File(h)) }
    }

    fn size(&self) -> R<u64> {
        let mut size = 0u64;
        done(k::GetFileSizeEx(self.0, GuestPtr::of(&mut size)))?;
        Ok(size)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        k::CloseHandle(self.0.into());
    }
}

pub fn size(path: &Path) -> R<u64> {
    File::open(path)?.size()
}

/// All of a file.
pub fn read(path: &Path) -> R<Vec<u8, ProcessHeap>> {
    let file = File::open(path)?;
    let size = u32::try_from(file.size()?).map_err(|_| E_OUTOFMEMORY)?;
    let mut bytes = room(size as usize)?;
    let mut n = 0u32;
    done(k::ReadFile(file.0, start_of_mut(&mut bytes), size, GuestPtr::of(&mut n), GuestPtr::null()))?;
    bytes.truncate(n as usize);
    Ok(bytes)
}

/// The version in a file's fixed version information; 0 for none.
pub fn version(path: &Path) -> R<u64> {
    let len = k::GetFileVersionInfoSizeW(path.at(), GuestPtr::null());
    let mut block = room(len as usize)?;
    let root = [u16::from(b'\\'), 0];
    let (mut at, mut n) = (nt_types::Ptr::default(), 0u32);
    if len == 0
        || k::GetFileVersionInfoW(path.at(), 0, len, start_of_mut(&mut block)) == 0
        || k::VerQueryValueW(start_of(&block), start_of(&root), GuestPtr::of(&mut at), GuestPtr::of(&mut n)) == 0
        || (n as usize) < size_of::<VsFixedFileInfo>()
    {
        return Ok(0);
    }
    let info = GuestPtr::<VsFixedFileInfo>::new(nt_types::wide(at)).read();
    Ok(u64::from(info.file_version_ms) << 32 | u64::from(info.file_version_ls))
}
