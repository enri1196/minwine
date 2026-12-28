//! What a program asks about and sets on a process (M11, D1112):
//! `Get`/`SetProcessInformation`, the priority boost, the working set sizes,
//! the shutdown parameters, the version, the debugger and critical checks;
//! and of the system its times, file cache limits and machine types. The
//! settings live in the NT layer (`crates/nt-layer/src/procinfo.rs`).

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

use nt_types::abi::FileTime;
use nt_types::create_process::PROTECTION_LEVEL_NONE;
use nt_types::procinfo::{self as pi, ProcessorPerformance, QuotaLimitsEx};
use pe_core::image::ImageDosHeader;

use crate::answer::{BAD_EXE_FORMAT, BAD_LENGTH, HResult, NOACCESS, R, Win32, boolean, check, of_status, or_zero};
use crate::create::process_id;
use crate::file::{open_to_read, read_at};
use crate::handle::Handle;
use crate::nt::{self, CURRENT_PROCESS, imports as ntdll};
use crate::process::{GetCurrentProcessId, is_wow64};
use crate::ptr::{GuestPtr, Pod};

/// The information `class` of the process, which is a `T`.
fn query<T: Pod + Default>(process: Handle, class: u32) -> R<T> {
    nt::process_information(process, class).map_err(of_status)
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

/// `APP_MEMORY_INFORMATION`: `AvailableCommit`, `PrivateCommitUsage`,
/// `PeakPrivateCommitUsage` and `TotalCommitUsage`.
type AppMemory = [u64; 4];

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
pub extern "system" fn GetProcessInformation(process: Handle, class: u32, info: GuestPtr<u8>, size: u32) -> u32 {
    boolean(get_information(process, class, info, size))
}

fn get_information(process: Handle, class: u32, info: GuestPtr<u8>, size: u32) -> R<()> {
    let expected = match class {
        // The right size of ProcessInPrivateInfo is not known: 4 is not it
        // (native run 51620172278), nor 8 (51756426351, D1260).
        IN_PRIVATE => return Err(if matches!(size, 4 | 8) { BAD_LENGTH } else { Win32::NOT_SUPPORTED }),
        // 32-bit Windows code takes the size and refuses the class (native
        // run 51756426351, `info-get-11-size-*`, D1260).
        MAX_OVERRIDE_PREFETCH if WOW64 && size == 4 => return Err(Win32::INVALID_PARAMETER),
        MEMORY_PRIORITY | PROTECTION_LEVEL | MAX_OVERRIDE_PREFETCH => 4,
        POWER_THROTTLING => 12,
        LEAP_SECOND | MACHINE_TYPE => 8,
        APP_MEMORY => size_of::<AppMemory>() as u32,
        _ => return Err(Win32::INVALID_PARAMETER),
    };
    if size != expected {
        return Err(BAD_LENGTH);
    }
    if info.is_null() {
        return Err(NOACCESS);
    }
    let ask = |class| check(ntdll::NtQueryInformationProcess(process, class, info, size, GuestPtr::null()));
    match class {
        MEMORY_PRIORITY => ask(pi::PROCESS_PAGE_PRIORITY),
        POWER_THROTTLING if info.cast::<u32>().read() != pi::POWER_THROTTLING_VERSION => Err(Win32::INVALID_PARAMETER),
        POWER_THROTTLING => ask(pi::PROCESS_POWER_THROTTLING),
        APP_MEMORY => {
            let m = crate::psapi::memory_info(process)?;
            // AvailableCommit is GlobalMemoryStatusEx's free page file, all
            // of it (D58).
            let commit = crate::memory::Memory::ask().map_err(|_| Win32::NOT_ENOUGH_MEMORY)?.physical;
            let (used, peak) = (nt_types::wide(m.private_usage), nt_types::wide(m.peak_pagefile_usage));
            info.cast::<AppMemory>().write([commit, used, peak, used]);
            Ok(())
        }
        MACHINE_TYPE => {
            // PROCESS_MACHINE_INFORMATION: ProcessMachine, Res0, attributes.
            let (machine, attributes) =
                if is_wow64(process)? { (MACHINE_I386, I386_ATTRIBUTES) } else { (MACHINE_AMD64, AMD64_ATTRIBUTES) };
            info.cast::<[u32; 2]>().write([machine.into(), attributes]);
            Ok(())
        }
        // The rest is the same for every process: only the handle can be wrong.
        _ => process_id(process).map(|_| match class {
            PROTECTION_LEVEL => info.cast::<u32>().write(PROTECTION_LEVEL_NONE),
            // PROCESS_LEAP_SECOND_INFO: Flags, Reserved.
            LEAP_SECOND => info.cast::<[u32; 2]>().write([0, 0]),
            // OVERRIDE_PREFETCH_PARAMETER: Value.
            _ => info.cast::<u32>().write(0),
        }),
    }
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
pub extern "system" fn SetProcessInformation(process: Handle, class: u32, info: GuestPtr<u8>, size: u32) -> u32 {
    boolean(set_information(process, class, info, size))
}

/// `PROCESS_MEMORY_EXHAUSTION_INFO`: version 1 and a reserved word, the type
/// (`PMETypeFailFastOnCommitFailure`), the value 0 (disabled) or 1.
type MemoryExhaustion = [usize; 1 + 8 / size_of::<usize>()];

fn set_information(process: Handle, class: u32, info: GuestPtr<u8>, size: u32) -> R<()> {
    let expected = match class {
        MEMORY_PRIORITY | OVERRIDE_PREFETCH => 4,
        POWER_THROTTLING => 12,
        LEAP_SECOND => 8,
        MEMORY_EXHAUSTION => size_of::<MemoryExhaustion>() as u32,
        // The right size of ProcessTelemetryCoverageInfo is not known.
        TELEMETRY_COVERAGE => return Err(if size == 4 { BAD_LENGTH } else { Win32::NOT_SUPPORTED }),
        _ => return Err(Win32::INVALID_PARAMETER),
    };
    if size != expected {
        return Err(BAD_LENGTH);
    }
    if info.is_null() {
        return Err(NOACCESS);
    }
    let set = |class| check(ntdll::NtSetInformationProcess(process, class, info, size));
    match class {
        MEMORY_PRIORITY => return set(pi::PROCESS_PAGE_PRIORITY),
        POWER_THROTTLING => return set(pi::PROCESS_POWER_THROTTLING),
        _ => process_id(process)?,
    };
    match class {
        LEAP_SECOND => match info.cast::<u32>().read() {
            0 => Ok(()),
            1 => Err(Win32::NOT_SUPPORTED),
            _ => Err(Win32::INVALID_PARAMETER),
        },
        MEMORY_EXHAUSTION => match info.cast::<MemoryExhaustion>().read() {
            [1, middle @ .., value @ 0..=1] if middle.iter().all(|&word| word == 0) => {
                if value == 0 {
                    Ok(())
                } else {
                    Err(Win32::NOT_SUPPORTED)
                }
            }
            _ => Err(Win32::INVALID_PARAMETER),
        },
        // OVERRIDE_PREFETCH, by width (`info-set-10-size-4` of native runs
        // 51620172278 and 51756426351, D1260).
        _ => Err(if WOW64 { Win32::INVALID_PARAMETER } else { Win32::NOT_SUPPORTED }),
    }
}

// ------------------------------------------------------------ settings of a process

/// `BOOL GetProcessPriorityBoost(HANDLE hProcess, PBOOL
/// pDisablePriorityBoost)`: what [`SetProcessPriorityBoost`] recorded, FALSE
/// at first. A NULL output faults (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessPriorityBoost(process: Handle, disabled: GuestPtr<u32>) -> u32 {
    boolean(query(process, pi::PROCESS_PRIORITY_BOOST).map(|v| disabled.write(v)))
}

/// `BOOL SetProcessPriorityBoost(HANDLE hProcess, BOOL
/// bDisablePriorityBoost)`: recorded. Linux's scheduler has no such boost to
/// disable.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessPriorityBoost(process: Handle, disable: u32) -> u32 {
    let disable = u32::from(disable != 0);
    boolean(check(nt::set_process_information(process, pi::PROCESS_PRIORITY_BOOST, disable)))
}

