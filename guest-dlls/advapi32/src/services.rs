//! The service control manager's client functions (M11, D880, D1308, D1421).
//!
//! The database is the prefix's registry, one key a service under
//! `HKLM\SYSTEM\CurrentControlSet\Services` with the values Learn's
//! `CreateServiceW` lists, read and written by the functions themselves:
//! minwine has no manager process. A key without a valid `Type` is no
//! service. Every service is stopped, because nothing starts one:
//! `StartService` fails (`limit services-start`), automatic starts and
//! failure actions do not happen, and no process is a service's, so
//! `StartServiceCtrlDispatcher` answers as for a console program and no
//! status handle exists. On Windows the functions are sechost's, through
//! advapi32; minwine has no sechost.dll, so advapi32 holds them.
//!
//! Here are the handles; `database` reads and writes the registry, under the
//! lock of the stores; `config` makes, changes and deletes services, `list`
//! finds them, `control` has their status and what a service would call itself,
//! `security` their descriptors and `notify` the notifications.

use alloc::boxed::Box;
use core::ops::Deref;

use guest_common::handles::HandleTable;
use rtl::scm;

use crate::error::{RPC_S_SERVER_UNAVAILABLE, Win32, done, fail};
use crate::handle::{Id, ScHandle};
use crate::imports::ProcessHeap;
use crate::ptr::GuestPtr;
use crate::store::{self, Text, Units};

mod config;
mod control;
mod database;
mod list;
mod notify;
mod security;

const INVALID_LEVEL: Win32 = Win32(124);
const INVALID_ADDRESS: Win32 = Win32(487);
const INVALID_IMAGE_HASH: Win32 = Win32(577);
const SERVICE_NO_THREAD: Win32 = Win32(1054);
const SERVICE_ALREADY_RUNNING: Win32 = Win32(1056);
const INVALID_SERVICE_ACCOUNT: Win32 = Win32(1057);
const SERVICE_DISABLED: Win32 = Win32(1058);
const CIRCULAR_DEPENDENCY: Win32 = Win32(1059);
const SERVICE_DOES_NOT_EXIST: Win32 = Win32(1060);
const FAILED_SERVICE_CONTROLLER_CONNECT: Win32 = Win32(1063);
const INVALID_SERVICE_LOCK: Win32 = Win32(1071);
const SERVICE_MARKED_FOR_DELETE: Win32 = Win32(1072);
const SERVICE_EXISTS: Win32 = Win32(1073);
const SERVICE_DEPENDENCY_DELETED: Win32 = Win32(1075);
/// "No attempts to start the service have been made since the last boot":
/// a stopped service's exit code.
const SERVICE_NEVER_STARTED: Win32 = Win32(1077);
const DUPLICATE_SERVICE_NAME: Win32 = Win32(1078);
const SERVICE_NOT_IN_EXE: Win32 = Win32(1083);
const CANCELLED: Win32 = Win32(1223);
const TIMEOUT: Win32 = Win32(1460);
/// `RPC_X_BAD_STUB_DATA`: an argument outside the range the manager's
/// interface gives it.
const BAD_STUB_DATA: Win32 = Win32(1783);

/// Handles open at once (`limit services-handles`).
const MAX_HANDLES: usize = 512;
/// The longest path, group or account name taken, in units.
const MAX_TEXT: usize = 8192;

/// A handle's service name. It is copied as a value: nothing is allocated
/// while the table of handles is locked.
#[derive(Clone, Copy)]
struct Name {
    len: usize,
    units: [u16; scm::MAX_NAME],
}

impl Name {
    /// `name` is one that `scm::valid_name` took.
    fn new(name: &[u16]) -> Name {
        let mut units = [0; scm::MAX_NAME];
        units.iter_mut().zip(name).for_each(|(to, &u)| *to = u);
        Name { len: name.len().min(scm::MAX_NAME), units }
    }
}

impl Deref for Name {
    type Target = [u16];

    fn deref(&self) -> &[u16] {
        &self.units[..self.len]
    }
}

/// What a handle names. The handle is the box's address, as Windows' is an
/// address in the process.
struct Object {
    id: Id,
    /// A service's name, `None` for the manager.
    service: Option<Name>,
    /// The service's type when this process last saw it: a service that is gone
    /// has no other.
    ty: u32,
    access: u32,
    /// The service was deleted through a handle of this process.
    deleted: bool,
    requests: notify::Requests,
    /// The caller knows that the service is stopped.
    told: bool,
}

type Boxed = Box<Object, ProcessHeap>;

/// Nothing is allocated, and no memory of the program's touched, while they are
/// locked.
static OPEN: HandleTable<Boxed, MAX_HANDLES, ScHandle> = HandleTable::new();

/// A service that a handle names.
struct Service {
    name: Name,
    ty: u32,
    /// The rights that the handle was opened with.
    access: u32,
}

/// What a handle names, all of one look: at a second one another object can have
/// the handle.
struct Opened {
    id: Id,
    /// `None` for the manager.
    service: Option<Service>,
    access: u32,
}

impl Opened {
    /// Was it opened with `access`?
    fn allows(&self, access: u32) -> Result<(), Win32> {
        if self.access & access == access { Ok(()) } else { Err(Win32::ACCESS_DENIED) }
    }
}

impl Object {
    fn is(&self, name: &[u16]) -> bool {
        self.service.as_ref().is_some_and(|s| scm::same(s, name))
    }
}

