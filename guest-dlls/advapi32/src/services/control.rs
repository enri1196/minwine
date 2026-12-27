//! Status and control, a service's own side, and the database lock.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::field;
use guest_common::handles::HandleTable;
use nt_types::Ptr;
use nt_types::abi::ServiceControlStatusReasonParams;
use rtl::scm;

use super::database::{self, Database};
use super::notify::event;
use super::{
    CANCELLED, FAILED_SERVICE_CONTROLLER_CONNECT, INVALID_LEVEL, INVALID_SERVICE_LOCK, SERVICE_ALREADY_RUNNING,
    SERVICE_DEPENDENCY_DELETED, SERVICE_DISABLED, SERVICE_NEVER_STARTED, SERVICE_NO_THREAD, SERVICE_NOT_IN_EXE,
    TIMEOUT, argument, within,
};
use crate::error::{Win32, done, fail};
use crate::handle::{Handle, ScHandle, ScLock, ServiceStatusHandle};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr, ServiceStatus, ServiceStatusProcess, ServiceTableEntry};
use crate::store::{Pack, Text};

/// The status of a service that is stopped, as every service is.
pub fn stopped(ty: u32) -> ServiceStatusProcess {
    /// `SERVICE_STOPPED`.
    const STOPPED: u32 = 1;
    let status = ServiceStatus { ty, state: STOPPED, exit_code: SERVICE_NEVER_STARTED.0, ..Default::default() };
    ServiceStatusProcess { status, ..Default::default() }
}

fn log(name: &[u16], what: &[u8]) {
    let mut line = [0u8; 80];
    let mut n = 0;
    for (o, &u) in line.iter_mut().zip(name) {
        *o = if (0x20..0x7F).contains(&u) { u as u8 } else { b'?' };
        n += 1;
    }
    guest_common::log::log(&[b"service ", &line[..n], b": ", what]);
}

/// The status of the service that `h` names.
fn status(h: ScHandle, access: u32) -> Result<ServiceStatusProcess, Win32> {
    database::type_of(&h.service(access)?).map(stopped)
}

/// `BOOL QueryServiceStatus(SC_HANDLE hService, LPSERVICE_STATUS
/// lpServiceStatus)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceStatus(h: ScHandle, out: GuestPtr<ServiceStatus>) -> u32 {
    done(status(h, scm::QUERY_STATUS).and_then(|s| {
        if out.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        out.write(s.status);
        Ok(())
    }))
}

/// `BOOL QueryServiceStatusEx(SC_HANDLE hService, SC_STATUS_TYPE InfoLevel,
/// LPBYTE lpBuffer, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceStatusEx(
    h: ScHandle,
    level: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    /// `SC_STATUS_PROCESS_INFO`.
    const PROCESS_INFO: u32 = 0;
    const SIZE: u32 = size_of::<ServiceStatusProcess>() as u32;
    done(within(size).and_then(|()| status(h, scm::QUERY_STATUS)).and_then(|s| {
        if level != PROCESS_INFO {
            return Err(INVALID_LEVEL);
        }
        if needed.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        needed.write(SIZE);
        if buf.is_null() || size < SIZE {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        buf.cast().write(s);
        Ok(())
    }))
}

/// `StartService`: the checks Learn's errors name, and then
/// `ERROR_SERVICE_NO_THREAD`: minwine has nothing that runs a service
/// (`limit services-start`). The refusal is logged.
fn start(h: ScHandle) -> Result<(), Win32> {
    let name = h.service(scm::START)?.name;
    let database = Database::lock()?;
    let (c, _) = database.held_config(&name, false)?;
    if c.start == scm::DISABLED {
        return Err(SERVICE_DISABLED);
    }
    let missing = |d: &[u16]| !d.starts_with(&[scm::GROUP]) && database.config(d).is_err();
    if scm::strings(&c.dependencies).any(missing) {
        return Err(SERVICE_DEPENDENCY_DELETED);
    }
    drop(database);
    log(&name, b"not started: minwine runs no services");
    Err(SERVICE_NO_THREAD)
}

