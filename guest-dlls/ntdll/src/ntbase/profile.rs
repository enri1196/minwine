//! What the kernel keeps for its own debugging and profiling (D1326). minwine
//! has no kernel debugger and no profile interrupt, and the program's token
//! has neither `SeDebugPrivilege` nor `SeSystemProfilePrivilege` (D798), so
//! most of this is refused, as Windows refuses it to such a program. The
//! statuses are native run 52106714478's (D1417), but for those of the missing
//! privileges, which the run's administrator held.

use nt_types::abi::ProcessBasicInformation;
use nt_types::{NtStatus, Ptr, SPtr, Sysno, narrow, wide, wide_s};

use super::{code, put};
use crate::ptr::addr_of;
use crate::stubs::call;

/// Is `h` a handle at all? Then it is none of a profile object, for there are
/// no such.
fn no_profile(h: SPtr) -> u32 {
    /// `ObjectBasicInformation` and its size.
    const BASIC: u64 = 0;
    let mut info = [0u64; 7];
    match call(Sysno::NtQueryObject, &[wide_s(h), BASIC, addr_of(&mut info), 56, 0]) {
        s if s == NtStatus::INVALID_HANDLE.0 => s,
        _ => NtStatus::OBJECT_TYPE_MISMATCH.0,
    }
}

/// Everything about a profile that can be wrong, and then that there is none
/// to be had.
fn profile(process: SPtr, bucket_shift: u32, buffer_size: u32) -> u32 {
    if buffer_size == 0 {
        return NtStatus::INVALID_PARAMETER_7.0;
    }
    if !(2..=31).contains(&bucket_shift) {
        return NtStatus::INVALID_PARAMETER.0;
    }
    if process == 0 {
        return NtStatus::PRIVILEGE_NOT_HELD.0;
    }
    /// `ProcessBasicInformation`.
    const BASIC: u32 = 0;
    let mut info = ProcessBasicInformation::default();
    let size = size_of::<ProcessBasicInformation>() as u32;
    match crate::stubs::NtQueryInformationProcess(process, BASIC, narrow(addr_of(&mut info)), size, 0) {
        0 => NtStatus::NOT_SUPPORTED.0,
        s => s,
    }
}

calls! {
    /// `NTSTATUS NtQueryDebugFilterState(ULONG ComponentId, ULONG Level)`:
    /// TRUE if a text of the level is shown, FALSE of a component there is
    /// not (native run 52106714478, D1417).
    fn NtQueryDebugFilterState raw_query_filter(component: u32, level: u32) {
        rtl::debug::shown(component, level).into()
    }

    /// `NTSTATUS NtSetDebugFilterState(ULONG ComponentId, ULONG Level, BOOLEAN
    /// State)`: it takes `SeDebugPrivilege`.
    fn NtSetDebugFilterState raw_set_filter(_component: u32, _level: u32, _state: u8) {
        NtStatus::ACCESS_DENIED.0
    }

    /// `NTSTATUS NtSystemDebugControl(SYSDBG_COMMAND Command, PVOID
    /// InputBuffer, ULONG InputBufferLength, PVOID OutputBuffer, ULONG
    /// OutputBufferLength, PULONG ReturnLength)`: it takes `SeDebugPrivilege`,
    /// and there is none in WoW64.
    fn NtSystemDebugControl raw_system_debug(_command: u32, _in: Ptr, _in_len: u32, _out: Ptr, _out_len: u32, _ret: Ptr) {
        if cfg!(target_pointer_width = "32") { NtStatus::NOT_IMPLEMENTED.0 } else { NtStatus::ACCESS_DENIED.0 }
    }

    /// `NTSTATUS NtQueryIntervalProfile(KPROFILE_SOURCE ProfileSource, PULONG
    /// Interval)`: the timer's is 1 ms; 0 is that of a source there is not.
    fn NtQueryIntervalProfile raw_query_interval(source: u32, interval: Ptr) {
        /// `ProfileTime`, and its interval in 100 ns.
        const TIME: u32 = 0;
        const EVERY: u32 = 10_000;
        let every = if source == TIME { EVERY } else { 0 };
        code(put(wide(interval), &every.to_le_bytes()))
    }

    /// `NTSTATUS NtSetIntervalProfile(ULONG Interval, KPROFILE_SOURCE
    /// Source)`: it takes `SeSystemProfilePrivilege`.
    fn NtSetIntervalProfile raw_set_interval(_interval: u32, _source: u32) {
        NtStatus::PRIVILEGE_NOT_HELD.0
    }

    /// `NTSTATUS NtCreateProfile(PHANDLE ProfileHandle, HANDLE Process, PVOID
    /// ProfileBase, SIZE_T ProfileSize, ULONG BucketSize, PULONG Buffer, ULONG
    /// BufferSize, KPROFILE_SOURCE ProfileSource, KAFFINITY Affinity)`
    fn NtCreateProfile raw_create_profile(_handle: Ptr, process: SPtr, _base: Ptr, _size: Ptr, bucket: u32, _buffer: Ptr, buffer_size: u32, _source: u32, _affinity: Ptr) {
        profile(process, bucket, buffer_size)
    }

    /// `NTSTATUS NtCreateProfileEx(PHANDLE ProfileHandle, HANDLE Process, PVOID
    /// ProfileBase, SIZE_T ProfileSize, ULONG BucketSize, PULONG Buffer, ULONG
    /// BufferSize, KPROFILE_SOURCE ProfileSource, USHORT GroupCount,
    /// PGROUP_AFFINITY GroupAffinity)`
    fn NtCreateProfileEx raw_create_profile_ex(_handle: Ptr, process: SPtr, _base: Ptr, _size: Ptr, bucket: u32, _buffer: Ptr, buffer_size: u32, _source: u32, _groups: u16, _affinity: Ptr) {
        profile(process, bucket, buffer_size)
    }

    /// `NTSTATUS NtStartProfile(HANDLE ProfileHandle)`
    fn NtStartProfile raw_start_profile(profile: SPtr) {
        no_profile(profile)
    }

    /// `NTSTATUS NtStopProfile(HANDLE ProfileHandle)`
    fn NtStopProfile raw_stop_profile(profile: SPtr) {
        // Not folded into NtStartProfile.
        core::hint::black_box(());
        no_profile(profile)
    }
}
