//! Resource updates (M9 Task 41 slice 4, D666 item 4, D667 item 5, D668
//! item 1): `BeginUpdateResourceA/W`, `UpdateResourceA/W` and
//! `EndUpdateResourceA/W`, kernel32's own code on 26100 (r1 `exports`).
//! Every answer is native run r2 of `m9_resupdate_probe`'s.
//!
//! The handle owns an [`UpdateState`]: the full path, the file's bytes as
//! Begin read them (zero past the end up to a page, as a mapped view
//! reads) and the table of type, name and language to data, each a `Vec`
//! on the process heap (D682 item 1). The handle is the state's address,
//! checked against the live handles of [`UPDATES`] before anything reads
//! the state. Nothing touches the file before `EndUpdateResource`. A
//! commit writes the whole new image to a temporary file in the same
//! directory, flushes it and renames it over the original (D292's rename
//! rules: a target loaded as an image refuses with ERROR_ACCESS_DENIED, r2
//! `loaded`); a failure at any step removes the temporary file and leaves
//! the original as it was. The writer is `pe_core`'s (D682 item 5).

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr};

use crate::imports::{self, ProcessHeap};

use nt_types::{Ptr, SPtr};
use pe_core::resource_write::{self, ImageError, Key};

const ERROR_FILE_INVALID: u32 = 1006;
const ERROR_BAD_EXE_FORMAT: u32 = 193;
const ERROR_WRITE_PROTECT: u32 = 19;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INTERNAL_ERROR: u32 = 1359;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const SHARE_ALL: u32 = 7;
const OPEN_EXISTING: u32 = 3;
const CREATE_ALWAYS: u32 = 2;
const FILE_ATTRIBUTE_READONLY: u32 = 1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const INVALID: u64 = u64::MAX;
const MOVEFILE_REPLACE_EXISTING: u32 = 1;
const MOVEFILE_WRITE_THROUGH: u32 = 8;

/// The largest file Begin reads.
const MAX_FILE: u64 = 1 << 30;
/// The page size Begin's view is rounded to.
const PAGE: u64 = 0x1000;
/// `GetTempFileNameW`'s buffer: `MAX_PATH` units and room to spare.
const TEMP_UNITS: usize = 262;

/// A process-heap `Vec`.
type HeapVec<T> = Vec<T, ProcessHeap>;

/// What a handle holds between Begin and End.
struct UpdateState {
    /// The file's full path, NUL-terminated.
    path: HeapVec<u16>,
    /// The file's bytes, zero past its end up to a page.
    view: HeapVec<u8>,
    /// The file's length, at most `view.len()`.
    file_len: usize,
    /// `resource_write`'s record table.
    table: HeapVec<u8>,
}

/// The live handles: Update and End find theirs here before reading it.
static UPDATES: Table<Box<UpdateState, ProcessHeap>, 256> = Table::new();

fn fail<T: Default>(e: u32) -> T {
    imports::SetLastError(e);
    T::default()
}

/// `n` zeros on the process heap, or `None` when it is out of memory.
fn zeros<T: Copy + Default>(n: usize) -> Option<HeapVec<T>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).ok()?;
    v.resize(n, T::default());
    Some(v)
}

/// The address of a buffer of ours, as the guest pointer an API takes.
fn addr<T>(v: &[T]) -> u64 {
    v.as_ptr() as u64
}

impl UpdateState {
    /// Append a record to the table; false when out of memory or a name is
    /// too long to store.
    fn append(table: &mut HeapVec<u8>, ty: &Key<'_>, name: &Key<'_>, lang: u16, data: &[u8]) -> bool {
        let Some(n) = resource_write::record_len(ty, name, data.len()) else { return false };
        let at = table.len();
        if table.try_reserve(n).is_err() {
            return false;
        }
        table.resize(at + n, 0);
        resource_write::put_record(&mut table[at..], ty, name, lang, data);
        true
    }
}

