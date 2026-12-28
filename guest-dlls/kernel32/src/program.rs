//! kernel32's own functions about programs (D1305; native run 49606840429:
//! each is code there): what kind of program a file is, the old ways to start
//! one, and the recovery and secured-memory callbacks.

use nt_types::Ptr;
use nt_types::abi::{ProcessInformation, SecurityAttributes, StartupInfoW};
use nt_types::procinfo::LoadParms;
use rtl::exetype;

use crate::error::*;
use crate::handle::Handle;
use crate::imports;
use crate::owned::{File, GENERIC_READ, OPEN_EXISTING, SHARE_ALL};
use crate::procinfo::start;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::{self, Char, Text, copy_in};
use crate::touch;

const S_OK: u32 = 0;
const E_FAIL: u32 = 0x8000_4005;
const E_INVALIDARG: u32 = 0x8007_0057;

/// What kind of program the file at the path `name` is.
fn binary_type(name: GuestPtr<u16>) -> R<u32> {
    const BAD_EXE_FORMAT: Win32 = Win32(193);
    // The last four units tell a three-letter extension. They are read before the
    // file is open: the name may be bad.
    let mut end = [0; 4];
    if let Some(from) = u16::length(name).checked_sub(end.len()) {
        GuestSlice::new(name.add(from), end.len()).read_into(&mut end);
    }
    let file = File::open(name, GENERIC_READ, SHARE_ALL, OPEN_EXISTING)?;
    let extension = if end[0] == u16::from(b'.') { &end[1..] } else { &[] };
    exetype::of(extension, |at, to| file.seek(at).and_then(|()| file.read(to)) == Ok(to.len())).ok_or(BAD_EXE_FORMAT)
}

/// `GetBinaryType`, in either character: `of` asks [`binary_type`] with the path
/// at `name`. The file is closed before the answer is written.
fn write_type<T: Char + PartialEq>(
    name: GuestPtr<T>,
    kind: GuestPtr<u32>,
    of: impl FnOnce(GuestPtr<T>) -> R<u32>,
) -> u32 {
    if name.is_null() || name.read() == T::default() {
        return boolean(Err(Win32::INVALID_NAME));
    }
    let before = last();
    boolean(of(name).map(|found| {
        kind.write(found);
        imports::SetLastError(before);
    }))
}

/// `BOOL GetBinaryTypeW(LPCWSTR lpApplicationName, LPDWORD lpBinaryType)`:
/// from the file's headers; what is no program, a DLL among them, is
/// `ERROR_BAD_EXE_FORMAT`, and no name `ERROR_INVALID_NAME`. A success leaves
/// the last error (D1416).
#[unsafe(no_mangle)]
pub extern "system" fn GetBinaryTypeW(name: GuestPtr<u16>, kind: GuestPtr<u32>) -> u32 {
    write_type(name, kind, binary_type)
}

/// `BOOL GetBinaryTypeA(LPCSTR lpApplicationName, LPDWORD lpBinaryType)`
#[unsafe(no_mangle)]
pub extern "system" fn GetBinaryTypeA(name: GuestPtr<u8>, kind: GuestPtr<u32>) -> u32 {
    write_type(name, kind, |name| binary_type(Text::new(name)?.ptr()))
}

/// `GetBinaryType`: `GetBinaryTypeA`'s older name.
#[unsafe(no_mangle)]
pub extern "system" fn GetBinaryType(name: GuestPtr<u8>, kind: GuestPtr<u32>) -> u32 {
    GetBinaryTypeA(name, kind)
}

/// `DWORD LoadModule(LPCSTR lpModuleName, LPVOID lpParameterBlock)`: start the
/// program `lpModuleName`, looked for as `SearchPath` does, with the command
/// line, environment and show state of a `LOADPARMS32`. The results are
/// `WinExec`'s: more than 31, or the error. The new program's command line is
/// the name as given, a space and the block's text, and a NULL `lpCmdShow` is
/// `SW_SHOWNORMAL` (both inferred).
#[unsafe(no_mangle)]
pub extern "system" fn LoadModule(name: GuestPtr<u8>, block: GuestPtr<LoadParms>) -> u32 {
    const SW_SHOWNORMAL: u16 = 1;
    const LONGEST: usize = 1024;
    /// Less than 32, for no memory or resources.
    const OUT_OF_MEMORY: u32 = 0;
    let p = block.read();
    let environment = GuestPtr::<u8>::new(nt_types::wide(p.environment));
    let text = GuestPtr::<u8>::new(nt_types::wide(p.command_line));
    let show = GuestPtr::<u16>::new(nt_types::wide(p.show));
    let mut found = [0u8; LONGEST];
    let (at, null) = (ptr::start_of_mut(&mut found), GuestPtr::null());
    let n =
        imports::SearchPathA(null, name, ptr::start_of(c".exe".to_bytes_with_nul()), LONGEST as u32, at, null.cast());
    if n == 0 || n as usize >= LONGEST {
        return or(Err(Win32::FILE_NOT_FOUND), Win32::FILE_NOT_FOUND.0);
    }
    // The text's first byte is its length.
    let text = if text.is_null() { GuestSlice::new(text, 0) } else { GuestSlice::new(text.add(1), text.read().into()) };
    // Two WORDs: 2, and the show state.
    let show = if show.is_null() { SW_SHOWNORMAL } else { show.add(1).read() };
    touch!(name);
    text::touch_data(text);
    let line = || {
        let mut line = copy_in(GuestSlice::new(name, u8::length(name)), text.len() + 2)?;
        if !text.is_empty() {
            line.push(b' ');
            line.extend(text.iter());
        }
        line.push(0);
        Ok(line)
    };
    match line() {
        Ok(mut line) => start(at, ptr::start_of_mut(&mut line), environment, show),
        Err(e) => or(Err(e), OUT_OF_MEMORY),
    }
}