impl ScHandle {
    fn open(service: Option<&[u16]>, ty: u32, access: u32) -> Result<ScHandle, Win32> {
        let o = Object {
            id: Id::next(),
            service: service.map(Name::new),
            ty,
            access,
            deleted: false,
            requests: Default::default(),
            told: false,
        };
        let o = guest_common::try_box!(o, ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        OPEN.insert(o).map_err(|_| Win32::NOT_ENOUGH_MEMORY)
    }

    fn opened(self) -> Result<Opened, Win32> {
        let mut open = OPEN.lock();
        let &mut Object { id, service, ty, access, .. } = &mut **open.get(self).ok_or(Win32::INVALID_HANDLE)?;
        Ok(Opened { id, service: service.map(|name| Service { name, ty, access }), access })
    }

    /// The object, opened with `access`: a service's name, or `None` for the
    /// manager.
    fn object(self, access: u32) -> Result<Option<Name>, Win32> {
        let o = self.opened()?;
        o.allows(access).map(|()| o.service.map(|s| s.name))
    }

    /// Is it the manager's, opened with `access`?
    fn manager(self, access: u32) -> Result<(), Win32> {
        let o = self.opened()?;
        if o.service.is_some() { Err(Win32::INVALID_HANDLE) } else { o.allows(access) }
    }

    /// The service it names, opened with `access`.
    fn service(self, access: u32) -> Result<Service, Win32> {
        let mut o = self.opened()?;
        let s = o.service.take().ok_or(Win32::INVALID_HANDLE)?;
        o.allows(access).map(|()| s)
    }
}

/// The handle, or NULL with the last error set.
fn handle(r: Result<ScHandle, Win32>) -> ScHandle {
    r.unwrap_or_else(|e| {
        fail(e);
        ScHandle::NULL
    })
}

/// A string argument; one that is too long is `ERROR_INVALID_PARAMETER`.
fn argument(p: Text, max: usize) -> Result<Option<Units>, Win32> {
    p.copy(max, Win32::INVALID_PARAMETER)
}

/// A service name argument: a longer one than there may be is
/// `RPC_X_BAD_STUB_DATA` (native run 52106714478, `CreateServiceW`; D1417), and
/// none `ERROR_INVALID_ADDRESS` (native run 52144912557, `OpenServiceW`; D1421).
fn service_name(p: Text) -> Result<Units, Win32> {
    let name = p.copy(scm::MAX_NAME, BAD_STUB_DATA)?.ok_or(INVALID_ADDRESS)?;
    if scm::valid_name(&name) { Ok(name) } else { Err(Win32::INVALID_NAME) }
}

/// The size of a buffer for a service's configuration or status: Learn has a
/// most of 8 KiB, and Windows refuses more before it looks at the handle's
/// access (native run 52106714478, D1417).
fn within(size: u32) -> Result<(), Win32> {
    if size > 8192 { Err(BAD_STUB_DATA) } else { Ok(()) }
}

fn open_manager(machine: Text, database: Text, access: u32) -> Result<ScHandle, Win32> {
    if !store::this_computer(machine)? {
        return Err(RPC_S_SERVER_UNAVAILABLE);
    }
    let active = "ServicesActive".as_bytes();
    let is_active =
        |d: &[u16]| d.len() == active.len() && scm::same(d, &core::array::from_fn::<_, 14, _>(|i| active[i].into()));
    if argument(database, MAX_TEXT)?.is_some_and(|d| !is_active(&d)) {
        return Err(Win32::INVALID_NAME);
    }
    ScHandle::open(None, 0, scm::granted(access, &scm::MANAGER_MAPPING))
}

/// `SC_HANDLE OpenSCManagerW(LPCWSTR lpMachineName, LPCWSTR
/// lpDatabaseName, DWORD dwDesiredAccess)` (Learn): a handle to this
/// computer's manager. A database other than `ServicesActive` is
/// `ERROR_INVALID_NAME` (native run 52106714478, D1417; Learn has
/// `ERROR_DATABASE_DOES_NOT_EXIST`); another computer is
/// `RPC_S_SERVER_UNAVAILABLE` (native run 52146788941, D1421). Every access asked for is
/// granted: the user is the prefix's administrator.
#[unsafe(no_mangle)]
pub extern "system" fn OpenSCManagerW(machine: GuestPtr<u16>, database: GuestPtr<u16>, access: u32) -> ScHandle {
    handle(open_manager(machine.into(), database.into(), access))
}

#[unsafe(no_mangle)]
pub extern "system" fn OpenSCManagerA(machine: GuestPtr<u8>, database: GuestPtr<u8>, access: u32) -> ScHandle {
    handle(open_manager(machine.into(), database.into(), access))
}

fn open_service(manager: ScHandle, name: Text, access: u32) -> Result<ScHandle, Win32> {
    manager.manager(0)?;
    let name = service_name(name)?;
    let ty = database::Database::lock()?.config(&name)?.ty;
    ScHandle::open(Some(&name), ty, scm::granted(access, &scm::SERVICE_MAPPING))
}

/// `SC_HANDLE OpenServiceW(SC_HANDLE hSCManager, LPCWSTR lpServiceName,
/// DWORD dwDesiredAccess)` (Learn): an empty name is `ERROR_INVALID_NAME`
/// (native run 52144912557, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn OpenServiceW(manager: ScHandle, name: GuestPtr<u16>, access: u32) -> ScHandle {
    handle(open_service(manager, name.into(), access))
}

#[unsafe(no_mangle)]
pub extern "system" fn OpenServiceA(manager: ScHandle, name: GuestPtr<u8>, access: u32) -> ScHandle {
    handle(open_service(manager, name.into(), access))
}

/// `BOOL CloseServiceHandle(SC_HANDLE hSCObject)` (Learn): the handle and
/// its notification requests end, those too that wait for their thread (native
/// run 52144912557, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn CloseServiceHandle(h: ScHandle) -> u32 {
    done(OPEN.remove(h).map(drop).ok_or(Win32::INVALID_HANDLE))
}