/// `BOOL StartServiceW(SC_HANDLE hService, DWORD dwNumServiceArgs, LPCWSTR
/// *lpServiceArgVectors)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceW(service: ScHandle, _argc: u32, _argv: GuestPtr<GuestPtr<u16>>) -> u32 {
    done(start(service))
}

/// `BOOL StartServiceA(SC_HANDLE hService, DWORD dwNumServiceArgs, LPCSTR
/// *lpServiceArgVectors)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceA(service: ScHandle, _argc: u32, _argv: GuestPtr<GuestPtr<u8>>) -> u32 {
    done(start(service))
}

/// The status of a service that a control was sent to. The control's error
/// comes after it: Learn's for a service that is stopped.
fn control(h: ScHandle, code: u32) -> Result<ServiceStatusProcess, Win32> {
    /// `SERVICE_CONTROL_LOWRESOURCES`: a program may send it, unlike the other
    /// notifications, with the right to start the service (native runs
    /// 52144912557 and 52146788941, D1421).
    const LOW_RESOURCES: u32 = 0x60;
    /// `SERVICE_CONTROL_TRIGGEREVENT`: refused with every right (the same runs).
    const TRIGGER_EVENT: u32 = 0x20;
    let access = match code {
        LOW_RESOURCES => scm::START,
        TRIGGER_EVENT => return Err(Win32::ACCESS_DENIED),
        code => scm::control_access(code).map_err(Win32)?,
    };
    status(h, access)
}

const NOT_ACTIVE: Win32 = Win32(scm::ERROR_SERVICE_NOT_ACTIVE);

/// `BOOL ControlService(SC_HANDLE hService, DWORD dwControl,
/// LPSERVICE_STATUS lpServiceStatus)` (Learn): the status is filled in, and
/// the service is `ERROR_SERVICE_NOT_ACTIVE`.
#[unsafe(no_mangle)]
pub extern "system" fn ControlService(service: ScHandle, code: u32, out: GuestPtr<ServiceStatus>) -> u32 {
    done(control(service, code).and_then(|s| {
        if out.is_null() {
            return Err(Win32::INVALID_PARAMETER);
        }
        out.write(s.status);
        Err(NOT_ACTIVE)
    }))
}

fn control_ex(
    h: ScHandle,
    code: u32,
    level: u32,
    params: GuestPtr<ServiceControlStatusReasonParams>,
    ansi: bool,
) -> Result<(), Win32> {
    /// `SERVICE_CONTROL_STOP`, `SERVICE_CONTROL_STATUS_REASON_INFO`.
    const STOP: u32 = 1;
    const REASON_INFO: u32 = 1;
    /// Learn: a comment has at most 127 characters.
    const MAX_COMMENT: usize = 127;
    let s = control(h, code)?;
    if level != REASON_INFO {
        return Err(INVALID_LEVEL);
    }
    if params.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    if code == STOP {
        if !scm::valid_stop_reason(field!(params, ServiceControlStatusReasonParams.reason).read()) {
            return Err(Win32::INVALID_PARAMETER);
        }
        let comment = field!(params, ServiceControlStatusReasonParams.comment).read();
        argument(Text::of(ptr::field_at::<u8>(comment), ansi), MAX_COMMENT)?;
    }
    field!(params, ServiceControlStatusReasonParams.service_status).cast().write(s);
    Err(NOT_ACTIVE)
}

