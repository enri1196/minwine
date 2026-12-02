//! Resource updates (M9 Task 41 slice 4, D666 item 4, D667 item 5, D668
//! item 1): `BeginUpdateResourceA/W`, `UpdateResourceA/W` and
//! `EndUpdateResourceA/W`, kernel32's own code on 26100 (r1 `exports`).
//! Every answer is native run r2 of `m9_resupdate_probe`'s.
//!
//! The handle holds the full path, the file's bytes as Begin read them
//! (zero past the end up to a page, as a mapped view reads) and the table
//! of type, name and language to data; nothing touches the file before
//! `EndUpdateResource`. A commit writes the whole new image to a temporary
//! file in the same directory, flushes it and renames it over the
//! original (D292's rename rules: a target loaded as an image refuses with
//! ERROR_ACCESS_DENIED, r2 `loaded`); a failure at any step removes the
//! temporary file and leaves the original as it was. The writer is
//! `crates/pe`'s, shared by `#[path]`.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr;

use crate::imports;

#[allow(dead_code)]
#[path = "../../../crates/pe/src/resource_write.rs"]
mod resource_write;

use resource_write::{ImageError, Key};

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

const MAGIC: u64 = u64::from_le_bytes(*b"RsUpdate");
// The handle's block.
const H_MAGIC: u64 = 0;
const H_PATH: u64 = 8;
const H_VIEW: u64 = 16;
const H_VIEW_LEN: u64 = 24;
const H_FILE_LEN: u64 = 32;
const H_TABLE: u64 = 40;
const H_TABLE_LEN: u64 = 48;
const H_TABLE_CAP: u64 = 56;
const H_SIZE: u64 = 64;

/// The live handles: Update and End check theirs here before reading it.
static LIVE: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];

fn alloc(n: u64) -> u64 {
    imports::HeapAlloc(imports::GetProcessHeap(), 0, n.max(1))
}

fn free(p: u64) {
    if p != 0 {
        imports::HeapFree(imports::GetProcessHeap(), 0, p);
    }
}

fn fail<T: Default>(e: u32) -> T {
    imports::SetLastError(e);
    T::default()
}

fn register(h: u64) -> bool {
    LIVE.iter().any(|s| s.compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire).is_ok())
}

fn is_live(h: u64) -> bool {
    h != 0 && LIVE.iter().any(|s| s.load(Ordering::Acquire) == h)
}

/// Remove `h` from the live handles; whether it was one.
fn unregister(h: u64) -> bool {
    h != 0 && LIVE.iter().any(|s| s.compare_exchange(h, 0, Ordering::AcqRel, Ordering::Acquire).is_ok())
}

fn release(h: u64) {
    for f in [H_PATH, H_VIEW, H_TABLE] {
        free(ptr::read_u64(h + f));
    }
    ptr::write_u64(h + H_MAGIC, 0);
    free(h);
}

/// The file's bytes into a block rounded up to a page, zero past the end;
/// (block, page-rounded length, file length).
fn read_file(path: u64) -> Result<(u64, u64, u64), u32> {
    let f = imports::CreateFileW(path, GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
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
        let view_len = size.div_ceil(0x1000) * 0x1000;
        let view = alloc(view_len);
        if view == 0 {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        ptr::fill(view, view_len, 0);
        let mut at = 0u64;
        while at < size {
            let mut got = 0u32;
            let want = (size - at).min(1 << 24) as u32;
            if imports::ReadFile(f, view + at, want, ptr::addr_of(&mut got), 0) == 0 || got == 0 {
                let e = imports::GetLastError();
                free(view);
                return Err(if e == 0 { ERROR_FILE_INVALID } else { e });
            }
            at += got as u64;
        }
        Ok((view, view_len, size))
    })();
    imports::CloseHandle(f);
    r
}

