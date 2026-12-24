//! What a program asks about and sets on a process (M11, D1112):
//! `Get`/`SetProcessInformation`, the priority boost, the working set sizes,
//! the shutdown parameters, the version, the debugger and critical checks;
//! and of the system its times, file cache limits and machine types. The
//! settings live in the NT layer (`crates/nt-layer/src/procinfo.rs`).

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use guest_common::ptr::{GuestPtr, addr_of, read_u32, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::abi::ProcessMemoryCountersEx;
use nt_types::create_process::PROTECTION_LEVEL_NONE;
use nt_types::procinfo::{self as pi, ProcessorPerformance, QuotaLimitsEx};

use crate::base::{self, FALSE, INVALID_HANDLE_VALUE, TRUE, bool_of, err, fail};
use crate::imports;

/// `NtQueryInformationProcess` of a fixed-size class into `out`.
fn query<T>(h: u64, class: u32, out: &mut T) -> Result<(), u32> {
    let s = imports::NtQueryInformationProcess(h, class, addr_of(out), size_of::<T>() as u32, 0);
    if NtStatus(s).is_success() { Ok(()) } else { Err(imports::RtlNtStatusToDosError(s)) }
}

/// A BOOL for the result, setting the error.
fn done(r: Result<(), u32>) -> u32 {
    r.map_or_else(fail, |()| TRUE)
}

// ------------------------------------------------------------ Get/SetProcessInformation

/// `PROCESS_INFORMATION_CLASS` (`processthreadsapi.h`).
const MEMORY_PRIORITY: u32 = 0;
const MEMORY_EXHAUSTION: u32 = 1;
const APP_MEMORY: u32 = 2;
const IN_PRIVATE: u32 = 3;
const POWER_THROTTLING: u32 = 4;
const TELEMETRY_COVERAGE: u32 = 6;
const PROTECTION_LEVEL: u32 = 7;
const LEAP_SECOND: u32 = 8;
const MACHINE_TYPE: u32 = 9;
const OVERRIDE_PREFETCH: u32 = 10;
const MAX_OVERRIDE_PREFETCH: u32 = 11;

/// `IMAGE_FILE_MACHINE_AMD64`, and its `MACHINE_ATTRIBUTES`: `UserEnabled |
/// KernelEnabled`.
const MACHINE_AMD64: u16 = 0x8664;
const AMD64_ATTRIBUTES: u32 = 3;

/// `BOOL GetProcessInformation(HANDLE hProcess, PROCESS_INFORMATION_CLASS
/// ProcessInformationClass, LPVOID ProcessInformation, DWORD
/// ProcessInformationSize)`. Learn documents the classes it answers and that
/// the size is the structure's; that another size, a NULL buffer and a class
/// it does not list are `ERROR_INVALID_PARAMETER` is inferred, from
/// `SetThreadInformation`'s observed answer (D781). `ProcessAppMemoryInfo`
/// is of the calling process only, `K32GetProcessMemoryInfo`'s figures;
/// `ProcessMaxOverridePrefetchParameter` is `ERROR_NOT_SUPPORTED`, minwine
/// having no prefetcher. No process is protected, and none runs with leap
/// seconds enabled.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessInformation(h: u64, class: u32, info: u64, size: u32) -> u32 {
    let expected = match class {
        MEMORY_PRIORITY | PROTECTION_LEVEL | MAX_OVERRIDE_PREFETCH => 4,
        POWER_THROTTLING => 12,
        LEAP_SECOND | MACHINE_TYPE => 8,
        APP_MEMORY => 32,
        _ => return fail(err::INVALID_PARAMETER),
    };
    if size != expected || info == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match class {
        MEMORY_PRIORITY => {
            return bool_of(imports::NtQueryInformationProcess(h, pi::PROCESS_PAGE_PRIORITY, info, size, 0));
        }
        POWER_THROTTLING => {
            return bool_of(imports::NtQueryInformationProcess(h, pi::PROCESS_POWER_THROTTLING, info, size, 0));
        }
        APP_MEMORY => {
            let mut m = ProcessMemoryCountersEx::default();
            let cb = size_of::<ProcessMemoryCountersEx>() as u32;
            if crate::psapi::K32GetProcessMemoryInfo(h, addr_of(&mut m), cb) == FALSE {
                return FALSE;
            }
            let Some((commit, _)) = crate::memory::memory() else { return fail(err::NOT_ENOUGH_MEMORY) };
            let out = GuestPtr::<u64>::new(info);
            // AvailableCommit is GlobalMemoryStatusEx's free page file, all
            // of it (D58).
            for (i, v) in [commit, m.private_usage, m.peak_pagefile_usage, m.private_usage].into_iter().enumerate() {
                out.add(i).write(v);
            }
            return TRUE;
        }
        _ => {}
    }
    // The rest is the same for every process: only the handle can be wrong.
    if crate::create::GetProcessId(h) == 0 {
        return FALSE;
    }
    match class {
        PROTECTION_LEVEL => write_u32(info, PROTECTION_LEVEL_NONE),
        // PROCESS_LEAP_SECOND_INFO: Flags, Reserved.
        LEAP_SECOND => write_u64(info, 0),
        MACHINE_TYPE => {
            // PROCESS_MACHINE_INFORMATION: ProcessMachine, Res0, attributes.
            let out = GuestPtr::<u32>::new(info);
            out.write(u32::from(MACHINE_AMD64));
            out.add(1).write(AMD64_ATTRIBUTES);
        }
        _ => return fail(err::NOT_SUPPORTED),
    }
    TRUE
}

