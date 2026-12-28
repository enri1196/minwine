//! `IStream` over a file (M11, D1324, D1466).
//!
//! The lock of a stream's position is held while the file is read or written, so
//! that two threads never get the same part. The kernel reads and writes the
//! program's buffer there: a bad address is an error of the call and no fault.

use alloc::vec::Vec;

use com::hr;
use guest_common::com::{Com, ISequentialStream, IStream, stream_seek};
use guest_common::object::{Answer, FALSE, OK, check, create};
use guest_common::{class, implement};
use nt_types::abi::{ByHandleFileInformation, Overlapped, StatStg};
use shell::legacy::find_file_name;
use shell::stgm::{self, NoSeek, Open};

use crate::handle::{FileHandle, Owned, Win32};
use crate::imports::{self as k, CoTaskBlock, CoTaskMem, HeapBlock, ProcessHeap, RwLock};
use crate::memory::STGTY_STREAM;
use crate::ptr::{self, GuestPtr, GuestSlice, keeping, start_of};
use crate::text::{Text, Unit};

const STATFLAG_NONAME: u32 = 1;
const ERROR_HANDLE_EOF: Win32 = Win32(38);
const ERROR_NEGATIVE_SEEK: u32 = 131;
/// How much `CopyTo` reads and writes at once, as Windows does (run C39).
const PART: usize = 0x1_0000;

/// The error of the call that has just failed.
fn last_error() -> u32 {
    hr::from_win32(k::GetLastError().0)
}

/// The answer of a function that has none but `BOOL`.
fn done(succeeded: u32) -> Result<(), u32> {
    if succeeded == 0 { Err(last_error()) } else { Ok(()) }
}

/// The place of a transfer or a lock.
fn place(at: u64) -> Overlapped {
    Overlapped { offset: at as u32, offset_high: (at >> 32) as u32, ..Default::default() }
}

struct FileStream {
    file: Owned<FileHandle>,
    /// What `Stat` calls it: the last part of the path that it was opened with.
    name: Vec<u16, ProcessHeap>,
    /// `STGM_*`.
    mode: u32,
    position: RwLock<u64>,
}

class! { FileStream in ProcessHeap { IStream } }

impl FileStream {
    fn read(&self, to: GuestPtr<u8>, len: u32) -> Result<u32, u32> {
        if !stgm::reads(self.mode) {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        let mut position = self.position.write();
        let (mut place, mut n) = (place(*position), 0u32);
        if k::ReadFile(self.file.get(), to, len, GuestPtr::of(&mut n), GuestPtr::of(&mut place)) == 0 {
            return if k::GetLastError() == ERROR_HANDLE_EOF { Ok(0) } else { Err(last_error()) };
        }
        *position += u64::from(n);
        Ok(n)
    }

    fn write(&self, from: GuestPtr<u8>, len: u32) -> Result<u32, u32> {
        if !stgm::writes(self.mode) {
            return Err(hr::STG_E_ACCESSDENIED);
        }
        if len == 0 {
            return Ok(0);
        }
        let mut position = self.position.write();
        let (mut place, mut n) = (place(*position), 0u32);
        done(k::WriteFile(self.file.get(), from, len, GuestPtr::of(&mut n), GuestPtr::of(&mut place)))?;
        *position += u64::from(n);
        Ok(n)
    }

    fn size(&self) -> Result<u64, u32> {
        let mut size = 0u64;
        done(k::GetFileSizeEx(self.file.get(), GuestPtr::of(&mut size)))?;
        Ok(size)
    }

    /// `block` by `block` to `to`, until `len` bytes are there or no more come: how
    /// many were read, how many were written, and what the program hears. A target
    /// that takes nothing any more has no room; Windows asks such a one for ever.
    fn copy(&self, to: GuestPtr<IStream>, len: u64, block: GuestPtr<u8>) -> (u64, u64, Answer) {
        let (mut taken, mut put) = (0, 0);
        while taken < len {
            let part = (len - taken).min(PART as u64) as u32;
            let n = match self.read(block, part) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => return (taken, put, Err(e)),
            };
            taken += u64::from(n);
            let mut at = 0;
            while at < n {
                let mut wrote = 0u32;
                let answer = to.base().write_bytes(block.add(at as usize), n - at, GuestPtr::of(&mut wrote));
                put += u64::from(wrote);
                at = at.saturating_add(wrote);
                if let Err(e) = check(answer) {
                    return (taken, put, Err(e));
                }
                if wrote == 0 {
                    return (taken, put, Err(hr::STG_E_MEDIUMFULL));
                }
            }
        }
        (taken, put, OK)
    }
}