/// `BOOL CreateProcessInternalA(HANDLE hUserToken, LPCSTR lpApplicationName,
/// ..., PHANDLE hRestrictedUserToken)`: `CreateProcessA` without a token; with
/// one it is `ERROR_NOT_SUPPORTED`, as `CreateProcessInternalW`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateProcessInternalA(
    token: Handle,
    app: GuestPtr<u8>,
    command: GuestPtr<u8>,
    process: GuestPtr<SecurityAttributes>,
    thread: GuestPtr<SecurityAttributes>,
    inherit: u32,
    flags: u32,
    environment: GuestPtr<u8>,
    directory: GuestPtr<u8>,
    startup: GuestPtr<StartupInfoW>,
    out: GuestPtr<ProcessInformation>,
    new_token: GuestPtr<Handle>,
) -> u32 {
    if !token.is_null() || !new_token.is_null() {
        return boolean(Err(Win32::NOT_SUPPORTED));
    }
    imports::CreateProcessA(app, command, process, thread, inherit, flags, environment, directory, startup, out)
}

/// `APPLICATION_RECOVERY_CALLBACK`.
pub type Recovery = extern "system" fn(Ptr) -> u32;

/// `HRESULT RegisterApplicationRecoveryCallback(APPLICATION_RECOVERY_CALLBACK
/// pRecoveyCallback, PVOID pvParameter, DWORD dwPingInterval, DWORD dwFlags)`:
/// an interval of 0 is five seconds, more than five minutes `E_INVALIDARG`
/// (Learn), as is NULL for the callback (inferred). minwine has no error
/// reporting and never calls it (`limit wer-service`).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterApplicationRecoveryCallback(
    callback: FnPtr<Recovery>,
    parameter: Ptr, // raw-address: the program's own value, which its callback gets back
    ping: u32,
    flags: u32,
) -> u32 {
    /// `RECOVERY_DEFAULT_PING_INTERVAL` and `RECOVERY_MAX_PING_INTERVAL`.
    const DEFAULT: u32 = 5000;
    const MOST: u32 = 5 * 60 * 1000;
    if callback.is_null() || ping > MOST {
        return E_INVALIDARG;
    }
    let ping = if ping == 0 { DEFAULT } else { ping };
    imports::minwine_application_recovery(callback, nt_types::wide(parameter), ping, flags);
    S_OK
}

/// `HRESULT UnregisterApplicationRecoveryCallback(void)`: `S_OK`, registered or
/// not (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterApplicationRecoveryCallback() -> u32 {
    imports::minwine_application_recovery(FnPtr::null(), 0, 0, 0);
    S_OK
}

/// `HRESULT ApplicationRecoveryInProgress(PBOOL pbCancelled)`: `E_FAIL`
/// outside of the recovery callback (Learn), which minwine never calls.
#[unsafe(no_mangle)]
pub extern "system" fn ApplicationRecoveryInProgress(cancelled: GuestPtr<u32>) -> u32 {
    if cancelled.is_null() { E_INVALIDARG } else { E_FAIL }
}

/// `VOID ApplicationRecoveryFinished(BOOL bSuccess)`: ends a program in its
/// recovery callback; no program is in one here, and outside of it the call
/// does nothing (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ApplicationRecoveryFinished(_success: u32) {}

/// `PSECURE_MEMORY_CACHE_CALLBACK`.
pub type SecureMemoryCache = extern "system" fn(GuestPtr<u8>, usize) -> u8;

/// `BOOL AddSecureMemoryCacheCallback(PSECURE_MEMORY_CACHE_CALLBACK
/// pfnCallBack)`: ntdll's list (D1277). NULL is `ERROR_INVALID_PARAMETER`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn AddSecureMemoryCacheCallback(callback: FnPtr<SecureMemoryCache>) -> u32 {
    boolean(if callback.is_null() {
        Err(Win32::INVALID_PARAMETER)
    } else {
        check(imports::RtlRegisterSecureMemoryCacheCallback(callback))
    })
}

/// `BOOL RemoveSecureMemoryCacheCallback(PSECURE_MEMORY_CACHE_CALLBACK
/// pfnCallBack)`: one that is not registered is `ERROR_INVALID_PARAMETER`
/// (inferred; Learn names no error).
#[unsafe(no_mangle)]
pub extern "system" fn RemoveSecureMemoryCacheCallback(callback: FnPtr<SecureMemoryCache>) -> u32 {
    let removed = imports::RtlDeregisterSecureMemoryCacheCallback(callback) != 0;
    boolean(if removed { Ok(()) } else { Err(Win32::INVALID_PARAMETER) })
}
