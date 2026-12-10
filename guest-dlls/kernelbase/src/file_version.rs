//! Version-file APIs (D181): raw PE reads, never load/execute the target.
use crate::base::{self, Wide, err};
use crate::imports::{HeapBlock, ProcessHeap};
use crate::{file, process};
use alloc::vec::Vec;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u16, read_u32, write_u32};
// Shared with the host through `pe_core` (D682 item 5): kernelbase uses
// `version` and `resource`; the host also uses `first_resource`.
pub(crate) use pe_core::resource_file;

/// The whole file `name` names, for `CreateActCtx` too (D315).
pub(crate) fn read_whole(name: u64, flags: u32) -> Option<Vec<u8, ProcessHeap>> {
    bytes(name, flags)
}

/// The file's bytes in a `Vec` of kernelbase's, which `ReadFile` fills in
/// place and the parsers then borrow (D688 rule 7: no view of guest memory).
fn bytes(name: u64, flags: u32) -> Option<Vec<u8, ProcessHeap>> {
    if name == 0 || read_u16(name) == 0 || flags & !7 != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return None;
    }
    let h = file::CreateFileW(name, 0x80000000, 7, 0, 3, 0, 0);
    if h == u64::MAX {
        return None;
    }
    let result = (|| {
        let mut len = 0u64;
        if file::GetFileSizeEx(h, addr_of(&mut len)) == 0 {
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
        if file::ReadFile(h, b.as_mut_ptr() as u64, len as u32, addr_of(&mut read), 0) == 0 {
            return None;
        }
        if read as u64 != len {
            base::set_error(38);
            return None;
        }
        Some(b)
    })();
    let e = ptr::last_error();
    process::CloseHandle(h);
    base::set_error(e);
    result
}
fn version(name: u64, flags: u32) -> Option<(HeapBlock, u32)> {
    let file = bytes(name, flags)?;
    let v = match resource_file::version(&file) {
        Ok(v) => v,
        Err(e) => {
            base::set_error(match e {
                resource_file::PeError::MissingResource => 1812,
                resource_file::PeError::MissingVersion => 1814,
                _ => 13,
            });
            return None;
        }
    };
    let Some(out) = HeapBlock::new(v.len() as u64) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return None;
    };
    ptr::copy(out.addr(), v.as_ptr() as u64, v.len() as u64);
    Some((out, v.len() as u32))
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeExW(flags: u32, name: u64, handle: u64) -> u32 {
    if handle != 0 {
        write_u32(handle, 0);
    }
    version(name, flags).map_or(0, |(_, len)| len)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeW(name: u64, handle: u64) -> u32 {
    GetFileVersionInfoSizeExW(2, name, handle)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoExW(flags: u32, name: u64, _handle: u32, len: u32, out: u64) -> u32 {
    if out == 0 || len == 0 {
        return base::fail(err::INVALID_PARAMETER);
    }
    let Some((data, n)) = version(name, flags) else {
        return 0;
    };
    ptr::copy(out, data.addr(), len.min(n) as u64);
    1
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoW(name: u64, handle: u32, len: u32, out: u64) -> u32 {
    GetFileVersionInfoExW(2, name, handle, len, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeExA(flags: u32, name: u64, handle: u64) -> u32 {
    if name == 0 {
        return GetFileVersionInfoSizeExW(flags, 0, handle);
    }
    let Some(w) = Wide::from_ansi(name) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    GetFileVersionInfoSizeExW(flags, w.ptr(), handle)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoSizeA(name: u64, handle: u64) -> u32 {
    GetFileVersionInfoSizeExA(2, name, handle)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoExA(flags: u32, name: u64, handle: u32, len: u32, out: u64) -> u32 {
    if name == 0 {
        return GetFileVersionInfoExW(flags, 0, handle, len, out);
    }
    let Some(w) = Wide::from_ansi(name) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    GetFileVersionInfoExW(flags, w.ptr(), handle, len, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn GetFileVersionInfoA(name: u64, handle: u32, len: u32, out: u64) -> u32 {
    GetFileVersionInfoExA(2, name, handle, len, out)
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
    let exists = crate::fileops::GetFileAttributesW(path.addr()) != u32::MAX;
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
    name: u64,
    _win: u64,
    app: u64,
    cur: u64,
    cur_len: u64,
    dest: u64,
    dest_len: u64,
) -> u32 {
    find_file(flags, name, app, cur, cur_len, dest, dest_len, false)
}
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn VerFindFileA(
    flags: u32,
    name: u64,
    _win: u64,
    app: u64,
    cur: u64,
    cur_len: u64,
    dest: u64,
    dest_len: u64,
) -> u32 {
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
pub extern "system" fn VerQueryValueW(block: u64, sub: u64, out: u64, len: u64) -> u32 {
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
                ptr::write_u64(out, block + at as u64);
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
/// *lplpBuffer, PUINT puLen)` (D764): the path through the ANSI code page,
/// then `VerQueryValueW`. The binary values (`\`, the `VS_FIXEDFILEINFO`,
/// and `\VarFileInfo\...`) are the same in both. A `\StringFileInfo\...`
/// string Windows returns converted to ANSI, in room a block of its own
/// size calculation leaves (Learn: the ANSI functions return ANSI
/// strings); minwine's blocks are the resource's exact size (D181), so such
/// a query fails (partial).
#[unsafe(no_mangle)]
pub extern "system" fn VerQueryValueA(block: u64, sub: u64, out: u64, len: u64) -> u32 {
    if block == 0 || sub == 0 {
        return 0;
    }
    let mut at = sub;
    while ptr::read_u8(at) == b'\\' {
        at += 1;
    }
    let first = ptr::bytes(at, ptr::strlen(at).min(14));
    if first.eq_ignore_ascii_case(b"StringFileInfo") {
        return 0;
    }
    let Some(w) = Wide::from_ansi(sub) else {
        return base::fail(err::NOT_ENOUGH_MEMORY);
    };
    VerQueryValueW(block, w.ptr(), out, len)
}