implement! {
    IStream for FileStream {
        ISequentialStream {
            fn read_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>) {
                let n = s.read(data, len);
                if !read.is_null() {
                    read.write(n.unwrap_or(0));
                }
                if n? < len { FALSE } else { OK }
            }
            /// The count stays as it is when nothing could be written (run C38).
            fn write_bytes(s: Uncounted, data: GuestPtr<u8>, len: u32, written: GuestPtr<u32>) {
                let n = s.write(data, len)?;
                if !written.is_null() {
                    written.write(n);
                }
                if n < len { Err(hr::STG_E_MEDIUMFULL) } else { OK }
            }
        }
        IStream {
            /// A failure leaves the position, and the program's answer too (run C37).
            fn seek(s: Uncounted, distance: i64, origin: u32, to: GuestPtr<u64>) {
                let size = if origin == stream_seek::END { s.size()? } else { 0 };
                let new = {
                    let mut position = s.position.write();
                    let new = stgm::seek_file(*position, size, distance, origin).map_err(|e| match e {
                        NoSeek::Origin => hr::E_INVALIDARG,
                        NoSeek::Place => hr::from_win32(ERROR_NEGATIVE_SEEK),
                    })?;
                    *position = new;
                    new
                };
                if !to.is_null() {
                    to.write(new);
                }
                OK
            }
            fn set_size(s: Uncounted, size: u64) {
                const FILE_END_OF_FILE_INFO: u32 = 6;
                if !stgm::writes(s.mode) {
                    return Err(hr::STG_E_ACCESSDENIED);
                }
                let (mut size, bytes) = (size, size_of::<u64>() as u32);
                let info = GuestPtr::of(&mut size);
                done(k::SetFileInformationByHandle(s.file.get(), FILE_END_OF_FILE_INFO, info, bytes))?;
                OK
            }
            fn copy_to(s: Uncounted, to: GuestPtr<IStream>, len: u64, read: GuestPtr<u64>, written: GuestPtr<u64>) {
                let block = HeapBlock::new(PART as u64).ok_or(hr::STG_E_INSUFFICIENTMEMORY)?;
                let (mine, (taken, put, answer)) =
                    keeping((s.shared(), block), |(s, block)| s.copy(to, len, block.ptr()));
                drop(mine);
                for (count, n) in [(read, taken), (written, put)] {
                    if !count.is_null() {
                        count.write(n);
                    }
                }
                answer
            }
            /// Changes go to the file at once.
            fn commit(s: Uncounted, _flags: u32) {
                OK
            }
            fn revert(s: Uncounted) {
                Err(hr::E_NOTIMPL)
            }
            /// `LOCK_WRITE` lets others read what it locks, and any other kind nobody
            /// (run C38).
            fn lock_region(s: Uncounted, at: u64, len: u64, kind: u32) {
                const LOCK_WRITE: u32 = 1;
                const FAIL_IMMEDIATELY: u32 = 1;
                const EXCLUSIVE: u32 = 2;
                let how = FAIL_IMMEDIATELY | if kind == LOCK_WRITE { 0 } else { EXCLUSIVE };
                let mut place = place(at);
                let (low, high) = (len as u32, (len >> 32) as u32);
                match k::LockFileEx(s.file.get(), how, 0, low, high, GuestPtr::of(&mut place)) {
                    0 => Err(hr::STG_E_LOCKVIOLATION),
                    _ => OK,
                }
            }
            fn unlock_region(s: Uncounted, at: u64, len: u64, _kind: u32) {
                let mut place = place(at);
                match k::UnlockFileEx(s.file.get(), 0, len as u32, (len >> 32) as u32, GuestPtr::of(&mut place)) {
                    0 => Err(hr::STG_E_LOCKVIOLATION),
                    _ => OK,
                }
            }
            /// `reserved` has the file's attributes (run C37).
            fn stat(s: Uncounted, out: GuestPtr<StatStg>, flag: u32) {
                if out.is_null() {
                    return Err(hr::STG_E_INVALIDPOINTER);
                }
                let mut info = ByHandleFileInformation::default();
                done(k::GetFileInformationByHandle(s.file.get(), GuestPtr::of(&mut info)))?;
                let name = if flag & STATFLAG_NONAME != 0 {
                    GuestPtr::null()
                } else {
                    let name = GuestSlice::new(start_of(&s.name), s.name.len());
                    u16::copied::<CoTaskMem>(name).ok_or(hr::STG_E_INSUFFICIENTMEMORY)?.into_ptr()
                };
                let stat = StatStg {
                    name: name.arg(), // raw-address: a field of the structure
                    kind: STGTY_STREAM,
                    size: u64::from(info.file_size_high) << 32 | u64::from(info.file_size_low),
                    mtime: info.last_write_time,
                    ctime: info.creation_time,
                    atime: info.last_access_time,
                    mode: s.mode,
                    reserved: info.file_attributes,
                    ..Default::default()
                };
                ptr::give(out, stat, || drop(CoTaskBlock::from_ptr(name)));
                OK
            }
            fn clone(s: Uncounted, out: GuestPtr<GuestPtr<IStream>>) {
                out.write(GuestPtr::null());
                Err(hr::E_NOTIMPL)
            }
        }
    }
}

/// A stream over the file `path`, opened as `how` says. The path is a copy of
/// shcore's: the file that is opened is the one that `Stat` names.
pub fn stream(path: Text, how: Open, mode: u32) -> Result<Com<IStream>, u32> {
    let units = path.units();
    let last = find_file_name(&path);
    let name = GuestSlice::new(units.ptr().add(last), units.len() - last);
    let name = guest_common::to_vec_in!(name, ProcessHeap::new()).ok_or(hr::E_OUTOFMEMORY)?;
    let none = GuestPtr::null();
    let file = k::CreateFileW(path.ptr(), how.access, how.share, none, how.disposition, how.flags, FileHandle::NULL);
    let file = Owned::new(file).ok_or_else(last_error)?;
    Ok(create(FileStream { file, name, mode, position: RwLock::new(0) })?.into_com())
}
