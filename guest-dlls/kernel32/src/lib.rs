//! Our kernel32.dll: forwarders to kernelbase, declared in `exports.def`,
//! and the functions Windows implements in kernel32 itself rather than in
//! kernelbase: the ANSI waitable-timer functions (M9 Task 08 follow-up,
//! D346; timer probe run r1: kernelbase does not export them) and the named
//! pipe identity functions (M9 Task 15 follow-up, D347), and the UI-language
//! entries ([`uilang`], M9 Task 41, D667 item 1), the resource updates
//! ([`resupdate`], M9 Task 41 slice 4), the write-watch entries (M9 Task
//! 52, D730), and the Toolhelp module snapshots ([`toolhelp`]), the job
//! objects ([`jobs`], D738, D798 item 6), the private profile files
//! ([`profile`], D740, D798 item 1) and `GetNumaNodeProcessorMask` (D798
//! item 4).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod imports;
pub mod jobs;
pub mod profile;
pub mod resupdate;
pub mod toolhelp;
pub mod uilang;

use guest_common::ptr;
use nt_types::abi::IoStatusBlock;

use crate::imports::HeapBlock;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// M9 Task 52 (D730): kernel32's GetWriteWatch and ResetWriteWatch are
// entries of its own (native run r1: not kernelbase's address), each a label
// `k32_<name>` jumping through kernel32's import of kernelbase's function, as
// the UI-language entries are (`uilang.rs`).
guest_common::own_entry! {
    import "k32_":
    GetWriteWatch,
    ResetWriteWatch,
}

// M11 slice 3a (D832): kernel32's registry functions are entries of its own
// too (native run 48995863837 `reg-export ... code`, at addresses other than
// advapi32's and kernelbase's), each jumping to kernelbase's.
guest_common::own_entry! {
    import "k32_":
    RegCloseKey,
    RegCopyTreeW,
    RegCreateKeyExA,
    RegCreateKeyExW,
    RegDeleteKeyExA,
    RegDeleteKeyExW,
    RegDeleteTreeA,
    RegDeleteTreeW,
    RegDeleteValueA,
    RegDeleteValueW,
    RegDisablePredefinedCacheEx,
    RegEnumKeyExA,
    RegEnumKeyExW,
    RegEnumValueA,
    RegEnumValueW,
    RegFlushKey,
    RegGetKeySecurity,
    RegGetValueA,
    RegGetValueW,
    RegLoadKeyA,
    RegLoadKeyW,
    RegLoadMUIStringA,
    RegLoadMUIStringW,
    RegNotifyChangeKeyValue,
    RegOpenCurrentUser,
    RegOpenKeyExA,
    RegOpenKeyExW,
    RegOpenUserClassesRoot,
    RegQueryInfoKeyA,
    RegQueryInfoKeyW,
    RegQueryValueExA,
    RegQueryValueExW,
    RegRestoreKeyA,
    RegRestoreKeyW,
    RegSaveKeyExA,
    RegSaveKeyExW,
    RegSetKeySecurity,
    RegSetValueExA,
    RegSetValueExW,
}

// kernel32 is forwarders to kernelbase and ntdll (M4): nothing to initialise.
guest_common::dll_entry!();

// Every allocation names its allocator (D682 item 3).
guest_common::explicit_allocators_only!();

/// `TIMER_ALL_ACCESS`, `CREATE_WAITABLE_TIMER_MANUAL_RESET`.
const TIMER_ALL_ACCESS: u32 = 0x001F_0003;
const MANUAL_RESET: u32 = 1;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// A name in the ANSI code page as a new NUL-terminated UTF-16 string in
/// the process heap (`None` for a NULL name), as kernelbase's `*A`
/// named-object functions convert theirs (D314); `Err` when out of memory.
fn wide(name: u64) -> Result<Option<HeapBlock>, ()> {
    if name == 0 {
        return Ok(None);
    }
    let n = ptr::strlen(name) as i32 + 1;
    let units = imports::MultiByteToWideChar(0, 0, name, n, 0, 0).max(1);
    let w = HeapBlock::new(2 * units as u64).ok_or(())?;
    imports::MultiByteToWideChar(0, 0, name, n, w.addr(), units);
    Ok(Some(w))
}

fn with_wide(name: u64, f: impl FnOnce(u64) -> u64) -> u64 {
    match wide(name) {
        Ok(w) => f(w.as_ref().map_or(0, HeapBlock::addr)),
        Err(()) => {
            imports::SetLastError(ERROR_NOT_ENOUGH_MEMORY);
            0
        }
    }
}