/// The file's bytes into a buffer rounded up to a page, zero past the
/// end; with the file's length.
fn read_file(path: &[u16]) -> Result<(HeapVec<u8>, usize), u32> {
    let f = imports::CreateFileW(addr(path), GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
    if f == INVALID {
        return Err(imports::GetLastError());
    }
    let r = (|| {
        let mut size = 0u64;
        if imports::GetFileSizeEx(f, ptr::addr_of(&mut size)) == 0 {
            return Err(imports::GetLastError());
        }
        // An empty file cannot be mapped (r2 `empty`: 1006).
        if size == 0 {
            return Err(ERROR_FILE_INVALID);
        }
        if size > MAX_FILE {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        let mut view = zeros::<u8>(size.next_multiple_of(PAGE) as usize).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let mut at = 0u64;
        while at < size {
            let mut got = 0u32;
            let want = (size - at).min(1 << 24) as u32;
            let dst = view.as_mut_ptr() as u64 + at;
            if imports::ReadFile(f, dst, want, ptr::addr_of(&mut got), 0) == 0 || got == 0 {
                let e = imports::GetLastError();
                return Err(if e == 0 { ERROR_FILE_INVALID } else { e });
            }
            at += got as u64;
        }
        Ok((view, size as usize))
    })();
    imports::CloseHandle(f);
    r
}

/// `HANDLE BeginUpdateResourceW(LPCWSTR pFileName, BOOL bDeleteExistingResources)`
#[unsafe(no_mangle)]
pub extern "system" fn BeginUpdateResourceW(name: Ptr, delete_existing: u32) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let units = imports::GetFullPathNameW(name, 0, 0, 0);
    if units == 0 {
        return fail(imports::GetLastError());
    }
    let saved = imports::GetLastError();
    match begin(name, units, delete_existing != 0) {
        Ok(h) => {
            // Success leaves the last error as it was (r2 `begin ok 0`).
            imports::SetLastError(saved);
            h
        }
        Err(e) => fail(e),
    }
}

fn begin(name: u64, units: u32, delete_existing: bool) -> Result<u64, u32> {
    let mut path = zeros::<u16>(units as usize + 1).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    if imports::GetFullPathNameW(name, units, path.as_mut_ptr() as u64, 0) == 0 {
        return Err(imports::GetLastError());
    }
    // A read-only file and a directory: ERROR_WRITE_PROTECT (r2 `readonly`,
    // `dirpath`); a missing file its open's error (r2 `missing`: 2).
    let attrs = imports::GetFileAttributesW(addr(&path));
    if attrs == u32::MAX {
        return Err(imports::GetLastError());
    }
    if attrs & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_DIRECTORY) != 0 {
        return Err(ERROR_WRITE_PROTECT);
    }
    let (view, file_len) = read_file(&path)?;
    if resource_write::check_image(&view).is_err() {
        return Err(ERROR_BAD_EXE_FORMAT);
    }
    let mut state = UpdateState { path, view, file_len, table: Vec::new_in(ProcessHeap::new()) };
    if !delete_existing {
        let mut ok = true;
        let UpdateState { view, file_len, table, .. } = &mut state;
        let _ = resource_write::existing(&view[..*file_len], |ty, name, lang, data| {
            ok &= UpdateState::append(table, &ty, &name, lang, data);
        });
        if !ok {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
    }
    // try_box! keeps an allocation failure ERROR_NOT_ENOUGH_MEMORY, as the
    // raw block before D682 gave (`Box::try_new_in` is not stable in 1.100).
    let state = guest_common::try_box!(state, ProcessHeap::new()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    UPDATES.insert(state).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)
}

/// `HANDLE BeginUpdateResourceA(LPCSTR pFileName, BOOL bDeleteExistingResources)`
#[unsafe(no_mangle)]
pub extern "system" fn BeginUpdateResourceA(name: Ptr, delete_existing: u32) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    match ansi(name) {
        Some(w) => BeginUpdateResourceW(nt_types::narrow(addr(&w)), delete_existing),
        None => fail(ERROR_NOT_ENOUGH_MEMORY),
    }
}

/// The ANSI string at `s`, NUL included, as UTF-16.
fn ansi(s: u64) -> Option<HeapVec<u16>> {
    let n = ptr::strlen(s) as i32 + 1;
    let units = imports::MultiByteToWideChar(0, 0, s, n, 0, 0).max(1);
    let mut w = zeros::<u16>(units as usize)?;
    imports::MultiByteToWideChar(0, 0, s, n, w.as_mut_ptr() as u64, units);
    Some(w)
}

