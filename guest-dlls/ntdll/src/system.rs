//! What a program asks about the system, its session and itself (D1167): the
//! edition and the device, the session's ids, whether a handle is the caller's
//! own process or thread, encoded pointers of a process, and what
//! `RtlSetProcessIsCritical` and the TEB's tags keep.

use guest_common::field;
use nt_types::abi::{KuserSharedData, ProcessBasicInformation, Teb, ThreadBasicInformation};
use nt_types::sync::SESSION_ID;
use nt_types::{Handle, NtStatus, Ptr, SPtr, narrow, wide, wide_s};

use crate::process::{self, RtlDecodePointer, RtlEncodePointer};
use crate::ptr::{self, GuestPtr, addr_of, write_ptr, write_u8, write_u32, write_u64};
use crate::stubs;

// ------------------------------------------------------------ the edition

/// `BOOLEAN RtlGetProductInfo(ULONG OSMajorVersion, ULONG OSMinorVersion, ULONG
/// SpMajorVersion, ULONG SpMinorVersion, PULONG ReturnedProductType)`: the
/// edition of the client. "The minimum value" of the version is 6 (Learn,
/// `GetProductInfo`): an older one has no product type.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProductInfo(major: u32, _minor: u32, _sp_major: u32, _sp_minor: u32, out: Ptr) -> u8 {
    /// `PRODUCT_PROFESSIONAL`, the client's (`win32-product-info result=1
    /// error=0 type=0x30`, D604; Server 2025 answers 8).
    const PROFESSIONAL: u32 = 0x30;
    const UNDEFINED: u32 = 0;
    if out == 0 {
        return 0;
    }
    let known = major >= 6;
    write_u32(wide(out), if known { PROFESSIONAL } else { UNDEFINED });
    known.into()
}

/// `ULONG RtlGetSuiteMask(VOID)`: `KUSER_SHARED_DATA`'s (D604).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSuiteMask() -> u32 {
    field!(ptr::kuser_shared_data(), KuserSharedData.suite_mask).read()
}

/// Bit `n` of `SharedDataFlags`.
fn shared_flag(n: u32) -> bool {
    field!(ptr::kuser_shared_data(), KuserSharedData.shared_data_flags).read() >> n & 1 != 0
}

/// `BOOLEAN RtlIsMultiSessionSku(VOID)`: `DbgMultiSessionSku`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsMultiSessionSku() -> u8 {
    shared_flag(8).into()
}

/// `BOOLEAN RtlIsMultiUsersInSessionSku(VOID)`: `DbgMultiUsersInSessionSku`.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsMultiUsersInSessionSku() -> u8 {
    shared_flag(9).into()
}

/// `NTSTATUS RtlQueryElevationFlags(PRTL_ELEVATION_FLAGS Flags)`: elevation (1),
/// virtualization (2) and installer detection (4) are the shared data's bits 1
/// to 3 (phnt has both; that one is read from the other is inferred), which
/// minwine leaves clear (D604).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryElevationFlags(flags: Ptr) -> u32 {
    let bits = (1..=3).filter(|&n| shared_flag(n)).fold(0, |bits, n| bits | 1 << (n - 1));
    write_u32(wide(flags), bits);
    0
}

// ------------------------------------------------------------ the device

/// `VOID RtlGetDeviceFamilyInfoEnum(ULONGLONG *pullUAPInfo, DWORD
/// *pulDeviceFamily, DWORD *pulDeviceForm)`: the system's version, a desktop,
/// of no known form.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetDeviceFamilyInfoEnum(version: Ptr, family: Ptr, form: Ptr) {
    /// `DEVICEFAMILYINFOENUM_DESKTOP`.
    const DESKTOP: u32 = 3;
    /// `DEVICEFAMILYDEVICEFORM_UNKNOWN`.
    const UNKNOWN: u32 = 0;
    if version != 0 {
        // Major, minor, build and revision, 16 bits each, as WinRT's
        // `DeviceFamilyVersion` packs them (inferred).
        let v = process::VERSION;
        write_u64(wide(version), u64::from(v.major) << 48 | u64::from(v.minor) << 32 | u64::from(v.build) << 16);
    }
    if family != 0 {
        write_u32(wide(family), DESKTOP);
    }
    if form != 0 {
        write_u32(wide(form), UNKNOWN);
    }
}