/// `HANDLE CreateWaitableTimerExA(LPSECURITY_ATTRIBUTES lpTimerAttributes,
/// LPCSTR lpTimerName, DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerExA(sa: u64, name: u64, flags: u32, access: u32) -> u64 {
    with_wide(name, |w| imports::CreateWaitableTimerExW(sa, w, flags, access))
}

/// `HANDLE CreateWaitableTimerA(LPSECURITY_ATTRIBUTES lpTimerAttributes,
/// BOOL bManualReset, LPCSTR lpTimerName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerA(sa: u64, manual: u32, name: u64) -> u64 {
    CreateWaitableTimerExA(sa, name, if manual != 0 { MANUAL_RESET } else { 0 }, TIMER_ALL_ACCESS)
}

/// `HANDLE OpenWaitableTimerA(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCSTR lpTimerName)`: a NULL name is ERROR_INVALID_PARAMETER (run r1
/// ansi-open-null-name).
#[unsafe(no_mangle)]
pub extern "system" fn OpenWaitableTimerA(access: u32, inherit: u32, name: u64) -> u64 {
    if name == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    with_wide(name, |w| imports::OpenWaitableTimerW(access, inherit, w))
}

// ------------------------------------------------------------ named-pipe ids (D347)

/// `FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE` and minwine's private server
/// attribute request (`docs/abi.md`).
const FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE: u32 = 0x0011_0030;
const FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE: u32 = 0x0011_2000;

/// One attribute (`name` with its NUL) of pipe `h` into the 4 bytes at
/// `out` (`out_len` 0 for a NULL output, which is ERROR_INSUFFICIENT_BUFFER,
/// npipe-id probe run r2 client-pid-null-out); TRUE or FALSE with the error.
fn attribute(h: u64, code: u32, name: &[u8], out: u64, out_len: u32) -> u32 {
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtFsControlFile(
        h,
        0,
        0,
        0,
        ptr::addr_of(&mut iosb),
        code,
        name.as_ptr() as u64,
        name.len() as u32,
        out,
        out_len,
    );
    if s != 0 {
        imports::SetLastError(imports::RtlNtStatusToDosError(s));
        return 0;
    }
    1
}

/// A process id: straight into the caller's ULONG.
fn pid(h: u64, code: u32, name: &[u8], out: u64) -> u32 {
    attribute(h, code, name, out, if out == 0 { 0 } else { 4 })
}

/// A session id: through a local, then written (a NULL output faults, run
/// r2 client-session-null-out).
fn session(h: u64, code: u32, name: &[u8], out: u64) -> u32 {
    let mut v = 0u32;
    if attribute(h, code, name, ptr::addr_of(&mut v), 4) == 0 {
        return 0;
    }
    ptr::write_u32(out, v);
    1
}

/// `BOOL GetNamedPipeClientProcessId(HANDLE Pipe, PULONG ClientProcessId)`
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeClientProcessId(h: u64, out: u64) -> u32 {
    pid(h, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE, b"ClientProcessId\0", out)
}

/// `BOOL GetNamedPipeClientSessionId(HANDLE Pipe, PULONG ClientSessionId)`
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeClientSessionId(h: u64, out: u64) -> u32 {
    session(h, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE, b"ClientSessionId\0", out)
}

/// `BOOL GetNamedPipeServerProcessId(HANDLE Pipe, PULONG ServerProcessId)`
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeServerProcessId(h: u64, out: u64) -> u32 {
    pid(h, FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE, b"ServerProcessId\0", out)
}

/// `BOOL GetNamedPipeServerSessionId(HANDLE Pipe, PULONG ServerSessionId)`
#[unsafe(no_mangle)]
pub extern "system" fn GetNamedPipeServerSessionId(h: u64, out: u64) -> u32 {
    session(h, FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE, b"ServerSessionId\0", out)
}

/// `PROCESS_QUERY_LIMITED_INFORMATION`.
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

/// `BOOL ProcessIdToSessionId(DWORD dwProcessId, DWORD *pSessionId)` (D764):
/// the session of a process that exists and that the caller may open
/// (Learn: it needs `PROCESS_QUERY_INFORMATION`; the limited right is
/// minwine's check, inferred). Every minwine process is in the interactive
/// session, `nt_types::sync::SESSION_ID`. A process that cannot be opened
/// fails with `OpenProcess`'s error; a NULL pointer is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ProcessIdToSessionId(pid: u32, out: u64) -> u32 {
    if out == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let h = imports::OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h == 0 {
        return 0;
    }
    imports::CloseHandle(h);
    ptr::write_u32(out, nt_types::sync::SESSION_ID);
    1
}

