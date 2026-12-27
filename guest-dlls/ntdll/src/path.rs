//! DOS paths and the current directory (M4, D56) over `rtl::path`:
//! `RtlGetFullPathName_U`, `RtlDosPathNameToNtPathName_U` and friends,
//! `RtlGetCurrentDirectory_U`, `RtlSetCurrentDirectory_U`, and the name
//! expression matching of `rtl::wildcard`.
//!
//! The rtl functions work on aligned slices, so guest strings are copied
//! into a process-heap scratch buffer first (guest buffers may be
//! unaligned).

use alloc::vec::Vec;

use nt_types::abi::{BuffPtr, Curdir, IoStatusBlock, ObjectAttributes, RtlUserProcessParameters, UnicodeString};
use nt_types::file::{OBJ_CASE_INSENSITIVE, access, options, share};
use nt_types::{Handle, NtStatus};
use rtl::path::{self, PathError};

use crate::heap::{HeapBlock, ProcessHeap};
use crate::process::{RtlAcquirePebLock, RtlReleasePebLock};
use guest_common::field;

use crate::ptr::{self, GuestPtr, GuestSlice, addr_of, write_ptr};
use crate::stubs;
use nt_types::Ptr;

/// A heap scratch buffer of UTF-16 units, freed on drop.
pub(crate) type Scratch = Vec<u16, ProcessHeap>;

/// A zeroed scratch buffer of `units` units; `None` without memory.
pub(crate) fn scratch(units: usize) -> Option<Scratch> {
    let mut s = Vec::new_in(ProcessHeap::new());
    s.try_reserve_exact(units).ok()?;
    s.resize(units, 0);
    Some(s)
}

/// An NT path, as `RtlDosPathNameToNtPathName_U*` makes one: the
/// `UNICODE_STRING` and the process-heap block that is its buffer, freed
/// when the path is dropped (a program frees it with
/// `RtlFreeUnicodeString`).
pub(crate) struct NtPath {
    string: UnicodeString,
    buffer: HeapBlock,
}

impl NtPath {
    /// The NT path of the DOS path `name` (`len` units), and the index of
    /// its file part.
    fn new(name: u64, len: usize) -> Result<(NtPath, Option<usize>), NtStatus> {
        if name == 0 || len == 0 {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        let n = copy_in(name, len).ok_or(NtStatus::NO_MEMORY)?;
        NtPath::of_units(&n)
    }

    /// The NT path of the DOS path `name`, and the index of its file part.
    fn of_units(name: &[u16]) -> Result<(NtPath, Option<usize>), NtStatus> {
        let c = cwd().ok_or(NtStatus::NO_MEMORY)?;
        let mut out = scratch(path::scratch_len(name, &c)).ok_or(NtStatus::NO_MEMORY)?;
        let (nt_len, fp) = path::nt_path(name, &c, &mut out).map_err(status)?;
        let buffer = HeapBlock::new(2 * (nt_len as u64 + 1)).ok_or(NtStatus::NO_MEMORY)?;
        copy_out(buffer.addr(), &out, nt_len);
        let string = UnicodeString {
            length: 2 * nt_len as u16,
            maximum_length: 2 * nt_len as u16 + 2,
            buffer: BuffPtr::new(buffer.addr()),
        };
        Ok((NtPath { string, buffer }, fp))
    }

    /// The NT path of the NUL-terminated DOS path at `dos`.
    pub(crate) fn of_dos(dos: u64) -> Result<NtPath, NtStatus> {
        let len = if dos == 0 { 0 } else { ptr::wcslen(dos) };
        NtPath::new(dos, len).map(|(path, _)| path)
    }

    /// The attributes that name this path, case-insensitively, for an
    /// open or a query while the path lives.
    pub(crate) fn attributes(&mut self) -> ObjectAttributes {
        ObjectAttributes::new(addr_of(&mut self.string), OBJ_CASE_INSENSITIVE)
    }

    /// Hand the string to the program, which frees its buffer.
    fn into_raw(self) -> UnicodeString {
        let _ = self.buffer.into_raw();
        self.string
    }
}

/// Copy `n` guest units at `addr` into a scratch buffer.
pub(crate) fn copy_in(addr: u64, n: usize) -> Option<Scratch> {
    let mut s = scratch(n)?;
    GuestSlice::new(GuestPtr::new(addr), n).read_into(&mut s);
    Some(s)
}

/// The process parameters' `CurrentDirectory`.
fn current_directory() -> GuestPtr<Curdir> {
    field!(ptr::process_parameters(), RtlUserProcessParameters.current_directory)
}

/// The process parameters' `CurrentDirectory.DosPath`.
fn cwd_string() -> GuestPtr<UnicodeString> {
    field!(current_directory(), Curdir.dos_path)
}

/// The units of a `UNICODE_STRING`, copied.
pub(crate) fn copy_string(s: UnicodeString) -> Option<Scratch> {
    copy_in(s.buffer.addr(), usize::from(s.length) / 2)
}

/// The current directory's DOS path (with its trailing `\`), copied.
fn cwd() -> Option<Scratch> {
    copy_string(cwd_string().read())
}

fn status(e: PathError) -> NtStatus {
    match e {
        PathError::Invalid => NtStatus::OBJECT_NAME_INVALID,
        PathError::TooLong => NtStatus::NAME_TOO_LONG,
        PathError::Scratch => NtStatus::NO_MEMORY,
    }
}

/// `RTL_PATH_TYPE RtlDetermineDosPathNameType_U(PCWSTR Path)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDetermineDosPathNameType_U(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    // Only the first four units matter.
    let n = ptr::wcslen(p).min(4);
    let mut u = [0u16; 4];
    GuestSlice::new(GuestPtr::new(p), n).read_into(&mut u[..n]);
    path::path_type(&u[..n]) as u32
}

