//! What a program asks about the system, its session and itself (D1277): the
//! edition and the device, the session's ids, whether a handle is the caller's
//! own process or thread, encoded pointers of a process, and what
//! `RtlSetProcessIsCritical` and the TEB's tags keep.

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::abi::{KuserSharedData, ProcessBasicInformation, Teb, ThreadBasicInformation};
use nt_types::sync::SESSION_ID;

use crate::process::{self, RtlDecodePointer, RtlEncodePointer, Word};
use crate::ptr::{self, GuestPtr};
use crate::stubs;

// ------------------------------------------------------------ the edition

/// `BOOLEAN RtlGetProductInfo(ULONG OSMajorVersion, ULONG OSMinorVersion, ULONG
/// SpMajorVersion, ULONG SpMinorVersion, PULONG ReturnedProductType)`: the
/// edition of the client. "The minimum value" of the version is 6 (Learn,
/// `GetProductInfo`): an older one has no product type.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetProductInfo(
    major: u32,
    _minor: u32,
    _sp_major: u32,
    _sp_minor: u32,
    out: GuestPtr<u32>,
) -> u8 {
    /// `PRODUCT_PROFESSIONAL`, the client's (`win32-product-info result=1
    /// error=0 type=0x30`, D604; Server 2025 answers 8).
    const PROFESSIONAL: u32 = 0x30;
    const UNDEFINED: u32 = 0;
    if out.is_null() {
        return 0;
    }
    let known = major >= 6;
    out.write(if known { PROFESSIONAL } else { UNDEFINED });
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
pub extern "system" fn RtlQueryElevationFlags(flags: GuestPtr<u32>) -> NtStatus {
    let bits = (1..=3).filter(|&n| shared_flag(n)).fold(0, |bits, n| bits | 1 << (n - 1));
    flags.write(bits);
    NtStatus::SUCCESS
}

// ------------------------------------------------------------ the device

/// `VOID RtlGetDeviceFamilyInfoEnum(ULONGLONG *pullUAPInfo, DWORD
/// *pulDeviceFamily, DWORD *pulDeviceForm)`: the system's version, a desktop,
/// of no known form.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetDeviceFamilyInfoEnum(version: GuestPtr<u64>, family: GuestPtr<u32>, form: GuestPtr<u32>) {
    /// `DEVICEFAMILYINFOENUM_DESKTOP`.
    const DESKTOP: u32 = 3;
    /// `DEVICEFAMILYDEVICEFORM_UNKNOWN`.
    const UNKNOWN: u32 = 0;
    if !version.is_null() {
        // Major, minor, build and revision, 16 bits each, as WinRT's
        // `DeviceFamilyVersion` packs them (inferred).
        let v = process::VERSION;
        version.write(u64::from(v.major) << 48 | u64::from(v.minor) << 32 | u64::from(v.build) << 16);
    }
    if !family.is_null() {
        family.write(DESKTOP);
    }
    if !form.is_null() {
        form.write(UNKNOWN);
    }
}