/// `BOOL SetProcessInformation(HANDLE hProcess, PROCESS_INFORMATION_CLASS
/// ProcessInformationClass, LPVOID ProcessInformation, DWORD
/// ProcessInformationSize)`. The memory priority and the power throttling
/// state are checked, kept and read back; minwine has neither memory
/// priorities nor EcoQoS, which Learn describes as hints to the memory
/// manager and the scheduler. A leap second or memory exhaustion setting that
/// asks for the state a process is already in succeeds; one that asks for the
/// other is `ERROR_NOT_SUPPORTED`, as the remaining settable classes are.
/// Sizes and unknown classes as in [`GetProcessInformation`].
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessInformation(h: u64, class: u32, info: u64, size: u32) -> u32 {
    let expected = match class {
        MEMORY_PRIORITY | OVERRIDE_PREFETCH => 4,
        POWER_THROTTLING => 12,
        LEAP_SECOND => 8,
        MEMORY_EXHAUSTION => 16,
        IN_PRIVATE | TELEMETRY_COVERAGE => return fail(err::NOT_SUPPORTED),
        _ => return fail(err::INVALID_PARAMETER),
    };
    if size != expected || info == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match class {
        MEMORY_PRIORITY => {
            return bool_of(imports::NtSetInformationProcess(h, pi::PROCESS_PAGE_PRIORITY, info, size));
        }
        POWER_THROTTLING => {
            return bool_of(imports::NtSetInformationProcess(h, pi::PROCESS_POWER_THROTTLING, info, size));
        }
        _ => {}
    }
    if crate::create::GetProcessId(h) == 0 {
        return FALSE;
    }
    match class {
        LEAP_SECOND => match read_u32(info) {
            0 => TRUE,
            1 => fail(err::NOT_SUPPORTED),
            _ => fail(err::INVALID_PARAMETER),
        },
        // PROCESS_MEMORY_EXHAUSTION_INFO: Version 1, Reserved,
        // PMETypeFailFastOnCommitFailure, Value 0 (disabled) or 1.
        MEMORY_EXHAUSTION => match GuestPtr::<[u64; 2]>::new(info).read() {
            [1, 0] => TRUE,
            [1, 1] => fail(err::NOT_SUPPORTED),
            _ => fail(err::INVALID_PARAMETER),
        },
        _ => fail(err::NOT_SUPPORTED),
    }
}

// ------------------------------------------------------------ settings of a process

/// `BOOL GetProcessPriorityBoost(HANDLE hProcess, PBOOL
/// pDisablePriorityBoost)`: what [`SetProcessPriorityBoost`] recorded, FALSE
/// at first. A NULL output faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessPriorityBoost(h: u64, disabled: u64) -> u32 {
    let mut v = 0u32;
    done(query(h, pi::PROCESS_PRIORITY_BOOST, &mut v).map(|()| write_u32(disabled, v)))
}