/// `ULONG RtlIsDosDeviceName_U(PCWSTR DosFileName)`: the device name's
/// byte offset in the high word and its byte length in the low word, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsDosDeviceName_U(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    let Some(s) = copy_in(p, ptr::wcslen(p)) else { return 0 };
    match path::dos_device(&s) {
        Some((off, len)) => ((2 * off as u32) << 16) | (2 * len as u32),
        None => 0,
    }
}

/// A full path in a scratch buffer: (buffer, length, file part).
pub(crate) fn full(name: u64, name_len: usize) -> Result<(Scratch, path::Full), NtStatus> {
    let n = copy_in(name, name_len).ok_or(NtStatus::NO_MEMORY)?;
    let c = cwd().ok_or(NtStatus::NO_MEMORY)?;
    let mut out = scratch(path::scratch_len(&n, &c)).ok_or(NtStatus::NO_MEMORY)?;
    let f = path::full_path(&n, &c, &mut out).map_err(status)?;
    Ok((out, f))
}

/// Copy `len` units and a NUL from `src` to the guest buffer `dst`.
fn copy_out(dst: u64, src: &[u16], len: usize) {
    let dst = GuestPtr::<u16>::new(dst);
    GuestSlice::new(dst, len).copy_from(&src[..len]);
    dst.add(len).write(0);
}

/// `ULONG RtlGetFullPathName_U(PCWSTR FileName, ULONG BufferLength, PWSTR Buffer,
/// PWSTR *FilePart)`: bytes written without the NUL, the bytes needed with it
/// if the buffer is too small, or 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFullPathName_U(name: Ptr, size: u32, buffer: Ptr, file_part: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let buffer = nt_types::wide(buffer);
    let file_part = nt_types::wide(file_part);
    if file_part != 0 {
        write_ptr(file_part, 0);
    }
    if name == 0 {
        return 0;
    }
    let Ok((out, f)) = full(name, ptr::wcslen(name)) else { return 0 };
    let need = 2 * (f.len as u32 + 1);
    if need > size {
        return need;
    }
    copy_out(buffer, &out, f.len);
    if file_part != 0
        && let Some(fp) = f.file_part
    {
        write_ptr(file_part, buffer + 2 * fp as u64);
    }
    2 * f.len as u32
}

/// `ULONG RtlGetFullPathName_UEx(PWSTR FileName, ULONG BufferLength, PWSTR Buffer,
/// PWSTR *FilePart, RTL_PATH_TYPE *InputPathType)`: `RtlGetFullPathName_U`
/// that also gives the input's path type (as the oracle and ReactOS
/// declare it; phnt's `NTSTATUS` and `BytesRequired` are not what it
/// does).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFullPathName_UEx(name: Ptr, size: u32, buffer: Ptr, file_part: Ptr, kind: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let buffer = nt_types::wide(buffer);
    let file_part = nt_types::wide(file_part);
    let kind = nt_types::wide(kind);
    if kind != 0 {
        ptr::write_u32(kind, if name == 0 { 0 } else { RtlDetermineDosPathNameType_U(nt_types::narrow(name)) });
    }
    RtlGetFullPathName_U(nt_types::narrow(name), size, nt_types::narrow(buffer), nt_types::narrow(file_part))
}

