//! Failed assertions and loads, silent exits, a token's object directory, and
//! the calls this system can only refuse (D1167).

use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};

use guest_common::log::log;
use nt_types::abi::{BuffPtr, ExceptionRecord, UnicodeString};
use nt_types::sync::SESSION_OBJECTS;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide};

use crate::path::scratch;
use crate::ptr::{self, GuestPtr, addr_of};
use crate::strings::RtlCreateUnicodeString;
use crate::stubs;

/// `VOID RtlAssert(PVOID VoidFailedAssertion, PVOID VoidFileName, ULONG
/// LineNumber, PSTR MutableMessage)`: the text goes to minwine's log, and then
/// the prompt a debugger would answer is a breakpoint, which ends a program
/// that does not handle it. The prompt is known from ReactOS's
/// `sdk/lib/rtl/assert.c`; that nobody answering it is an unhandled breakpoint
/// is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAssert(assertion: Ptr, file: Ptr, line: u32, message: Ptr) {
    let text = |at: Ptr| if at == 0 { &[][..] } else { ptr::bytes(wide(at), ptr::strlen(wide(at)) as usize) };
    let mut digits = [0u8; 10];
    let mut left = line;
    let mut n = digits.len();
    loop {
        n -= 1;
        digits[n] = b'0' + (left % 10) as u8;
        left /= 10;
        if left == 0 {
            break;
        }
    }
    log(&[
        b"Assertion failed: ",
        text(message),
        text(assertion),
        b"; source file: ",
        text(file),
        b", line ",
        &digits[n..],
    ]);
    let mut record =
        ExceptionRecord { exception_code: NtStatus::BREAKPOINT.to_raw(), number_parameters: 1, ..Default::default() };
    crate::except::RtlRaiseException(addr_of(&mut record));
}

/// `LDR_FAILURE_DATA` (phnt).
#[repr(C)]
struct Failure {
    status: AtomicU32,
    dll_name: [AtomicU16; 32],
    additional_info: [AtomicU16; 32],
}

static FAILURE: Failure = Failure {
    status: AtomicU32::new(0),
    dll_name: [const { AtomicU16::new(0) }; 32],
    additional_info: [const { AtomicU16::new(0) }; 32],
};

/// Note that loading the DLL named by the `UNICODE_STRING` at `name` ended
/// with `status`.
pub(crate) fn note_failure(status: u32, name: u64) {
    if name == 0 {
        return;
    }
    let name = GuestPtr::<UnicodeString>::new(name).read();
    let units = GuestPtr::<u16>::new(name.buffer.addr());
    FAILURE.status.store(status, Ordering::Relaxed);
    let last = FAILURE.dll_name.len() - 1;
    for (i, to) in FAILURE.dll_name.iter().enumerate() {
        let unit = if i < last && i < usize::from(name.length) / 2 { units.add(i).read() } else { 0 };
        to.store(unit, Ordering::Relaxed);
    }
}

/// `PLDR_FAILURE_DATA LdrGetFailureData(VOID)`: the last DLL `LdrLoadDll`
/// could not load, all zero before (inferred: phnt says "failure data from the
/// loader"). `AdditionalInfo` stays empty.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetFailureData() -> u64 {
    core::ptr::from_ref(&FAILURE) as u64
}

/// `NTSTATUS RtlReportSilentProcessExit(HANDLE ProcessHandle, NTSTATUS
/// ExitStatus)`: only a program whose `GlobalFlag` option has
/// `FLG_MONITOR_SILENT_PROCESS_EXIT` is watched (Learn, "Monitoring Silent
/// Process Exit"), so for any other there is nothing to report. There is no
/// monitor here to report to.
#[unsafe(no_mangle)]
pub extern "system" fn RtlReportSilentProcessExit(process: Ptr, _status: u32) -> u32 {
    const MONITOR_SILENT_PROCESS_EXIT: u32 = 0x200;
    const REG_DWORD: u32 = 4;
    // A `UNICODE_STRING` and the longest path after it.
    let Some(mut image) = scratch(0x8000 + size_of::<UnicodeString>()) else { return NtStatus::NO_MEMORY.to_raw() };
    let at = image.as_mut_ptr() as u64;
    let s = stubs::NtQueryInformationProcess(
        process as SPtr,
        nt_types::memory::PROCESS_IMAGE_FILE_NAME_WIN32,
        narrow(at),
        2 * image.len() as u32,
        0,
    );
    if s != 0 {
        return s;
    }
    let mut option = b"GlobalFlag\0".map(u16::from);
    let mut flags = 0u32;
    let found = crate::regkeys::LdrQueryImageFileExecutionOptions(
        narrow(at),
        narrow(addr_of(&mut option)),
        REG_DWORD,
        narrow(addr_of(&mut flags)),
        4,
        0,
    );
    if found != 0 || flags & MONITOR_SILENT_PROCESS_EXIT == 0 {
        return NtStatus::SUCCESS.to_raw();
    }
    log(&[b"ntdll: RtlReportSilentProcessExit: there is no monitor to report the exit to"]);
    NtStatus::NOT_SUPPORTED.to_raw()
}

/// [`SESSION_OBJECTS`]' sibling.
const APP_CONTAINER_OBJECTS: &str = r"\Sessions\1\AppContainerNamedObjects\";

