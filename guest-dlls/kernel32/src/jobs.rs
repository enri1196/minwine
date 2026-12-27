//! Job objects (D798 item 6), kernel32's own as on Windows
//! (`api-ms-win-core-job-l2` is hosted by kernel32): `CreateJobObjectA/W`,
//! `OpenJobObjectA/W`, `AssignProcessToJobObject` and the limit classes of
//! `SetInformationJobObject` and `QueryInformationJobObject`, over ntdll's
//! job calls. What a job does is the NT layer's (`crates/nt-layer/src/jobs.rs`).
//!
//! A job's name is mapped as kernelbase maps the other named objects'
//! (D75): `Global\x` to `\BaseNamedObjects\x`, `Local\x` and `x` to the
//! session's directory, case-sensitive (D536).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, ObjectAttributes, SecurityAttributes, UnicodeString};

use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// `JOB_OBJECT_ALL_ACCESS`, `OBJ_INHERIT`, `OBJ_OPENIF`.
const JOB_OBJECT_ALL_ACCESS: u32 = 0x001F_001F;
const OBJ_INHERIT: u32 = 0x02;
const OBJ_OPENIF: u32 = 0x80;
/// `ERROR_SUCCESS`, `ERROR_ALREADY_EXISTS`, `ERROR_FILENAME_EXCED_RANGE`,
/// `ERROR_INVALID_NAME`.
const ERROR_SUCCESS: u32 = 0;
const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_FILENAME_EXCED_RANGE: u32 = 206;
const ERROR_INVALID_NAME: u32 = 123;
use crate::{ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY};

const GLOBAL: &str = "\\BaseNamedObjects\\";
const SESSION: &str = "\\Sessions\\1\\BaseNamedObjects\\";

/// A job's NT name, on the process heap.
struct ObjectName {
    /// Holds the text `us` points at.
    _block: HeapBlock,
    us: UnicodeString,
}

/// Does the UTF-16 string at `s` (`n` units) start with the ASCII `prefix`,
/// in exactly that case?
fn has_prefix(s: u64, n: usize, prefix: &str) -> bool {
    prefix.len() <= n && prefix.bytes().enumerate().all(|(i, b)| GuestPtr::<u16>::new(s).add(i).read() == b as u16)
}

impl ObjectName {
    /// The NT name for the Win32 name at `name`; `None` for NULL or empty.
    /// `Err` is a Win32 error.
    fn new(name: u64) -> Result<Option<ObjectName>, u32> {
        if name == 0 {
            return Ok(None);
        }
        let n = ptr::wcslen(name);
        if n == 0 {
            return Ok(None);
        }
        let (dir, skip) = if has_prefix(name, n, "Global\\") {
            (GLOBAL, 7)
        } else if has_prefix(name, n, "Local\\") {
            (SESSION, 6)
        } else {
            (SESSION, 0)
        };
        let units = dir.len() + n - skip;
        if units > 0x7FFE {
            return Err(ERROR_FILENAME_EXCED_RANGE);
        }
        let block = HeapBlock::new(2 * units as u64).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        for (i, b) in dir.bytes().enumerate() {
            GuestPtr::<u16>::new(block.addr()).add(i).write(b as u16);
        }
        ptr::copy(block.addr() + 2 * dir.len() as u64, name + 2 * skip as u64, 2 * (n - skip) as u64);
        let us = UnicodeString::counted(BuffPtr::new(block.addr()), units);
        Ok(Some(ObjectName { _block: block, us }))
    }
}

/// `SECURITY_ATTRIBUTES.bInheritHandle` as `OBJ_INHERIT`.
fn inherit(sa: u64) -> u32 {
    let sa = GuestPtr::<SecurityAttributes>::new(sa);
    if !sa.is_null() && field!(sa, SecurityAttributes.inherit_handle).read() != 0 { OBJ_INHERIT } else { 0 }
}

/// The status's Win32 error, set as the last error; 0.
fn nt_fail(status: u32) -> u32 {
    imports::SetLastError(imports::RtlNtStatusToDosError(status));
    0
}

/// A status as a BOOL, setting the error on failure.
pub(crate) fn bool_of(status: u32) -> u32 {
    if NtStatus(status).is_success() { 1 } else { nt_fail(status) }
}