/// The UTF-16 string at `s` upper-cased, without its NUL, as the
/// little-endian bytes a key holds (r2 `names`: "MiXed" is stored as
/// "MIXED", "#123" stays a name).
fn upper(s: u64) -> Option<HeapVec<u8>> {
    let s = ptr::wide_str(GuestPtr::new(s));
    let mut w = Vec::new_in(ProcessHeap::new());
    w.try_reserve_exact(2 * s.len()).ok()?;
    for u in s.iter() {
        w.extend_from_slice(&imports::RtlUpcaseUnicodeChar(u).to_le_bytes());
    }
    Some(w)
}

/// A type or name argument: an ID (`IS_INTRESOURCE`), or its upper-cased
/// string.
enum KeyArg {
    Id(u16),
    Name(HeapVec<u8>),
}

impl KeyArg {
    fn of(v: u64) -> Option<KeyArg> {
        if v >> 16 == 0 { Some(KeyArg::Id(v as u16)) } else { upper(v).map(KeyArg::Name) }
    }

    fn key(&self) -> Key<'_> {
        match self {
            KeyArg::Id(id) => Key::Id(*id),
            KeyArg::Name(s) => Key::Name(s),
        }
    }
}

/// `BOOL UpdateResourceW(HANDLE hUpdate, LPCWSTR lpType, LPCWSTR lpName,
/// WORD wLanguage, LPVOID lpData, DWORD cb)`: NULL data with size 0
/// deletes; NULL data with a size, data with size 0, an unknown handle or
/// a deletion of a resource the table lacks give 87 (r2 `delete`,
/// `badhandle`). Replacing or adding appends the new record.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateResourceW(h: SPtr, ty: Ptr, name: Ptr, lang: u16, data: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let ty = nt_types::wide(ty);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    if !UPDATES.contains(h) || (data == 0) != (size == 0) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (Some(kt), Some(kn)) = (KeyArg::of(ty), KeyArg::of(name)) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    };
    let (t, n) = (kt.key(), kn.key());
    // The new record is built from the caller's bytes before the table's
    // lock is taken: reading `lpData` may fault or take long, and neither
    // may happen while every handle's updates wait on the lock. The bytes
    // are copied in first, so no Rust slice spans the program's buffer
    // (D688 rule 7).
    let mut record = Vec::new_in(ProcessHeap::new());
    if data != 0 {
        let Some(mut bytes) = zeros::<u8>(size as usize) else {
            return fail(ERROR_NOT_ENOUGH_MEMORY);
        };
        ptr::read_bytes_into(GuestPtr::new(data), &mut bytes);
        if !UpdateState::append(&mut record, &t, &n, lang, &bytes) {
            return fail(ERROR_NOT_ENOUGH_MEMORY);
        }
    }
    let r = UPDATES.with(h, |state| {
        let table = &mut state.table;
        if data == 0 {
            return if resource_write::kill(table, &t, &n, lang) == 0 { Err(ERROR_INVALID_PARAMETER) } else { Ok(()) };
        }
        // The old record goes once the new one is in (a failed append
        // changes nothing): kill the live ones before the new record.
        let before = table.len();
        if table.try_reserve(record.len()).is_err() {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        table.extend_from_slice(&record);
        resource_write::kill(&mut table[..before], &t, &n, lang);
        Ok(())
    });
    match r {
        Some(Ok(())) => 1,
        Some(Err(e)) => fail(e),
        // Ended by another thread since the check above.
        None => fail(ERROR_INVALID_PARAMETER),
    }
}

