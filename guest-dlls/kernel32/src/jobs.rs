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
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, ObjectAttributes, SecurityAttributes, UnicodeString};

use crate::error::*;
use crate::handle::Handle;
use crate::imports::{self, HeapBlock};
use crate::nt::OBJ_INHERIT;
use crate::ptr::{self, GuestPtr};
use crate::text::{Char, Text, Units, copied};

/// `JOB_OBJECT_ALL_ACCESS`, `OBJ_OPENIF`.
const JOB_OBJECT_ALL_ACCESS: u32 = 0x001F_001F;
const OBJ_OPENIF: u32 = 0x80;

/// A job's NT name.
struct ObjectName {
    /// Holds the text `us` points at.
    _units: Units,
    us: UnicodeString,
}

/// `units` behind the ASCII `prefix`, in exactly that case.
fn without<'a>(units: &'a [u16], prefix: &str) -> Option<&'a [u16]> {
    let (head, rest) = units.split_at_checked(prefix.len())?;
    head.iter().copied().eq(prefix.bytes().map(u16::from)).then_some(rest)
}

impl ObjectName {
    /// The NT name for the Win32 name at `name`; `None` for NULL or empty.
    fn new<T: Char>(name: GuestPtr<T>) -> R<Option<ObjectName>> {
        const GLOBAL: &str = "\\BaseNamedObjects\\";
        const SESSION: &str = "\\Sessions\\1\\BaseNamedObjects\\";
        const LONGEST: usize = 0x7FFE;
        let Some(name) = Text::optional(name)?.filter(|name| !name.units().is_empty()) else {
            return Ok(None);
        };
        let name = name.units();
        let (dir, name) = match (without(name, "Global\\"), without(name, "Local\\")) {
            (Some(rest), _) => (GLOBAL, rest),
            (_, Some(rest)) => (SESSION, rest),
            _ => (SESSION, name),
        };
        if dir.len() + name.len() > LONGEST {
            return Err(FILENAME_EXCED_RANGE);
        }
        let mut units: Units = copied(&[], dir.len() + name.len())?;
        units.extend(dir.bytes().map(u16::from));
        units.extend_from_slice(name);
        let us = UnicodeString::counted(BuffPtr::new(ptr::start_of(&units).addr()), units.len());
        Ok(Some(ObjectName { _units: units, us }))
    }
}

/// `CreateJobObject`, in either character.
fn create<T: Char>(sa: GuestPtr<SecurityAttributes>, name: GuestPtr<T>) -> R<Handle> {
    let inherit = !sa.is_null() && field!(sa, SecurityAttributes.inherit_handle).read() != 0;
    let inherit = if inherit { OBJ_INHERIT } else { 0 };
    let mut name = ObjectName::new(name)?;
    let mut attributes = match &mut name {
        Some(name) => ObjectAttributes::new(GuestPtr::of(&mut name.us).addr(), inherit | OBJ_OPENIF),
        None => ObjectAttributes::new(0, inherit),
    };
    let mut h = Handle::NULL;
    let attributes = GuestPtr::of(&mut attributes);
    let last = match imports::NtCreateJobObject(GuestPtr::of(&mut h), JOB_OBJECT_ALL_ACCESS, attributes) {
        NtStatus::SUCCESS => Win32::SUCCESS,
        NtStatus::OBJECT_NAME_EXISTS => Win32::ALREADY_EXISTS,
        status => return Err(imports::RtlNtStatusToDosError(status)),
    };
    imports::SetLastError(last);
    Ok(h)
}

/// `HANDLE CreateJobObjectW(LPSECURITY_ATTRIBUTES lpJobAttributes, LPCWSTR
/// lpName)`: a job with `JOB_OBJECT_ALL_ACCESS` (Learn); an existing job of
/// that name is opened with `ERROR_ALREADY_EXISTS`, and a name another kind
/// of object holds is NULL with `ERROR_INVALID_HANDLE` (Learn). A new one
/// leaves the last error `ERROR_SUCCESS` (inferred, as kernelbase's other
/// creations do). The security descriptor is not read (D543: no object
/// security).
#[unsafe(no_mangle)]
pub extern "system" fn CreateJobObjectW(sa: GuestPtr<SecurityAttributes>, name: GuestPtr<u16>) -> Handle {
    or_null(create(sa, name))
}

/// `HANDLE CreateJobObjectA(LPSECURITY_ATTRIBUTES lpJobAttributes, LPCSTR
/// lpName)`: the name in the ANSI code page.
#[unsafe(no_mangle)]
pub extern "system" fn CreateJobObjectA(sa: GuestPtr<SecurityAttributes>, name: GuestPtr<u8>) -> Handle {
    or_null(create(sa, name))
}

/// `OpenJobObject`, in either character.
fn open<T: Char>(access: u32, inherit: u32, name: GuestPtr<T>) -> R<Handle> {
    let mut name = ObjectName::new(given(name)?)?.ok_or(Win32::INVALID_NAME)?;
    let inherit = if inherit != 0 { OBJ_INHERIT } else { 0 };
    let mut attributes = ObjectAttributes::new(GuestPtr::of(&mut name.us).addr(), inherit);
    let mut h = Handle::NULL;
    match imports::NtOpenJobObject(GuestPtr::of(&mut h), access, GuestPtr::of(&mut attributes)) {
        NtStatus::SUCCESS => Ok(h),
        status => Err(imports::RtlNtStatusToDosError(status)),
    }
}

