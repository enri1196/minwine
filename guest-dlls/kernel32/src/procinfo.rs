//! kernel32's own process and system functions (M11, D1112), code rather
//! than jumps in Windows' kernel32 too (native run 49113584341): the I/O
//! counters, the DEP policies, the registry quota, the console session,
//! `WinExec` and the NUMA functions that are not kernelbase's.

use guest_common::ptr::{GuestPtr, addr_of, write_ptr, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::abi::{MemoryStatusEx, ProcessInformation, StartupInfoW};
use nt_types::procinfo::{IoCounters, PROCESS_IO_COUNTERS, RegistryQuota, SYSTEM_REGISTRY_QUOTA_INFORMATION};
use nt_types::{Ptr, SPtr};

use crate::ERROR_INVALID_PARAMETER;
use crate::imports;

const ERROR_NOT_SUPPORTED: u32 = 50;

fn fail(e: u32) -> u32 {
    imports::SetLastError(e);
    0
}

fn nt_fail(status: u32) -> u32 {
    fail(imports::RtlNtStatusToDosError(status))
}

/// `BOOL GetProcessIoCounters(HANDLE hProcess, PIO_COUNTERS lpIoCounters)`:
/// the host process's reads and writes, the runtime's own among them. Linux
/// counts no other operations: those two members are 0
/// (`limit io-counters-host`).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessIoCounters(process: SPtr, counters: Ptr) -> u32 {
    let process = nt_types::wide_s(process);
    let counters = nt_types::wide(counters);
    let mut c = IoCounters::default();
    let size = size_of::<IoCounters>() as u32;
    let s = imports::NtQueryInformationProcess(process, PROCESS_IO_COUNTERS, addr_of(&mut c), size, 0);
    if !NtStatus(s).is_success() {
        return nt_fail(s);
    }
    let words = [c.read_operations, c.write_operations, c.other_operations, c.read_bytes, c.write_bytes, c.other_bytes];
    for (i, v) in words.into_iter().enumerate() {
        GuestPtr::<u64>::new(counters).add(i).write(v);
    }
    1
}

// ------------------------------------------------------------ DEP

/// `PROCESS_MITIGATION_DEP_POLICY` of `process`: its flags and `Permanent`.
/// `None` with the last error set for a handle that is no process's.
fn dep_policy(process: u64) -> Option<(u32, u32)> {
    const PROCESS_DEP_POLICY: u32 = 0;
    let mut p = [0u32; 2];
    let size = size_of_val(&p) as u64;
    (imports::GetProcessMitigationPolicy(process, PROCESS_DEP_POLICY, addr_of(&mut p), size) != 0)
        .then_some((p[0], p[1]))
}

/// `BOOL GetProcessDEPPolicy(HANDLE hProcess, LPDWORD lpFlags, PBOOL
/// lpPermanent)`: on for good in a 64-bit process. Learn has the call
/// fail there with `ERROR_NOT_SUPPORTED`, but it succeeds (native run
/// 51620172278, `dep-get`, D1157). A 32-bit process has DEP on for good when
/// its exe is marked compatible with it, else off for good (D1199); another
/// process is answered as this one. The flags are the policy's two:
/// `PROCESS_DEP_DISABLE_ATL_THUNK_EMULATION` is given with the first in a
/// 32-bit process (native run 51756426351, `dep-get-gives 3 1`, D1260), and
/// so in a 64-bit one (inferred: its policy holds the same flags, D861).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessDEPPolicy(process: SPtr, flags: Ptr, permanent: Ptr) -> u32 {
    const PROCESS_DEP_FLAGS: u32 = 3;
    let Some((on, fixed)) = dep_policy(nt_types::wide_s(process)) else { return 0 };
    write_u32(nt_types::wide(flags), on & PROCESS_DEP_FLAGS);
    write_u32(nt_types::wide(permanent), fixed & 0xFF);
    1
}