/// `BOOL SetProcessPriorityBoost(HANDLE hProcess, BOOL
/// bDisablePriorityBoost)`: recorded. Linux's scheduler has no such boost to
/// disable.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessPriorityBoost(h: u64, disable: u32) -> u32 {
    let mut v = u32::from(disable != 0);
    bool_of(imports::NtSetInformationProcess(h, pi::PROCESS_PRIORITY_BOOST, addr_of(&mut v), 4))
}

/// `BOOL GetProcessWorkingSetSizeEx(HANDLE hProcess, PSIZE_T
/// lpMinimumWorkingSetSize, PSIZE_T lpMaximumWorkingSetSize, PDWORD Flags)`:
/// 50 and 345 pages until they are set (Learn), and one
/// `QUOTA_LIMITS_HARDWS_*` flag of each pair.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWorkingSetSizeEx(h: u64, min: u64, max: u64, flags: u64) -> u32 {
    let mut q = QuotaLimitsEx::default();
    done(query(h, pi::PROCESS_QUOTA_LIMITS, &mut q).map(|()| {
        write_u64(min, q.min_working_set);
        write_u64(max, q.max_working_set);
        write_u32(flags, q.flags);
    }))
}

/// `BOOL GetProcessWorkingSetSize(HANDLE hProcess, PSIZE_T
/// lpMinimumWorkingSetSize, PSIZE_T lpMaximumWorkingSetSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWorkingSetSize(h: u64, min: u64, max: u64) -> u32 {
    let mut flags = 0u32;
    GetProcessWorkingSetSizeEx(h, min, max, addr_of(&mut flags))
}

/// `BOOL SetProcessWorkingSetSizeEx(HANDLE hProcess, SIZE_T
/// dwMinimumWorkingSetSize, SIZE_T dwMaximumWorkingSetSize, DWORD Flags)`:
/// kept, and the minimum bounds what `VirtualLock` locks, as Learn has it.
/// minwine does not hold the process to the sizes: Learn guarantees nothing
/// without a hard limit, and a hard limit (`QUOTA_LIMITS_HARDWS_*_ENABLE`) is
/// recorded without being enforced (`limit working-set-not-enforced`). Both
/// sizes -1 ask to empty the working set, which Linux does under memory
/// pressure only.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessWorkingSetSizeEx(h: u64, min: u64, max: u64, flags: u32) -> u32 {
    let mut q = QuotaLimitsEx { min_working_set: min, max_working_set: max, flags, ..Default::default() };
    let size = size_of::<QuotaLimitsEx>() as u32;
    bool_of(imports::NtSetInformationProcess(h, pi::PROCESS_QUOTA_LIMITS, addr_of(&mut q), size))
}

/// `BOOL SetProcessWorkingSetSize(HANDLE hProcess, SIZE_T
/// dwMinimumWorkingSetSize, SIZE_T dwMaximumWorkingSetSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessWorkingSetSize(h: u64, min: u64, max: u64) -> u32 {
    SetProcessWorkingSetSizeEx(h, min, max, 0)
}

/// The shutdown level and flags: 0x280 for every process (Learn).
static SHUTDOWN_LEVEL: AtomicU32 = AtomicU32::new(0x280);
static SHUTDOWN_FLAGS: AtomicU32 = AtomicU32::new(0);
/// The levels Learn lists end here; `SHUTDOWN_NORETRY` is the only flag.
const SHUTDOWN_LAST_LEVEL: u32 = 0x4FF;
const SHUTDOWN_NORETRY: u32 = 1;

/// `BOOL SetProcessShutdownParameters(DWORD dwLevel, DWORD dwFlags)`: kept
/// for [`GetProcessShutdownParameters`]. No system shutdown reaches minwine's
/// processes, so the order changes nothing. A level past 0x4FF or an unknown
/// flag is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessShutdownParameters(level: u32, flags: u32) -> u32 {
    if level > SHUTDOWN_LAST_LEVEL || flags & !SHUTDOWN_NORETRY != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    SHUTDOWN_LEVEL.store(level, Relaxed);
    SHUTDOWN_FLAGS.store(flags, Relaxed);
    TRUE
}

