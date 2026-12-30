//! Failed assertions and loads, silent exits, a token's object directory, and
//! the calls this system can only refuse (D1277).

use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};

use guest_common::handle::{HModule, Handle};
use guest_common::log::log;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, UnicodeString};
use nt_types::sync::SESSION_OBJECTS;

use crate::ptr::{self, GuestPtr};
use crate::secabi::Sid;
use crate::strings::RtlCreateUnicodeString;
use crate::{stubs, text};

/// `VOID RtlAssert(PVOID VoidFailedAssertion, PVOID VoidFileName, ULONG
/// LineNumber, PSTR MutableMessage)`: a line in minwine's log. The program
/// goes on: without a debugger Windows raises nothing (run 52106714478, D1416).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAssert(assertion: GuestPtr<u8>, file: GuestPtr<u8>, line: u32, message: GuestPtr<u8>) {
    let mut digits = [0u8; 16];
    let line = number(line.into(), 10, &mut digits);
    let (what, file, note) = (Note::copy(assertion), Note::copy(file), Note::copy(message));
    let (open, close): (&[u8], &[u8]) = if note.is_empty() { (b"", b"") } else { (b" (", b")") };
    log(&[b"RtlAssert at ", &file, b":", line, b": \"", &what, b"\" does not hold", open, &note, close]);
}

/// A text of the program for the log, copied: another thread may write it
/// meanwhile. What is past the room is left out.
struct Note {
    bytes: [u8; 512],
    n: usize,
}

impl Note {
    /// The bytes at `at` up to a NUL; none for NULL.
    fn copy(at: GuestPtr<u8>) -> Note {
        let mut note = Note { bytes: [0; 512], n: 0 };
        while !at.is_null() && note.n < note.bytes.len() {
            match at.add(note.n).read_once() {
                0 => break,
                b => note.bytes[note.n] = b,
            }
            note.n += 1;
        }
        note
    }
}

impl core::ops::Deref for Note {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[..self.n]
    }
}

/// `v` in base `base`, 10 or 16.
fn number(mut v: u64, base: u64, digits: &mut [u8; 16]) -> &[u8] {
    let mut n = digits.len();
    loop {
        n -= 1;
        digits[n] = b"0123456789abcdef"[(v % base) as usize];
        v /= base;
        if v == 0 || n == 0 {
            return &digits[n..];
        }
    }
}

/// `VOID RtlApplicationVerifierStop(ULONG_PTR Code, PSTR Message, ULONG_PTR
/// Param1, PSTR Description1, … ULONG_PTR Param4, PSTR Description4)`
/// (`winnt.h`): "reports an Application Verifier stop, breaking into the
/// debugger with the supplied diagnostic parameters" (phnt). The report is
/// lines of minwine's log; without a debugger there is no breakpoint (run
/// 52106714478, D1416).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn RtlApplicationVerifierStop(
    code: usize,
    message: GuestPtr<u8>,
    param1: usize,
    description1: GuestPtr<u8>,
    param2: usize,
    description2: GuestPtr<u8>,
    param3: usize,
    description3: GuestPtr<u8>,
    param4: usize,
    description4: GuestPtr<u8>,
) {
    let mut digits = [0u8; 16];
    log(&[b"RtlApplicationVerifierStop: stop 0x", number(code as u64, 16, &mut digits), b": ", &Note::copy(message)]);
    for (value, description) in
        [(param1, description1), (param2, description2), (param3, description3), (param4, description4)]
    {
        // One without a description is not there.
        if !description.is_null() {
            log(&[b"    0x", number(value as u64, 16, &mut digits), b": ", &Note::copy(description)]);
        }
    }
}

/// `RtlNtdllName`'s text.
static NTDLL_NAME: [u16; 10] = {
    let mut units = [0; 10];
    let name = b"ntdll.dll";
    let mut i = 0;
    while i < name.len() {
        units[i] = name[i] as u16;
        i += 1;
    }
    units
};

/// `PCWSTR RtlNtdllName`: a variable, not a function (phnt).
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static RtlNtdllName: &[u16; 10] = &NTDLL_NAME;

/// `OS_DEPLOYEMENT_STATE_VALUES RtlOsDeploymentState(DWORD Flags)`
/// (`winnt.h`): not a compact installation. That no flag changes the answer is
/// inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlOsDeploymentState(_flags: u32) -> u32 {
    const OS_DEPLOYMENT_STANDARD: u32 = 1;
    OS_DEPLOYMENT_STANDARD
}

/// `LDR_FAILURE_DATA` (phnt).
#[repr(C)]
pub struct Failure {
    status: AtomicU32,
    dll_name: [AtomicU16; 32],
    additional_info: [AtomicU16; 32],
}

