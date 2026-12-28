//! kernel32's own process and system functions (M11, D1112), code rather
//! than jumps in Windows' kernel32 too (native run 49113584341): the I/O
//! counters, the DEP policies, the registry quota, the console session,
//! `WinExec` and the NUMA functions that are not kernelbase's.

use nt_types::NtStatus;
use nt_types::abi::{MemoryStatusEx, ProcessInformation, SecurityAttributes, StartupInfoW};
use nt_types::procinfo::{IoCounters, PROCESS_IO_COUNTERS, RegistryQuota, SYSTEM_REGISTRY_QUOTA_INFORMATION};

use crate::error::*;
use crate::handle::{FileHandle, Handle};
use crate::imports;
use crate::owned::Owned;
use crate::ptr::GuestPtr;
use crate::text::{Text, ptr_of, touch_struct};

/// `BOOL GetProcessIoCounters(HANDLE hProcess, PIO_COUNTERS lpIoCounters)`:
/// the host process's reads and writes, the runtime's own among them. Linux
/// counts no other operations: those two members are 0
/// (`limit io-counters-host`).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessIoCounters(process: Handle, counters: GuestPtr<IoCounters>) -> u32 {
    let mut c = IoCounters::default();
    let (to, size) = (GuestPtr::of(&mut c).cast(), size_of::<IoCounters>() as u32);
    let status = imports::NtQueryInformationProcess(process, PROCESS_IO_COUNTERS, to, size, GuestPtr::null());
    boolean(check(status).map(|()| counters.write(c)))
}

// ------------------------------------------------------------ DEP