/// `BOOL SetProcessDEPPolicy(DWORD dwFlags)`: `ERROR_NOT_SUPPORTED` for a
/// 64-bit process (Learn, observed); a 32-bit one's DEP is what its exe asks
/// for, for good, so it cannot be changed: `ERROR_ACCESS_DENIED` (Learn,
/// D1139, D1199).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDEPPolicy(_flags: u32) -> u32 {
    const ERROR_ACCESS_DENIED: u32 = 5;
    fail(if cfg!(target_pointer_width = "32") { ERROR_ACCESS_DENIED } else { ERROR_NOT_SUPPORTED })
}

/// `DEP_SYSTEM_POLICY_TYPE GetSystemDEPPolicy(VOID)`: `DEPPolicyOptIn`, the
/// "default setting for client versions of Windows" (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDEPPolicy() -> u32 {
    2
}

// ------------------------------------------------------------ the system

/// `HRESULT GetProcessesInVirtualizationContext(PCWSTR packageFamilyName, UINT32
/// *count, HANDLE **processes)`: the processes that share a package's
/// virtualization. No minwine process belongs to a package:
/// `S_OK` with no processes and no list for a package that is not there, and
/// `RPC_X_NULL_REF_POINTER`, the outputs left alone, without a name (native
/// run 51756426351, `virtualization*`, D1260). That a NULL output gives the
/// same error is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessesInVirtualizationContext(family: Ptr, count: Ptr, processes: Ptr) -> u32 {
    const RPC_X_NULL_REF_POINTER: u32 = 1780;
    if family == 0 || count == 0 || processes == 0 {
        return RPC_X_NULL_REF_POINTER;
    }
    write_u32(nt_types::wide(count), 0);
    write_ptr(nt_types::wide(processes), 0);
    0
}

/// `BOOL GetSystemRegistryQuota(PDWORD pdwQuotaAllowed, PDWORD
/// pdwQuotaUsed)`: `SystemRegistryQuotaInformation`; each pointer may be NULL
/// (Learn). The size used is that of minwine's hives in memory.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemRegistryQuota(allowed: Ptr, used: Ptr) -> u32 {
    let allowed = nt_types::wide(allowed);
    let used = nt_types::wide(used);
    let mut q = RegistryQuota::default();
    let size = size_of::<RegistryQuota>() as u32;
    let s = imports::NtQuerySystemInformation(SYSTEM_REGISTRY_QUOTA_INFORMATION, addr_of(&mut q), size, 0);
    if s != 0 {
        return nt_fail(s);
    }
    if allowed != 0 {
        write_u32(allowed, q.allowed);
    }
    if used != 0 {
        write_u32(used, q.used);
    }
    1
}

/// `DWORD WTSGetActiveConsoleSessionId(VOID)`: the interactive session every
/// minwine process is in.
#[unsafe(no_mangle)]
pub extern "system" fn WTSGetActiveConsoleSessionId() -> u32 {
    nt_types::sync::SESSION_ID
}

/// `UINT WinExec(LPCSTR lpCmdLine, UINT uCmdShow)`: `CreateProcessA` with the
/// show state. Learn: more than 31 on success (33, inferred), else 0 (no
/// memory or resources), `ERROR_FILE_NOT_FOUND`, `ERROR_PATH_NOT_FOUND` or
/// `ERROR_BAD_FORMAT`. Another error below 32 is returned as it is, one above
/// as 0 (inferred). It returns once the process is created: Learn's wait for
/// the program's first `GetMessage` is a time-out this call leaves out.
#[unsafe(no_mangle)]
pub extern "system" fn WinExec(command: Ptr, show: u32) -> u32 {
    start(0, nt_types::wide(command), 0, show as u16)
}

/// `CreateProcessA` for `WinExec` and `LoadModule`, with their results.
pub(crate) fn start(app: u64, command: u64, environment: u64, show: u16) -> u32 {
    const STARTF_USESHOWWINDOW: u32 = 1;
    const ERROR_BAD_FORMAT: u32 = 11;
    const ERROR_BAD_EXE_FORMAT: u32 = 193;
    // STARTUPINFOA has the same layout; no string of it is given.
    let mut si = StartupInfoW {
        cb: size_of::<StartupInfoW>() as u32,
        flags: STARTF_USESHOWWINDOW,
        show_window: show,
        ..Default::default()
    };
    let mut pi = ProcessInformation::default();
    let (si, out) = (addr_of(&mut si), addr_of(&mut pi));
    if imports::CreateProcessA(app, command, 0, 0, 0, 0, environment, 0, si, out) == 0 {
        return match imports::GetLastError() {
            // The documented "invalid .exe"; a file that is no program has
            // 216 (D281), which Windows answers with 0 (observed, D1157).
            ERROR_BAD_EXE_FORMAT => ERROR_BAD_FORMAT,
            e if e < 32 => e,
            _ => 0,
        };
    }
    imports::CloseHandle(nt_types::wide_s(pi.thread));
    imports::CloseHandle(nt_types::wide_s(pi.process));
    33
}

