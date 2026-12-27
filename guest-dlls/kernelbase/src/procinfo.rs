//! What a program asks about and sets on a process (M11, D1112):
//! `Get`/`SetProcessInformation`, the priority boost, the working set sizes,
//! the shutdown parameters, the version, the debugger and critical checks;
//! and of the system its times, file cache limits and machine types. The
//! settings live in the NT layer (`crates/nt-layer/src/procinfo.rs`).

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use nt_types::{Ptr, SPtr};

use guest_common::ptr::{GuestPtr, addr_of, read_ptr, read_u32, read_u64, write_ptr, write_u32, write_u64};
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

const ERROR_BAD_LENGTH: u32 = 24;

/// This is the 32-bit kernelbase.
const WOW64: bool = cfg!(target_pointer_width = "32");

/// `IMAGE_FILE_MACHINE_AMD64`, and its `MACHINE_ATTRIBUTES`: `UserEnabled |
/// KernelEnabled`.
const MACHINE_AMD64: u16 = 0x8664;
const AMD64_ATTRIBUTES: u32 = 3;
/// `IMAGE_FILE_MACHINE_I386`, and its attributes: `UserEnabled |
/// Wow64Container` (Learn: "requires WOW64"; D1154).
const MACHINE_I386: u16 = 0x14C;
const I386_ATTRIBUTES: u32 = 5;

