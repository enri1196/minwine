//! Version-file APIs (D181): raw PE reads, never load/execute the target.
use crate::base::{self, Wide, err};
use crate::imports::{HeapBlock, ProcessHeap};
use crate::{file, process};
use alloc::vec::Vec;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, read_u16, read_u32, write_u32};
use nt_types::Ptr;
// Shared with the host through `pe_core` (D682 item 5): kernelbase uses
// `version` and `resource`; the host also uses `first_resource`.
pub(crate) use pe_core::resource_file;

/// The whole file `name` names, for `CreateActCtx` too (D315).
pub(crate) fn read_whole(name: u64, flags: u32) -> Option<Vec<u8, ProcessHeap>> {
    bytes(name, flags)
}

/// The file `name` names, opened for reading (`f` gets its handle), or
/// `None` with the error set. With `search`, a bare name (no `\`, `/` or
/// drive) is looked for in the standard search order and is
/// `ERROR_FILE_NOT_FOUND` when no directory has it (D902); any other name,
/// and every name without `search`, is opened as it is.
fn with_file<T>(name: u64, flags: u32, search: bool, f: impl FnOnce(u64) -> Option<T>) -> Option<T> {
    if name == 0 || read_u16(name) == 0 || flags & !7 != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return None;
    }
    let found = if search && rtl::path::is_bare_name(ptr::wide_str(GuestPtr::new(name)).iter()) {
        let Some(b) = HeapBlock::new(2 * 32800) else {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            return None;
        };
        let n = crate::fileops::search_standard(name, 32800, b.addr());
        if n == 0 || n >= 32800 {
            base::set_error(err::FILE_NOT_FOUND);
            return None;
        }
        Some(b)
    } else {
        None
    };
    let name = found.as_ref().map_or(name, |b| b.addr());
    let h = file::CreateFileW(nt_types::narrow(name), 0x80000000, 7, 0, 3, 0, 0);
    if h == u64::MAX {
        return None;
    }
    let result = f(h);
    let e = ptr::last_error();
    process::CloseHandle(nt_types::narrow(h));
    base::set_error(e);
    result
}

/// Fill `buf` from offset `at` of the file `h`; a short read is
/// `ERROR_HANDLE_EOF` (38).
fn read_at(h: u64, at: u64, buf: &mut [u8]) -> Option<()> {
    if buf.is_empty() {
        return Some(());
    }
    if file::SetFilePointerEx(nt_types::narrow(h), at as i64, 0, 0) == 0 {
        return None;
    }
    let mut read = 0u32;
    if file::ReadFile(
        nt_types::narrow(h),
        nt_types::narrow(buf.as_mut_ptr() as u64),
        buf.len() as u32,
        nt_types::narrow(addr_of(&mut read)),
        0,
    ) == 0
    {
        return None;
    }
    if read as usize != buf.len() {
        base::set_error(38);
        return None;
    }
    Some(())
}

/// The first bytes of an image read for its headers, and the most read
/// when its section table ends past them (D834).
const HEAD: u64 = 64 * 1024;
const HEAD_MAX: u64 = 16 * 1024 * 1024;
/// The most raw data of the resource section read (D834): a bound on
/// kernelbase's heap, not a Windows limit (`ERROR_NOT_ENOUGH_MEMORY`).
const RESOURCE_MAX: u32 = 256 * 1024 * 1024;