/// `BOOL UpdateResourceA(HANDLE hUpdate, LPCSTR lpType, LPCSTR lpName,
/// WORD wLanguage, LPVOID lpData, DWORD cb)`: strings in the ANSI code
/// page, then as UpdateResourceW (r2 `ansi`).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateResourceA(h: SPtr, ty: Ptr, name: Ptr, lang: u16, data: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let ty = nt_types::wide(ty);
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    let conv = |v: u64| if v >> 16 == 0 { Some(None) } else { ansi(v).map(Some) };
    match (conv(ty), conv(name)) {
        (Some(t), Some(n)) => UpdateResourceW(
            nt_types::narrow(h),
            t.as_deref().map_or(nt_types::narrow(ty), |b| nt_types::narrow(addr(b))),
            n.as_deref().map_or(nt_types::narrow(name), |b| nt_types::narrow(addr(b))),
            lang,
            nt_types::narrow(data),
            size,
        ),
        _ => fail(ERROR_NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL EndUpdateResourceW(HANDLE hUpdate, BOOL fDiscard)`: NULL 87, an
/// unknown handle 6 (r2 `badhandle`); the handle is freed either way.
#[unsafe(no_mangle)]
pub extern "system" fn EndUpdateResourceW(h: SPtr, discard: u32) -> u32 {
    let h = nt_types::wide_s(h);
    if h == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some(state) = UPDATES.remove(h) else {
        return fail(ERROR_INVALID_HANDLE);
    };
    let saved = imports::GetLastError();
    let r = if discard != 0 { Ok(()) } else { commit(&state) };
    drop(state);
    match r {
        Ok(()) => {
            // Success leaves the last error as it was (r2 `end 1 0`).
            imports::SetLastError(saved);
            1
        }
        Err(e) => fail(e),
    }
}

/// `BOOL EndUpdateResourceA(HANDLE hUpdate, BOOL fDiscard)`
#[unsafe(no_mangle)]
pub extern "system" fn EndUpdateResourceA(h: SPtr, discard: u32) -> u32 {
    let h = nt_types::wide_s(h);
    EndUpdateResourceW(nt_types::narrow(h), discard)
}

fn commit(state: &UpdateState) -> Result<(), u32> {
    let t = &state.table;
    if resource_write::emptied_name(t) {
        return Err(ERROR_INTERNAL_ERROR);
    }
    let mut order = zeros::<u32>(resource_write::live_count(t)).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    resource_write::sort(t, &mut order);
    let tree = resource_write::tree_len(t, &order).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let plan = resource_write::plan(&state.view, tree).map_err(|e| match e {
        ImageError::NotPe => ERROR_BAD_EXE_FORMAT,
        ImageError::Layout => ERROR_INTERNAL_ERROR,
    })?;
    let mut out = zeros::<u8>(plan.out_len()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    resource_write::write_image(&state.view, &plan, &mut out).map_err(|_| ERROR_INTERNAL_ERROR)?;
    resource_write::write_tree(t, &order, plan.rva, &mut out[plan.raw as usize..]).ok_or(ERROR_INTERNAL_ERROR)?;
    replace(&state.path, &out)
}

/// Write `data` to a temporary file beside `path` (NUL-terminated), flush
/// it and rename it over `path`; on failure the temporary file goes.
fn replace(path: &[u16], data: &[u8]) -> Result<(), u32> {
    let len = path.iter().position(|&u| u == 0).unwrap_or(path.len());
    let cut = path[..len].iter().rposition(|&u| u == u16::from(b'\\')).unwrap_or(0);
    let mut dir = zeros::<u16>(cut + 1).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    dir[..cut].copy_from_slice(&path[..cut]);
    let mut tmp = [0u16; TEMP_UNITS];
    let prefix = [u16::from(b'R'), u16::from(b'C'), u16::from(b'X'), 0];
    if imports::GetTempFileNameW(addr(&dir), addr(&prefix), 0, tmp.as_mut_ptr() as u64) == 0 {
        return Err(imports::GetLastError());
    }
    let r = (|| {
        let f = imports::CreateFileW(addr(&tmp), GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
        if f == INVALID {
            return Err(imports::GetLastError());
        }
        let mut ok = true;
        let mut rest = data;
        while ok && !rest.is_empty() {
            let mut put = 0u32;
            let want = rest.len().min(1 << 24) as u32;
            ok = imports::WriteFile(f, addr(rest), want, ptr::addr_of(&mut put), 0) != 0 && put != 0;
            rest = &rest[(put as usize).min(rest.len())..];
        }
        ok = ok && imports::FlushFileBuffers(f) != 0;
        let e = imports::GetLastError();
        imports::CloseHandle(f);
        if !ok {
            return Err(e);
        }
        if imports::MoveFileExW(addr(&tmp), addr(path), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) == 0 {
            return Err(imports::GetLastError());
        }
        Ok(())
    })();
    if r.is_err() {
        imports::DeleteFileW(addr(&tmp));
    }
    r
}