/// `BOOL GetProcessInformation(HANDLE hProcess, PROCESS_INFORMATION_CLASS
/// ProcessInformationClass, LPVOID ProcessInformation, DWORD
/// ProcessInformationSize)`. Learn documents the classes it answers and that
/// the size is the structure's. Observed (native run 51620172278,
/// `info-get-*`, D1157): another size is `ERROR_BAD_LENGTH`, a class it does
/// not answer `ERROR_INVALID_PARAMETER`, a NULL buffer `ERROR_NOACCESS`; the
/// power throttling state is asked for with its version set.
/// `ProcessAppMemoryInfo` is of the calling process only,
/// `K32GetProcessMemoryInfo`'s figures. `ProcessMaxOverridePrefetchParameter`
/// succeeds on Windows; that the largest parameter is 0 here, minwine having
/// no prefetcher, is a choice. No process is protected, and none runs with
/// leap seconds enabled.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessInformation(h: SPtr, class: u32, info: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let expected = match class {
        // The right size of ProcessInPrivateInfo is not known: 4 is not it
        // (native run 51620172278), nor 8 (51756426351, D1260).
        IN_PRIVATE => return fail(if matches!(size, 4 | 8) { ERROR_BAD_LENGTH } else { err::NOT_SUPPORTED }),
        // 32-bit Windows code takes the size and refuses the class (native
        // run 51756426351, `info-get-11-size-*`, D1260).
        MAX_OVERRIDE_PREFETCH if WOW64 && size == 4 => return fail(err::INVALID_PARAMETER),
        MEMORY_PRIORITY | PROTECTION_LEVEL | MAX_OVERRIDE_PREFETCH => 4,
        POWER_THROTTLING => 12,
        LEAP_SECOND | MACHINE_TYPE => 8,
        APP_MEMORY => 32,
        _ => return fail(err::INVALID_PARAMETER),
    };
    if size != expected {
        return fail(ERROR_BAD_LENGTH);
    }
    if info == 0 {
        return fail(err::NOACCESS);
    }
    match class {
        MEMORY_PRIORITY => {
            return bool_of(imports::NtQueryInformationProcess(h, pi::PROCESS_PAGE_PRIORITY, info, size, 0));
        }
        POWER_THROTTLING if read_u32(info) != pi::POWER_THROTTLING_VERSION => {
            return fail(err::INVALID_PARAMETER);
        }
        POWER_THROTTLING => {
            return bool_of(imports::NtQueryInformationProcess(h, pi::PROCESS_POWER_THROTTLING, info, size, 0));
        }
        APP_MEMORY => {
            let mut m = ProcessMemoryCountersEx::default();
            let cb = size_of::<ProcessMemoryCountersEx>() as u32;
            if crate::psapi::K32GetProcessMemoryInfo(nt_types::narrow(h), nt_types::narrow(addr_of(&mut m)), cb)
                == FALSE
            {
                return FALSE;
            }
            let Some((commit, _)) = crate::memory::memory() else { return fail(err::NOT_ENOUGH_MEMORY) };
            let out = GuestPtr::<u64>::new(info);
            // AvailableCommit is GlobalMemoryStatusEx's free page file, all
            // of it (D58).
            for (i, v) in [
                commit,
                nt_types::wide(m.private_usage),
                nt_types::wide(m.peak_pagefile_usage),
                nt_types::wide(m.private_usage),
            ]
            .into_iter()
            .enumerate()
            {
                out.add(i).write(v);
            }
            return TRUE;
        }
        _ => {}
    }
    // The rest is the same for every process: only the handle can be wrong.
    if crate::create::GetProcessId(nt_types::narrow(h)) == 0 {
        return FALSE;
    }
    match class {
        PROTECTION_LEVEL => write_u32(info, PROTECTION_LEVEL_NONE),
        // PROCESS_LEAP_SECOND_INFO: Flags, Reserved.
        LEAP_SECOND => write_u64(info, 0),
        MACHINE_TYPE => {
            // PROCESS_MACHINE_INFORMATION: ProcessMachine, Res0, attributes.
            let out = GuestPtr::<u32>::new(info);
            let Some(wow64) = crate::process::is_wow64(h) else { return FALSE };
            let (machine, attributes) =
                if wow64 { (MACHINE_I386, I386_ATTRIBUTES) } else { (MACHINE_AMD64, AMD64_ATTRIBUTES) };
            out.write(u32::from(machine));
            out.add(1).write(attributes);
        }
        // OVERRIDE_PREFETCH_PARAMETER: Value.
        _ => write_u32(info, 0),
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
/// Sizes and unknown classes as in [`GetProcessInformation`] (observed,
/// `info-set-*`; a NULL buffer inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessInformation(h: SPtr, class: u32, info: Ptr, size: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let expected = match class {
        MEMORY_PRIORITY | OVERRIDE_PREFETCH => 4,
        POWER_THROTTLING => 12,
        LEAP_SECOND => 8,
        // Two USHORTs, an enum and a ULONG_PTR.
        MEMORY_EXHAUSTION => 8 + size_of::<Ptr>() as u32,
        // The right size of ProcessTelemetryCoverageInfo is not known.
        TELEMETRY_COVERAGE => return fail(if size == 4 { ERROR_BAD_LENGTH } else { err::NOT_SUPPORTED }),
        _ => return fail(err::INVALID_PARAMETER),
    };
    if size != expected {
        return fail(ERROR_BAD_LENGTH);
    }
    if info == 0 {
        return fail(err::NOACCESS);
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
    if crate::create::GetProcessId(nt_types::narrow(h)) == 0 {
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
        MEMORY_EXHAUSTION => match [read_u64(info), read_ptr(info + 8)] {
            [1, 0] => TRUE,
            [1, 1] => fail(err::NOT_SUPPORTED),
            _ => fail(err::INVALID_PARAMETER),
        },
        // OVERRIDE_PREFETCH, by width (`info-set-10-size-4` of native runs
        // 51620172278 and 51756426351, D1260).
        _ => fail(if WOW64 { err::INVALID_PARAMETER } else { err::NOT_SUPPORTED }),
    }
}

// ------------------------------------------------------------ settings of a process

/// `BOOL GetProcessPriorityBoost(HANDLE hProcess, PBOOL
/// pDisablePriorityBoost)`: what [`SetProcessPriorityBoost`] recorded, FALSE
/// at first. A NULL output faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessPriorityBoost(h: SPtr, disabled: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let disabled = nt_types::wide(disabled);
    let mut v = 0u32;
    done(query(h, pi::PROCESS_PRIORITY_BOOST, &mut v).map(|()| write_u32(disabled, v)))
}

/// `BOOL SetProcessPriorityBoost(HANDLE hProcess, BOOL
/// bDisablePriorityBoost)`: recorded. Linux's scheduler has no such boost to
/// disable.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessPriorityBoost(h: SPtr, disable: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let mut v = u32::from(disable != 0);
    bool_of(imports::NtSetInformationProcess(h, pi::PROCESS_PRIORITY_BOOST, addr_of(&mut v), 4))
}