/// `BOOL GetProcessShutdownParameters(LPDWORD lpdwLevel, LPDWORD lpdwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessShutdownParameters(level: u64, flags: u64) -> u32 {
    write_u32(level, SHUTDOWN_LEVEL.load(Relaxed));
    write_u32(flags, SHUTDOWN_FLAGS.load(Relaxed));
    TRUE
}

// ------------------------------------------------------------ what a process is

/// `IMAGE_DOS_HEADER.e_lfanew`'s offset; from the NT headers, the offsets of
/// `FileHeader.Machine`'s signature and `OptionalHeader.MajorSubsystemVersion`.
const E_LFANEW: u64 = 0x3C;
const NT_SUBSYSTEM_VERSION: u64 = 24 + 48;
const ERROR_BAD_EXE_FORMAT: u32 = 193;

/// The subsystem version in the headers of the file `path` names.
fn file_version(path: u64) -> Result<u32, u32> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    let f = crate::file::CreateFileW(path, GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
    if f == INVALID_HANDLE_VALUE {
        return Err(guest_common::ptr::last_error());
    }
    let word_at = |at: u64| {
        let (mut v, mut n) = (0u32, 0u32);
        (crate::file::SetFilePointerEx(f, at as i64, 0, 0) != 0
            && crate::file::ReadFile(f, addr_of(&mut v), 4, addr_of(&mut n), 0) != 0
            && n == 4)
            .then_some(v)
    };
    let version = word_at(0)
        .filter(|v| v & 0xFFFF == 0x5A4D)
        .and_then(|_| word_at(E_LFANEW))
        .map(u64::from)
        .filter(|&nt| word_at(nt) == Some(0x4550))
        .and_then(|nt| word_at(nt + NT_SUBSYSTEM_VERSION));
    base::close(f);
    version.ok_or(ERROR_BAD_EXE_FORMAT)
}

/// `DWORD GetProcessVersion(DWORD ProcessId)`: the subsystem version of the
/// process's exe, the major part high (Learn: "stamped in the image header
/// of the .exe file"). 0 and this process's id are answered from its loaded
/// image, another process's from its file.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessVersion(pid: u32) -> u32 {
    let words = |v: u32| (v & 0xFFFF) << 16 | v >> 16;
    if pid == 0 || pid == crate::process::GetCurrentProcessId() {
        let exe = crate::module::GetModuleHandleW(0);
        let nt = exe + u64::from(GuestPtr::<u32>::new(exe).add(E_LFANEW as usize / 4).read());
        return words(GuestPtr::<u32>::new(nt).add(NT_SUBSYSTEM_VERSION as usize / 4).read());
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let h = crate::create::OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h == 0 {
        return 0;
    }
    let mut units = 32768u32;
    let Some(path) = imports::HeapBlock::new(2 * u64::from(units)) else {
        base::close(h);
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let named = crate::security::QueryFullProcessImageNameW(h, 0, path.addr(), addr_of(&mut units));
    base::close(h);
    if named == FALSE {
        return 0;
    }
    file_version(path.addr()).map_or_else(fail, words)
}

/// `BOOL CheckRemoteDebuggerPresent(HANDLE hProcess, PBOOL
/// pbDebuggerPresent)`: `ProcessDebugPort`, which is 0: nothing in minwine
/// attaches a debugger. A NULL handle or output is `ERROR_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CheckRemoteDebuggerPresent(h: u64, present: u64) -> u32 {
    if h == 0 || present == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut port = 0u64;
    done(query(h, pi::PROCESS_DEBUG_PORT, &mut port).map(|()| write_u32(present, u32::from(port != 0))))
}

/// `BOOL IsProcessCritical(HANDLE hProcess, PBOOL Critical)`:
/// `ProcessBreakOnTermination`; no process of minwine's is critical.
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessCritical(h: u64, critical: u64) -> u32 {
    let mut v = 0u32;
    done(query(h, pi::PROCESS_BREAK_ON_TERMINATION, &mut v).map(|()| write_u32(critical, u32::from(v != 0))))
}