/// The table's room for `n` more bytes; its new end's offset.
fn reserve(h: u64, n: usize) -> Option<u64> {
    let (t, len, cap) = (ptr::read_u64(h + H_TABLE), ptr::read_u64(h + H_TABLE_LEN), ptr::read_u64(h + H_TABLE_CAP));
    let need = len.checked_add(n as u64)?;
    if need > cap {
        let new_cap = need.max(cap.saturating_mul(2)).max(4096);
        let nt = alloc(new_cap);
        if nt == 0 {
            return None;
        }
        if len != 0 {
            ptr::copy(nt, t, len);
        }
        free(t);
        ptr::write_u64(h + H_TABLE, nt);
        ptr::write_u64(h + H_TABLE_CAP, new_cap);
    }
    ptr::write_u64(h + H_TABLE_LEN, need);
    Some(len)
}

fn table<'a>(h: u64) -> &'a mut [u8] {
    let t = ptr::read_u64(h + H_TABLE);
    let n = ptr::read_u64(h + H_TABLE_LEN) as usize;
    if t == 0 { &mut [] } else { ptr::bytes_mut(t, n) }
}

fn append(h: u64, ty: &Key<'_>, name: &Key<'_>, lang: u16, data: &[u8]) -> bool {
    let Some(n) = resource_write::record_len(ty, name, data.len()) else { return false };
    let Some(at) = reserve(h, n) else { return false };
    let t = table(h);
    resource_write::put_record(&mut t[at as usize..], ty, name, lang, data);
    true
}

/// `HANDLE BeginUpdateResourceW(LPCWSTR pFileName, BOOL bDeleteExistingResources)`
#[unsafe(no_mangle)]
pub extern "system" fn BeginUpdateResourceW(name: u64, delete_existing: u32) -> u64 {
    if name == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let units = imports::GetFullPathNameW(name, 0, 0, 0);
    if units == 0 {
        return fail(imports::GetLastError());
    }
    let saved = imports::GetLastError();
    let path = alloc(2 * units as u64 + 2);
    if path == 0 {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    }
    let r = begin(path, name, units, delete_existing != 0);
    match r {
        Ok(h) => {
            // Success leaves the last error as it was (r2 `begin ok 0`).
            imports::SetLastError(saved);
            h
        }
        Err(e) => {
            free(path);
            fail(e)
        }
    }
}