static FAILURE: Failure = Failure {
    status: AtomicU32::new(0),
    dll_name: [const { AtomicU16::new(0) }; 32],
    additional_info: [const { AtomicU16::new(0) }; 32],
};

/// `PLDR_FAILURE_DATA LdrGetFailureData(VOID)`: "failure data from the loader"
/// (phnt). It is all zero, as on Windows after a `LoadLibrary` that found no
/// DLL (run 52106714478, D1416); that a failed start of the process fills it
/// is inferred, and no program runs then.
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetFailureData() -> &'static Failure {
    &FAILURE
}

/// `NTSTATUS RtlReportSilentProcessExit(HANDLE ProcessHandle, NTSTATUS
/// ExitStatus)`: only a program whose `GlobalFlag` option has
/// `FLG_MONITOR_SILENT_PROCESS_EXIT` is watched (Learn, "Monitoring Silent
/// Process Exit"), so for any other there is nothing to report. For a watched
/// one Windows succeeds too (run 52106714478, D1416); there is no monitor here
/// to report to, which the log says.
#[unsafe(no_mangle)]
pub extern "system" fn RtlReportSilentProcessExit(process: Handle, _status: NtStatus) -> NtStatus {
    const MONITOR_SILENT_PROCESS_EXIT: u32 = 0x200;
    const REG_DWORD: u32 = 4;
    // A `UNICODE_STRING` and the longest path after it.
    let mut image = match text::zeroed(0x8000 + size_of::<UnicodeString>()) {
        Ok(image) => image,
        Err(s) => return s,
    };
    let at = ptr::start_of_mut(&mut image);
    let s = stubs::NtQueryInformationProcess(
        process,
        nt_types::memory::PROCESS_IMAGE_FILE_NAME_WIN32,
        at.cast(),
        2 * image.len() as u32,
        GuestPtr::null(),
    );
    if s != NtStatus::SUCCESS {
        return s;
    }
    let option = b"GlobalFlag\0".map(u16::from);
    let mut flags = 0u32;
    let found = crate::regkeys::LdrQueryImageFileExecutionOptions(
        at.cast(),
        ptr::start_of(&option),
        REG_DWORD,
        GuestPtr::of(&mut flags).cast(),
        4,
        GuestPtr::null(),
    );
    if found != NtStatus::SUCCESS || flags & MONITOR_SILENT_PROCESS_EXIT == 0 {
        return NtStatus::SUCCESS;
    }
    log(&[b"ntdll: RtlReportSilentProcessExit: there is no monitor to report the exit to"]);
    NtStatus::SUCCESS
}

/// Is there a package's SID at `sid`? They are `S-1-15-2-` and seven more
/// numbers.
fn package_sid(sid: GuestPtr<Sid>) -> bool {
    const PACKAGE: [u8; 12] = [1, 8, 0, 0, 0, 0, 0, 15, 2, 0, 0, 0];
    // One with fewer numbers may end before the first.
    sid.cast::<[u8; 2]>().read() == PACKAGE[..2] && sid.cast::<[u8; 12]>().read() == PACKAGE
}

/// [`SESSION_OBJECTS`]' sibling.
const APP_CONTAINER_OBJECTS: &str = r"\Sessions\1\AppContainerNamedObjects\";

/// `NTSTATUS RtlGetTokenNamedObjectPath(HANDLE TokenHandle, PSID Sid,
/// PUNICODE_STRING ObjectPath)`: the directory of the token's session where
/// named objects are, or an app container's by its `Sid`, whose name below the
/// session is that of Learn's `GetAppContainerNamedObjectPath`. Windows takes
/// a SID that is no package's, and one of revision 0, but not for that
/// directory (run 52106714478, D1416): that it is the ordinary one is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetTokenNamedObjectPath(
    token: Handle,
    sid: GuestPtr<Sid>,
    out: GuestPtr<UnicodeString>,
) -> NtStatus {
    // The token is only checked: every process is in the one session there is.
    const TOKEN_TYPE: u32 = 8;
    let (mut kind, mut returned) = (0u32, 0u32);
    let s = stubs::NtQueryInformationToken(
        token,
        TOKEN_TYPE,
        GuestPtr::of(&mut kind).cast(),
        4,
        GuestPtr::of(&mut returned),
    );
    if s != NtStatus::SUCCESS {
        return s;
    }
    // The longest SID's text has 184 units.
    let mut path = [0u16; 0x100];
    let mut n = 0;
    let mut put = |text: &str| {
        for u in text.encode_utf16() {
            path[n] = u;
            n += 1;
        }
    };
    if sid.is_null() || !package_sid(sid) {
        put(SESSION_OBJECTS.trim_end_matches('\\'));
    } else {
        put(APP_CONTAINER_OBJECTS);
        let at = path[n..].as_mut_ptr() as u64;
        let mut text =
            UnicodeString { length: 0, maximum_length: 2 * (path.len() - n) as u16, buffer: BuffPtr::new(at) }; // raw-address: `BuffPtr` is made of a number
        let s = crate::sid::RtlConvertSidToUnicodeString(GuestPtr::of(&mut text), sid, 0);
        if s != NtStatus::SUCCESS {
            return s;
        }
    }
    if RtlCreateUnicodeString(out, ptr::start_of(&path)) == 0 {
        return NtStatus::NO_MEMORY;
    }
    NtStatus::SUCCESS
}

