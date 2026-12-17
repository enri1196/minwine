//! `api-ms-win-core-path-l1-1-0` (M9 Task 22, D327; D179's
//! `PathCchSkipRoot` before it). The rules are `shell::cch`'s; this file
//! reads and writes the guest's buffers in place, and copies a path to the
//! heap where the output is the input.

use guest_common::ptr::{GuestPtr, write_ptr, write_u16};
use shell::cch;
use shell::hr;
use shell::text::{Text, TextMut};

use crate::imports::HeapBlock;
use nt_types::Ptr;

/// A guest string: UTF-16 (`wide`) or ANSI bytes, read and written by
/// unit.
#[derive(Clone, Copy)]
pub struct G {
    pub p: u64,
    pub wide: bool,
}

impl G {
    pub fn w(p: u64) -> G {
        G { p, wide: true }
    }

    pub fn a(p: u64) -> G {
        G { p, wide: false }
    }

    /// The address of unit `i`.
    pub fn at_addr(&self, i: usize) -> u64 {
        self.p + if self.wide { 2 * i as u64 } else { i as u64 }
    }
}

impl Text for G {
    fn at(&self, i: usize) -> u16 {
        if self.wide {
            GuestPtr::<u16>::new(self.p).add(i).read()
        } else {
            GuestPtr::<u8>::new(self.p).add(i).read() as u16
        }
    }
}

impl TextMut for G {
    fn put(&mut self, i: usize, c: u16) {
        if self.wide {
            GuestPtr::<u16>::new(self.p).add(i).write(c)
        } else {
            GuestPtr::<u8>::new(self.p).add(i).write(c as u8)
        }
    }
}

/// A heap copy of a guest UTF-16 string (with its NUL).
pub struct Copy {
    b: HeapBlock,
}

impl Copy {
    pub fn of(p: u64) -> Option<Copy> {
        let n = G::w(p).len();
        let b = HeapBlock::new(2 * (n as u64 + 1))?;
        guest_common::ptr::copy(b.addr(), p, 2 * (n as u64 + 1));
        Some(Copy { b })
    }

    pub fn text(&self) -> G {
        G::w(self.b.addr())
    }
}

/// A heap scratch buffer of `cch` units.
fn scratch(cch: usize) -> Option<HeapBlock> {
    HeapBlock::new(2 * cch.max(1) as u64)
}

/// `HRESULT PathCchSkipRoot(PCWSTR pszPath, PCWSTR *ppszRootEnd)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchSkipRoot(path: Ptr, end: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let end = nt_types::wide(end);
    if path == 0 || end == 0 {
        return hr::E_INVALIDARG;
    }
    let t = G::w(path);
    if t.is_empty() {
        return hr::E_INVALIDARG;
    }
    match cch::skip_root(&t) {
        Ok(e) => {
            write_ptr(end, path + 2 * e as u64);
            hr::S_OK
        }
        Err(h) => {
            write_ptr(end, 0);
            h
        }
    }
}

/// `BOOL PathCchIsRoot(PCWSTR pszPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchIsRoot(path: Ptr) -> u32 {
    let path = nt_types::wide(path);
    (path != 0 && cch::is_root(&G::w(path))) as u32
}

/// `HRESULT PathCchAddBackslash(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAddBackslash(path: Ptr, size: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    cch::add_backslash(&mut G::w(path), size as usize)
}

/// `HRESULT PathCchAddBackslashEx(PWSTR pszPath, size_t cchPath, PWSTR *ppszEnd,
/// size_t *pcchRemaining)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAddBackslashEx(path: Ptr, size: Ptr, end: Ptr, rem: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let end = nt_types::wide(end);
    let rem = nt_types::wide(rem);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    let (h, e, r) = cch::add_backslash_ex(&mut G::w(path), size as usize);
    ex_out(path, h, e, r, end, rem)
}

fn ex_out(path: u64, h: u32, e: Option<usize>, r: usize, end: u64, rem: u64) -> u32 {
    if let Some(e) = e {
        if end != 0 {
            write_ptr(end, path + 2 * e as u64);
        }
        if rem != 0 {
            write_ptr(rem, r as u64);
        }
    }
    h
}

/// `HRESULT PathCchRemoveBackslash(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveBackslash(path: Ptr, size: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    cch::remove_backslash(&mut G::w(path), size as usize)
}

/// `HRESULT PathCchRemoveBackslashEx(PWSTR pszPath, size_t cchPath, PWSTR *ppszEnd,
/// size_t *pcchRemaining)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveBackslashEx(path: Ptr, size: Ptr, end: Ptr, rem: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let end = nt_types::wide(end);
    let rem = nt_types::wide(rem);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    let (h, e, r) = cch::remove_backslash_ex(&mut G::w(path), size as usize);
    ex_out(path, h, e, r, end, rem)
}

/// `HRESULT PathCchFindExtension(PCWSTR pszPath, size_t cchPath, PCWSTR *ppszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchFindExtension(path: Ptr, size: Ptr, ext: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let ext = nt_types::wide(ext);
    if path == 0 || ext == 0 {
        if ext != 0 {
            write_ptr(ext, 0);
        }
        return hr::E_INVALIDARG;
    }
    let (h, e) = cch::find_extension(&G::w(path), size as usize);
    write_ptr(ext, e.map_or(0, |e| path + 2 * e as u64));
    h
}