/// The NT path of the DOS path `name` (`len` units), as a heap
/// `UNICODE_STRING` in `nt` (the caller's, freed with
/// `RtlFreeUnicodeString`), with the file part's address.
fn to_nt(name: u64, len: usize, nt: GuestPtr<UnicodeString>, file_part: u64) -> NtStatus {
    if file_part != 0 {
        write_ptr(file_part, 0);
    }
    let (path, fp) = match NtPath::new(name, len) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let string = path.into_raw();
    nt.write(string);
    if file_part != 0
        && let Some(fp) = fp
    {
        write_ptr(file_part, string.buffer.add(fp).addr());
    }
    NtStatus::SUCCESS
}

/// Zero an `RTL_RELATIVE_NAME_U` (no relative-name optimisation: the NT
/// path is always absolute).
fn no_relative_name(rel: u64) {
    if rel != 0 {
        ptr::fill(rel, 32, 0);
    }
}

/// `NTSTATUS RtlDosPathNameToNtPathName_U_WithStatus(PCWSTR DosFileName,
/// PUNICODE_STRING NtFileName, PWSTR *FilePart, PRTL_RELATIVE_NAME_U RelativeName)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToNtPathName_U_WithStatus(name: Ptr, nt: Ptr, file_part: Ptr, rel: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let nt = GuestPtr::<UnicodeString>::new(nt_types::wide(nt));
    let file_part = nt_types::wide(file_part);
    let rel = nt_types::wide(rel);
    no_relative_name(rel);
    let len = if name == 0 { 0 } else { ptr::wcslen(name) };
    to_nt(name, len, nt, file_part).to_raw()
}

/// `BOOLEAN RtlDosPathNameToNtPathName_U(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToNtPathName_U(name: Ptr, nt: Ptr, file_part: Ptr, rel: Ptr) -> u8 {
    (RtlDosPathNameToNtPathName_U_WithStatus(name, nt, file_part, rel) == 0) as u8
}

/// `NTSTATUS RtlDosPathNameToRelativeNtPathName_U_WithStatus(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToRelativeNtPathName_U_WithStatus(
    name: Ptr,
    nt: Ptr,
    file_part: Ptr,
    rel: Ptr,
) -> u32 {
    RtlDosPathNameToNtPathName_U_WithStatus(name, nt, file_part, rel)
}

/// `BOOLEAN RtlDosPathNameToRelativeNtPathName_U(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDosPathNameToRelativeNtPathName_U(name: Ptr, nt: Ptr, file_part: Ptr, rel: Ptr) -> u8 {
    RtlDosPathNameToNtPathName_U(name, nt, file_part, rel)
}

/// `VOID RtlReleaseRelativeName(PRTL_RELATIVE_NAME_U RelativeName)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlReleaseRelativeName(_rel: Ptr) {
    let _rel = nt_types::wide(_rel);
}

/// `ULONG RtlGetLongestNtPathLength(VOID)`: `MAX_PATH` with the longest
/// prefix (`\??\UNC\`) and the NUL, 277, as on Windows; longer paths are
/// fine anyway.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetLongestNtPathLength() -> u32 {
    260 + 16 + 1
}

/// `ULONG RtlGetCurrentDirectory_U(ULONG BufferLength, PWSTR Buffer)`: the
/// current directory without its trailing `\` (except a root), in bytes;
/// the size needed with the NUL if the buffer is too small.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentDirectory_U(size: u32, buffer: Ptr) -> u32 {
    let buffer = nt_types::wide(buffer);
    RtlAcquirePebLock();
    let c = cwd_string().read();
    let mut n = usize::from(c.length) / 2;
    // `C:\` keeps its separator; `C:\work\` loses it.
    if n > 3 && GuestPtr::from(c.buffer.add(n - 1)).read() == b'\\' as u16 {
        n -= 1;
    }
    let need = 2 * (n as u32 + 1);
    let r = if need > size {
        need
    } else {
        ptr::copy(buffer, c.buffer.addr(), 2 * n as u64);
        GuestPtr::<u16>::new(buffer).add(n).write(0);
        2 * n as u32
    };
    RtlReleasePebLock();
    r
}