/// `BOOL ControlServiceExW(SC_HANDLE hService, DWORD dwControl, DWORD
/// dwInfoLevel, PVOID pControlParams)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn ControlServiceExW(
    service: ScHandle,
    code: u32,
    level: u32,
    params: GuestPtr<ServiceControlStatusReasonParams>,
) -> u32 {
    done(control_ex(service, code, level, params, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn ControlServiceExA(
    service: ScHandle,
    code: u32,
    level: u32,
    params: GuestPtr<ServiceControlStatusReasonParams>,
) -> u32 {
    done(control_ex(service, code, level, params, true))
}

// ---------------------------------------------------------------------------
// A service's own side: no process is a service's.

/// `BOOL StartServiceCtrlDispatcherW(const SERVICE_TABLE_ENTRYW
/// *lpServiceStartTable)` (Learn): `ERROR_FAILED_SERVICE_CONTROLLER_CONNECT`,
/// as for any program not started by the manager. A NULL table is an access
/// violation, and a first entry without a name is `ERROR_INVALID_PARAMETER`,
/// where Learn has `ERROR_INVALID_DATA`; its function is not looked at (native
/// run 52166444813, D1421). A process has one try, and these count too: later
/// calls are `ERROR_SERVICE_ALREADY_RUNNING`, with whatever table (native run
/// 52106714478, D1417), also while the first one still reads its table (native
/// run 52150693778, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceCtrlDispatcherW(table: GuestPtr<ServiceTableEntry>) -> u32 {
    static TRIED: AtomicBool = AtomicBool::new(false);
    if TRIED.swap(true, Ordering::Relaxed) {
        return fail(SERVICE_ALREADY_RUNNING);
    }
    let first = table.read();
    fail(if first.name == 0 { Win32::INVALID_PARAMETER } else { FAILED_SERVICE_CONTROLLER_CONNECT })
}

#[unsafe(no_mangle)]
pub extern "system" fn StartServiceCtrlDispatcherA(table: GuestPtr<ServiceTableEntry>) -> u32 {
    StartServiceCtrlDispatcherW(table)
}

/// The answer of the four functions that register a control handler:
/// `ERROR_SERVICE_NOT_IN_EXE` (Learn), as no `StartServiceCtrlDispatcher`
/// table names the service.
fn no_service_of_this_process() -> ServiceStatusHandle {
    fail(SERVICE_NOT_IN_EXE);
    ServiceStatusHandle::NULL
}

/// `SERVICE_STATUS_HANDLE RegisterServiceCtrlHandlerW(LPCWSTR
/// lpServiceName, LPHANDLER_FUNCTION lpHandlerProc)`.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerW(_name: GuestPtr<u16>, _handler: Ptr) -> ServiceStatusHandle {
    no_service_of_this_process()
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerA(_name: GuestPtr<u8>, _handler: Ptr) -> ServiceStatusHandle {
    no_service_of_this_process()
}

/// `SERVICE_STATUS_HANDLE RegisterServiceCtrlHandlerExW(LPCWSTR
/// lpServiceName, LPHANDLER_FUNCTION_EX lpHandlerProc, LPVOID lpContext)`.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerExW(
    _name: GuestPtr<u16>,
    _handler: Ptr, // raw-address: never called
    _context: Ptr, // raw-address: the program's own, not read
) -> ServiceStatusHandle {
    no_service_of_this_process()
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerExA(
    _name: GuestPtr<u8>,
    _handler: Ptr, // raw-address: never called
    _context: Ptr, // raw-address: the program's own, not read
) -> ServiceStatusHandle {
    no_service_of_this_process()
}

/// `BOOL SetServiceStatus(SERVICE_STATUS_HANDLE hServiceStatus,
/// LPSERVICE_STATUS lpServiceStatus)` (Learn): every handle is
/// `ERROR_INVALID_HANDLE`, which comes before a structure that is not valid
/// (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn SetServiceStatus(_handle: ServiceStatusHandle, _status: GuestPtr<ServiceStatus>) -> u32 {
    fail(Win32::INVALID_HANDLE)
}

/// `BOOL SetServiceBits(SERVICE_STATUS_HANDLE hServiceStatus, DWORD
/// dwServiceBits, BOOL bSetBitsOn, BOOL bUpdateImmediately)` (Learn): the bits
/// Microsoft keeps for itself are `ERROR_INVALID_DATA`, whatever the handle
/// (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn SetServiceBits(_handle: ServiceStatusHandle, bits: u32, _on: u32, _now: u32) -> u32 {
    const RESERVED: u32 = 0xC00F_3F7B;
    fail(if bits & RESERVED != 0 { Win32::INVALID_DATA } else { Win32::INVALID_HANDLE })
}