/// What the version lookup reads of the image `name` (D834): its headers
/// and the raw data of its resource section, as one buffer in which that
/// section's `PointerToRawData` names where the data now is
/// ([`resource_file::resource_ranges`]). Windows maps the file as a data
/// file and touches only these pages, so the file's size does not matter:
/// an image of any size, or with an overlay past 4 GiB, is read in a few
/// KiB (native run 48995863837). Headers that do not parse come back as
/// read, for `resource_file::version` to fail on as it fails on the whole
/// file.
fn resources(name: u64, flags: u32) -> Option<Vec<u8, ProcessHeap>> {
    with_file(name, flags, true, |h| {
        let mut len = 0u64;
        if file::GetFileSizeEx(nt_types::narrow(h), nt_types::narrow(addr_of(&mut len))) == 0 {
            return None;
        }
        let zeros = |n: usize| {
            let b = base::zeros::<u8>(n);
            if b.is_none() {
                base::set_error(err::NOT_ENOUGH_MEMORY);
            }
            b
        };
        let mut want = HEAD;
        loop {
            let n = len.min(want) as usize;
            let mut head = zeros(n)?;
            read_at(h, 0, &mut head)?;
            let r = match resource_file::resource_ranges(&head) {
                Err(resource_file::PeError::Truncated) if (n as u64) < len && want < HEAD_MAX => {
                    want = HEAD_MAX;
                    continue;
                }
                Err(_) => return Some(head),
                Ok(r) => r,
            };
            let Some(s) = r.section else {
                head.truncate(r.headers);
                return Some(head);
            };
            if s.size > RESOURCE_MAX {
                base::set_error(err::NOT_ENOUGH_MEMORY);
                return None;
            }
            // The data the file has; a section cut short stays short, and
            // the lookup fails on it as on the whole file.
            let data = len.saturating_sub(u64::from(s.offset)).min(u64::from(s.size)) as usize;
            let mut b = zeros(r.headers + data)?;
            b[..r.headers].copy_from_slice(&head[..r.headers]);
            read_at(h, u64::from(s.offset), &mut b[r.headers..])?;
            b[s.pointer_at..s.pointer_at + 4].copy_from_slice(&(r.headers as u32).to_le_bytes());
            return Some(b);
        }
    })
}

/// The file's bytes in a `Vec` of kernelbase's, which `ReadFile` fills in
/// place and the parsers then borrow (D688 rule 7: no view of guest memory).
/// No search: `CreateActCtx` (D315) and `GetFileMUIInfo` open the name as
/// given.
fn bytes(name: u64, flags: u32) -> Option<Vec<u8, ProcessHeap>> {
    with_file(name, flags, false, |h| {
        let mut len = 0u64;
        if file::GetFileSizeEx(nt_types::narrow(h), nt_types::narrow(addr_of(&mut len))) == 0 {
            return None;
        }
        // An explicit implementation limit, not a Windows file-size limit.
        if len > 256 * 1024 * 1024 {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            return None;
        }
        // At least one byte, so an empty file's `ReadFile` still gets a heap
        // address.
        let Some(mut b) = base::zeros::<u8>(len.max(1) as usize) else {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            return None;
        };
        b.truncate(len as usize);
        let mut read = 0u32;
        if file::ReadFile(
            nt_types::narrow(h),
            nt_types::narrow(b.as_mut_ptr() as u64),
            len as u32,
            nt_types::narrow(addr_of(&mut read)),
            0,
        ) == 0
        {
            return None;
        }
        if read as u64 != len {
            base::set_error(38);
            return None;
        }
        Some(b)
    })
}
/// `f` of the file's `VS_VERSIONINFO` block (its `wLength` bytes), or
/// `None` with the error set. A file with no resource directory is
/// `ERROR_RESOURCE_TYPE_NOT_FOUND` (1813: observed, native run 48995863837,
/// D834); one without RT_VERSION `ERROR_RESOURCE_NAME_NOT_FOUND` (1814,
/// D197, not observed).
fn with_version<T>(name: u64, flags: u32, f: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    let file = resources(name, flags)?;
    match resource_file::version(&file) {
        Ok(v) => f(v),
        Err(e) => {
            base::set_error(match e {
                resource_file::PeError::MissingResource => 1813,
                resource_file::PeError::MissingVersion => 1814,
                _ => 13,
            });
            None
        }
    }
}
fn version(name: u64, flags: u32) -> Option<(HeapBlock, u32)> {
    with_version(name, flags, |v| {
        let Some(out) = HeapBlock::new(v.len() as u64) else {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            return None;
        };
        ptr::copy(out.addr(), v.as_ptr() as u64, v.len() as u64);
        Some((out, v.len() as u32))
    })
}

/// The 4 bytes `GetFileVersionInfo(Ex)A` writes right after the block's
/// `wLength` bytes when the buffer has the room `GetFileVersionInfoSizeA`
/// asks for (D767). The ANSI copies of the strings follow them, each at its
/// wide value's offset in the block, so each has the wide value's own bytes
/// of room. These bytes are minwine's own mark: what Windows writes in the
/// room besides the strings is not observed (inferred).
const ANSI_ROOM: [u8; 4] = *b"ANSI";

/// The `n` UTF-16 units at `at` (guest memory).
fn units(at: u64, n: u32) -> impl Iterator<Item = u16> {
    GuestSlice::new(GuestPtr::<u16>::new(at), n as usize).iter()
}