fn begin(path: u64, name: u64, units: u32, delete_existing: bool) -> Result<u64, u32> {
    if imports::GetFullPathNameW(name, units, path, 0) == 0 {
        return Err(imports::GetLastError());
    }
    // A read-only file and a directory: ERROR_WRITE_PROTECT (r2 `readonly`,
    // `dirpath`); a missing file its open's error (r2 `missing`: 2).
    let attrs = imports::GetFileAttributesW(path);
    if attrs == u32::MAX {
        return Err(imports::GetLastError());
    }
    if attrs & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_DIRECTORY) != 0 {
        return Err(ERROR_WRITE_PROTECT);
    }
    let (view, view_len, file_len) = read_file(path)?;
    let bytes = ptr::bytes(view, view_len as usize);
    if resource_write::check_image(bytes).is_err() {
        free(view);
        return Err(ERROR_BAD_EXE_FORMAT);
    }
    let h = alloc(H_SIZE);
    if h == 0 {
        free(view);
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    ptr::fill(h, H_SIZE, 0);
    ptr::write_u64(h + H_MAGIC, MAGIC);
    ptr::write_u64(h + H_PATH, path);
    ptr::write_u64(h + H_VIEW, view);
    ptr::write_u64(h + H_VIEW_LEN, view_len);
    ptr::write_u64(h + H_FILE_LEN, file_len);
    if !delete_existing {
        let mut ok = true;
        let file = ptr::bytes(view, file_len as usize);
        let _ = resource_write::existing(file, |ty, name, lang, data| {
            ok &= append(h, &ty, &name, lang, data);
        });
        if !ok {
            ptr::write_u64(h + H_PATH, 0);
            release(h);
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
    }
    if !register(h) {
        ptr::write_u64(h + H_PATH, 0);
        release(h);
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    Ok(h)
}

/// `HANDLE BeginUpdateResourceA(LPCSTR pFileName, BOOL bDeleteExistingResources)`
#[unsafe(no_mangle)]
pub extern "system" fn BeginUpdateResourceA(name: u64, delete_existing: u32) -> u64 {
    if name == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    match Wide::ansi(name) {
        Some(w) => BeginUpdateResourceW(w.0, delete_existing),
        None => fail(ERROR_NOT_ENOUGH_MEMORY),
    }
}

/// A heap block freed on drop.
struct Wide(u64);

impl Drop for Wide {
    fn drop(&mut self) {
        free(self.0);
    }
}

impl Wide {
    /// The ANSI string at `s`, NUL included, as UTF-16.
    fn ansi(s: u64) -> Option<Wide> {
        let n = ptr::strlen(s) as i32 + 1;
        let units = imports::MultiByteToWideChar(0, 0, s, n, 0, 0).max(1);
        let w = Wide(alloc(2 * units as u64));
        if w.0 == 0 {
            return None;
        }
        imports::MultiByteToWideChar(0, 0, s, n, w.0, units);
        Some(w)
    }

    /// The UTF-16 string at `s` upper-cased, without its NUL (r2 `names`:
    /// "MiXed" is stored as "MIXED", "#123" stays a name).
    fn upper(s: u64) -> Option<(Wide, usize)> {
        let n = ptr::wcslen(s);
        let w = Wide(alloc(2 * n as u64));
        if w.0 == 0 {
            return None;
        }
        for i in 0..n as u64 {
            ptr::write_u16(w.0 + 2 * i, imports::RtlUpcaseUnicodeChar(ptr::read_u16(s + 2 * i)));
        }
        Some((w, 2 * n))
    }
}

/// A type or name argument: an ID (`IS_INTRESOURCE`), or its upper-cased
/// string, held in `keep`.
fn key_of(v: u64, keep: &mut Option<(Wide, usize)>) -> Option<Key<'static>> {
    if v >> 16 == 0 {
        return Some(Key::Id(v as u16));
    }
    *keep = Some(Wide::upper(v)?);
    let (w, n) = keep.as_ref()?;
    Some(Key::Name(ptr::bytes(w.0, *n)))
}

/// `BOOL UpdateResourceW(HANDLE hUpdate, LPCWSTR lpType, LPCWSTR lpName,
/// WORD wLanguage, LPVOID lpData, DWORD cb)`: NULL data with size 0
/// deletes; NULL data with a size, data with size 0, an unknown handle or
/// a deletion of a resource the table lacks give 87 (r2 `delete`,
/// `badhandle`). Replacing or adding appends the new record.
#[unsafe(no_mangle)]
pub extern "system" fn UpdateResourceW(h: u64, ty: u64, name: u64, lang: u16, data: u64, size: u32) -> u32 {
    if !is_live(h) || ptr::read_u64(h + H_MAGIC) != MAGIC || (data == 0) != (size == 0) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (mut kt, mut kn) = (None, None);
    let (Some(t), Some(n)) = (key_of(ty, &mut kt), key_of(name, &mut kn)) else {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    };
    if data == 0 {
        if resource_write::kill(table(h), &t, &n, lang) == 0 {
            return fail(ERROR_INVALID_PARAMETER);
        }
        return 1;
    }
    // The old record goes once the new one is in (a failed append changes
    // nothing): kill the live ones before the new record's offset.
    let before = ptr::read_u64(h + H_TABLE_LEN) as usize;
    if !append(h, &t, &n, lang, ptr::bytes(data, size as usize)) {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    }
    resource_write::kill(&mut table(h)[..before], &t, &n, lang);
    1
}

/// `BOOL UpdateResourceA(HANDLE hUpdate, LPCSTR lpType, LPCSTR lpName,
/// WORD wLanguage, LPVOID lpData, DWORD cb)`: strings in the ANSI code
/// page, then as UpdateResourceW (r2 `ansi`).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateResourceA(h: u64, ty: u64, name: u64, lang: u16, data: u64, size: u32) -> u32 {
    let conv = |v: u64| if v >> 16 == 0 { Some(None) } else { Wide::ansi(v).map(Some) };
    match (conv(ty), conv(name)) {
        (Some(t), Some(n)) => {
            UpdateResourceW(h, t.as_ref().map_or(ty, |w| w.0), n.as_ref().map_or(name, |w| w.0), lang, data, size)
        }
        _ => fail(ERROR_NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL EndUpdateResourceW(HANDLE hUpdate, BOOL fDiscard)`: NULL 87, an
/// unknown handle 6 (r2 `badhandle`); the handle is freed either way.
#[unsafe(no_mangle)]
pub extern "system" fn EndUpdateResourceW(h: u64, discard: u32) -> u32 {
    if h == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if !unregister(h) || ptr::read_u64(h + H_MAGIC) != MAGIC {
        return fail(ERROR_INVALID_HANDLE);
    }
    let saved = imports::GetLastError();
    let r = if discard != 0 { Ok(()) } else { commit(h) };
    release(h);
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
pub extern "system" fn EndUpdateResourceA(h: u64, discard: u32) -> u32 {
    EndUpdateResourceW(h, discard)
}

fn commit(h: u64) -> Result<(), u32> {
    let t = table(h);
    if resource_write::emptied_name(t) {
        return Err(ERROR_INTERNAL_ERROR);
    }
    let live = resource_write::live_count(t);
    let order_block = Wide(alloc(4 * live as u64));
    if order_block.0 == 0 {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    let order = ptr::bytes_mut(order_block.0, 4 * live);
    resource_write::sort(t, order);
    let tree = resource_write::tree_len(t, order).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let view = ptr::bytes(ptr::read_u64(h + H_VIEW), ptr::read_u64(h + H_VIEW_LEN) as usize);
    let plan = resource_write::plan(view, tree).map_err(|e| match e {
        ImageError::NotPe => ERROR_BAD_EXE_FORMAT,
        ImageError::Layout => ERROR_INTERNAL_ERROR,
    })?;
    let out = Wide(alloc(plan.out_len() as u64));
    if out.0 == 0 {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    ptr::fill(out.0, plan.out_len() as u64, 0);
    let bytes = ptr::bytes_mut(out.0, plan.out_len());
    resource_write::write_image(view, &plan, bytes).map_err(|_| ERROR_INTERNAL_ERROR)?;
    resource_write::write_tree(t, order, plan.rva, &mut bytes[plan.raw as usize..]).ok_or(ERROR_INTERNAL_ERROR)?;
    replace(ptr::read_u64(h + H_PATH), out.0, plan.out_len() as u64)
}

/// Write `n` bytes at `data` to a temporary file beside `path`, flush it
/// and rename it over `path`; on failure the temporary file goes.
fn replace(path: u64, data: u64, n: u64) -> Result<(), u32> {
    let len = ptr::wcslen(path);
    let cut = (0..len).rev().find(|&i| ptr::read_u16(path + 2 * i as u64) == b'\\' as u16).unwrap_or(0);
    let dir = Wide(alloc(2 * (cut as u64 + 2)));
    let tmp = Wide(alloc(2 * 262));
    if dir.0 == 0 || tmp.0 == 0 {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    ptr::copy(dir.0, path, 2 * cut as u64);
    ptr::write_u16(dir.0 + 2 * cut as u64, 0);
    let prefix: [u16; 4] = [b'R' as u16, b'C' as u16, b'X' as u16, 0];
    if imports::GetTempFileNameW(dir.0, prefix.as_ptr() as u64, 0, tmp.0) == 0 {
        return Err(imports::GetLastError());
    }
    let r = (|| {
        let f = imports::CreateFileW(tmp.0, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
        if f == INVALID {
            return Err(imports::GetLastError());
        }
        let mut at = 0u64;
        let mut ok = true;
        while ok && at < n {
            let mut put = 0u32;
            let want = (n - at).min(1 << 24) as u32;
            ok = imports::WriteFile(f, data + at, want, ptr::addr_of(&mut put), 0) != 0 && put != 0;
            at += put as u64;
        }
        ok = ok && imports::FlushFileBuffers(f) != 0;
        let e = imports::GetLastError();
        imports::CloseHandle(f);
        if !ok {
            return Err(e);
        }
        if imports::MoveFileExW(tmp.0, path, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) == 0 {
            return Err(imports::GetLastError());
        }
        Ok(())
    })();
    if r.is_err() {
        imports::DeleteFileW(tmp.0);
    }
    r
}
