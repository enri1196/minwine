//! The file to verify, read once: every answer about it, the state's message
//! included, is about the same bytes (D1362).

use certs::status;
use certs::trust::Verdict;
use guest_common::field;
use nt_types::abi::{WintrustData, WintrustFileInfo};

use crate::handle::{Handle, INVALID_HANDLE_VALUE, Owned};
use crate::imports as k;
use crate::ptr::{self, GuestPtr, start_of_mut};
use crate::{Bytes, bytes};

const WTD_CHOICE_FILE: u32 = 1;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const PAGE_READONLY: u32 = 2;
const FILE_MAP_READ: u32 = 4;
/// The largest file read (`limit wintrust-file-size`).
const MAX_FILE: u64 = 1 << 30;
/// Read, or mapped, at a time.
const PART: usize = 1 << 26;

/// What `WINTRUST_FILE_INFO` names.
#[derive(Clone, Copy)]
pub enum Subject {
    /// `hFile`: the file that the program has open (Learn: "the open file to be
    /// verified"), whatever the path says (run 52106714478, D1417).
    Open(Handle),
    /// `pcwszFilePath`, without an `hFile`.
    Path(GuestPtr<u16>),
}

impl Subject {
    /// The subject of `data`: a file with a path, which Learn asks for with an
    /// `hFile` too.
    pub fn of(data: GuestPtr<WintrustData>) -> Result<Subject, Verdict> {
        if field!(data, WintrustData.dw_union_choice).read() != WTD_CHOICE_FILE {
            return Err(Verdict::of(status::HRESULT_NOT_SUPPORTED));
        }
        let info = GuestPtr::<WintrustFileInfo>::new(nt_types::wide(field!(data, WintrustData.p_choice).read()));
        if info.is_null() || (field!(info, WintrustFileInfo.cb_struct).read() as usize) < size_of::<WintrustFileInfo>()
        {
            return Err(Verdict::of(status::E_INVALIDARG));
        }
        let path = field!(info, WintrustFileInfo.pcwsz_file_path).cast::<GuestPtr<u16>>().read();
        if path.is_null() {
            // The last error is run 52106714478's (D1417).
            return Err(Verdict::of(status::TRUST_E_SUBJECT_FORM_UNKNOWN));
        }
        let file = field!(info, WintrustFileInfo.h_file).cast::<Handle>().read();
        // INVALID_HANDLE_VALUE is no file, as NULL is (run 52106714478, D1417).
        Ok(if file.is_null() || file == INVALID_HANDLE_VALUE { Subject::Path(path) } else { Subject::Open(file) })
    }

    /// The whole file. One that cannot be read is `CRYPT_E_FILE_ERROR` by its
    /// path, and a subject of no known form by a handle (run 52106714478, D1417:
    /// the last errors; that they are the results too is inferred).
    pub fn read(self) -> Result<Bytes, Verdict> {
        let (r, unread) = match self {
            Subject::Open(file) => (read_mapped(file), status::TRUST_E_SUBJECT_FORM_UNKNOWN),
            Subject::Path(path) => (read_path(path), status::CRYPT_E_FILE_ERROR),
        };
        r.map_err(|e| Verdict::of(if e == status::ERROR_NOT_ENOUGH_MEMORY { e } else { unread }))
    }

    /// Is it a handle for overlapped I/O? Windows' digest reads without an
    /// `OVERLAPPED`, which fails on one, and is then a bad digest (run
    /// 52106714478, D1417).
    pub fn is_overlapped(self) -> bool {
        let Subject::Open(file) = self else { return false };
        let mut got = 0u32;
        k::ReadFile(file, GuestPtr::null(), 0, GuestPtr::of(&mut got), 0) == 0
            && ptr::last_error() == status::ERROR_INVALID_PARAMETER
    }
}

/// A buffer for all of `file`.
fn buffer_for(file: Handle) -> Result<Bytes, u32> {
    let mut size = 0u64;
    if k::GetFileSizeEx(file, GuestPtr::of(&mut size)) == 0 {
        return Err(ptr::last_error());
    }
    if size > MAX_FILE {
        return Err(status::ERROR_NOT_ENOUGH_MEMORY);
    }
    bytes(size as usize).ok_or(status::ERROR_NOT_ENOUGH_MEMORY)
}

fn read_path(path: GuestPtr<u16>) -> Result<Bytes, u32> {
    let h = k::CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, Handle::NULL);
    let file = Handle::from_wide(h);
    if file == INVALID_HANDLE_VALUE {
        return Err(ptr::last_error());
    }
    let file = Owned(file);
    let mut v = buffer_for(file.0)?;
    let mut at = 0usize;
    while at < v.len() {
        let want = (v.len() - at).min(PART) as u32;
        let mut got = 0u32;
        if k::ReadFile(file.0, start_of_mut(&mut v[at..]), want, GuestPtr::of(&mut got), 0) == 0 {
            return Err(ptr::last_error());
        }
        if got == 0 {
            v.truncate(at);
            break;
        }
        at += got as usize;
    }
    Ok(v)
}

/// A mapped part of a file, unmapped when dropped.
struct View(GuestPtr<u8>);

impl Drop for View {
    fn drop(&mut self) {
        k::UnmapViewOfFile(self.0);
    }
}

/// The program's `file`, through a mapping: a read would move the file pointer
/// that its other threads may be reading with, and would need an event if the
/// file is open for overlapped I/O.
fn read_mapped(file: Handle) -> Result<Bytes, u32> {
    let mut v = buffer_for(file)?;
    if v.is_empty() {
        return Ok(v);
    }
    let section = Handle::from_wide(k::CreateFileMappingW(file, 0, PAGE_READONLY, 0, 0, GuestPtr::null()));
    if section.is_null() {
        return Err(ptr::last_error());
    }
    let section = Owned(section);
    for (i, part) in v.chunks_mut(PART).enumerate() {
        // Below MAX_FILE, so the offset fits its low half.
        let view = GuestPtr::new(k::MapViewOfFile(section.0, FILE_MAP_READ, 0, (i * PART) as u32, part.len() as u64));
        if view.is_null() {
            return Err(ptr::last_error());
        }
        let view = View(view);
        ptr::read_bytes_into(view.0, part);
    }
    Ok(v)
}