/// `BOOL SetProcessDynamicEHContinuationTargets(HANDLE Process, USHORT
/// NumberOfTargets, PPROCESS_DYNAMIC_EH_CONTINUATION_TARGET Targets)`: the
/// targets matter only to user-mode hardware-enforced stack protection
/// (Learn), which no minwine process has. `ERROR_NOT_SUPPORTED`; Windows'
/// error for a process without it is not observed.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDynamicEHContinuationTargets(_h: u64, _count: u16, _targets: u64) -> u32 {
    fail(err::NOT_SUPPORTED)
}

/// `BOOL SetProcessDynamicEnforcedCetCompatibleRanges(HANDLE Process, USHORT
/// NumberOfRanges, PPROCESS_DYNAMIC_ENFORCED_ADDRESS_RANGE Ranges)`: as
/// [`SetProcessDynamicEHContinuationTargets`].
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDynamicEnforcedCetCompatibleRanges(_h: u64, _count: u16, _ranges: u64) -> u32 {
    fail(err::NOT_SUPPORTED)
}

// ------------------------------------------------------------ the system

/// `HRESULT GetMachineTypeAttributes(USHORT Machine, MACHINE_ATTRIBUTES
/// *MachineTypeAttributes)`: AMD64 runs in user and kernel mode; no other
/// architecture runs in minwine, 32-bit x86 included, so its attributes are
/// 0. A NULL output is `E_INVALIDARG` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetMachineTypeAttributes(machine: u16, attributes: u64) -> u32 {
    const E_INVALIDARG: u32 = 0x8007_0057;
    if attributes == 0 {
        return E_INVALIDARG;
    }
    write_u32(attributes, if machine == MACHINE_AMD64 { AMD64_ATTRIBUTES } else { 0 });
    0
}

/// `BOOL GetSystemTimes(PFILETIME lpIdleTime, PFILETIME lpKernelTime,
/// PFILETIME lpUserTime)`: the sums over the processors of
/// `SystemProcessorPerformanceInformation`, the kernel time with the idle
/// time in it (Learn). Each pointer may be NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimes(idle: u64, kernel: u64, user: u64) -> u32 {
    let mut cpus = [ProcessorPerformance::default(); 64];
    let (size, mut got) = (size_of_val(&cpus) as u32, 0u32);
    let class = pi::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
    let s = imports::NtQuerySystemInformation(class, addr_of(&mut cpus), size, addr_of(&mut got));
    if s != 0 {
        return bool_of(s);
    }
    let cpus = &cpus[..(got as usize / size_of::<ProcessorPerformance>()).min(cpus.len())];
    let sum = |f: fn(&ProcessorPerformance) -> i64| cpus.iter().map(f).sum::<i64>() as u64;
    for (out, v) in [(idle, sum(|c| c.idle_time)), (kernel, sum(|c| c.kernel_time)), (user, sum(|c| c.user_time))] {
        if out != 0 {
            write_u64(out, v);
        }
    }
    TRUE
}

/// `BOOL GetSystemFileCacheSize(PSIZE_T lpMinimumFileCacheSize, PSIZE_T
/// lpMaximumFileCacheSize, PDWORD lpFlags)`: no limit is enabled, flags 0.
/// The sizes Windows then reports are not observed: 1 MiB and 1 TiB are a
/// choice.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemFileCacheSize(min: u64, max: u64, flags: u64) -> u32 {
    write_u64(min, 1 << 20);
    write_u64(max, 1 << 40);
    write_u32(flags, 0);
    TRUE
}

/// `BOOL SetSystemFileCacheSize(SIZE_T MinimumFileCacheSize, SIZE_T
/// MaximumFileCacheSize, DWORD Flags)`: Learn requires
/// `SE_INCREASE_QUOTA_NAME`, which a standard user's token does not hold
/// (D798 item 5): `ERROR_PRIVILEGE_NOT_HELD`. Both flags of a pair, or an
/// unknown one, are `ERROR_INVALID_PARAMETER` first (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemFileCacheSize(_min: u64, _max: u64, flags: u32) -> u32 {
    if flags & !0xF != 0 || flags & 3 == 3 || flags & 0xC == 0xC {
        return fail(err::INVALID_PARAMETER);
    }
    fail(err::PRIVILEGE_NOT_HELD)
}