/// `BOOL GetProcessWorkingSetSizeEx(HANDLE hProcess, PSIZE_T
/// lpMinimumWorkingSetSize, PSIZE_T lpMaximumWorkingSetSize, PDWORD Flags)`:
/// 50 and 345 pages until they are set (Learn), and one
/// `QUOTA_LIMITS_HARDWS_*` flag of each pair.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWorkingSetSizeEx(h: SPtr, min: Ptr, max: Ptr, flags: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let min = nt_types::wide(min);
    let max = nt_types::wide(max);
    let flags = nt_types::wide(flags);
    let mut q = QuotaLimitsEx::default();
    done(query(h, pi::PROCESS_QUOTA_LIMITS, &mut q).map(|()| {
        write_ptr(min, nt_types::wide(q.min_working_set));
        write_ptr(max, nt_types::wide(q.max_working_set));
        write_u32(flags, q.flags);
    }))
}

/// `BOOL GetProcessWorkingSetSize(HANDLE hProcess, PSIZE_T
/// lpMinimumWorkingSetSize, PSIZE_T lpMaximumWorkingSetSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWorkingSetSize(h: SPtr, min: Ptr, max: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let min = nt_types::wide(min);
    let max = nt_types::wide(max);
    let mut flags = 0u32;
    GetProcessWorkingSetSizeEx(
        nt_types::narrow(h),
        nt_types::narrow(min),
        nt_types::narrow(max),
        nt_types::narrow(addr_of(&mut flags)),
    )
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
pub extern "system" fn SetProcessWorkingSetSizeEx(h: SPtr, min: Ptr, max: Ptr, flags: u32) -> u32 {
    let h = nt_types::wide_s(h);
    let min = nt_types::wide(min);
    let max = nt_types::wide(max);
    let mut q = QuotaLimitsEx {
        min_working_set: nt_types::narrow(min),
        max_working_set: nt_types::narrow(max),
        flags,
        ..Default::default()
    };
    let size = size_of::<QuotaLimitsEx>() as u32;
    bool_of(imports::NtSetInformationProcess(h, pi::PROCESS_QUOTA_LIMITS, addr_of(&mut q), size))
}

/// `BOOL SetProcessWorkingSetSize(HANDLE hProcess, SIZE_T
/// dwMinimumWorkingSetSize, SIZE_T dwMaximumWorkingSetSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessWorkingSetSize(h: SPtr, min: Ptr, max: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let min = nt_types::wide(min);
    let max = nt_types::wide(max);
    SetProcessWorkingSetSizeEx(nt_types::narrow(h), nt_types::narrow(min), nt_types::narrow(max), 0)
}

/// The shutdown level and flags: 0x280 for every process (Learn).
static SHUTDOWN_LEVEL: AtomicU32 = AtomicU32::new(0x280);
static SHUTDOWN_FLAGS: AtomicU32 = AtomicU32::new(0);
/// `SHUTDOWN_NORETRY`, the only flag.
const SHUTDOWN_NORETRY: u32 = 1;

/// `BOOL SetProcessShutdownParameters(DWORD dwLevel, DWORD dwFlags)`: kept
/// for [`GetProcessShutdownParameters`]. No system shutdown reaches minwine's
/// processes, so the order changes nothing. An unknown flag is error 641, and
/// a level past the last one Learn lists, 0x4FF, is taken (native run
/// 51620172278, `shutdown-*`, D1157).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessShutdownParameters(level: u32, flags: u32) -> u32 {
    const UNKNOWN_FLAG: u32 = 641;
    if flags & !SHUTDOWN_NORETRY != 0 {
        return fail(UNKNOWN_FLAG);
    }
    SHUTDOWN_LEVEL.store(level, Relaxed);
    SHUTDOWN_FLAGS.store(flags, Relaxed);
    TRUE
}

/// `BOOL GetProcessShutdownParameters(LPDWORD lpdwLevel, LPDWORD lpdwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessShutdownParameters(level: Ptr, flags: Ptr) -> u32 {
    let level = nt_types::wide(level);
    let flags = nt_types::wide(flags);
    write_u32(level, SHUTDOWN_LEVEL.load(Relaxed));
    write_u32(flags, SHUTDOWN_FLAGS.load(Relaxed));
    TRUE
}