/// `BOOL SetProcessAffinityMask(HANDLE hProcess, DWORD_PTR
/// dwProcessAffinityMask)` (D764): Learn's checks, a mask that is not
/// zero and is a subset of the system's (else `ERROR_INVALID_PARAMETER`),
/// on a process `GetProcessAffinityMask` can query. minwine records no
/// process affinity: the call succeeds and threads keep every processor,
/// as `SetThreadAffinityMask`'s mask is recorded and not applied (partial).
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessAffinityMask(h: u64, mask: u64) -> u32 {
    let (mut process, mut system) = (0u64, 0u64);
    if imports::GetProcessAffinityMask(h, ptr::addr_of(&mut process), ptr::addr_of(&mut system)) == 0 {
        return 0;
    }
    if mask == 0 || mask & !system != 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    1
}

/// `BOOL ReplaceFileA(LPCSTR lpReplacedFileName, LPCSTR
/// lpReplacementFileName, LPCSTR lpBackupFileName, DWORD dwReplaceFlags,
/// LPVOID lpExclude, LPVOID lpReserved)` (D766): kernel32's own, as on
/// Windows (`api-ms-win-core-file-ansi-l2` is hosted by kernel32). The
/// names go through the ANSI code page, then kernelbase's `ReplaceFileW`
/// answers.
#[unsafe(no_mangle)]
pub extern "system" fn ReplaceFileA(
    replaced: u64,
    replacement: u64,
    backup: u64,
    flags: u32,
    exclude: u64,
    reserved: u64,
) -> u32 {
    let (Ok(a), Ok(b), Ok(c)) = (wide(replaced), wide(replacement), wide(backup)) else {
        imports::SetLastError(ERROR_NOT_ENOUGH_MEMORY);
        return 0;
    };
    let p = |w: &Option<HeapBlock>| w.as_ref().map_or(0, HeapBlock::addr);
    imports::ReplaceFileW(p(&a), p(&b), p(&c), flags, exclude, reserved)
}

/// `BOOL GetNumaNodeProcessorMask(UCHAR Node, PULONGLONG ProcessorMask)`
/// (D798 item 4), kernel32's own as on Windows
/// (`api-ms-win-core-kernel32-legacy`): the mask of the NUMA node record
/// `GetLogicalProcessorInformationEx` gives for `Node` in group 0, the
/// calling thread's (Learn: a node in another group, or with no processors,
/// has a zero mask), so it agrees with `GetNumaHighestNodeNumber` (D790). A
/// node above the highest is `ERROR_INVALID_PARAMETER`, as is a NULL mask
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaNodeProcessorMask(node: u8, mask: u64) -> u32 {
    use nt_types::abi::NumaNodeRelationship;
    /// `RelationNumaNode`.
    const RELATION_NUMA_NODE: u32 = 1;
    if mask == 0 {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let mut nodes = [NumaNodeRelationship::default(); 64];
    let mut length = core::mem::size_of_val(&nodes) as u32;
    if imports::GetLogicalProcessorInformationEx(
        RELATION_NUMA_NODE,
        ptr::addr_of(&mut nodes),
        ptr::addr_of(&mut length),
    ) == 0
    {
        return 0;
    }
    let n = (length as usize / core::mem::size_of::<NumaNodeRelationship>()).min(nodes.len());
    let nodes = &nodes[..n];
    let highest = nodes.iter().map(|r| r.node_number).max().unwrap_or(0);
    if u32::from(node) > highest {
        imports::SetLastError(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let m = nodes.iter().find(|r| r.node_number == u32::from(node) && r.group == 0).map_or(0, |r| r.mask);
    guest_common::ptr::GuestPtr::<u64>::new(mask).write(m);
    1
}

/// `BOOL GetNumaProcessorNode(UCHAR Processor, PUCHAR NodeNumber)` (D832),
/// kernel32's own as on Windows (`api-ms-win-core-kernel32-legacy`): group
/// 0's processor through `GetNumaProcessorNodeEx`. Native run 48995863837:
/// a processor past the last is `ERROR_INVALID_PARAMETER` with the node
/// 0xFF; a NULL node faults.
#[unsafe(no_mangle)]
pub extern "system" fn GetNumaProcessorNode(processor: u8, node: u64) -> u32 {
    // PROCESSOR_NUMBER: Group 0, Number, Reserved 0.
    let mut number = u32::from(processor) << 16;
    let mut ex = 0u16;
    let ok = imports::GetNumaProcessorNodeEx(ptr::addr_of(&mut number), ptr::addr_of(&mut ex));
    guest_common::ptr::GuestPtr::<u8>::new(node).write(if ok != 0 { ex as u8 } else { 0xFF });
    ok
}