/// `HANDLE CreateJobObjectW(LPSECURITY_ATTRIBUTES lpJobAttributes, LPCWSTR
/// lpName)`: a job with `JOB_OBJECT_ALL_ACCESS` (Learn); an existing job of
/// that name is opened with `ERROR_ALREADY_EXISTS`, and a name another kind
/// of object holds is NULL with `ERROR_INVALID_HANDLE` (Learn). A new one
/// leaves the last error `ERROR_SUCCESS` (inferred, as kernelbase's other
/// creations do). The security descriptor is not read (D543: no object
/// security).
#[unsafe(no_mangle)]
pub extern "system" fn CreateJobObjectW(sa: Ptr, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    let mut n = match ObjectName::new(name) {
        Ok(n) => n,
        Err(e) => {
            imports::SetLastError(e);
            return 0;
        }
    };
    let attributes = inherit(sa);
    let mut h = 0u64;
    let s = match n.as_mut() {
        Some(n) => {
            let mut oa = ObjectAttributes::new(addr_of(&mut n.us), attributes | OBJ_OPENIF);
            imports::NtCreateJobObject(addr_of(&mut h), JOB_OBJECT_ALL_ACCESS, addr_of(&mut oa))
        }
        None => {
            let mut oa = ObjectAttributes::new(0, attributes);
            imports::NtCreateJobObject(addr_of(&mut h), JOB_OBJECT_ALL_ACCESS, addr_of(&mut oa))
        }
    };
    if s == NtStatus::OBJECT_NAME_EXISTS.to_raw() {
        imports::SetLastError(ERROR_ALREADY_EXISTS);
        return h;
    }
    if s != 0 {
        nt_fail(s);
        return 0;
    }
    imports::SetLastError(ERROR_SUCCESS);
    h
}

/// `HANDLE CreateJobObjectA(LPSECURITY_ATTRIBUTES lpJobAttributes, LPCSTR
/// lpName)`: the name in the ANSI code page, then the W form.
#[unsafe(no_mangle)]
pub extern "system" fn CreateJobObjectA(sa: Ptr, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    crate::with_wide(name, |w| CreateJobObjectW(nt_types::narrow(sa), nt_types::narrow(w)))
}

/// `HANDLE OpenJobObjectW(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCWSTR lpName)`: the job of that name (Learn). NULL is
/// `ERROR_INVALID_PARAMETER` and an empty name `ERROR_INVALID_NAME`, as for
/// kernelbase's other `Open*` functions (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenJobObjectW(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut n = match ObjectName::new(name) {
        Ok(Some(n)) => n,
        Ok(None) => {
            imports::SetLastError(ERROR_INVALID_NAME);
            return 0;
        }
        Err(e) => {
            imports::SetLastError(e);
            return 0;
        }
    };
    let attributes = if inherit_handle != 0 { OBJ_INHERIT } else { 0 };
    let mut oa = ObjectAttributes::new(addr_of(&mut n.us), attributes);
    let mut h = 0u64;
    let s = imports::NtOpenJobObject(addr_of(&mut h), access, addr_of(&mut oa));
    if s != 0 {
        nt_fail(s);
        return 0;
    }
    h
}

/// `HANDLE OpenJobObjectA(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCSTR lpName)`.
#[unsafe(no_mangle)]
pub extern "system" fn OpenJobObjectA(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    crate::with_wide(name, |w| OpenJobObjectW(access, inherit_handle, nt_types::narrow(w)))
}

/// `BOOL AssignProcessToJobObject(HANDLE hJob, HANDLE hProcess)` (Learn:
/// `JOB_OBJECT_ASSIGN_PROCESS` on the job, `PROCESS_SET_QUOTA` and
/// `PROCESS_TERMINATE` on the process).
#[unsafe(no_mangle)]
pub extern "system" fn AssignProcessToJobObject(job: SPtr, process: SPtr) -> u32 {
    let job = nt_types::wide_s(job);
    let process = nt_types::wide_s(process);
    bool_of(imports::NtAssignProcessToJobObject(job, process))
}

/// `BOOL SetInformationJobObject(HANDLE hJob, JOBOBJECTINFOCLASS
/// JobObjectInformationClass, LPVOID lpJobObjectInformation, DWORD
/// cbJobObjectInformationLength)`: the basic and extended limits; other
/// classes fail (`limit job-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn SetInformationJobObject(job: SPtr, class: u32, info: Ptr, length: u32) -> u32 {
    let job = nt_types::wide_s(job);
    let info = nt_types::wide(info);
    bool_of(imports::NtSetInformationJobObject(job, class, info, length))
}