/// `PROCESS_MITIGATION_DEP_POLICY`: the flags, and the BOOLEAN `Permanent`.
#[repr(C)]
#[derive(Default)]
struct DepPolicy {
    flags: u32,
    permanent: u32,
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
pub extern "system" fn GetProcessDEPPolicy(process: Handle, flags: GuestPtr<u32>, permanent: GuestPtr<u32>) -> u32 {
    const PROCESS_DEP_POLICY: u32 = 0;
    const PROCESS_DEP_FLAGS: u32 = 3;
    let mut dep = DepPolicy::default();
    let (to, size) = (GuestPtr::of(&mut dep).cast(), size_of::<DepPolicy>());
    let asked = done(imports::GetProcessMitigationPolicy(process, PROCESS_DEP_POLICY, to, size));
    boolean(asked.map(|()| {
        flags.write(dep.flags & PROCESS_DEP_FLAGS);
        permanent.write(dep.permanent & 0xFF);
    }))
}

/// `BOOL SetProcessDEPPolicy(DWORD dwFlags)`: `ERROR_NOT_SUPPORTED` for a
/// 64-bit process (Learn, observed); a 32-bit one's DEP is what its exe asks
/// for, for good, so it cannot be changed: `ERROR_ACCESS_DENIED` (Learn,
/// D1139, D1199).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessDEPPolicy(_flags: u32) -> u32 {
    let narrow = cfg!(target_pointer_width = "32");
    boolean(Err(if narrow { Win32::ACCESS_DENIED } else { Win32::NOT_SUPPORTED }))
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
pub extern "system" fn GetProcessesInVirtualizationContext(
    family: GuestPtr<u16>,
    count: GuestPtr<u32>,
    processes: GuestPtr<GuestPtr<Handle>>,
) -> u32 {
    const RPC_X_NULL_REF_POINTER: u32 = 1780;
    if family.is_null() || count.is_null() || processes.is_null() {
        return RPC_X_NULL_REF_POINTER;
    }
    count.write(0);
    processes.write(GuestPtr::null());
    0
}

/// `BOOL GetSystemRegistryQuota(PDWORD pdwQuotaAllowed, PDWORD
/// pdwQuotaUsed)`: `SystemRegistryQuotaInformation`; each pointer may be NULL
/// (Learn). The size used is that of minwine's hives in memory.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemRegistryQuota(allowed: GuestPtr<u32>, used: GuestPtr<u32>) -> u32 {
    let mut quota = RegistryQuota::default();
    let (to, size) = (GuestPtr::of(&mut quota).cast(), size_of::<RegistryQuota>() as u32);
    let class = SYSTEM_REGISTRY_QUOTA_INFORMATION;
    let status = imports::NtQuerySystemInformation(class, to, size, GuestPtr::null());
    if status != NtStatus::SUCCESS {
        return or(Err(imports::RtlNtStatusToDosError(status)), 0);
    }
    for (to, bytes) in [(allowed, quota.allowed), (used, quota.used)] {
        if !to.is_null() {
            to.write(bytes);
        }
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
pub extern "system" fn WinExec(command: GuestPtr<u8>, show: u32) -> u32 {
    start(GuestPtr::null(), command, GuestPtr::null(), show as u16)
}

/// `CreateProcessA` for `WinExec` and `LoadModule`, with their results.
pub(crate) fn start(app: GuestPtr<u8>, command: GuestPtr<u8>, environment: GuestPtr<u8>, show: u16) -> u32 {
    const STARTF_USESHOWWINDOW: u32 = 1;
    const BAD_FORMAT: u32 = 11;
    const BAD_EXE_FORMAT: u32 = 193;
    // STARTUPINFOA has the same layout; no string of it is given.
    let mut startup = StartupInfoW {
        cb: size_of::<StartupInfoW>() as u32,
        flags: STARTF_USESHOWWINDOW,
        show_window: show,
        ..Default::default()
    };
    let mut made = ProcessInformation::default();
    let (startup, out) = (GuestPtr::of(&mut startup), GuestPtr::of(&mut made));
    let (sa, directory) = (GuestPtr::null(), GuestPtr::null());
    if imports::CreateProcessA(app, command, sa, sa, 0, 0, environment, directory, startup, out) == 0 {
        return match last().0 {
            // The documented "invalid .exe"; a file that is no program has
            // 216 (D281), which Windows answers with 0 (observed, D1157).
            BAD_EXE_FORMAT => BAD_FORMAT,
            e if e < 32 => e,
            _ => 0,
        };
    }
    for handle in [made.thread, made.process] {
        drop(Owned::new(Handle::from_wide(nt_types::wide_s(handle))));
    }
    33
}

// ------------------------------------------------------------ NUMA

/// `HANDLE CreateFileMappingNumaA(HANDLE hFile, LPSECURITY_ATTRIBUTES
/// lpFileMappingAttributes, DWORD flProtect, DWORD dwMaximumSizeHigh, DWORD
/// dwMaximumSizeLow, LPCSTR lpName, DWORD nndPreferred)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateFileMappingNumaA(
    file: FileHandle,
    sa: GuestPtr<SecurityAttributes>,
    protect: u32,
    high: u32,
    low: u32,
    name: GuestPtr<u8>,
    node: u32,
) -> Handle {
    touch_struct(sa);
    or_null(
        Text::optional(name)
            .map(|name| imports::CreateFileMappingNumaW(file, sa, protect, high, low, ptr_of(&name), node)),
    )
}

/// The highest node number.
fn highest_node() -> u32 {
    let mut n = 0;
    imports::GetNumaHighestNodeNumber(GuestPtr::of(&mut n));
    n
}

/// `BOOL GetNumaAvailableMemoryNodeEx(USHORT Node, PULONGLONG
/// AvailableBytes)`: with one node the available bytes of the system (Learn),
/// `GlobalMemoryStatusEx`'s; with more, an equal share each, minwine not
/// knowing the nodes' own (`limit numa-memory-share`). A node past the
/// highest is `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaAvailableMemoryNodeEx(node: u16, available: GuestPtr<u64>) -> u32 {
    let highest = highest_node();
    if u32::from(node) > highest {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let mut memory = MemoryStatusEx { length: size_of::<MemoryStatusEx>() as u32, ..Default::default() };
    let asked = done(imports::GlobalMemoryStatusEx(GuestPtr::of(&mut memory)));
    boolean(asked.map(|()| available.write(memory.avail_phys / u64::from(highest + 1))))
}

/// `BOOL GetNumaAvailableMemoryNode(UCHAR Node, PULONGLONG AvailableBytes)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaAvailableMemoryNode(node: u8, available: GuestPtr<u64>) -> u32 {
    GetNumaAvailableMemoryNodeEx(u16::from(node), available)
}

/// `BOOL GetNumaProximityNode(ULONG ProximityId, PUCHAR NodeNumber)`:
/// `GetNumaProximityNodeEx`'s node, 0 when there is none (observed, D1157;
/// Learn has 0xFF).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaProximityNode(proximity: u32, node: GuestPtr<u8>) -> u32 {
    let mut n = 0;
    let found = imports::GetNumaProximityNodeEx(proximity, GuestPtr::of(&mut n));
    node.write(n as u8);
    found
}

/// `BOOL GetNumaNodeNumberFromHandle(HANDLE hFile, PUSHORT NodeNumber)`:
/// FALSE when the device has no node (Learn). minwine does not know a
/// device's node; with one node in the system it can only be node 0
/// (inferred), with more the call is `ERROR_NOT_SUPPORTED`. A handle that is
/// no file's is the error `GetFileType` gives.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaNodeNumberFromHandle(file: FileHandle, node: GuestPtr<u16>) -> u32 {
    imports::SetLastError(Win32::SUCCESS);
    // FILE_TYPE_UNKNOWN with an error: not a file.
    if imports::GetFileType(file) == 0 && !last().is_success() {
        return 0;
    }
    if highest_node() != 0 {
        return boolean(Err(Win32::NOT_SUPPORTED));
    }
    node.write(0);
    1
}
