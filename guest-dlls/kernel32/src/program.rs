//! kernel32's own functions about programs (D1305; native run 49606840429:
//! each is code there): what kind of program a file is, the old ways to start
//! one, and the recovery and secured-memory callbacks.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, addr_of, write_u32};
use nt_types::procinfo::LoadParms;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};
use rtl::exetype;

use crate::ERROR_INVALID_PARAMETER;
use crate::imports::{self, ProcessHeap};
use crate::nt::{err, fail};
use crate::procinfo::start;

const S_OK: u32 = 0;
const E_FAIL: u32 = 0x8000_4005;
const E_INVALIDARG: u32 = 0x8007_0057;

/// An open file, closed on drop.
struct File(u64);

impl Drop for File {
    fn drop(&mut self) {
        imports::CloseHandle(self.0);
    }
}

impl File {
    /// `to.len()` bytes at `at`: false when the file ends before.
    fn read(&self, at: u64, to: &mut [u8]) -> bool {
        const FILE_BEGIN: u32 = 0;
        let (n, mut done) = (to.len() as u32, 0u32);
        imports::SetFilePointerEx(self.0, at as i64, 0, FILE_BEGIN) != 0
            && imports::ReadFile(self.0, to.as_mut_ptr() as u64, n, addr_of(&mut done), 0) != 0
            && done == n
    }
}

/// `BOOL GetBinaryTypeW(LPCWSTR lpApplicationName, LPDWORD lpBinaryType)`:
/// from the file's headers; what is no program, a DLL among them, is
/// `ERROR_BAD_EXE_FORMAT`, and no name `ERROR_INVALID_NAME`. A success leaves
/// the last error (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn GetBinaryTypeW(name: Ptr, kind: Ptr) -> u32 {
    const GENERIC_READ: u32 = 0x8000_0000;
    const SHARE_ALL: u32 = 7;
    const OPEN_EXISTING: u32 = 3;
    const ERROR_BAD_EXE_FORMAT: u32 = 193;
    let name = wide(name);
    if name == 0 || GuestPtr::<u16>::new(name).read() == 0 {
        return fail(err::INVALID_NAME);
    }
    let before = imports::GetLastError();
    let file = imports::CreateFileW(name, GENERIC_READ, SHARE_ALL, 0, OPEN_EXISTING, 0, 0);
    if file == u64::MAX {
        return 0;
    }
    let file = File(file);
    let units = ptr::GuestSlice::new(GuestPtr::<u16>::new(name), ptr::wcslen(name));
    // The last four units tell a three-letter extension.
    let mut end = [0u16; 4];
    let after = if units.len() < 4 { 4 } else { units.len() - 4 };
    for (to, i) in end.iter_mut().zip(after..units.len()) {
        *to = units.get(i);
    }
    let extension = if end[0] == u16::from(b'.') { &end[1..] } else { &[] };
    match exetype::of(extension, |at, to| file.read(at, to)) {
        Some(found) => {
            write_u32(wide(kind), found);
            imports::SetLastError(before);
            1
        }
        None => fail(ERROR_BAD_EXE_FORMAT),
    }
}

/// `BOOL GetBinaryTypeA(LPCSTR lpApplicationName, LPDWORD lpBinaryType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetBinaryTypeA(name: Ptr, kind: Ptr) -> u32 {
    crate::with_wide(wide(name), |w| GetBinaryTypeW(narrow(w), kind).into()) as u32
}

/// `GetBinaryType`: `GetBinaryTypeA`'s older name.
#[unsafe(no_mangle)]
pub extern "system" fn GetBinaryType(name: Ptr, kind: Ptr) -> u32 {
    GetBinaryTypeA(name, kind)
}

/// `DWORD LoadModule(LPCSTR lpModuleName, LPVOID lpParameterBlock)`: start the
/// program `lpModuleName`, looked for as `SearchPath` does, with the command
/// line, environment and show state of a `LOADPARMS32`. The results are
/// `WinExec`'s: more than 31, or the error. The new program's command line is
/// the name as given, a space and the block's text, and a NULL `lpCmdShow` is
/// `SW_SHOWNORMAL` (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LoadModule(name: Ptr, block: Ptr) -> u32 {
    const SW_SHOWNORMAL: u16 = 1;
    const LONGEST: u32 = 1024;
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    /// Less than 32, for no memory or resources.
    const OUT_OF_MEMORY: u32 = 0;
    let name = wide(name);
    let p = GuestPtr::<LoadParms>::new(wide(block)).read();
    let (environment, text, show) = (wide(p.environment), wide(p.command_line), wide(p.show));
    let mut found = [0u8; LONGEST as usize];
    let n = imports::SearchPathA(0, name, c".exe".as_ptr() as u64, LONGEST, addr_of(&mut found), 0);
    if n == 0 || n >= LONGEST {
        return fail(ERROR_FILE_NOT_FOUND) + ERROR_FILE_NOT_FOUND;
    }
    // The text's first byte is its length.
    let text = if text == 0 { (0, 0) } else { (text + 1, usize::from(ptr::read_u8(text))) };
    let mut line: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let name = ptr::GuestSlice::new(GuestPtr::<u8>::new(name), ptr::strlen(name));
    if line.try_reserve_exact(name.len() + text.1 + 2).is_err() {
        return fail(err::NOT_ENOUGH_MEMORY) + OUT_OF_MEMORY;
    }
    line.extend(name.iter());
    if text.1 != 0 {
        line.push(b' ');
        line.extend(ptr::GuestSlice::new(GuestPtr::<u8>::new(text.0), text.1).iter());
    }
    line.push(0);
    // Two WORDs: 2, and the show state.
    let show = if show == 0 { SW_SHOWNORMAL } else { ptr::GuestSlice::new(GuestPtr::<u16>::new(show), 2).get(1) };
    start(addr_of(&mut found), line.as_mut_ptr() as u64, environment, show)
}