/// `HANDLE OpenJobObjectW(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCWSTR lpName)`: the job of that name (Learn). NULL is
/// `ERROR_INVALID_PARAMETER` and an empty name `ERROR_INVALID_NAME`, as for
/// kernelbase's other `Open*` functions (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenJobObjectW(access: u32, inherit: u32, name: GuestPtr<u16>) -> Handle {
    or_null(open(access, inherit, name))
}

/// `HANDLE OpenJobObjectA(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCSTR lpName)`.
#[unsafe(no_mangle)]
pub extern "system" fn OpenJobObjectA(access: u32, inherit: u32, name: GuestPtr<u8>) -> Handle {
    or_null(open(access, inherit, name))
}

/// `BOOL AssignProcessToJobObject(HANDLE hJob, HANDLE hProcess)` (Learn:
/// `JOB_OBJECT_ASSIGN_PROCESS` on the job, `PROCESS_SET_QUOTA` and
/// `PROCESS_TERMINATE` on the process).
#[unsafe(no_mangle)]
pub extern "system" fn AssignProcessToJobObject(job: Handle, process: Handle) -> u32 {
    boolean(check(imports::NtAssignProcessToJobObject(job, process)))
}

/// `BOOL SetInformationJobObject(HANDLE hJob, JOBOBJECTINFOCLASS
/// JobObjectInformationClass, LPVOID lpJobObjectInformation, DWORD
/// cbJobObjectInformationLength)`: the basic and extended limits; other
/// classes fail (`limit job-classes`).
#[unsafe(no_mangle)]
pub extern "system" fn SetInformationJobObject(job: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> u32 {
    boolean(check(imports::NtSetInformationJobObject(job, class, info, length)))
}

/// `BOOL QueryInformationJobObject(HANDLE hJob, JOBOBJECTINFOCLASS
/// JobObjectInformationClass, LPVOID lpJobObjectInformation, DWORD
/// cbJobObjectInformationLength, LPDWORD lpReturnLength)` (D738, amended by
/// D798): the basic and extended limits of the job, or with a NULL handle
/// of the job this process is in; NULL with no job stays
/// `ERROR_INVALID_HANDLE` (D738's answer, inferred).
#[unsafe(no_mangle)]
pub extern "system" fn QueryInformationJobObject(
    job: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> u32 {
    boolean(check(imports::NtQueryInformationJobObject(job, class, info, length, ret)))
}

/// `BOOL TerminateJobObject(HANDLE hJob, UINT uExitCode)` (D1113): every
/// process of the job ends with `uExitCode`, as by `TerminateProcess`
/// (Learn), the calling one last when it is in the job. The handle needs
/// `JOB_OBJECT_TERMINATE`.
#[unsafe(no_mangle)]
pub extern "system" fn TerminateJobObject(job: Handle, code: u32) -> u32 {
    boolean(check(imports::NtTerminateJobObject(job, code)))
}

/// `BOOL CreateJobSet(ULONG NumJob, PJOB_SET_ARRAY UserJobSet, ULONG
/// Flags)`: sets of jobs are what nested jobs replaced: `ERROR_NOT_SUPPORTED`
/// whatever the arguments, as on Windows (native run 51620172278,
/// `job-set-*`, D1157).
#[unsafe(no_mangle)]
pub extern "system" fn CreateJobSet(_count: u32, _set: GuestPtr<u8>, _flags: u32) -> u32 {
    boolean(Err(Win32::NOT_SUPPORTED))
}

/// `VOID FreeMemoryJobObject(VOID *Buffer)`: a block of the process heap, as
/// `QueryIoRateControlInformationJobObject` would allocate it.
#[unsafe(no_mangle)]
pub extern "system" fn FreeMemoryJobObject(buffer: GuestPtr<u8>) {
    drop(HeapBlock::from_raw(buffer.addr()));
}

/// `JOBOBJECT_IO_RATE_CONTROL_INFORMATION`.
#[repr(C)]
pub struct IoRateControl {
    max_iops: i64,
    max_bandwidth: i64,
    reservation_iops: i64,
    volume_name: GuestPtr<u16>,
    base_io_size: u32,
    control_flags: u32,
}

/// `DWORD QueryIoRateControlInformationJobObject(HANDLE hJob, PCWSTR
/// VolumeName, JOBOBJECT_IO_RATE_CONTROL_INFORMATION **InfoBlocks, ULONG
/// *InfoBlockCount)`: Learn: "Windows 10, version 1607, and newer: This
/// function is not supported." 0 with `ERROR_BAD_LENGTH`, as Windows answers
/// for a job without a limit (native run 51620172278, `io-rate-query`,
/// D1157).
#[unsafe(no_mangle)]
pub extern "system" fn QueryIoRateControlInformationJobObject(
    _job: Handle,
    _volume: GuestPtr<u16>,
    _blocks: GuestPtr<GuestPtr<IoRateControl>>,
    _count: GuestPtr<u32>,
) -> u32 {
    boolean(Err(BAD_LENGTH))
}

/// `BOOL SetIoRateControlInformationJobObject(HANDLE hJob,
/// JOBOBJECT_IO_RATE_CONTROL_INFORMATION *IoRateControlInfo)`: a structure
/// succeeds, whether it enables a control or not (native runs 51620172278
/// `io-rate-set` and 51756426351 `io-rate-enable`). minwine limits nothing,
/// and [`QueryIoRateControlInformationJobObject`] goes on to say the job has
/// no limit, as it does in that run right after a control was enabled
/// (D1260). `info` is read, so that a bad pointer faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetIoRateControlInformationJobObject(_job: Handle, info: GuestPtr<IoRateControl>) -> u32 {
    field!(info, IoRateControl.control_flags).read_once();
    1
}