// ------------------------------------------------------------ what a process is

/// `IMAGE_DOS_HEADER.e_lfanew`'s offset; from the NT headers, the offsets of
/// `FileHeader.Machine` and `OptionalHeader.MajorSubsystemVersion`.
const E_LFANEW: u64 = 0x3C;
const NT_MACHINE: u64 = 4;
const NT_SUBSYSTEM_VERSION: u64 = 24 + 48;
const ERROR_BAD_EXE_FORMAT: u32 = 193;

/// The machine in the headers of the file `path` names.
pub(crate) fn file_machine(path: u64) -> Result<u16, u32> {
    nt_word(path, NT_MACHINE).map(|v| v as u16)
}

/// The four bytes at `offset` from the NT headers of the file `path` names.
fn nt_word(path: u64, offset: u64) -> Result<u32, u32> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    let f = crate::file::CreateFileW(nt_types::narrow(path), GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
    if f == INVALID_HANDLE_VALUE {
        return Err(guest_common::ptr::last_error());
    }
    let word_at = |at: u64| {
        let (mut v, mut n) = (0u32, 0u32);
        (crate::file::SetFilePointerEx(nt_types::narrow(f), at as i64, 0, 0) != 0
            && crate::file::ReadFile(
                nt_types::narrow(f),
                nt_types::narrow(addr_of(&mut v)),
                4,
                nt_types::narrow(addr_of(&mut n)),
                0,
            ) != 0
            && n == 4)
            .then_some(v)
    };
    let word = word_at(0)
        .filter(|v| v & 0xFFFF == 0x5A4D)
        .and_then(|_| word_at(E_LFANEW))
        .map(u64::from)
        .filter(|&nt| word_at(nt) == Some(0x4550))
        .and_then(|nt| word_at(nt + offset));
    base::close(f);
    word.ok_or(ERROR_BAD_EXE_FORMAT)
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
    let named = crate::security::QueryFullProcessImageNameW(
        nt_types::narrow(h),
        0,
        nt_types::narrow(path.addr()),
        nt_types::narrow(addr_of(&mut units)),
    );
    base::close(h);
    if named == FALSE {
        return 0;
    }
    nt_word(path.addr(), NT_SUBSYSTEM_VERSION).map_or_else(fail, words)
}

/// Has this process a debugger?
pub(crate) fn debug_port() -> bool {
    let mut port: Ptr = 0;
    query(nt_types::Handle::CURRENT_PROCESS.0, pi::PROCESS_DEBUG_PORT, &mut port).is_ok() && port != 0
}

/// `BOOL CheckRemoteDebuggerPresent(HANDLE hProcess, PBOOL
/// pbDebuggerPresent)`: `ProcessDebugPort`, which a debugger sets (D1326). A
/// NULL handle or output is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CheckRemoteDebuggerPresent(h: SPtr, present: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let present = nt_types::wide(present);
    if h == 0 || present == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let mut port: Ptr = 0;
    done(query(h, pi::PROCESS_DEBUG_PORT, &mut port).map(|()| write_u32(present, u32::from(port != 0))))
}

/// `BOOL IsProcessCritical(HANDLE hProcess, PBOOL Critical)`:
/// `ProcessBreakOnTermination`; no process of minwine's is critical.
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessCritical(h: SPtr, critical: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let critical = nt_types::wide(critical);
    let mut v = 0u32;
    done(query(h, pi::PROCESS_BREAK_ON_TERMINATION, &mut v).map(|()| write_u32(critical, u32::from(v != 0))))
}

/// `BOOL SetProcessDynamicEHContinuationTargets(HANDLE Process, USHORT
/// NumberOfTargets, PPROCESS_DYNAMIC_EH_CONTINUATION_TARGET Targets)`: the
/// targets matter only to user-mode hardware-enforced stack protection
/// (Learn), which no minwine process has. In 32-bit code Windows' error is
/// `ERROR_INVALID_PARAMETER`, with a target or with none (native run
/// 51756426351, `eh-*`, D1260); a 64-bit process's is not observed and is
/// `ERROR_NOT_SUPPORTED` here.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDynamicEHContinuationTargets(_h: SPtr, _count: u16, _targets: Ptr) -> u32 {
    fail(DYNAMIC_RANGES)
}