/// `BOOL QueryServiceDynamicInformation(SERVICE_STATUS_HANDLE
/// hServiceStatus, DWORD dwInfoLevel, PVOID *ppDynamicInfo)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceDynamicInformation(
    _handle: ServiceStatusHandle,
    _level: u32,
    _info: GuestPtr<GuestPtr<u8>>,
) -> u32 {
    fail(Win32::INVALID_HANDLE)
}

/// `BOOL WaitServiceState(SC_HANDLE hService, DWORD dwNotify, DWORD
/// dwTimeout, HANDLE hCancelEvent)`: wait until the service is in a state of
/// the mask. It is stopped and stays so; any other state ends with the timeout
/// or the event. `winsvc.h` declares a DWORD, but it is TRUE for the state and
/// FALSE for a bad handle, the timeout and the event (native run 52106714478,
/// D1417). No state at all is waited for too (native run 52144912557, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn WaitServiceState(h: ScHandle, mask: u32, timeout: u32, cancel: Handle) -> u32 {
    done((|| {
        h.service(scm::QUERY_STATUS)?;
        if mask & !(event::STATES | event::DELETE_PENDING) != 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        if mask & event::STOPPED != 0 {
            return Ok(());
        }
        if cancel.is_null() {
            k::Sleep(timeout);
            return Err(TIMEOUT);
        }
        Err(match k::WaitForSingleObject(cancel, timeout) {
            0 => CANCELLED,
            258 => TIMEOUT,
            _ => Win32::INVALID_HANDLE,
        })
    })())
}

// ---------------------------------------------------------------------------
// The database lock, which has had no effect since Windows Vista (Learn).

/// What `LockServiceDatabase` returns. Windows' lock is a handle too; a
/// program only gives it back.
struct Lock(#[expect(dead_code, reason = "gives the lock an address")] u8);

static LOCKS: HandleTable<Box<Lock, ProcessHeap>, 64, ScLock> = HandleTable::new();

fn lock(manager: ScHandle) -> Result<ScLock, Win32> {
    manager.manager(scm::MANAGER_LOCK)?;
    let lock = guest_common::try_box!(Lock(0), ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    LOCKS.insert(lock).map_err(|_| Win32::NOT_ENOUGH_MEMORY)
}

/// `SC_LOCK LockServiceDatabase(SC_HANDLE hSCManager)` (Learn): "returns a
/// lock but has no other effect".
#[unsafe(no_mangle)]
pub extern "system" fn LockServiceDatabase(manager: ScHandle) -> ScLock {
    lock(manager).unwrap_or_else(|e| {
        fail(e);
        ScLock::NULL
    })
}

/// `BOOL UnlockServiceDatabase(SC_LOCK ScLock)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn UnlockServiceDatabase(lock: ScLock) -> u32 {
    done(LOCKS.remove(lock).map(drop).ok_or(INVALID_SERVICE_LOCK))
}

fn lock_status(
    manager: ScHandle,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    ansi: bool,
) -> Result<(), Win32> {
    within(size)?;
    manager.manager(scm::MANAGER_QUERY_LOCK)?;
    if needed.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let mut p = Pack::new(ansi);
    p.u32(0).string(&[]).u32(0);
    p.answer(buf, size, needed)
}

/// `BOOL QueryServiceLockStatusW(SC_HANDLE hSCManager,
/// LPQUERY_SERVICE_LOCK_STATUSW lpLockStatus, DWORD cbBufSize, LPDWORD
/// pcbBytesNeeded)` (Learn): never locked, as a lock has no effect.
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceLockStatusW(
    manager: ScHandle,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(lock_status(manager, buf, size, needed, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceLockStatusA(
    manager: ScHandle,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(lock_status(manager, buf, size, needed, true))
}