/// `BOOL GetProcessWorkingSetSizeEx(HANDLE hProcess, PSIZE_T
/// lpMinimumWorkingSetSize, PSIZE_T lpMaximumWorkingSetSize, PDWORD Flags)`:
/// 50 and 345 pages until they are set (Learn), and one
/// `QUOTA_LIMITS_HARDWS_*` flag of each pair.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWorkingSetSizeEx(
    process: Handle,
    min: GuestPtr<usize>,
    max: GuestPtr<usize>,
    flags: GuestPtr<u32>,
) -> u32 {
    boolean(query(process, pi::PROCESS_QUOTA_LIMITS).map(|q: QuotaLimitsEx| {
        min.write(q.min_working_set as usize);
        max.write(q.max_working_set as usize);
        flags.write(q.flags);
    }))
}

/// `BOOL GetProcessWorkingSetSize(HANDLE hProcess, PSIZE_T
/// lpMinimumWorkingSetSize, PSIZE_T lpMaximumWorkingSetSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWorkingSetSize(process: Handle, min: GuestPtr<usize>, max: GuestPtr<usize>) -> u32 {
    let mut flags = 0;
    GetProcessWorkingSetSizeEx(process, min, max, GuestPtr::of(&mut flags))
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
pub extern "system" fn SetProcessWorkingSetSizeEx(process: Handle, min: usize, max: usize, flags: u32) -> u32 {
    let limits = QuotaLimitsEx { min_working_set: min as _, max_working_set: max as _, flags, ..Default::default() };
    boolean(check(nt::set_process_information(process, pi::PROCESS_QUOTA_LIMITS, limits)))
}