/// `BOOL SetProcessDynamicEnforcedCetCompatibleRanges(HANDLE Process, USHORT
/// NumberOfRanges, PPROCESS_DYNAMIC_ENFORCED_ADDRESS_RANGE Ranges)`: as
/// [`SetProcessDynamicEHContinuationTargets`].
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDynamicEnforcedCetCompatibleRanges(_h: SPtr, _count: u16, _ranges: Ptr) -> u32 {
    fail(DYNAMIC_RANGES)
}

/// The answer of the two functions above (`eh-*`, `cet-*`, D1260).
const DYNAMIC_RANGES: u32 = if WOW64 { err::INVALID_PARAMETER } else { err::NOT_SUPPORTED };

// ------------------------------------------------------------ the system

/// `HRESULT GetMachineTypeAttributes(USHORT Machine, MACHINE_ATTRIBUTES
/// *MachineTypeAttributes)`: AMD64 runs in user and kernel mode and 32-bit
/// x86 in user mode under WoW64 (D1125, D1154); no other architecture runs in
/// minwine, so its attributes are 0. A NULL output is `E_INVALIDARG`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetMachineTypeAttributes(machine: u16, attributes: Ptr) -> u32 {
    let attributes = nt_types::wide(attributes);
    const E_INVALIDARG: u32 = 0x8007_0057;
    if attributes == 0 {
        return E_INVALIDARG;
    }
    let v = match machine {
        MACHINE_AMD64 => AMD64_ATTRIBUTES,
        MACHINE_I386 => I386_ATTRIBUTES,
        _ => 0,
    };
    write_u32(attributes, v);
    0
}

/// `BOOL GetSystemTimes(PFILETIME lpIdleTime, PFILETIME lpKernelTime,
/// PFILETIME lpUserTime)`: the sums over the processors of
/// `SystemProcessorPerformanceInformation`, the kernel time with the idle
/// time in it (Learn). Each pointer may be NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimes(idle: Ptr, kernel: Ptr, user: Ptr) -> u32 {
    let idle = nt_types::wide(idle);
    let kernel = nt_types::wide(kernel);
    let user = nt_types::wide(user);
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

/// `ERROR_ARITHMETIC_OVERFLOW`.
const ERROR_ARITHMETIC_OVERFLOW: u32 = 534;

/// `BOOL GetSystemFileCacheSize(PSIZE_T lpMinimumFileCacheSize, PSIZE_T
/// lpMaximumFileCacheSize, PDWORD lpFlags)`: no limit is enabled, flags 0.
/// 256 and 2^32 pages, which Windows reports then (native run 51620172278,
/// `file-cache-pages`). The maximum does not fit a 32-bit `SIZE_T`: there
/// the call fails with `ERROR_ARITHMETIC_OVERFLOW` and writes nothing the
/// caller can see (native run 51756426351, `file-cache`, D1260).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemFileCacheSize(min: Ptr, max: Ptr, flags: Ptr) -> u32 {
    let min = nt_types::wide(min);
    let max = nt_types::wide(max);
    let flags = nt_types::wide(flags);
    if WOW64 {
        return fail(ERROR_ARITHMETIC_OVERFLOW);
    }
    write_ptr(min, 1 << 20);
    write_ptr(max, 1 << 44);
    write_u32(flags, 0);
    TRUE
}

/// `BOOL SetSystemFileCacheSize(SIZE_T MinimumFileCacheSize, SIZE_T
/// MaximumFileCacheSize, DWORD Flags)`: Learn requires
/// `SE_INCREASE_QUOTA_NAME`, which a standard user's token does not hold
/// (D798 item 5): `ERROR_ACCESS_DENIED` (native run 51620172278,
/// `file-cache-set`). Both flags of a pair, or an unknown one, are
/// `ERROR_INVALID_PARAMETER` first (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemFileCacheSize(_min: Ptr, _max: Ptr, flags: u32) -> u32 {
    if flags & !0xF != 0 || flags & 3 == 3 || flags & 0xC == 0xC {
        return fail(err::INVALID_PARAMETER);
    }
    fail(err::ACCESS_DENIED)
}