/// `DWORD RtlConvertDeviceFamilyInfoToString(PDWORD pulDeviceFamilyBufferSize,
/// PDWORD pulDeviceFormBufferSize, PWSTR DeviceFamily, PWSTR DeviceForm)`: both
/// sizes come back; both texts only when both fit.
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertDeviceFamilyInfoToString(
    family_size: Ptr,
    form_size: Ptr,
    family: Ptr,
    form: Ptr,
) -> u32 {
    let texts = [(family_size, family, "Windows.Desktop"), (form_size, form, "Unknown")];
    let mut fit = true;
    for (size, _, text) in texts {
        let (size, need) = (GuestPtr::<u32>::new(wide(size)), 2 * (text.len() as u32 + 1));
        fit &= size.read() >= need;
        size.write(need);
    }
    if !fit {
        return NtStatus::BUFFER_TOO_SMALL.to_raw();
    }
    for (_, out, text) in texts {
        for (i, c) in text.encode_utf16().chain([0]).enumerate() {
            GuestPtr::<u16>::new(wide(out)).add(i).write(c);
        }
    }
    0
}

/// `NTSTATUS RtlRaiseCustomSystemEventTrigger(PCUSTOM_SYSTEM_EVENT_TRIGGER_CONFIG
/// TriggerConfig)`: there is no system event broker, so "no subscribers are
/// present" (Learn's words for the status).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseCustomSystemEventTrigger(config: Ptr) -> u32 {
    if config == 0 { NtStatus::INVALID_PARAMETER.to_raw() } else { NtStatus::INSTANCE_NOT_AVAILABLE.to_raw() }
}

// ------------------------------------------------------------ the session

/// `ULONG RtlGetActiveConsoleId(VOID)`: the one session there is.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetActiveConsoleId() -> u32 {
    SESSION_ID
}

/// `ULONG RtlGetCurrentServiceSessionId(VOID)`: 0, "if none is assigned"
/// (phnt): the process is in no container.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetCurrentServiceSessionId() -> u32 {
    0
}

/// `LONGLONG RtlGetConsoleSessionForegroundProcessId(VOID)`: 0, for nobody
/// tells ntdll which process has the foreground window.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetConsoleSessionForegroundProcessId() -> u64 {
    0
}

/// `NTSTATUS RtlGetSessionProperties(ULONG SessionId, PRTL_SESSION_PROPERTIES
/// SessionProperties)`: whether it is the caller's session.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSessionProperties(session: u32, properties: Ptr) -> u32 {
    write_u32(wide(properties), (session == SESSION_ID).into());
    0
}

// ------------------------------------------------------------ this process and thread

/// `BOOLEAN RtlIsCurrentProcess(HANDLE ProcessHandle)`: by the process id, so a
/// handle without a query right is told apart as another's.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCurrentProcess(process: SPtr) -> u8 {
    if wide_s(process) == Handle::CURRENT_PROCESS.0 {
        return 1;
    }
    let mut info = ProcessBasicInformation::default();
    let (out, size) = (narrow(addr_of(&mut info)), size_of_val(&info) as u32);
    let s = stubs::NtQueryInformationProcess(process, nt_types::memory::PROCESS_BASIC_INFORMATION, out, size, 0);
    let own = field!(ptr::this_teb(), Teb.client_id).read();
    (s == 0 && info.unique_process_id == own.unique_process).into()
}

/// `BOOLEAN RtlIsCurrentThread(HANDLE ThreadHandle)`, by the thread id.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCurrentThread(thread: SPtr) -> u8 {
    if wide_s(thread) == Handle::CURRENT_THREAD.0 {
        return 1;
    }
    let mut info = ThreadBasicInformation::default();
    let (out, size) = (narrow(addr_of(&mut info)), size_of_val(&info) as u32);
    let s = stubs::NtQueryInformationThread(thread, nt_types::sync::thread::BASIC_INFORMATION, out, size, 0);
    let own = field!(ptr::this_teb(), Teb.client_id).read();
    let its = info.client_id;
    (s == 0 && (its.unique_process, its.unique_thread) == (own.unique_process, own.unique_thread)).into()
}

/// Write `value` to `out` if `process` is the caller's; an `HRESULT_FROM_NT`
/// of the failed query otherwise.
fn remote(process: SPtr, out: Ptr, value: impl FnOnce() -> u64) -> u32 {
    /// `FACILITY_NT_BIT`.
    const NT: u32 = 0x1000_0000;
    let failure = |s: NtStatus| s.to_raw() | NT;
    if out == 0 {
        return failure(NtStatus::INVALID_PARAMETER);
    }
    // Another process does not give its cookie here.
    if RtlIsCurrentProcess(process) == 0 {
        let mut cookie = 0u32;
        let class = nt_types::memory::PROCESS_COOKIE;
        let s = NtStatus(stubs::NtQueryInformationProcess(process, class, narrow(addr_of(&mut cookie)), 4, 0));
        return failure(if s.is_error() { s } else { NtStatus::NOT_SUPPORTED });
    }
    write_ptr(wide(out), value());
    0
}

