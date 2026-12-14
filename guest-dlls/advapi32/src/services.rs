//! The service control manager's client functions (M11, D880), over an
//! empty service database: minwine has no service control manager and
//! installs no services (`limit services-none`, D880). The target program's
//! a third-party DLL asks whether its process runs as a service
//! (`StartServiceCtrlDispatcherW`) and GOG a third-party SDK looks its service up
//! (`OpenSCManagerA`, `OpenServiceA`). On Windows the functions are
//! sechost's, through advapi32; minwine has no sechost.dll, so advapi32
//! holds them.
//!
//! - The manager opens: a handle that `OpenService*` and
//!   `CloseServiceHandle` take.
//! - No service exists: `OpenService*` is `ERROR_SERVICE_DOES_NOT_EXIST`,
//!   so no service handle is ever handed out, and every function that
//!   takes one is `ERROR_INVALID_HANDLE` (Learn lists it for each).
//! - No process runs as a service: `StartServiceCtrlDispatcherW` is
//!   `ERROR_FAILED_SERVICE_CONTROLLER_CONNECT`, Learn's answer for a
//!   program run as a console application.
//!
//! `CreateService*`, `RegisterServiceCtrlHandler*` and `SetServiceStatus`
//! are not exported: a program that installs a service, or a service's own
//! entry, fails closed (D54).

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr};

use crate::Wide;
use crate::imports::{self as k, HeapBlock};

const FALSE: u32 = 0;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_NAME: u32 = 123;
const ERROR_SERVICE_DOES_NOT_EXIST: u32 = 1060;
const ERROR_FAILED_SERVICE_CONTROLLER_CONNECT: u32 = 1063;
const ERROR_DATABASE_DOES_NOT_EXIST: u32 = 1065;
/// `RPC_S_SERVER_UNAVAILABLE`: another computer's manager (inferred).
const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;
/// Learn: a service name is at most 256 characters.
const MAX_SERVICE_NAME: usize = 256;
/// Manager handles open at once (`limit services-handles`).
const MAX_MANAGERS: usize = 64;

/// The open manager handles: each a block holding the access asked for. A
/// handle is the block's address, as Windows' is an address in the process.
static MANAGERS: Table<HeapBlock, MAX_MANAGERS> = Table::new();

fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    FALSE
}

fn fail_null(e: u32) -> u64 {
    k::SetLastError(e);
    0
}

/// Is the database name at `p` NULL or `ServicesActive`
/// (`SERVICES_ACTIVE_DATABASE`), case ignored?
fn active_database(p: u64) -> bool {
    if p == 0 {
        return true;
    }
    let name = b"ServicesActive";
    let at = GuestPtr::<u16>::new(p);
    name.iter().enumerate().all(|(i, &b)| {
        let u = at.add(i).read();
        u < 0x80 && (u as u8).eq_ignore_ascii_case(&b)
    }) && at.add(name.len()).read() == 0
}

/// `SC_HANDLE OpenSCManagerW(LPCWSTR lpMachineName, LPCWSTR
/// lpDatabaseName, DWORD dwDesiredAccess)` (Learn): a handle to this
/// computer's manager. A database other than `ServicesActive` is
/// `ERROR_DATABASE_DOES_NOT_EXIST` (Learn); another computer is
/// `RPC_S_SERVER_UNAVAILABLE` (inferred). Every access is granted
/// (inferred: nothing the handle allows changes anything).
#[unsafe(no_mangle)]
pub extern "system" fn OpenSCManagerW(machine: u64, database: u64, access: u32) -> u64 {
    if !crate::local(machine) {
        return fail_null(RPC_S_SERVER_UNAVAILABLE);
    }
    if !active_database(database) {
        return fail_null(ERROR_DATABASE_DOES_NOT_EXIST);
    }
    let Some(block) = HeapBlock::new(8) else { return fail_null(ERROR_NOT_ENOUGH_MEMORY) };
    ptr::write_u32(block.addr(), access);
    match MANAGERS.insert(block) {
        Ok(h) => h,
        Err(_) => fail_null(ERROR_NOT_ENOUGH_MEMORY),
    }
}

/// `OpenSCManagerA`: the names in code page 1252 (D48).
#[unsafe(no_mangle)]
pub extern "system" fn OpenSCManagerA(machine: u64, database: u64, access: u32) -> u64 {
    let (Some(m), Some(d)) = (Wide::from_ansi(machine), Wide::from_ansi(database)) else {
        return fail_null(ERROR_NOT_ENOUGH_MEMORY);
    };
    OpenSCManagerW(m.ptr(), d.ptr(), access)
}