/// The ANSI length of the string of `n` units at `at`: the bytes those
/// units give in the ANSI code page (D314), its NUL counted when they end
/// with one. `None` when that, with a NUL, needs more than the `2n` bytes
/// the wide value has (UTF-8 can: inferred to fail).
fn ansi_len(at: u64, n: u32) -> Option<u32> {
    let len = crate::ansi::encode_len(units(at, n));
    let nul = units(at, n).last() != Some(0);
    (len + usize::from(nul) <= 2 * n as usize).then_some(len as u32)
}

/// Copy the block `v` to `out` (`len` bytes) for the ANSI functions (D767).
/// With room for the 2n + 4 bytes `GetFileVersionInfoSizeA` gave, the room
/// after the block gets [`ANSI_ROOM`] and each `\StringFileInfo` string in
/// the ANSI code page, NUL-terminated, at its wide value's offset; the rest
/// of the room is zero. A shorter buffer gets the block as the wide
/// functions copy it, and no mark.
fn ansi_block(v: &[u8], len: u32, out: u64) {
    let n = v.len() as u64;
    let len = u64::from(len);
    ptr::copy(out, v.as_ptr() as u64, len.min(n));
    let room = out + n;
    if len < 2 * n + 4 {
        if len >= n + 4 {
            ptr::fill(room, 4, 0);
        }
        return;
    }
    ptr::fill(room, n + 4, 0);
    resource_file::string_values(v, |at, k| {
        let src = out + at as u64;
        if ansi_len(src, k).is_some() {
            let mut dst = room + 4 + at as u64;
            crate::ansi::encode(units(src, k), |b| {
                ptr::write_u8(dst, b);
                dst += 1;
            });
        }
    });
    ptr::write_bytes(GuestPtr::new(room), &ANSI_ROOM);
}
/// `DWORD GetFileVersionInfoSizeExW(DWORD dwFlags, LPCWSTR lpwstrFilename,
/// LPDWORD lpdwHandle)`: twice the block's size plus 4, as the A size is
/// (D767); Windows answered the W size equal to the A size in native run
/// 48503769901 (D768). 0 when there is no block.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeExW(flags: u32, name: Ptr, handle: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let handle = nt_types::wide(handle);
    if handle != 0 {
        write_u32(handle, 0);
    }
    version(name, flags).map_or(0, |(_, n)| 2 * n + 4)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeW(name: Ptr, handle: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let handle = nt_types::wide(handle);
    GetFileVersionInfoSizeExW(2, nt_types::narrow(name), nt_types::narrow(handle))
}
/// `BOOL GetFileVersionInfoExW(DWORD dwFlags, LPCWSTR lpwstrFilename, DWORD
/// dwHandle, DWORD dwLen, LPVOID lpData)`: the block, truncated to `dwLen`.
/// With the 2n + 4 bytes `GetFileVersionInfoSizeExW` asks for, the n + 4
/// bytes of room after the block are zero (D768): what Windows writes there
/// is not observed (inferred), and with no [`ANSI_ROOM`] mark
/// `VerQueryValueA` fails a string on this block, as D767 has it. A
/// shorter buffer gets the block alone.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoExW(flags: u32, name: Ptr, _handle: u32, len: u32, out: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    if out == 0 || len == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let Some((data, n)) = version(name, flags) else {
        return 0;
    };
    let n = u64::from(n);
    ptr::copy(out, data.addr(), u64::from(len).min(n));
    if u64::from(len) >= 2 * n + 4 {
        ptr::fill(out + n, n + 4, 0);
    }
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoW(name: Ptr, handle: u32, len: u32, out: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    GetFileVersionInfoExW(2, nt_types::narrow(name), handle, len, nt_types::narrow(out))
}
/// `DWORD GetFileVersionInfoSizeExA(DWORD dwFlags, LPCSTR lptstrFilename,
/// LPDWORD lpdwHandle)`: twice the block's size plus 4, room for the ANSI
/// copies of its strings (D767; Windows answered 2n + 4 in native run
/// 48496565596). The wide size, which is the same (D768).
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeExA(flags: u32, name: Ptr, handle: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let handle = nt_types::wide(handle);
    if name == 0 {
        return GetFileVersionInfoSizeExW(flags, 0, nt_types::narrow(handle));
    }
    let Some(w) = Wide::from_ansi(name) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    GetFileVersionInfoSizeExW(flags, nt_types::narrow(w.ptr()), nt_types::narrow(handle))
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeA(name: Ptr, handle: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let handle = nt_types::wide(handle);
    GetFileVersionInfoSizeExA(2, nt_types::narrow(name), nt_types::narrow(handle))
}
/// `BOOL GetFileVersionInfoExA(DWORD dwFlags, LPCSTR lpwstrFilename, DWORD
/// dwHandle, DWORD dwLen, LPVOID lpData)`: the block, and with the room
/// `GetFileVersionInfoSizeExA` asks for, the ANSI copies of its strings
/// that `VerQueryValueA` answers (D767, [`ansi_block`]).
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoExA(flags: u32, name: Ptr, handle: u32, len: u32, out: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    if name == 0 || out == 0 || len == 0 {
        return GetFileVersionInfoExW(flags, 0, handle, len, nt_types::narrow(out));
    }
    let Some(w) = Wide::from_ansi(name) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    with_version(w.ptr(), flags, |v| {
        ansi_block(v, len, out);
        Some(1)
    })
    .unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoA(name: Ptr, handle: u32, len: u32, out: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    GetFileVersionInfoExA(2, nt_types::narrow(name), handle, len, nt_types::narrow(out))
}

// Private app-file placement only. Shared-system policy and in-use detection
// are still unsupported; the public status is partial, never a success stub.
fn copy_path(source: u64, out: u64, cap: u32, ansi: bool) -> u32 {
    let n = ptr::wcslen(source) as u32;
    if cap > 0 && out != 0 {
        if ansi {
            base::to_ansi(source, n.min(cap - 1) as usize, out, cap as usize);
        } else {
            for i in 0..n.min(cap - 1) as usize {
                GuestPtr::<u16>::new(out).add(i).write(GuestPtr::<u16>::new(source).add(i).read());
            }
            GuestPtr::<u16>::new(out).add(n.min(cap - 1) as usize).write(0);
        }
    }
    n + 1
}
#[allow(clippy::too_many_arguments)]
fn find_file(flags: u32, name: u64, app: u64, cur: u64, cur_len: u64, dest: u64, dest_len: u64, ansi: bool) -> u32 {
    if flags != 0 || name == 0 || app == 0 || cur_len == 0 || dest_len == 0 {
        base::set_error(if flags != 0 { err::CALL_NOT_IMPLEMENTED } else { err::INVALID_PARAMETER });
        return 4;
    }
    let n = ptr::wcslen(app);
    let m = ptr::wcslen(name);
    let Some(path) = HeapBlock::new(2 * (n + m + 2) as u64) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 4;
    };
    ptr::copy(path.addr(), app, 2 * n as u64);
    GuestPtr::<u16>::new(path.addr()).add(n).write(92);
    ptr::copy(path.addr() + 2 * (n + 1) as u64, name, 2 * (m + 1) as u64);
    let exists = crate::fileops::GetFileAttributesW(nt_types::narrow(path.addr())) != u32::MAX;
    let empty = [0u16];
    let cp = if exists { app } else { empty.as_ptr() as u64 };
    let cc = read_u32(cur_len);
    let dc = read_u32(dest_len);
    let cn = copy_path(cp, cur, cc, ansi);
    let dn = copy_path(app, dest, dc, ansi);
    write_u32(cur_len, cn);
    write_u32(dest_len, dn);
    if cc < cn || dc < dn { 4 } else { 0 }
}
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn VerFindFileW(
    flags: u32,
    name: Ptr,
    _win: Ptr,
    app: Ptr,
    cur: Ptr,
    cur_len: Ptr,
    dest: Ptr,
    dest_len: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let _win = nt_types::wide(_win);
    let app = nt_types::wide(app);
    let cur = nt_types::wide(cur);
    let cur_len = nt_types::wide(cur_len);
    let dest = nt_types::wide(dest);
    let dest_len = nt_types::wide(dest_len);
    find_file(flags, name, app, cur, cur_len, dest, dest_len, false)
}
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn VerFindFileA(
    flags: u32,
    name: Ptr,
    _win: Ptr,
    app: Ptr,
    cur: Ptr,
    cur_len: Ptr,
    dest: Ptr,
    dest_len: Ptr,
) -> u32 {
    let name = nt_types::wide(name);
    let _win = nt_types::wide(_win);
    let app = nt_types::wide(app);
    let cur = nt_types::wide(cur);
    let cur_len = nt_types::wide(cur_len);
    let dest = nt_types::wide(dest);
    let dest_len = nt_types::wide(dest_len);
    if name == 0 || app == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 4;
    }
    let (Some(n), Some(a)) = (Wide::from_ansi(name), Wide::from_ansi(app)) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return 4;
    };
    find_file(flags, n.ptr(), a.ptr(), cur, cur_len, dest, dest_len, true)
}