/// `HRESULT RtlEncodeRemotePointer(HANDLE ProcessHandle, PVOID Pointer, PVOID
/// *EncodedPointer)`: `RtlEncodePointer` with the process's cookie.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEncodeRemotePointer(process: SPtr, pointer: Ptr, out: Ptr) -> u32 {
    remote(process, out, || RtlEncodePointer(pointer))
}

/// `HRESULT RtlDecodeRemotePointer(HANDLE ProcessHandle, PVOID Pointer, PVOID
/// *DecodedPointer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecodeRemotePointer(process: SPtr, pointer: Ptr, out: Ptr) -> u32 {
    remote(process, out, || RtlDecodePointer(pointer))
}

/// `BOOLEAN RtlValidProcessProtection(PS_PROTECTION ProcessProtection)`: the
/// bytes phnt lists.
#[unsafe(no_mangle)]
pub extern "system" fn RtlValidProcessProtection(protection: u8) -> u8 {
    const VALID: [u8; 12] = [0, 8, 18, 33, 49, 65, 81, 82, 97, 98, 114, 129];
    VALID.contains(&protection).into()
}

/// `ULONG RtlSetProxiedProcessId(ULONG ProxiedProcessId)`: the thread's, in its
/// TEB; the one before is returned.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetProxiedProcessId(id: u32) -> u32 {
    let kept = field!(ptr::this_teb(), Teb.proxied_process_id);
    let was = kept.read();
    kept.write(id);
    was
}

/// `PVOID RtlSetThreadSubProcessTag(PVOID SubProcessTag)`: likewise.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadSubProcessTag(tag: Ptr) -> u64 {
    let kept = field!(ptr::this_teb(), Teb.sub_process_tag);
    let was = kept.read();
    kept.write(tag);
    wide(was)
}

/// `BreakOnTermination` of the process or the thread, read into `old` and set.
/// With `check` nothing is set unless the image asks for critical breaks
/// (`FLG_ENABLE_SYSTEM_CRIT_BREAKS`, inferred).
fn critical(on: u8, old: Ptr, check: u8, query: impl Fn(Ptr) -> u32, set: impl Fn(Ptr) -> u32) -> u32 {
    const SYSTEM_CRIT_BREAKS: u32 = 0x0010_0000;
    if check != 0 && process::RtlGetNtGlobalFlags() & SYSTEM_CRIT_BREAKS == 0 {
        return NtStatus::UNSUCCESSFUL.to_raw();
    }
    let mut value = 0u32;
    if old != 0 {
        write_u8(wide(old), 0);
        let s = query(narrow(addr_of(&mut value)));
        if NtStatus(s).is_error() {
            return s;
        }
        write_u8(wide(old), (value != 0).into());
    }
    value = u32::from(on != 0);
    set(narrow(addr_of(&mut value)))
}

/// `NTSTATUS __cdecl RtlSetProcessIsCritical(BOOLEAN NewValue, PBOOLEAN
/// OldValue, BOOLEAN CheckFlag)`: the NT layer makes no process critical, and
/// its status is the answer.
#[unsafe(no_mangle)]
pub extern "C" fn RtlSetProcessIsCritical(on: u8, old: Ptr, check: u8) -> u32 {
    const CLASS: u32 = nt_types::procinfo::PROCESS_BREAK_ON_TERMINATION;
    let own = narrow(Handle::CURRENT_PROCESS.0);
    critical(
        on,
        old,
        check,
        |v| stubs::NtQueryInformationProcess(own, CLASS, v, 4, 0),
        |v| stubs::NtSetInformationProcess(own, CLASS, v, 4),
    )
}

/// `NTSTATUS __cdecl RtlSetThreadIsCritical(BOOLEAN NewValue, PBOOLEAN
/// OldValue, BOOLEAN CheckFlag)`, likewise.
#[unsafe(no_mangle)]
pub extern "C" fn RtlSetThreadIsCritical(on: u8, old: Ptr, check: u8) -> u32 {
    /// `ThreadBreakOnTermination`.
    const CLASS: u32 = 18;
    let own = narrow(Handle::CURRENT_THREAD.0);
    critical(
        on,
        old,
        check,
        |v| stubs::NtQueryInformationThread(own, CLASS, v, 4, 0),
        |v| stubs::NtSetInformationThread(own, CLASS, v, 4),
    )
}