/// Refuse a call there is nothing behind, and say so once in the log.
macro_rules! refused {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) = $status:ident: $why:literal;)*) => {$(
        $(#[$doc])*
        #[unsafe(no_mangle)]
        pub extern "system" fn $name($($arg: $ty),*) -> NtStatus {
            static SAID: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                log(&[concat!("ntdll: ", stringify!($name), " refused: ", $why).as_bytes()]);
            }
            NtStatus::$status
        }
    )*};
}

refused! {
    /// `NTSTATUS RtlSetImageMitigationPolicy(PCWSTR ImagePath,
    /// IMAGE_MITIGATION_POLICY Policy, ULONG Flags, PVOID Buffer, ULONG
    /// BufferSize)`
    RtlSetImageMitigationPolicy(
        _image: GuestPtr<u16>, _policy: u32, _flags: u32, _buffer: GuestPtr<u8>, _size: u32) = NOT_SUPPORTED:
        "no program is started with a mitigation policy";
    /// `NTSTATUS RtlQueryImageMitigationPolicy(PCWSTR ImagePath,
    /// IMAGE_MITIGATION_POLICY Policy, ULONG Flags, PVOID Buffer, ULONG
    /// BufferSize)`
    RtlQueryImageMitigationPolicy(
        _image: GuestPtr<u16>, _policy: u32, _flags: u32, _buffer: GuestPtr<u8>, _size: u32) = NOT_SUPPORTED:
        "no program is started with a mitigation policy";
    /// `NTSTATUS RtlLockCurrentThread(VOID)`
    RtlLockCurrentThread() = NOT_SUPPORTED: "what it locks is not documented";
    /// `NTSTATUS RtlUnlockCurrentThread(VOID)`
    RtlUnlockCurrentThread() = NOT_SUPPORTED: "what it unlocks is not documented";
    /// `NTSTATUS RtlDebugPrintTimes(VOID)`
    RtlDebugPrintTimes() = NOT_SUPPORTED: "no times are collected";
    /// `NTSTATUS RtlGetLocaleFileMappingAddress(PVOID *BaseAddress, PLCID
    /// DefaultLocaleId, PLARGE_INTEGER DefaultCasingTableSize)`: phnt has a
    /// fourth argument, a pointer, and llvm-mingw's i686 library takes 12
    /// bytes as here (D1127).
    RtlGetLocaleFileMappingAddress(_base: GuestPtr<GuestPtr<u8>>, _locale: GuestPtr<u32>, _size: GuestPtr<i64>) = NOT_SUPPORTED:
        "there is no locale.nls";
    /// `NTSTATUS LdrSetImplicitPathOptions(PVOID DllHandle, ULONG
    /// ImplicitPathOptions)`
    LdrSetImplicitPathOptions(_dll: HModule, _options: u32) = NOT_SUPPORTED: "the options are not documented";
    /// `NTSTATUS LdrProcessInitializationComplete(VOID)`
    LdrProcessInitializationComplete() = NOT_SUPPORTED: "the loader waits for no such word";
    /// `NTSTATUS RtlComputeImportTableHash(HANDLE FileHandle, PUCHAR Hash,
    /// ULONG ImportTableHashRevision)`: 16 bytes, of revision 1 (phnt).
    RtlComputeImportTableHash(_file: Handle, _hash: GuestPtr<[u8; 16]>, _revision: u32) = NOT_SUPPORTED:
        "how the hash is computed is not documented";
}

/// `BOOL LdrInitShimEngineDynamic(PVOID ImageBase, PVOID ShimData)`: FALSE when
/// the shim engine was not loaded (phnt), and there is none. Two arguments on
/// Windows (run r1, D1400).
#[unsafe(no_mangle)]
pub extern "system" fn LdrInitShimEngineDynamic(_image: HModule, _data: GuestPtr<u8>) -> u32 {
    0
}