/// `BOOL VerQueryValueW(LPCVOID pBlock, LPCWSTR lpSubBlock, LPVOID
/// *lplpBuffer, PUINT puLen)` (D740 item 1): the value of the node the
/// path names, as a pointer into the block and its `wValueLength`.
#[unsafe(no_mangle)]
pub extern "system" fn VerQueryValueW(block: Ptr, sub: Ptr, out: Ptr, len: Ptr) -> u32 {
    let block = nt_types::wide(block);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    let len = nt_types::wide(len);
    if block == 0 || sub == 0 {
        return 0;
    }
    let size = usize::from(read_u16(block));
    let path = ptr::wide_str(GuestPtr::new(sub));
    let (Some(mut b), Some(mut p)) = (base::zeros::<u8>(size.max(1)), base::zeros::<u16>(path.len().max(1))) else {
        return 0;
    };
    b.truncate(size);
    p.truncate(path.len());
    ptr::read_bytes_into(GuestPtr::new(block), &mut b);
    path.read_into(&mut p);
    match resource_file::query_value(&b, &p) {
        Some((at, n)) => {
            if out != 0 {
                ptr::write_ptr(out, block + at as u64);
            }
            if len != 0 {
                write_u32(len, n);
            }
            1
        }
        None => 0,
    }
}