/// `SC_HANDLE OpenServiceW(SC_HANDLE hSCManager, LPCWSTR lpServiceName,
/// DWORD dwDesiredAccess)` (Learn): a handle that is not an open manager is
/// `ERROR_INVALID_HANDLE`; a NULL, empty or longer than 256-character name
/// `ERROR_INVALID_NAME` (inferred for NULL and empty); any other name
/// `ERROR_SERVICE_DOES_NOT_EXIST`, as the database is empty.
#[unsafe(no_mangle)]
pub extern "system" fn OpenServiceW(manager: u64, name: u64, _access: u32) -> u64 {
    if !MANAGERS.contains(manager) {
        return fail_null(ERROR_INVALID_HANDLE);
    }
    if name == 0 {
        return fail_null(ERROR_INVALID_NAME);
    }
    let at = GuestPtr::<u16>::new(name);
    let len = (0..=MAX_SERVICE_NAME).find(|&i| at.add(i).read() == 0);
    match len {
        Some(n) if n > 0 => fail_null(ERROR_SERVICE_DOES_NOT_EXIST),
        _ => fail_null(ERROR_INVALID_NAME),
    }
}

/// `OpenServiceA`: the name in code page 1252 (D48).
#[unsafe(no_mangle)]
pub extern "system" fn OpenServiceA(manager: u64, name: u64, access: u32) -> u64 {
    let Some(n) = Wide::from_ansi(name) else { return fail_null(ERROR_NOT_ENOUGH_MEMORY) };
    OpenServiceW(manager, n.ptr(), access)
}

/// `BOOL CloseServiceHandle(SC_HANDLE hSCObject)` (Learn): an open manager
/// handle closed; any other is `ERROR_INVALID_HANDLE`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseServiceHandle(h: u64) -> u32 {
    match MANAGERS.remove(h) {
        Some(_) => 1,
        None => fail(ERROR_INVALID_HANDLE),
    }
}

/// `BOOL StartServiceCtrlDispatcherW(const SERVICE_TABLE_ENTRYW
/// *lpServiceStartTable)` (Learn): `ERROR_FAILED_SERVICE_CONTROLLER_CONNECT`,
/// as for any program not started by the manager. A NULL table is
/// `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceCtrlDispatcherW(table: u64) -> u32 {
    if table == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    fail(ERROR_FAILED_SERVICE_CONTROLLER_CONNECT)
}

/// The answer of every function that takes a service handle: no service
/// handle exists, so the handle is `ERROR_INVALID_HANDLE` (a manager
/// handle, the wrong kind, included).
fn no_service() -> u32 {
    fail(ERROR_INVALID_HANDLE)
}

/// `BOOL QueryServiceStatus(SC_HANDLE hService, LPSERVICE_STATUS
/// lpServiceStatus)`.
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceStatus(_service: u64, _status: u64) -> u32 {
    no_service()
}

/// `BOOL StartServiceW(SC_HANDLE hService, DWORD dwNumServiceArgs, LPCWSTR
/// *lpServiceArgVectors)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceW(_service: u64, _argc: u32, _argv: u64) -> u32 {
    no_service()
}

/// `BOOL StartServiceA(SC_HANDLE hService, DWORD dwNumServiceArgs, LPCSTR
/// *lpServiceArgVectors)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceA(_service: u64, _argc: u32, _argv: u64) -> u32 {
    no_service()
}

/// `BOOL ControlService(SC_HANDLE hService, DWORD dwControl,
/// LPSERVICE_STATUS lpServiceStatus)`.
#[unsafe(no_mangle)]
pub extern "system" fn ControlService(_service: u64, _control: u32, _status: u64) -> u32 {
    no_service()
}

/// `BOOL QueryServiceConfigW(SC_HANDLE hService, LPQUERY_SERVICE_CONFIGW
/// lpServiceConfig, DWORD cbBufSize, LPDWORD pcbBytesNeeded)`.
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfigW(_service: u64, _config: u64, _size: u32, _needed: u64) -> u32 {
    no_service()
}

/// `BOOL QueryServiceConfig2W(SC_HANDLE hService, DWORD dwInfoLevel,
/// LPBYTE lpBuffer, DWORD cbBufSize, LPDWORD pcbBytesNeeded)`.
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfig2W(_service: u64, _level: u32, _buf: u64, _size: u32, _needed: u64) -> u32 {
    no_service()
}

/// `BOOL ChangeServiceConfigW(SC_HANDLE hService, DWORD dwServiceType,
/// DWORD dwStartType, DWORD dwErrorControl, LPCWSTR lpBinaryPathName,
/// LPCWSTR lpLoadOrderGroup, LPDWORD lpdwTagId, LPCWSTR lpDependencies,
/// LPCWSTR lpServiceStartName, LPCWSTR lpPassword, LPCWSTR lpDisplayName)`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ChangeServiceConfigW(
    _service: u64,
    _ty: u32,
    _start: u32,
    _error: u32,
    _path: u64,
    _group: u64,
    _tag: u64,
    _deps: u64,
    _account: u64,
    _password: u64,
    _display: u64,
) -> u32 {
    no_service()
}

/// `BOOL ChangeServiceConfig2W(SC_HANDLE hService, DWORD dwInfoLevel,
/// LPVOID lpInfo)`.
#[unsafe(no_mangle)]
pub extern "system" fn ChangeServiceConfig2W(_service: u64, _level: u32, _info: u64) -> u32 {
    no_service()
}

/// `BOOL DeleteService(SC_HANDLE hService)`.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteService(_service: u64) -> u32 {
    no_service()
}