/// `DWORD RtlConvertDeviceFamilyInfoToString(PDWORD pulDeviceFamilyBufferSize,
/// PDWORD pulDeviceFormBufferSize, PWSTR DeviceFamily, PWSTR DeviceForm)`: both
/// sizes come back; both texts only when both fit. Both sizes are read before one is
/// written (native run A51).
#[unsafe(no_mangle)]
pub extern "system" fn RtlConvertDeviceFamilyInfoToString(
    family_size: GuestPtr<u32>,
    form_size: GuestPtr<u32>,
    family: GuestPtr<u16>,
    form: GuestPtr<u16>,
) -> NtStatus {
    const FAMILY: &str = "Windows.Desktop";
    const FORM: &str = "Unknown";
    let bytes = |text: &str| 2 * (text.len() as u32 + 1);
    let fit = [family_size.read() >= bytes(FAMILY), form_size.read() >= bytes(FORM)];
    family_size.write(bytes(FAMILY));
    form_size.write(bytes(FORM));
    if fit != [true; 2] {
        return NtStatus::BUFFER_TOO_SMALL;
    }
    for (out, text) in [(family, FAMILY), (form, FORM)] {
        for (i, c) in text.encode_utf16().chain([0]).enumerate() {
            out.add(i).write(c);
        }
    }
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlRaiseCustomSystemEventTrigger(PCUSTOM_SYSTEM_EVENT_TRIGGER_CONFIG
/// TriggerConfig)`: there is no system event broker, so "no subscribers are
/// present" (Learn's words for the status). A trigger without an id is wrong
/// (native run 52106714478, D1416).
#[unsafe(no_mangle)]
pub extern "system" fn RtlRaiseCustomSystemEventTrigger(config: GuestPtr<TriggerConfig>) -> NtStatus {
    if config.is_null() || field!(config, TriggerConfig.id).read().is_null() {
        NtStatus::INVALID_PARAMETER
    } else {
        NtStatus::INSTANCE_NOT_AVAILABLE
    }
}

/// `CUSTOM_SYSTEM_EVENT_TRIGGER_CONFIG` (`winnt.h`).
#[repr(C)]
pub struct TriggerConfig {
    size: u32,
    /// `PCWSTR TriggerId`.
    id: GuestPtr<u16>,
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
/// SessionProperties)`: 0, for the caller's session and for another (native
/// run 52106714478, D1416). NULL is refused (native run A51).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetSessionProperties(_session: u32, properties: GuestPtr<u32>) -> NtStatus {
    if properties.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    properties.write(0);
    NtStatus::SUCCESS
}

// ------------------------------------------------------------ this process and thread

/// `BOOLEAN RtlIsCurrentProcess(HANDLE ProcessHandle)`: by the process id, so a
/// handle without a query right is told apart as another's.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCurrentProcess(process: Handle) -> u8 {
    if process == Handle::CURRENT_PROCESS {
        return 1;
    }
    let mut info = ProcessBasicInformation::default();
    let (out, size) = (GuestPtr::of(&mut info).cast(), size_of_val(&info) as u32);
    let s = stubs::NtQueryInformationProcess(
        process,
        nt_types::memory::PROCESS_BASIC_INFORMATION,
        out,
        size,
        GuestPtr::null(),
    );
    let own = field!(ptr::this_teb(), Teb.client_id).read();
    (s == NtStatus::SUCCESS && info.unique_process_id == own.unique_process).into()
}

/// `BOOLEAN RtlIsCurrentThread(HANDLE ThreadHandle)`, by the thread id.
#[unsafe(no_mangle)]
pub extern "system" fn RtlIsCurrentThread(thread: Handle) -> u8 {
    if thread == Handle::CURRENT_THREAD {
        return 1;
    }
    let mut info = ThreadBasicInformation::default();
    let (out, size) = (GuestPtr::of(&mut info).cast(), size_of_val(&info) as u32);
    let s =
        stubs::NtQueryInformationThread(thread, nt_types::sync::thread::BASIC_INFORMATION, out, size, GuestPtr::null());
    let own = field!(ptr::this_teb(), Teb.client_id).read();
    let its = info.client_id;
    (s == NtStatus::SUCCESS && (its.unique_process, its.unique_thread) == (own.unique_process, own.unique_thread))
        .into()
}

/// Write `value` to `out` if `process` is the caller's and the handle may ask
/// for the cookie; an `HRESULT_FROM_NT` of the failed query otherwise. The place is
/// not looked at before (native run A51).
fn remote(process: Handle, out: GuestPtr<Word>, value: impl FnOnce() -> Word) -> u32 {
    /// `FACILITY_NT_BIT`.
    const NT: u32 = 0x1000_0000;
    let mut cookie = 0u32;
    let class = nt_types::memory::PROCESS_COOKIE;
    let s = stubs::NtQueryInformationProcess(process, class, GuestPtr::of(&mut cookie).cast(), 4, GuestPtr::null());
    if s.is_error() {
        return s.to_raw() | NT;
    }
    // Another process does not give its cookie here.
    if RtlIsCurrentProcess(process) == 0 {
        return NtStatus::NOT_SUPPORTED.to_raw() | NT;
    }
    out.write(value());
    0
}

/// `HRESULT RtlEncodeRemotePointer(HANDLE ProcessHandle, PVOID Pointer, PVOID
/// *EncodedPointer)`: `RtlEncodePointer` with the process's cookie. An encoded pointer
/// is a number.
#[unsafe(no_mangle)]
pub extern "system" fn RtlEncodeRemotePointer(process: Handle, pointer: Word, out: GuestPtr<Word>) -> u32 {
    remote(process, out, || nt_types::narrow(RtlEncodePointer(pointer)))
}

/// `HRESULT RtlDecodeRemotePointer(HANDLE ProcessHandle, PVOID Pointer, PVOID
/// *DecodedPointer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDecodeRemotePointer(process: Handle, pointer: Word, out: GuestPtr<Word>) -> u32 {
    remote(process, out, || nt_types::narrow(RtlDecodePointer(pointer)))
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

/// `PVOID RtlSetThreadSubProcessTag(PVOID SubProcessTag)`: likewise. A tag points to
/// nothing.
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetThreadSubProcessTag(tag: Word) -> Word {
    let kept = field!(ptr::this_teb(), Teb.sub_process_tag);
    let was = kept.read();
    kept.write(tag);
    was
}

/// Whether the process or the thread is critical: it is not, as `old` learns,
/// and it takes `SeDebugPrivilege` to change that, which the caller does not
/// have. With `check` the image must have asked for critical breaks first
/// (`FLG_ENABLE_SYSTEM_CRIT_BREAKS`, inferred).
fn critical(old: GuestPtr<u8>, check: u8) -> NtStatus {
    const SYSTEM_CRIT_BREAKS: u32 = 0x0010_0000;
    // Before anything is refused (native run A51).
    if !old.is_null() {
        old.write(0);
    }
    if check != 0 && process::RtlGetNtGlobalFlags() & SYSTEM_CRIT_BREAKS == 0 {
        return NtStatus::UNSUCCESSFUL;
    }
    NtStatus::PRIVILEGE_NOT_HELD
}

/// `NTSTATUS __cdecl RtlSetProcessIsCritical(BOOLEAN NewValue, PBOOLEAN
/// OldValue, BOOLEAN CheckFlag)`
#[unsafe(no_mangle)]
pub extern "C" fn RtlSetProcessIsCritical(_on: u8, old: GuestPtr<u8>, check: u8) -> NtStatus {
    critical(old, check)
}

/// `NTSTATUS __cdecl RtlSetThreadIsCritical(BOOLEAN NewValue, PBOOLEAN
/// OldValue, BOOLEAN CheckFlag)`
#[unsafe(no_mangle)]
pub extern "C" fn RtlSetThreadIsCritical(_on: u8, old: GuestPtr<u8>, check: u8) -> NtStatus {
    critical(old, check)
}