/// `NTSTATUS RtlGetTokenNamedObjectPath(HANDLE TokenHandle, PSID Sid,
/// PUNICODE_STRING ObjectPath)`: the directory of the token's session where
/// named objects are, or an app container's by its `Sid`, whose name below the
/// session is that of Learn's `GetAppContainerNamedObjectPath`. The rest of
/// the paths is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetTokenNamedObjectPath(token: Ptr, sid: Ptr, out: Ptr) -> u32 {
    // The token is only checked: every process is in the one session there is.
    const TOKEN_TYPE: u32 = 8;
    let (mut kind, mut returned) = (0u32, 0u32);
    let s = stubs::NtQueryInformationToken(
        token as SPtr,
        TOKEN_TYPE,
        narrow(addr_of(&mut kind)),
        4,
        narrow(addr_of(&mut returned)),
    );
    if s != 0 {
        return s;
    }
    // The longest SID's text has 184 units.
    let Some(mut path) = scratch(0x100) else { return NtStatus::NO_MEMORY.to_raw() };
    let mut n = 0;
    let mut put = |text: &str| {
        for u in text.encode_utf16() {
            path[n] = u;
            n += 1;
        }
    };
    if sid == 0 {
        put(SESSION_OBJECTS.trim_end_matches('\\'));
    } else {
        put(APP_CONTAINER_OBJECTS);
        let at = path[n..].as_mut_ptr() as u64;
        let mut text =
            UnicodeString { length: 0, maximum_length: 2 * (path.len() - n) as u16, buffer: BuffPtr::new(at) };
        let s = crate::sid::RtlConvertSidToUnicodeString(narrow(addr_of(&mut text)), sid, 0);
        if s != 0 {
            return s;
        }
    }
    if RtlCreateUnicodeString(out, narrow(path.as_ptr() as u64)) == 0 {
        return NtStatus::NO_MEMORY.to_raw();
    }
    NtStatus::SUCCESS.to_raw()
}

/// Refuse a call there is nothing behind, and say so once in the log.
macro_rules! refused {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) = $status:ident: $why:literal;)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($($arg: $ty),*) -> u32 {
            static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                log(&[concat!("ntdll: ", stringify!($name), " refused: ", $why).as_bytes()]);
            }
            NtStatus::$status.to_raw()
        }
    )*};
}

refused! {
    /// `NTSTATUS RtlSetImageMitigationPolicy(PCWSTR ImagePath,
    /// IMAGE_MITIGATION_POLICY Policy, ULONG Flags, PVOID Buffer, ULONG
    /// BufferSize)`
    RtlSetImageMitigationPolicy(_image: Ptr, _policy: u32, _flags: u32, _buffer: Ptr, _size: u32) = NOT_SUPPORTED:
        "no program is started with a mitigation policy";
    /// `NTSTATUS RtlQueryImageMitigationPolicy(PCWSTR ImagePath,
    /// IMAGE_MITIGATION_POLICY Policy, ULONG Flags, PVOID Buffer, ULONG
    /// BufferSize)`
    RtlQueryImageMitigationPolicy(_image: Ptr, _policy: u32, _flags: u32, _buffer: Ptr, _size: u32) = NOT_SUPPORTED:
        "no program is started with a mitigation policy";
    /// `NTSTATUS RtlLockCurrentThread(VOID)`
    RtlLockCurrentThread() = NOT_SUPPORTED: "what it locks is not documented";
    /// `NTSTATUS RtlUnlockCurrentThread(VOID)`
    RtlUnlockCurrentThread() = NOT_SUPPORTED: "what it unlocks is not documented";
    /// `NTSTATUS RtlDebugPrintTimes(VOID)`
    RtlDebugPrintTimes() = NOT_SUPPORTED: "no times are collected";
    /// `NTSTATUS RtlGetLocaleFileMappingAddress(PVOID *BaseAddress, PLCID
    /// DefaultLocaleId, PLARGE_INTEGER DefaultCasingTableSize)`
    RtlGetLocaleFileMappingAddress(_base: Ptr, _locale: Ptr, _size: Ptr) = NOT_SUPPORTED: "there is no locale.nls";
    /// `NTSTATUS LdrSetImplicitPathOptions(PVOID DllHandle, ULONG
    /// ImplicitPathOptions)`
    LdrSetImplicitPathOptions(_dll: Ptr, _options: u32) = NOT_SUPPORTED: "the options are not documented";
    /// `NTSTATUS LdrProcessInitializationComplete(VOID)`
    LdrProcessInitializationComplete() = NOT_SUPPORTED: "the loader waits for no such word";
    /// `NTSTATUS RtlComputeImportTableHash(HANDLE FileHandle, PUCHAR Hash,
    /// ULONG ImportTableHashRevision)`
    RtlComputeImportTableHash(_file: Ptr, _hash: Ptr, _revision: u32) = NOT_SUPPORTED: "the hash is not documented";
}

/// `BOOL LdrInitShimEngineDynamic(PVOID ImageBase, PVOID ShimData)`: FALSE when
/// the shim engine was not loaded (phnt), and there is none.
#[unsafe(no_mangle)]
pub extern "system" fn LdrInitShimEngineDynamic(_image: Ptr) -> u32 {
    0
}