/// `NTSTATUS RtlSetCurrentDirectory_U(PUNICODE_STRING PathName)`: open the
/// directory (so it must exist and be one), then replace the handle and
/// the path in the process parameters.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetCurrentDirectory_U(name: Ptr) -> u32 {
    let name = GuestPtr::<UnicodeString>::new(nt_types::wide(name));
    let s = name.read();
    let (mut out, f) = match full(s.buffer.addr(), usize::from(s.length) / 2) {
        Ok(v) => v,
        Err(e) => return e.to_raw(),
    };
    if f.device {
        return NtStatus::NOT_A_DIRECTORY.to_raw();
    }
    let mut len = f.len;
    // Room for the trailing separator.
    let dos = &mut out[..];
    if len == 0 || dos[len - 1] != b'\\' as u16 {
        if len >= dos.len() {
            return NtStatus::NAME_TOO_LONG.to_raw();
        }
        dos[len] = b'\\' as u16;
        len += 1;
    }
    // Open it by its NT path, without the separator (but a root's), so a
    // missing directory is a missing name.
    let mut nt = match NtPath::of_units(&out[..if len > 3 { len - 1 } else { len }]) {
        Ok((path, _)) => path,
        Err(st) => return st.to_raw(),
    };
    let mut attrs = nt.attributes();
    let (mut handle, mut iosb) = (0u64, IoStatusBlock::default());
    let st = stubs::NtOpenFile(
        nt_types::narrow(addr_of(&mut handle)),
        access::FILE_TRAVERSE | access::SYNCHRONIZE,
        nt_types::narrow(addr_of(&mut attrs)),
        nt_types::narrow(addr_of(&mut iosb)),
        share::READ | share::WRITE,
        options::FILE_DIRECTORY_FILE | options::FILE_SYNCHRONOUS_IO_NONALERT | options::FILE_OPEN_FOR_BACKUP_INTENT,
    );
    drop(nt);
    if st != 0 {
        return st;
    }
    RtlAcquirePebLock();
    let cd = cwd_string();
    let c = cd.read();
    let r = if 2 * len + 2 > usize::from(c.maximum_length) {
        stubs::NtClose(nt_types::narrow(handle));
        NtStatus::NAME_TOO_LONG
    } else {
        GuestSlice::new(GuestPtr::from(c.buffer), len).copy_from(&out[..len]);
        GuestPtr::from(c.buffer.add(len)).write(0);
        field!(cd, UnicodeString.length).write(2 * len as u16);
        let at = field!(current_directory(), Curdir.handle);
        let old = at.read();
        at.write(nt_types::narrow(handle));
        if old != 0 && old != nt_types::narrow(Handle::NULL.0) {
            stubs::NtClose(old);
        }
        NtStatus::SUCCESS
    };
    RtlReleasePebLock();
    r.to_raw()
}

/// `BOOLEAN RtlDoesFileExists_U(PCWSTR FileName)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDoesFileExists_U(name: Ptr) -> u8 {
    let name = nt_types::wide(name);
    let Ok(mut nt) = NtPath::of_dos(name) else { return 0 };
    let mut attrs = nt.attributes();
    let mut basic = [0u64; 5];
    let st = stubs::NtQueryAttributesFile(nt_types::narrow(addr_of(&mut attrs)), nt_types::narrow(addr_of(&mut basic)));
    drop(nt);
    (st == 0) as u8
}

/// `BOOLEAN RtlIsNameInExpression(PUNICODE_STRING Expression, PUNICODE_STRING Name,
/// BOOLEAN IgnoreCase, PWCH UpcaseTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsNameInExpression(expr: Ptr, name: Ptr, ignore_case: u8, _upcase: Ptr) -> u8 {
    let expr = GuestPtr::<UnicodeString>::new(nt_types::wide(expr));
    let name = GuestPtr::<UnicodeString>::new(nt_types::wide(name));
    let _upcase = nt_types::wide(_upcase);
    let (Some(es), Some(ns)) = (copy_string(expr.read()), copy_string(name.read())) else {
        return 0;
    };
    rtl::wildcard::matches(&es, &ns, ignore_case != 0) as u8
}

/// `BOOLEAN RtlDoesNameContainWildCards(PUNICODE_STRING Expression)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDoesNameContainWildCards(expr: Ptr) -> u8 {
    let expr = GuestPtr::<UnicodeString>::new(nt_types::wide(expr));
    let Some(s) = copy_string(expr.read()) else { return 0 };
    rtl::wildcard::has_wildcards(&s) as u8
}