/// `HRESULT PathCchAddExtension(PWSTR pszPath, size_t cchPath, PCWSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAddExtension(path: Ptr, size: Ptr, ext: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let ext = nt_types::wide(ext);
    if path == 0 || ext == 0 {
        return hr::E_INVALIDARG;
    }
    cch::add_extension(&mut G::w(path), size as usize, &G::w(ext))
}

/// `HRESULT PathCchRenameExtension(PWSTR pszPath, size_t cchPath, PCWSTR pszExt)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRenameExtension(path: Ptr, size: Ptr, ext: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let ext = nt_types::wide(ext);
    if path == 0 || ext == 0 {
        return hr::E_INVALIDARG;
    }
    cch::rename_extension(&mut G::w(path), size as usize, &G::w(ext))
}

/// `HRESULT PathCchRemoveExtension(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveExtension(path: Ptr, size: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    cch::remove_extension(&mut G::w(path), size as usize)
}

/// `HRESULT PathCchRemoveFileSpec(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchRemoveFileSpec(path: Ptr, size: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    cch::remove_file_spec(&mut G::w(path), size as usize)
}

/// `HRESULT PathCchStripPrefix(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchStripPrefix(path: Ptr, size: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    cch::strip_prefix(&mut G::w(path), size as usize)
}

/// `HRESULT PathCchStripToRoot(PWSTR pszPath, size_t cchPath)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchStripToRoot(path: Ptr, size: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    cch::strip_to_root(&mut G::w(path), size as usize)
}

/// `HRESULT PathCchCanonicalize(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCanonicalize(out: Ptr, size: Ptr, src: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    let src = nt_types::wide(src);
    canonicalize(out, size, src, None)
}

/// `HRESULT PathCchCanonicalizeEx(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn,
/// ULONG dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCanonicalizeEx(out: Ptr, size: Ptr, src: Ptr, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    let src = nt_types::wide(src);
    canonicalize(out, size, src, Some(flags))
}

fn canonicalize(out: u64, size: u64, src: u64, flags: Option<u32>) -> u32 {
    if out == 0 || src == 0 {
        if out != 0 && size != 0 && (size as usize) <= cch::MAX_CCH {
            write_u16(out, 0);
        }
        return hr::E_INVALIDARG;
    }
    // The output may be the input: canonicalize a copy.
    let Some(c) = Copy::of(src) else { return hr::E_OUTOFMEMORY };
    match flags {
        None => cch::canonicalize_cch(&mut G::w(out), size as usize, &c.text()),
        Some(f) => cch::canonicalize_ex(&mut G::w(out), size as usize, &c.text(), f),
    }
}

/// `HRESULT PathCchCombine(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn,
/// PCWSTR pszMore)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCombine(out: Ptr, size: Ptr, a: Ptr, b: Ptr) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    PathCchCombineEx(nt_types::narrow(out), nt_types::narrow(size), nt_types::narrow(a), nt_types::narrow(b), 0)
}

/// `HRESULT PathCchCombineEx(PWSTR pszPathOut, size_t cchPathOut, PCWSTR pszPathIn,
/// PCWSTR pszMore, ULONG dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchCombineEx(out: Ptr, size: Ptr, a: Ptr, b: Ptr, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let size = nt_types::wide(size);
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    let size = size as usize;
    if size == 0 || size > cch::MAX_CCH {
        return hr::E_INVALIDARG;
    }
    // The output may be either input: copy them.
    let ca = if a != 0 { Copy::of(a) } else { None };
    let cb = if b != 0 { Copy::of(b) } else { None };
    if (a != 0 && ca.is_none()) || (b != 0 && cb.is_none()) {
        return hr::E_OUTOFMEMORY;
    }
    let Some(s) = scratch(size) else { return hr::E_OUTOFMEMORY };
    let ta = ca.as_ref().map(Copy::text);
    let tb = cb.as_ref().map(Copy::text);
    cch::combine_ex(&mut G::w(out), size, ta.as_ref(), tb.as_ref(), flags, &mut G::w(s.addr()))
}

/// `HRESULT PathCchAppend(PWSTR pszPath, size_t cchPath, PCWSTR pszMore)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAppend(path: Ptr, size: Ptr, more: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let more = nt_types::wide(more);
    PathCchAppendEx(nt_types::narrow(path), nt_types::narrow(size), nt_types::narrow(more), 0)
}

/// `HRESULT PathCchAppendEx(PWSTR pszPath, size_t cchPath, PCWSTR pszMore, ULONG dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn PathCchAppendEx(path: Ptr, size: Ptr, more: Ptr, flags: u32) -> u32 {
    let path = nt_types::wide(path);
    let size = nt_types::wide(size);
    let more = nt_types::wide(more);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    let size = size as usize;
    if size == 0 || size > cch::MAX_CCH {
        return hr::E_INVALIDARG;
    }
    let Some(c) = Copy::of(path) else { return hr::E_OUTOFMEMORY };
    let cm = if more != 0 { Copy::of(more) } else { None };
    if more != 0 && cm.is_none() {
        return hr::E_OUTOFMEMORY;
    }
    let Some(s) = scratch(size) else { return hr::E_OUTOFMEMORY };
    let tm = cm.as_ref().map(Copy::text);
    cch::append_ex(&mut G::w(path), size, &c.text(), tm.as_ref(), flags, &mut G::w(s.addr()))
}