/// `BOOL VerQueryValueA(LPCVOID pBlock, LPCSTR lpSubBlock, LPVOID
/// *lplpBuffer, PUINT puLen)`: the path through the ANSI code page, then
/// `VerQueryValueW` (D764). The binary values (`\`, the
/// `VS_FIXEDFILEINFO`, and `\VarFileInfo\...`) are the same in both. A
/// `\StringFileInfo\...` string is its ANSI copy in the room after the
/// block (D767, [`ansi_block`]; Windows answered the string in ANSI in
/// native run 48496565596), its length the copy's bytes; a block without
/// the mark in that room (from the wide functions, whose room is zero
/// (D768), or a short buffer) fails. A node there with no value (a table)
/// answers as in `VerQueryValueW`.
#[unsafe(no_mangle)]
pub extern "system" fn VerQueryValueA(block: Ptr, sub: Ptr, out: Ptr, len: Ptr) -> u32 {
    let block = nt_types::wide(block);
    let sub = nt_types::wide(sub);
    let out = nt_types::wide(out);
    let len = nt_types::wide(len);
    if block == 0 || sub == 0 {
        return 0;
    }
    let mut at = sub;
    while ptr::read_u8(at) == b'\\' {
        at += 1;
    }
    let first = ptr::bytes(at, ptr::strlen(at).min(14));
    let strings = first.eq_ignore_ascii_case(b"StringFileInfo");
    let Some(w) = Wide::from_ansi(sub) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    if !strings {
        return VerQueryValueW(
            nt_types::narrow(block),
            nt_types::narrow(w.ptr()),
            nt_types::narrow(out),
            nt_types::narrow(len),
        );
    }
    let (mut value, mut n) = (0u64, 0u32);
    if VerQueryValueW(
        nt_types::narrow(block),
        nt_types::narrow(w.ptr()),
        nt_types::narrow(addr_of(&mut value)),
        nt_types::narrow(addr_of(&mut n)),
    ) == 0
    {
        return 0;
    }
    if n != 0 {
        let room = block + u64::from(read_u16(block));
        if read_u32(room) != u32::from_le_bytes(ANSI_ROOM) {
            return 0;
        }
        let Some(bytes) = ansi_len(value, n) else { return 0 };
        value = room + 4 + (value - block);
        n = bytes;
    }
    if out != 0 {
        ptr::write_ptr(out, value);
    }
    if len != 0 {
        write_u32(len, n);
    }
    1
}