// ------------------------------------------------------------ NUMA

/// `HANDLE CreateFileMappingNumaA(HANDLE hFile, LPSECURITY_ATTRIBUTES
/// lpFileMappingAttributes, DWORD flProtect, DWORD dwMaximumSizeHigh, DWORD
/// dwMaximumSizeLow, LPCSTR lpName, DWORD nndPreferred)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingNumaA(
    file: SPtr,
    sa: Ptr,
    protect: u32,
    hi: u32,
    lo: u32,
    name: Ptr,
    node: u32,
) -> u64 {
    let file = nt_types::wide_s(file);
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    crate::with_wide(name, |w| imports::CreateFileMappingNumaW(file, sa, protect, hi, lo, w, node))
}

/// The highest node number.
fn highest_node() -> u32 {
    let mut n = 0u32;
    imports::GetNumaHighestNodeNumber(addr_of(&mut n));
    n
}

/// `BOOL GetNumaAvailableMemoryNodeEx(USHORT Node, PULONGLONG
/// AvailableBytes)`: with one node the available bytes of the system (Learn),
/// `GlobalMemoryStatusEx`'s; with more, an equal share each, minwine not
/// knowing the nodes' own (`limit numa-memory-share`). A node past the
/// highest is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaAvailableMemoryNodeEx(node: u16, available: Ptr) -> u32 {
    let available = nt_types::wide(available);
    let highest = highest_node();
    if u32::from(node) > highest {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut m = MemoryStatusEx { length: size_of::<MemoryStatusEx>() as u32, ..Default::default() };
    if imports::GlobalMemoryStatusEx(addr_of(&mut m)) == 0 {
        return 0;
    }
    write_u64(available, m.avail_phys / u64::from(highest + 1));
    1
}

/// `BOOL GetNumaAvailableMemoryNode(UCHAR Node, PULONGLONG AvailableBytes)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaAvailableMemoryNode(node: u8, available: Ptr) -> u32 {
    let available = nt_types::wide(available);
    GetNumaAvailableMemoryNodeEx(u16::from(node), nt_types::narrow(available))
}

/// `BOOL GetNumaProximityNode(ULONG ProximityId, PUCHAR NodeNumber)`:
/// `GetNumaProximityNodeEx`'s node, 0 when there is none (observed, D1157;
/// Learn has 0xFF).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaProximityNode(proximity: u32, node: Ptr) -> u32 {
    let node = nt_types::wide(node);
    let mut n = 0u16;
    let ok = imports::GetNumaProximityNodeEx(proximity, addr_of(&mut n));
    GuestPtr::<u8>::new(node).write(n as u8);
    ok
}

/// `BOOL GetNumaNodeNumberFromHandle(HANDLE hFile, PUSHORT NodeNumber)`:
/// FALSE when the device has no node (Learn). minwine does not know a
/// device's node; with one node in the system it can only be node 0
/// (inferred), with more the call is `ERROR_NOT_SUPPORTED`. A handle that is
/// no file's is the error `GetFileType` gives.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaNodeNumberFromHandle(file: SPtr, node: Ptr) -> u32 {
    let file = nt_types::wide_s(file);
    let node = nt_types::wide(node);
    imports::SetLastError(0);
    // FILE_TYPE_UNKNOWN with an error: not a file.
    if imports::GetFileType(file) == 0 && imports::GetLastError() != 0 {
        return 0;
    }
    if highest_node() != 0 {
        return fail(ERROR_NOT_SUPPORTED);
    }
    GuestPtr::<u16>::new(node).write(0);
    1
}