/// `BOOL SetProcessWorkingSetSize(HANDLE hProcess, SIZE_T
/// dwMinimumWorkingSetSize, SIZE_T dwMaximumWorkingSetSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessWorkingSetSize(process: Handle, min: usize, max: usize) -> u32 {
    SetProcessWorkingSetSizeEx(process, min, max, 0)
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
    const UNKNOWN_FLAG: Win32 = Win32(641);
    if flags & !SHUTDOWN_NORETRY != 0 {
        return boolean(Err(UNKNOWN_FLAG));
    }
    SHUTDOWN_LEVEL.store(level, Relaxed);
    SHUTDOWN_FLAGS.store(flags, Relaxed);
    1
}

/// `BOOL GetProcessShutdownParameters(LPDWORD lpdwLevel, LPDWORD lpdwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessShutdownParameters(level: GuestPtr<u32>, flags: GuestPtr<u32>) -> u32 {
    level.write(SHUTDOWN_LEVEL.load(Relaxed));
    flags.write(SHUTDOWN_FLAGS.load(Relaxed));
    1
}

// ------------------------------------------------------------ what a process is

/// A `DWORD` of an image's headers, by its offset from the `PE\0\0`: with
/// `FileHeader.Machine`, and `OptionalHeader.MajorSubsystemVersion` and `MinorSubsystemVersion`.
#[derive(Clone, Copy)]
struct Header(u32);

const MACHINE: Header = Header(4);
const SUBSYSTEM_VERSION: Header = Header(24 + 48);
/// `IMAGE_DOS_HEADER.e_lfanew`.
const E_LFANEW: usize = core::mem::offset_of!(ImageDosHeader, e_lfanew);

/// The machine in the headers of the file `path` names.
pub(crate) fn file_machine(path: GuestPtr<u16>) -> R<u16> {
    of_file(path, MACHINE).map(|v| v as u16)
}

/// The `header` of the file `path` names.
fn of_file(path: GuestPtr<u16>, header: Header) -> R<u32> {
    let file = open_to_read(path)?;
    let word_at = |at: u32| {
        let mut word = [0; 4];
        read_at(&file, at.into(), &mut word).ok().map(|()| u32::from_le_bytes(word))
    };
    word_at(0)
        .filter(|v| v & 0xFFFF == 0x5A4D)
        .and_then(|_| word_at(E_LFANEW as u32))
        .filter(|&nt| word_at(nt) == Some(0x4550))
        .and_then(|nt| word_at(nt.checked_add(header.0)?))
        .ok_or(BAD_EXE_FORMAT)
}