/// `BOOL QueryInformationJobObject(HANDLE hJob, JOBOBJECTINFOCLASS
/// JobObjectInformationClass, LPVOID lpJobObjectInformation, DWORD
/// cbJobObjectInformationLength, LPDWORD lpReturnLength)` (D738, amended by
/// D798): the basic and extended limits of the job, or with a NULL handle
/// of the job this process is in; NULL with no job stays
/// `ERROR_INVALID_HANDLE` (D738's answer, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn QueryInformationJobObject(job: SPtr, class: u32, info: Ptr, length: u32, ret: Ptr) -> u32 {
    let job = nt_types::wide_s(job);
    let info = nt_types::wide(info);
    let ret = nt_types::wide(ret);
    bool_of(imports::NtQueryInformationJobObject(job, class, info, length, ret))
}

/// `BOOL TerminateJobObject(HANDLE hJob, UINT uExitCode)` (D1113): every
/// process of the job ends with `uExitCode`, as by `TerminateProcess`
/// (Learn), the calling one last when it is in the job. The handle needs
/// `JOB_OBJECT_TERMINATE`.
#[unsafe(no_mangle)]
pub extern "system" fn TerminateJobObject(job: SPtr, code: u32) -> u32 {
    let job = nt_types::wide_s(job);
    bool_of(imports::NtTerminateJobObject(job, code))
}

/// `ERROR_NOT_SUPPORTED`.
const ERROR_NOT_SUPPORTED: u32 = 50;

fn fail(e: u32) -> u32 {
    imports::SetLastError(e);
    0
}

/// `BOOL CreateJobSet(ULONG NumJob, PJOB_SET_ARRAY UserJobSet, ULONG
/// Flags)`: sets of jobs are what nested jobs replaced: `ERROR_NOT_SUPPORTED`
/// whatever the arguments, as on Windows (native run 51620172278,
/// `job-set-*`, D1157).
#[unsafe(no_mangle)]
pub extern "system" fn CreateJobSet(_count: u32, _set: Ptr, _flags: u32) -> u32 {
    fail(ERROR_NOT_SUPPORTED)
}

/// `VOID FreeMemoryJobObject(VOID *Buffer)`: a block of the process heap, as
/// `QueryIoRateControlInformationJobObject` would allocate it.
#[unsafe(no_mangle)]
pub extern "system" fn FreeMemoryJobObject(buffer: Ptr) {
    let buffer = nt_types::wide(buffer);
    drop(imports::HeapBlock::from_raw(buffer));
}

/// `DWORD QueryIoRateControlInformationJobObject(HANDLE hJob, PCWSTR
/// VolumeName, JOBOBJECT_IO_RATE_CONTROL_INFORMATION **InfoBlocks, ULONG
/// *InfoBlockCount)`: Learn: "Windows 10, version 1607, and newer: This
/// function is not supported." 0 with `ERROR_BAD_LENGTH`, as Windows answers
/// for a job without a limit (native run 51620172278, `io-rate-query`,
/// D1157).
#[unsafe(no_mangle)]
pub extern "system" fn QueryIoRateControlInformationJobObject(
    _job: SPtr,
    _volume: Ptr,
    _blocks: Ptr,
    _count: Ptr,
) -> u32 {
    const ERROR_BAD_LENGTH: u32 = 24;
    fail(ERROR_BAD_LENGTH)
}

/// `BOOL SetIoRateControlInformationJobObject(HANDLE hJob,
/// JOBOBJECT_IO_RATE_CONTROL_INFORMATION *IoRateControlInfo)`: a structure
/// succeeds, whether it enables a control or not (native runs 51620172278
/// `io-rate-set` and 51756426351 `io-rate-enable`). minwine limits nothing,
/// and [`QueryIoRateControlInformationJobObject`] goes on to say the job has
/// no limit, as it does in that run right after a control was enabled
/// (D1260). `info` is read, so that a bad pointer faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetIoRateControlInformationJobObject(_job: SPtr, info: Ptr) -> u32 {
    /// `ControlFlags` as a DWORD of the structure, after three LONG64s, a
    /// pointer and `BaseIoSize`.
    const CONTROL_FLAGS: usize = 7 + size_of::<Ptr>() / 4;
    GuestPtr::<u32>::new(nt_types::wide(info)).add(CONTROL_FLAGS).read();
    1
}