/// `BOOL CreateProcessInternalA(HANDLE hUserToken, LPCSTR lpApplicationName,
/// ..., PHANDLE hRestrictedUserToken)`: `CreateProcessA` without a token; with
/// one it is `ERROR_NOT_SUPPORTED`, as `CreateProcessInternalW`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessInternalA(
    token: SPtr,
    app: Ptr,
    command: Ptr,
    process: Ptr,
    thread: Ptr,
    inherit: u32,
    flags: u32,
    environment: Ptr,
    directory: Ptr,
    startup: Ptr,
    out: Ptr,
    new_token: Ptr,
) -> u32 {
    const ERROR_NOT_SUPPORTED: u32 = 50;
    if wide_s(token) != 0 || new_token != 0 {
        return fail(ERROR_NOT_SUPPORTED);
    }
    imports::CreateProcessA(
        wide(app),
        wide(command),
        wide(process),
        wide(thread),
        inherit,
        flags,
        wide(environment),
        wide(directory),
        wide(startup),
        wide(out),
    )
}

/// `HRESULT RegisterApplicationRecoveryCallback(APPLICATION_RECOVERY_CALLBACK
/// pRecoveyCallback, PVOID pvParameter, DWORD dwPingInterval, DWORD dwFlags)`:
/// an interval of 0 is five seconds, more than five minutes `E_INVALIDARG`
/// (Learn), as is NULL for the callback (inferred). minwine has no error
/// reporting and never calls it (`limit wer-service`).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterApplicationRecoveryCallback(
    callback: Ptr,
    parameter: Ptr,
    ping: u32,
    flags: u32,
) -> u32 {
    /// `RECOVERY_DEFAULT_PING_INTERVAL` and `RECOVERY_MAX_PING_INTERVAL`.
    const DEFAULT: u32 = 5000;
    const MOST: u32 = 5 * 60 * 1000;
    if callback == 0 || ping > MOST {
        return E_INVALIDARG;
    }
    imports::minwine_application_recovery(
        wide(callback),
        wide(parameter),
        if ping == 0 { DEFAULT } else { ping },
        flags,
    );
    S_OK
}

/// `HRESULT UnregisterApplicationRecoveryCallback(void)`: `S_OK`, registered or
/// not (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterApplicationRecoveryCallback() -> u32 {
    imports::minwine_application_recovery(0, 0, 0, 0);
    S_OK
}

/// `HRESULT ApplicationRecoveryInProgress(PBOOL pbCancelled)`: `E_FAIL`
/// outside of the recovery callback (Learn), which minwine never calls.
#[unsafe(no_mangle)]
pub extern "system" fn ApplicationRecoveryInProgress(cancelled: Ptr) -> u32 {
    if cancelled == 0 { E_INVALIDARG } else { E_FAIL }
}

/// `VOID ApplicationRecoveryFinished(BOOL bSuccess)`: ends a program in its
/// recovery callback; no program is in one here, and outside of it the call
/// does nothing (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ApplicationRecoveryFinished(_success: u32) {}

/// `BOOL AddSecureMemoryCacheCallback(PSECURE_MEMORY_CACHE_CALLBACK
/// pfnCallBack)`: ntdll's list (D1277). NULL is `ERROR_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn AddSecureMemoryCacheCallback(callback: Ptr) -> u32 {
    if callback == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let s = imports::RtlRegisterSecureMemoryCacheCallback(wide(callback));
    if NtStatus(s).is_success() { 1 } else { fail(imports::RtlNtStatusToDosError(s)) }
}

/// `BOOL RemoveSecureMemoryCacheCallback(PSECURE_MEMORY_CACHE_CALLBACK
/// pfnCallBack)`: one that is not registered is `ERROR_INVALID_PARAMETER`
/// (inferred; Learn names no error).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveSecureMemoryCacheCallback(callback: Ptr) -> u32 {
    if imports::RtlDeregisterSecureMemoryCacheCallback(wide(callback)) != 0 { 1 } else { fail(ERROR_INVALID_PARAMETER) }
}