/// The `header` of this process's exe, as it is loaded.
fn of_exe(Header(offset): Header) -> u32 {
    let exe = GuestPtr::<u8>::new(crate::module::GetModuleHandleW(0));
    let nt = exe.add(E_LFANEW).cast::<u32>().read();
    exe.add((nt + offset) as usize).cast::<u32>().read()
}

/// `DWORD GetProcessVersion(DWORD ProcessId)`: the subsystem version of the
/// process's exe, the major part high (Learn: "stamped in the image header
/// of the .exe file"). 0 and this process's id are answered from its loaded
/// image, another process's from its file.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessVersion(pid: u32) -> u32 {
    let version = if pid == 0 || pid == GetCurrentProcessId() {
        Ok(of_exe(SUBSYSTEM_VERSION))
    } else {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        crate::create::open_process(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .and_then(|process| crate::security::image_name(process.handle()))
            .and_then(|path| of_file(path.ptr(), SUBSYSTEM_VERSION))
    };
    or_zero(version.map(|v| (v & 0xFFFF) << 16 | v >> 16))
}

/// The process's `ProcessDebugPort`: has it a debugger?
fn debugged(process: Handle) -> R<bool> {
    query(process, pi::PROCESS_DEBUG_PORT).map(|port: usize| port != 0)
}

/// Has this process a debugger?
pub(crate) fn debug_port() -> bool {
    debugged(CURRENT_PROCESS).unwrap_or(false)
}

/// `BOOL CheckRemoteDebuggerPresent(HANDLE hProcess, PBOOL
/// pbDebuggerPresent)`: `ProcessDebugPort`, which a debugger sets (D1326). A
/// NULL handle or output is `ERROR_INVALID_PARAMETER` (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn CheckRemoteDebuggerPresent(process: Handle, present: GuestPtr<u32>) -> u32 {
    if process.is_null() || present.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(debugged(process).map(|is| present.write(is.into())))
}

/// `BOOL IsProcessCritical(HANDLE hProcess, PBOOL Critical)`:
/// `ProcessBreakOnTermination`; no process of minwine's is critical.
#[unsafe(no_mangle)]
pub extern "system" fn IsProcessCritical(process: Handle, critical: GuestPtr<u32>) -> u32 {
    boolean(query(process, pi::PROCESS_BREAK_ON_TERMINATION).map(|v: u32| critical.write((v != 0).into())))
}

/// `BOOL SetProcessDynamicEHContinuationTargets(HANDLE Process, USHORT
/// NumberOfTargets, PPROCESS_DYNAMIC_EH_CONTINUATION_TARGET Targets)`: the
/// targets matter only to user-mode hardware-enforced stack protection
/// (Learn), which no minwine process has. In 32-bit code Windows' error is
/// `ERROR_INVALID_PARAMETER`, with a target or with none (native run
/// 51756426351, `eh-*`, D1260); a 64-bit process's is not observed and is
/// `ERROR_NOT_SUPPORTED` here.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDynamicEHContinuationTargets(
    _process: Handle,
    _count: u16,
    _targets: GuestPtr<u8>,
) -> u32 {
    boolean(Err(DYNAMIC_RANGES))
}

/// `BOOL SetProcessDynamicEnforcedCetCompatibleRanges(HANDLE Process, USHORT
/// NumberOfRanges, PPROCESS_DYNAMIC_ENFORCED_ADDRESS_RANGE Ranges)`: as
/// [`SetProcessDynamicEHContinuationTargets`].
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDynamicEnforcedCetCompatibleRanges(
    _process: Handle,
    _count: u16,
    _ranges: GuestPtr<u8>,
) -> u32 {
    boolean(Err(DYNAMIC_RANGES))
}

/// The answer of the two functions above (`eh-*`, `cet-*`, D1260).
const DYNAMIC_RANGES: Win32 = if WOW64 { Win32::INVALID_PARAMETER } else { Win32::NOT_SUPPORTED };

