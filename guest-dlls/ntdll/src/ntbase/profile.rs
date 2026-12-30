//! What the kernel keeps for its own debugging and profiling (D1326). minwine
//! has no kernel debugger and no profile interrupt, and the program's token
//! has neither `SeDebugPrivilege` nor `SeSystemProfilePrivilege` (D798), so
//! most of this is refused, as Windows refuses it to such a program. The
//! statuses are native run 52106714478's (D1417), but for those of the missing
//! privileges, which the run's administrator held.

use core::ffi::c_void;

use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::abi::ProcessBasicInformation;

use super::{GroupAffinity, code, put};
use crate::ptr::GuestPtr;
use crate::stubs;

/// Is `h` a handle at all? Then it is none of a profile object, for there are
/// no such.
fn no_profile(h: Handle) -> NtStatus {
    /// `ObjectBasicInformation` and its size.
    const BASIC: u32 = 0;
    let mut info = [0u64; 7];
    match stubs::NtQueryObject(h, BASIC, GuestPtr::of(&mut info).cast(), 56, GuestPtr::null()) {
        NtStatus::INVALID_HANDLE => NtStatus::INVALID_HANDLE,
        _ => NtStatus::OBJECT_TYPE_MISMATCH,
    }
}

/// Everything about a profile that can be wrong, and then that there is none
/// to be had.
fn profile(process: Handle, bucket_shift: u32, buffer_size: u32) -> NtStatus {
    if buffer_size == 0 {
        return NtStatus::INVALID_PARAMETER_7;
    }
    if !(2..=31).contains(&bucket_shift) {
        return NtStatus::INVALID_PARAMETER;
    }
    if process.is_null() {
        return NtStatus::PRIVILEGE_NOT_HELD;
    }
    /// `ProcessBasicInformation`.
    const BASIC: u32 = 0;
    let mut info = ProcessBasicInformation::default();
    let size = size_of::<ProcessBasicInformation>() as u32;
    match stubs::NtQueryInformationProcess(process, BASIC, GuestPtr::of(&mut info).cast(), size, GuestPtr::null()) {
        NtStatus::SUCCESS => NtStatus::NOT_SUPPORTED,
        s => s,
    }
}

calls! {
    /// `NTSTATUS NtQueryDebugFilterState(ULONG ComponentId, ULONG Level)`:
    /// TRUE if a text of the level is shown, FALSE of a component there is
    /// not (native run 52106714478, D1417).
    fn NtQueryDebugFilterState raw_query_filter(component: u32, level: u32) {
        // An answer, not a status.
        NtStatus(rtl::debug::shown(component, level).into())
    }

    /// `NTSTATUS NtSetDebugFilterState(ULONG ComponentId, ULONG Level, BOOLEAN
    /// State)`: it takes `SeDebugPrivilege`.
    fn NtSetDebugFilterState raw_set_filter(_component: u32, _level: u32, _state: u8) {
        NtStatus::ACCESS_DENIED
    }

    /// `NTSTATUS NtSystemDebugControl(SYSDBG_COMMAND Command, PVOID
    /// InputBuffer, ULONG InputBufferLength, PVOID OutputBuffer, ULONG
    /// OutputBufferLength, PULONG ReturnLength)`: it takes `SeDebugPrivilege`,
    /// and there is none in WoW64.
    fn NtSystemDebugControl raw_system_debug(_command: u32, _in: GuestPtr<u8>, _in_len: u32, _out: GuestPtr<u8>, _out_len: u32, _ret: GuestPtr<u32>) {
        if cfg!(target_pointer_width = "32") { NtStatus::NOT_IMPLEMENTED } else { NtStatus::ACCESS_DENIED }
    }

    /// `NTSTATUS NtQueryIntervalProfile(KPROFILE_SOURCE ProfileSource, PULONG
    /// Interval)`: the timer's is 1 ms; 0 is that of a source there is not.
    fn NtQueryIntervalProfile raw_query_interval(source: u32, interval: GuestPtr<u32>) {
        /// `ProfileTime`, and its interval in 100 ns.
        const TIME: u32 = 0;
        const EVERY: u32 = 10_000;
        let every = if source == TIME { EVERY } else { 0 };
        code(put(interval, every))
    }

    /// `NTSTATUS NtSetIntervalProfile(ULONG Interval, KPROFILE_SOURCE
    /// Source)`: it takes `SeSystemProfilePrivilege`.
    fn NtSetIntervalProfile raw_set_interval(_interval: u32, _source: u32) {
        NtStatus::PRIVILEGE_NOT_HELD
    }

    /// `NTSTATUS NtCreateProfile(PHANDLE ProfileHandle, HANDLE Process, PVOID
    /// ProfileBase, SIZE_T ProfileSize, ULONG BucketSize, PULONG Buffer, ULONG
    /// BufferSize, KPROFILE_SOURCE ProfileSource, KAFFINITY Affinity)`
    fn NtCreateProfile raw_create_profile(_handle: GuestPtr<Handle>, process: Handle, _base: GuestPtr<c_void>, _size: usize, bucket: u32, _buffer: GuestPtr<u32>, buffer_size: u32, _source: u32, _affinity: usize) {
        profile(process, bucket, buffer_size)
    }

    /// `NTSTATUS NtCreateProfileEx(PHANDLE ProfileHandle, HANDLE Process, PVOID
    /// ProfileBase, SIZE_T ProfileSize, ULONG BucketSize, PULONG Buffer, ULONG
    /// BufferSize, KPROFILE_SOURCE ProfileSource, USHORT GroupCount,
    /// PGROUP_AFFINITY GroupAffinity)`
    fn NtCreateProfileEx raw_create_profile_ex(_handle: GuestPtr<Handle>, process: Handle, _base: GuestPtr<c_void>, _size: usize, bucket: u32, _buffer: GuestPtr<u32>, buffer_size: u32, _source: u32, _groups: u16, _affinity: GuestPtr<GroupAffinity>) {
        profile(process, bucket, buffer_size)
    }

    /// `NTSTATUS NtStartProfile(HANDLE ProfileHandle)`
    fn NtStartProfile raw_start_profile(profile: Handle) {
        no_profile(profile)
    }

    /// `NTSTATUS NtStopProfile(HANDLE ProfileHandle)`
    fn NtStopProfile raw_stop_profile(profile: Handle) {
        // Not folded into NtStartProfile.
        core::hint::black_box(());
        no_profile(profile)
    }
}