// ------------------------------------------------------------ the system

/// `HRESULT GetMachineTypeAttributes(USHORT Machine, MACHINE_ATTRIBUTES
/// *MachineTypeAttributes)`: AMD64 runs in user and kernel mode and 32-bit
/// x86 in user mode under WoW64 (D1125, D1154); no other architecture runs in
/// minwine, so its attributes are 0. A NULL output is `E_INVALIDARG`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetMachineTypeAttributes(machine: u16, attributes: GuestPtr<u32>) -> HResult {
    if attributes.is_null() {
        return HResult::INVALID_ARG;
    }
    attributes.write(match machine {
        MACHINE_AMD64 => AMD64_ATTRIBUTES,
        MACHINE_I386 => I386_ATTRIBUTES,
        _ => 0,
    });
    HResult::OK
}

/// `BOOL GetSystemTimes(PFILETIME lpIdleTime, PFILETIME lpKernelTime,
/// PFILETIME lpUserTime)`: the sums over the processors of
/// `SystemProcessorPerformanceInformation`, the kernel time with the idle
/// time in it (Learn). Each pointer may be NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemTimes(
    idle: GuestPtr<FileTime>,
    kernel: GuestPtr<FileTime>,
    user: GuestPtr<FileTime>,
) -> u32 {
    let mut cpus = [ProcessorPerformance::default(); 64];
    let (at, size, mut got) = (GuestPtr::of(&mut cpus).cast(), size_of_val(&cpus) as u32, 0);
    let class = pi::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;
    boolean(check(ntdll::NtQuerySystemInformation(class, at, size, GuestPtr::of(&mut got))).map(|()| {
        let cpus = cpus.iter().take(got as usize / size_of::<ProcessorPerformance>());
        let sum = |f: fn(&ProcessorPerformance) -> i64| cpus.clone().map(f).sum::<i64>() as u64;
        let sums = [(idle, sum(|c| c.idle_time)), (kernel, sum(|c| c.kernel_time)), (user, sum(|c| c.user_time))];
        for (out, ticks) in sums {
            if !out.is_null() {
                out.write(FileTime::from_ticks(ticks));
            }
        }
    }))
}

/// `ERROR_ARITHMETIC_OVERFLOW`.
const ARITHMETIC_OVERFLOW: Win32 = Win32(534);

/// `BOOL GetSystemFileCacheSize(PSIZE_T lpMinimumFileCacheSize, PSIZE_T
/// lpMaximumFileCacheSize, PDWORD lpFlags)`: no limit is enabled, flags 0.
/// 256 and 2^32 pages, which Windows reports then (native run 51620172278,
/// `file-cache-pages`). The maximum does not fit a 32-bit `SIZE_T`: there
/// the call fails with `ERROR_ARITHMETIC_OVERFLOW` and writes nothing the
/// caller can see (native run 51756426351, `file-cache`, D1260).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemFileCacheSize(min: GuestPtr<usize>, max: GuestPtr<usize>, flags: GuestPtr<u32>) -> u32 {
    boolean(usize::try_from(1u64 << 44).map_err(|_| ARITHMETIC_OVERFLOW).map(|most| {
        min.write(1 << 20);
        max.write(most);
        flags.write(0);
    }))
}

/// `BOOL SetSystemFileCacheSize(SIZE_T MinimumFileCacheSize, SIZE_T
/// MaximumFileCacheSize, DWORD Flags)`: Learn requires
/// `SE_INCREASE_QUOTA_NAME`, which a standard user's token does not hold
/// (D798 item 5): `ERROR_ACCESS_DENIED` (native run 51620172278,
/// `file-cache-set`). Both flags of a pair, or an unknown one, are
/// `ERROR_INVALID_PARAMETER` first (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetSystemFileCacheSize(_min: usize, _max: usize, flags: u32) -> u32 {
    let wrong = flags & !0xF != 0 || flags & 3 == 3 || flags & 0xC == 0xC;
    boolean(Err(if wrong { Win32::INVALID_PARAMETER } else { Win32::ACCESS_DENIED }))
}
