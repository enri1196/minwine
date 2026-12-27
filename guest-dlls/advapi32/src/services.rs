//! The service control manager's client functions (M11, D880, D1308).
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

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::SpinLock;
use nt_types::abi::{ServiceControlStatusReasonParams, ServiceFailureActions, ServiceNotify};
use nt_types::{Ptr, SPtr, wide, wide_s};
use rtl::descriptor;
use rtl::scm::{self, Account};

use crate::old::objsec::Secured;
use crate::old::store::Part;
use crate::old::store::{
    self, Bytes, HKLM, Key, NO_MEMORY, Pack, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ, Units, done, text,
};
use crate::old::{self as k, LocalBlock, ProcessHeap};
use crate::{account, objsec};

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = scm::ERROR_INVALID_PARAMETER;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_INVALID_NAME: u32 = scm::ERROR_INVALID_NAME;
const ERROR_INVALID_LEVEL: u32 = 124;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_INVALID_IMAGE_HASH: u32 = 577;
const ERROR_SERVICE_NO_THREAD: u32 = 1054;
const ERROR_INVALID_SERVICE_ACCOUNT: u32 = 1057;
const ERROR_SERVICE_DISABLED: u32 = 1058;
const ERROR_CIRCULAR_DEPENDENCY: u32 = 1059;
const ERROR_SERVICE_DOES_NOT_EXIST: u32 = 1060;
const ERROR_FAILED_SERVICE_CONTROLLER_CONNECT: u32 = 1063;
const ERROR_SERVICE_ALREADY_RUNNING: u32 = 1056;
const ERROR_INVALID_SERVICE_LOCK: u32 = 1071;
const ERROR_SERVICE_MARKED_FOR_DELETE: u32 = 1072;
const ERROR_SERVICE_EXISTS: u32 = 1073;
const ERROR_SERVICE_DEPENDENCY_DELETED: u32 = 1075;
/// "No attempts to start the service have been made since the last boot":
/// a stopped service's exit code.
const ERROR_SERVICE_NEVER_STARTED: u32 = 1077;
const ERROR_DUPLICATE_SERVICE_NAME: u32 = 1078;
/// `RPC_X_BAD_STUB_DATA`: an argument outside the range the manager's
/// interface gives it.
const BAD_STUB_DATA: u32 = 1783;
const ERROR_SERVICE_NOT_IN_EXE: u32 = 1083;
const ERROR_CANCELLED: u32 = 1223;
const ERROR_ALREADY_REGISTERED: u32 = 1242;
const ERROR_TIMEOUT: u32 = 1460;
/// `RPC_S_SERVER_UNAVAILABLE`: another computer's manager (inferred).
const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;

const SERVICES: &str = "SYSTEM\\CurrentControlSet\\Services";
/// Handles open at once (`limit services-handles`).
const MAX_HANDLES: usize = 512;
/// The longest path, group or account name taken, in units.
const MAX_TEXT: usize = 8192;

type R<T> = Result<T, u32>;

/// A `NotifyServiceStatusChange` request that waits.
#[derive(Clone, Copy)]
struct Request {
    buffer: u64,
    mask: u32,
    thread: u32,
}

/// What a handle names. The handle is the box's address, as Windows' is an
/// address in the process.
struct Object {
    /// A service's name, `None` for the manager.
    service: Option<Units>,
    ty: u32,
    access: u32,
    /// The service was deleted through a handle of this process.
    deleted: bool,
    request: Option<Request>,
    /// The caller knows that the service is stopped.
    told: bool,
}

type Boxed = Box<Object, ProcessHeap>;
static OPEN: SpinLock<[Option<Boxed>; MAX_HANDLES]> = SpinLock::new([const { None }; MAX_HANDLES]);

fn address(o: &Boxed) -> u64 {
    core::ptr::from_ref::<Object>(o) as u64
}

fn with<T>(h: u64, f: impl FnOnce(&mut Object) -> T) -> R<T> {
    OPEN.with(|t| t.iter_mut().flatten().find(|o| address(o) == h).map(|o| f(o))).ok_or(ERROR_INVALID_HANDLE)
}

fn open(service: Option<Units>, ty: u32, access: u32) -> R<u64> {
    let o = Object { service, ty, access, deleted: false, request: None, told: false };
    let b = guest_common::try_box!(o, ProcessHeap::new()).map_err(|_| NO_MEMORY)?;
    let h = address(&b);
    let left = OPEN.with(|t| match t.iter_mut().find(|s| s.is_none()) {
        Some(free) => {
            *free = Some(b);
            None
        }
        None => Some(b),
    });
    if left.is_some() { Err(NO_MEMORY) } else { Ok(h) }
}

/// Is `h` the manager's, opened with `access`?
fn manager(h: u64, access: u32) -> R<()> {
    match with(h, |o| (o.service.is_none(), o.access & access == access))? {
        (true, true) => Ok(()),
        (true, false) => Err(ERROR_ACCESS_DENIED),
        (false, _) => Err(ERROR_INVALID_HANDLE),
    }
}

/// The name and type of the service `h` names, opened with `access`.
fn service(h: u64, access: u32) -> R<(Units, u32)> {
    with(h, |o| {
        let name = o.service.as_deref().ok_or(ERROR_INVALID_HANDLE)?;
        if o.access & access != access {
            return Err(ERROR_ACCESS_DENIED);
        }
        Ok((store::copy_units(name)?, o.ty))
    })?
}

// ---------------------------------------------------------------------------
// The database.

struct Config {
    ty: u32,
    start: u32,
    error: u32,
    tag: u32,
    path: Units,
    group: Units,
    /// Services, then groups with `+`, each with its NUL.
    dependencies: Units,
    account: Units,
    display: Units,
}

fn key(name: &[u16], write: bool) -> R<Key> {
    match Key::open(HKLM, &[Part::Text(SERVICES), Part::Text("\\"), Part::Units(name)], write) {
        Err(ERROR_FILE_NOT_FOUND | 3) => Err(ERROR_SERVICE_DOES_NOT_EXIST),
        r => r,
    }
}

/// The key of a service whose handle is open: gone when another handle
/// deleted it.
fn held(name: &[u16], write: bool) -> R<Key> {
    let k = key(name, write).map_err(gone)?;
    if k.dword("Type").is_none() { Err(ERROR_SERVICE_MARKED_FOR_DELETE) } else { Ok(k) }
}

fn gone(e: u32) -> u32 {
    if e == ERROR_SERVICE_DOES_NOT_EXIST { ERROR_SERVICE_MARKED_FOR_DELETE } else { e }
}

fn join(k: &Key) -> R<Units> {
    let mut v = k.strings("DependOnService").unwrap_or_else(store::new_units);
    if let Some(groups) = k.strings("DependOnGroup") {
        for g in scm::strings(&groups) {
            v.try_reserve(g.len() + 2).map_err(|_| NO_MEMORY)?;
            v.push(scm::GROUP);
            v.extend_from_slice(g);
            v.push(0);
        }
    }
    Ok(v)
}

/// The configuration under `k`; `ERROR_SERVICE_DOES_NOT_EXIST` for a key
/// that is no service's.
fn read(name: &[u16], k: &Key) -> R<Config> {
    let ty = k.dword("Type").filter(|&t| t != 0 && t & !scm::TYPE_ALL == 0).ok_or(ERROR_SERVICE_DOES_NOT_EXIST)?;
    let or_empty = |s: Option<Units>| s.unwrap_or_else(store::new_units);
    let account = match k.string("ObjectName") {
        Some(a) => a,
        None if scm::is_driver(ty) => store::new_units(),
        None => local_system()?,
    };
    Ok(Config {
        ty,
        start: k.dword("Start").unwrap_or(3),
        error: k.dword("ErrorControl").unwrap_or(1),
        tag: k.dword("Tag").unwrap_or(0),
        path: or_empty(k.string("ImagePath")),
        group: or_empty(k.string("Group")),
        dependencies: join(k)?,
        account,
        display: match k.string("DisplayName") {
            Some(d) if !d.is_empty() => d,
            _ => store::copy_units(name)?,
        },
    })
}

fn local_system() -> R<Units> {
    let mut w = [0u16; 11];
    w.iter_mut().zip(b"LocalSystem").for_each(|(w, &b)| *w = b.into());
    store::copy_units(&w)
}

struct Entry {
    /// Its place among the keys.
    index: u32,
    name: Units,
    config: Config,
}

/// Every service, in the registry's order.
fn all() -> R<Vec<Entry, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    let root = match Key::open(HKLM, &[Part::Text(SERVICES)], false) {
        Ok(k) => k,
        Err(ERROR_FILE_NOT_FOUND | 3) => return Ok(v),
        Err(e) => return Err(e),
    };
    for index in 0.. {
        let Some(name) = root.child(index) else { break };
        let config = match key(&name, false).and_then(|k| read(&name, &k)) {
            Ok(c) => c,
            Err(NO_MEMORY) => return Err(NO_MEMORY),
            Err(_) => continue,
        };
        v.try_reserve(1).map_err(|_| NO_MEMORY)?;
        v.push(Entry { index, name, config });
    }
    Ok(v)
}

/// Does a service with `dependencies` name `target` itself? A dependency on
/// `target`'s group makes neither a dependent service nor a circle (native run
/// 52106714478, D1417).
fn depends(dependencies: &[u16], target: &[u16]) -> bool {
    scm::strings(dependencies).any(|d| scm::same(d, target))
}

/// The places in `all` of the services that depend on `target`, those that
/// start last first (Learn: the reverse of the start order).
fn dependents(all: &[Entry], target: &[u16]) -> R<Vec<usize, ProcessHeap>> {
    let mut walk = Walk { seen: Vec::new_in(ProcessHeap::new()), order: Vec::new_in(ProcessHeap::new()) };
    walk.from(all, target, CHAIN)?;
    Ok(walk.order)
}

/// Each service is looked at once: a program may have written a circle into
/// the registry.
struct Walk {
    seen: Vec<usize, ProcessHeap>,
    order: Vec<usize, ProcessHeap>,
}

impl Walk {
    fn from(&mut self, all: &[Entry], target: &[u16], depth: u32) -> R<()> {
        for (i, e) in all.iter().enumerate() {
            if depth == 0 || self.seen.contains(&i) || !depends(&e.config.dependencies, target) {
                continue;
            }
            self.seen.try_reserve(1).map_err(|_| NO_MEMORY)?;
            self.seen.push(i);
            self.from(all, &e.name, depth - 1)?;
            self.order.try_reserve(1).map_err(|_| NO_MEMORY)?;
            self.order.push(i);
        }
        Ok(())
    }
}

/// The longest chain of dependencies followed.
const CHAIN: u32 = 64;

/// `ERROR_CIRCULAR_DEPENDENCY` when a service `name` with `dependencies`
/// would depend on itself.
fn no_circle(all: &[Entry], name: &[u16], dependencies: &[u16]) -> R<()> {
    let after = dependents(all, name)?;
    let circle = |d: &[u16]| scm::same(d, name) || after.iter().any(|&i| scm::same(&all[i].name, d));
    if scm::strings(dependencies).any(circle) { Err(ERROR_CIRCULAR_DEPENDENCY) } else { Ok(()) }
}

/// `ERROR_DUPLICATE_SERVICE_NAME` when another service has `display` as its
/// name (Learn). Learn says so of another's display name too, but Windows makes
/// two services with one (native run 52106714478, D1417).
fn unique(all: &[Entry], name: &[u16], display: &[u16]) -> R<()> {
    let taken = all.iter().any(|e| !scm::same(&e.name, name) && scm::same(&e.name, display));
    if taken { Err(ERROR_DUPLICATE_SERVICE_NAME) } else { Ok(()) }
}

/// Does the account a service is to run in exist? `.\name` is a user of
/// this computer (Learn).
fn check_account(ty: u32, name: &[u16]) -> R<()> {
    let own: [u16; 2] = [b'.'.into(), b'\\'.into()];
    let known = || account::account_of_name(name.strip_prefix(&own).unwrap_or(name)).is_some();
    if scm::is_driver(ty) || scm::account(name) != Account::Other || known() {
        Ok(())
    } else {
        Err(ERROR_INVALID_SERVICE_ACCOUNT)
    }
}

/// Store `list` as `DependOnService` and `DependOnGroup`.
fn write_dependencies(k: &Key, list: &[u16]) -> R<()> {
    for (value, groups) in [("DependOnService", false), ("DependOnGroup", true)] {
        let mut v = store::new_units();
        v.try_reserve(list.len()).map_err(|_| NO_MEMORY)?;
        for s in scm::strings(list).filter(|s| s.starts_with(&[scm::GROUP]) == groups) {
            v.extend_from_slice(if groups { &s[1..] } else { s });
            v.push(0);
        }
        if v.is_empty() {
            k.remove(value)?;
        } else {
            k.set_text(value, REG_MULTI_SZ, &v)?;
        }
    }
    Ok(())
}

/// A string value, deleted when it is empty.
fn write_text(k: &Key, name: &str, ty: u32, s: &[u16]) -> R<()> {
    if s.is_empty() { k.remove(name) } else { k.set_text(name, ty, s) }
}

/// `SERVICE_STATUS_PROCESS` of a service that is stopped, as every service
/// is; a `SERVICE_STATUS` is its first seven words.
fn status(ty: u32) -> [u32; 9] {
    [ty, 1, 0, ERROR_SERVICE_NEVER_STARTED, 0, 0, 0, 0, 0]
}

fn write_words(at: u64, words: &[u32]) {
    let out = GuestPtr::<u32>::new(at);
    words.iter().enumerate().for_each(|(i, &w)| out.add(i).write(w));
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

/// A string argument; one that is too long is `ERROR_INVALID_PARAMETER`.
fn arg(p: Ptr, ansi: bool, max: usize) -> R<Option<Units>> {
    text(wide(p), ansi, max, ERROR_INVALID_PARAMETER)
}

/// A service name argument: a longer one than there may be is
/// `RPC_X_BAD_STUB_DATA` (native run 52106714478, `CreateServiceW`; D1417).
fn name_arg(p: Ptr, ansi: bool) -> R<Units> {
    let name = text(wide(p), ansi, scm::MAX_NAME, BAD_STUB_DATA)?.ok_or(ERROR_INVALID_NAME)?;
    if scm::valid_name(&name) { Ok(name) } else { Err(ERROR_INVALID_NAME) }
}

fn handle(r: R<u64>) -> u64 {
    r.unwrap_or_else(|e| store::fail(e).into())
}

// ---------------------------------------------------------------------------
// Handles.

fn open_manager(machine: Ptr, database: Ptr, access: u32, ansi: bool) -> R<u64> {
    let machine = arg(machine, ansi, MAX_TEXT)?;
    if let Some(mut m) = machine {
        m.try_reserve(1).map_err(|_| NO_MEMORY)?;
        m.push(0);
        if !crate::old::local(m.as_ptr() as u64) {
            return Err(RPC_S_SERVER_UNAVAILABLE);
        }
    }
    let mut active = [0u16; 14];
    active.iter_mut().zip(b"ServicesActive").for_each(|(w, &b)| *w = b.into());
    if arg(database, ansi, MAX_TEXT)?.is_some_and(|d| !scm::same(&d, &active)) {
        return Err(ERROR_INVALID_NAME);
    }
    open(None, 0, scm::granted(access, &scm::MANAGER_MAPPING))
}

/// `SC_HANDLE OpenSCManagerW(LPCWSTR lpMachineName, LPCWSTR
/// lpDatabaseName, DWORD dwDesiredAccess)` (Learn): a handle to this
/// computer's manager. A database other than `ServicesActive` is
/// `ERROR_INVALID_NAME` (native run 52106714478, D1417; Learn has
/// `ERROR_DATABASE_DOES_NOT_EXIST`); another computer is
/// `RPC_S_SERVER_UNAVAILABLE` (inferred). Every access asked for is
/// granted: the user is the prefix's administrator.
#[unsafe(no_mangle)]
pub extern "system" fn OpenSCManagerW(machine: Ptr, database: Ptr, access: u32) -> u64 {
    handle(open_manager(machine, database, access, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn OpenSCManagerA(machine: Ptr, database: Ptr, access: u32) -> u64 {
    handle(open_manager(machine, database, access, true))
}

fn open_service(m: Ptr, name: Ptr, access: u32, ansi: bool) -> R<u64> {
    manager(wide(m), 0)?;
    let name = name_arg(name, ansi)?;
    let ty = read(&name, &key(&name, false)?)?.ty;
    open(Some(name), ty, scm::granted(access, &scm::SERVICE_MAPPING))
}

/// `SC_HANDLE OpenServiceW(SC_HANDLE hSCManager, LPCWSTR lpServiceName,
/// DWORD dwDesiredAccess)` (Learn): a NULL or empty name is
/// `ERROR_INVALID_NAME` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenServiceW(manager: Ptr, name: Ptr, access: u32) -> u64 {
    handle(open_service(manager, name, access, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn OpenServiceA(manager: Ptr, name: Ptr, access: u32) -> u64 {
    handle(open_service(manager, name, access, true))
}

/// `BOOL CloseServiceHandle(SC_HANDLE hSCObject)` (Learn): the handle and
/// its notification request end.
#[unsafe(no_mangle)]
pub extern "system" fn CloseServiceHandle(h: Ptr) -> u32 {
    let h = wide(h);
    let old = OPEN.with(|t| t.iter_mut().find(|o| o.as_ref().is_some_and(|o| address(o) == h)).and_then(Option::take));
    done(old.map(drop).ok_or(ERROR_INVALID_HANDLE))
}

// ---------------------------------------------------------------------------
// Configuration.

/// The strings `CreateService` and `ChangeServiceConfig` take.
struct Texts {
    path: Option<Units>,
    group: Option<Units>,
    dependencies: Option<Units>,
    account: Option<Units>,
    display: Option<Units>,
}

impl Texts {
    /// The password is not looked at: it is not stored, and nothing logs on
    /// with it.
    fn new(path: Ptr, group: Ptr, dependencies: Ptr, account: Ptr, display: Ptr, ansi: bool) -> R<Texts> {
        let dependencies = store::list(wide(dependencies), ansi, ERROR_INVALID_PARAMETER)?;
        scm::check_dependencies(dependencies.as_deref().unwrap_or(&[]))?;
        Ok(Texts {
            path: arg(path, ansi, MAX_TEXT)?,
            group: arg(group, ansi, MAX_TEXT)?,
            dependencies,
            account: arg(account, ansi, MAX_TEXT)?,
            display: arg(display, ansi, scm::MAX_NAME)?,
        })
    }

    /// Store the strings that are given; `ImagePath` may name variables.
    fn write(&self, k: &Key) -> R<()> {
        if let Some(p) = &self.path {
            k.set_text("ImagePath", REG_EXPAND_SZ, p)?;
        }
        if let Some(g) = &self.group {
            write_text(k, "Group", REG_SZ, g)?;
        }
        if let Some(d) = &self.dependencies {
            write_dependencies(k, d)?;
        }
        if let Some(a) = &self.account {
            write_text(k, "ObjectName", REG_SZ, a)?;
        }
        match &self.display {
            Some(d) => write_text(k, "DisplayName", REG_SZ, d),
            None => Ok(()),
        }
    }
}

/// A new tag in `group` for the service `name`, for `lpdwTagId`:
/// `ERROR_INVALID_PARAMETER` without a group (inferred: a tag is unique in
/// one).
fn new_tag(all: &[Entry], name: &[u16], group: &[u16]) -> R<u32> {
    if group.is_empty() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let others = all.iter().filter(|e| scm::same(&e.config.group, group) && !scm::same(&e.name, name));
    Ok(scm::next_tag(others.map(|e| e.config.tag)))
}

struct New {
    access: u32,
    ty: u32,
    start: u32,
    error: u32,
    tag: u64,
}

fn create(m: Ptr, name: Ptr, n: &New, texts: R<Texts>, ansi: bool) -> R<u64> {
    manager(wide(m), scm::MANAGER_CREATE)?;
    let name = name_arg(name, ansi)?;
    let mut texts = texts?;
    let account = texts.account.as_deref().unwrap_or(&[]);
    let local = scm::account(account) == Account::LocalSystem;
    if !scm::valid_config(n.ty, n.start, n.error, local)
        || (texts.path.as_ref().is_none_or(|p| p.is_empty()) && !scm::is_driver(n.ty))
    {
        return Err(ERROR_INVALID_PARAMETER);
    }
    check_account(n.ty, account)?;
    if texts.account.as_ref().is_none_or(|a| a.is_empty()) && !scm::is_driver(n.ty) {
        texts.account = Some(local_system()?);
    }
    let marked = |o: &Boxed| o.deleted && o.service.as_ref().is_some_and(|s| scm::same(s, &name));
    if OPEN.with(|t| t.iter().flatten().any(marked)) {
        return Err(ERROR_SERVICE_MARKED_FOR_DELETE);
    }
    let all = all()?;
    if all.iter().any(|e| scm::same(&e.name, &name)) {
        return Err(ERROR_SERVICE_EXISTS);
    }
    let display = texts.display.as_deref().filter(|d| !d.is_empty()).unwrap_or(&name);
    unique(&all, &name, display)?;
    let group = texts.group.as_deref().unwrap_or(&[]);
    no_circle(&all, &name, texts.dependencies.as_deref().unwrap_or(&[]))?;
    let tag = if n.tag != 0 { Some(new_tag(&all, &name, group)?) } else { None };
    let path = [Part::Text(SERVICES), Part::Text("\\"), Part::Units(&name)];
    // A key may be there without being a service's: a driver's parameters,
    // say. It keeps what it has.
    let (k, made) = Key::create(HKLM, &path)?;
    let write = || {
        k.set_dword("Start", n.start)?;
        k.set_dword("ErrorControl", n.error)?;
        texts.write(&k)?;
        if let Some(t) = tag {
            k.set_dword("Tag", t)?;
        }
        // The type makes the key a service's, so it comes last.
        k.set_dword("Type", n.ty)
    };
    let access = scm::granted(n.access, &scm::SERVICE_MAPPING);
    let opened = write().and_then(|()| open(Some(store::copy_units(&name)?), n.ty, access));
    let h = match opened {
        Ok(h) => h,
        Err(e) => {
            if made {
                let _ = store::delete_tree(HKLM, &path);
            } else {
                let _ = k.remove("Type");
            }
            return Err(e);
        }
    };
    if let Some(t) = tag {
        ptr::write_u32(n.tag, t);
    }
    announce(None, notify::CREATED, &name);
    Ok(h)
}

/// `SC_HANDLE CreateServiceW(SC_HANDLE hSCManager, LPCWSTR lpServiceName,
/// LPCWSTR lpDisplayName, DWORD dwDesiredAccess, DWORD dwServiceType, DWORD
/// dwStartType, DWORD dwErrorControl, LPCWSTR lpBinaryPathName, LPCWSTR
/// lpLoadOrderGroup, LPDWORD lpdwTagId, LPCWSTR lpDependencies, LPCWSTR
/// lpServiceStartName, LPCWSTR lpPassword)` (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateServiceW(
    manager: Ptr,
    name: Ptr,
    display: Ptr,
    access: u32,
    ty: u32,
    start: u32,
    error: u32,
    path: Ptr,
    group: Ptr,
    tag: Ptr,
    dependencies: Ptr,
    account: Ptr,
    _password: Ptr,
) -> u64 {
    let n = New { access, ty, start, error, tag: wide(tag) };
    let texts = Texts::new(path, group, dependencies, account, display, false);
    handle(create(manager, name, &n, texts, false))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateServiceA(
    manager: Ptr,
    name: Ptr,
    display: Ptr,
    access: u32,
    ty: u32,
    start: u32,
    error: u32,
    path: Ptr,
    group: Ptr,
    tag: Ptr,
    dependencies: Ptr,
    account: Ptr,
    _password: Ptr,
) -> u64 {
    let n = New { access, ty, start, error, tag: wide(tag) };
    let texts = Texts::new(path, group, dependencies, account, display, true);
    handle(create(manager, name, &n, texts, true))
}

fn change(h: Ptr, n: &New, texts: R<Texts>) -> R<()> {
    let (name, _) = service(wide(h), scm::CHANGE_CONFIG)?;
    let texts = texts?;
    let k = held(&name, true)?;
    let old = read(&name, &k).map_err(gone)?;
    let or = |new: u32, old: u32| if new == scm::NO_CHANGE { old } else { new };
    let (ty, start, error) = (or(n.ty, old.ty), or(n.start, old.start), or(n.error, old.error));
    let account = texts.account.as_deref().unwrap_or(&old.account);
    if !scm::valid_config(ty, start, error, scm::account(account) == Account::LocalSystem)
        || texts.path.as_ref().is_some_and(|p| p.is_empty() && !scm::is_driver(ty))
    {
        return Err(ERROR_INVALID_PARAMETER);
    }
    check_account(ty, account)?;
    let all = all()?;
    if let Some(d) = texts.display.as_deref().filter(|d| !d.is_empty()) {
        unique(&all, &name, d)?;
    }
    let group = texts.group.as_deref().unwrap_or(&old.group);
    no_circle(&all, &name, texts.dependencies.as_deref().unwrap_or(&old.dependencies))?;
    let tag = if n.tag != 0 { Some(new_tag(&all, &name, group)?) } else { None };
    for (value, new) in [("Type", n.ty), ("Start", n.start), ("ErrorControl", n.error)] {
        if new != scm::NO_CHANGE {
            k.set_dword(value, new)?;
        }
    }
    texts.write(&k)?;
    if let Some(t) = tag {
        k.set_dword("Tag", t)?;
        ptr::write_u32(n.tag, t);
    }
    with(wide(h), |o| o.ty = ty)
}

/// `BOOL ChangeServiceConfigW(SC_HANDLE hService, DWORD dwServiceType,
/// DWORD dwStartType, DWORD dwErrorControl, LPCWSTR lpBinaryPathName,
/// LPCWSTR lpLoadOrderGroup, LPDWORD lpdwTagId, LPCWSTR lpDependencies,
/// LPCWSTR lpServiceStartName, LPCWSTR lpPassword, LPCWSTR lpDisplayName)`
/// (Learn): `SERVICE_NO_CHANGE` and NULL leave a setting as it is.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ChangeServiceConfigW(
    service: Ptr,
    ty: u32,
    start: u32,
    error: u32,
    path: Ptr,
    group: Ptr,
    tag: Ptr,
    dependencies: Ptr,
    account: Ptr,
    _password: Ptr,
    display: Ptr,
) -> u32 {
    let n = New { access: 0, ty, start, error, tag: wide(tag) };
    done(change(service, &n, Texts::new(path, group, dependencies, account, display, false)))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ChangeServiceConfigA(
    service: Ptr,
    ty: u32,
    start: u32,
    error: u32,
    path: Ptr,
    group: Ptr,
    tag: Ptr,
    dependencies: Ptr,
    account: Ptr,
    _password: Ptr,
    display: Ptr,
) -> u32 {
    let n = New { access: 0, ty, start, error, tag: wide(tag) };
    done(change(service, &n, Texts::new(path, group, dependencies, account, display, true)))
}

/// `s` with its environment variables expanded.
fn expand(s: &[u16]) -> R<Units> {
    let mut src = store::copy_units(s)?;
    src.try_reserve(1).map_err(|_| NO_MEMORY)?;
    src.push(0);
    let mut v = store::new_units();
    let mut n = k::ExpandEnvironmentStringsW(src.as_ptr() as u64, 0, 0);
    for _ in 0..4 {
        v.clear();
        v.try_reserve(n as usize).map_err(|_| NO_MEMORY)?;
        v.resize(n as usize, 0);
        let got = k::ExpandEnvironmentStringsW(src.as_ptr() as u64, v.as_mut_ptr() as u64, n);
        if got != 0 && got <= n {
            v.truncate(got as usize - 1);
            return Ok(v);
        }
        n = got;
    }
    store::copy_units(s)
}

/// A pointer to a double-NUL-terminated list.
fn put_list(p: &mut Pack, list: &[u16]) {
    // `string` adds the last NUL; an empty list is two.
    if list.is_empty() {
        p.string(&[0])
    } else {
        p.string(list)
    };
}

/// The size of a buffer for a service's configuration or status: Learn has a
/// most of 8 KiB, and Windows refuses more before it looks at the handle's
/// access (native run 52106714478, D1417).
fn within(size: u32) -> R<()> {
    if size > 8192 { Err(BAD_STUB_DATA) } else { Ok(()) }
}

fn query_config(h: Ptr, buf: Ptr, size: u32, needed: Ptr, ansi: bool) -> R<()> {
    within(size)?;
    let (name, _) = service(wide(h), scm::QUERY_CONFIG)?;
    if needed == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let c = read(&name, &held(&name, false)?).map_err(gone)?;
    let mut p = Pack::new(ansi);
    p.u32(c.ty).u32(c.start).u32(c.error).string(&expand(&c.path)?).string(&c.group).u32(c.tag);
    put_list(&mut p, &c.dependencies);
    p.string(&c.account).string(&c.display);
    store::answer(&p, wide(buf), size, wide(needed))
}

/// `BOOL QueryServiceConfigW(SC_HANDLE hService, LPQUERY_SERVICE_CONFIGW
/// lpServiceConfig, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn). The
/// path's variables are expanded (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfigW(service: Ptr, config: Ptr, size: u32, needed: Ptr) -> u32 {
    done(query_config(service, config, size, needed, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfigA(service: Ptr, config: Ptr, size: u32, needed: Ptr) -> u32 {
    done(query_config(service, config, size, needed, true))
}

/// `SERVICE_CONFIG_*`.
mod level {
    pub const DESCRIPTION: u32 = 1;
    pub const FAILURE_ACTIONS: u32 = 2;
    pub const DELAYED_AUTO_START: u32 = 3;
    pub const FAILURE_ACTIONS_FLAG: u32 = 4;
    pub const SERVICE_SID: u32 = 5;
    pub const REQUIRED_PRIVILEGES: u32 = 6;
    pub const PRESHUTDOWN: u32 = 7;
    pub const LAUNCH_PROTECTED: u32 = 12;
}

/// The registry value of an information level that is one word, and the
/// word of a service without it (Learn: 10 seconds before a shutdown).
fn word_level(l: u32) -> Option<(&'static str, u32)> {
    Some(match l {
        level::DELAYED_AUTO_START => ("DelayedAutostart", 0),
        level::FAILURE_ACTIONS_FLAG => ("FailureActionsOnNonCrashFailures", 0),
        level::SERVICE_SID => ("ServiceSidType", 0),
        level::PRESHUTDOWN => ("PreshutdownTimeout", 10_000),
        level::LAUNCH_PROTECTED => ("LaunchProtected", 0),
        _ => return None,
    })
}

fn set_failure_actions(k: &Key, access: u32, info: u64, ansi: bool) -> R<()> {
    /// `SC_ACTION_RESTART`, `SC_ACTION_OWN_RESTART` the last.
    const RESTART: u32 = 1;
    const LAST: u32 = 4;
    let a = GuestPtr::<ServiceFailureActions>::new(info).read();
    let message = arg(a.reboot_message, ansi, MAX_TEXT)?;
    let command = arg(a.command, ansi, MAX_TEXT)?;
    let mut actions: Option<Bytes> = None;
    if a.actions != 0 {
        if a.count as usize > scm::MAX_ACTIONS {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let b = store::bytes(wide(a.actions), 8 * a.count as usize)?;
        for &[kind, _delay] in b.as_chunks::<4>().0.as_chunks::<2>().0 {
            match u32::from_le_bytes(kind) {
                RESTART if access & scm::START == 0 => return Err(ERROR_ACCESS_DENIED),
                0..=LAST => {}
                _ => return Err(ERROR_INVALID_PARAMETER),
            }
        }
        actions = Some(b);
    }
    if let Some(m) = &message {
        write_text(k, "RebootMessage", REG_SZ, m)?;
    }
    if let Some(c) = &command {
        write_text(k, "FailureCommand", REG_SZ, c)?;
    }
    match actions {
        None => Ok(()),
        // Learn: no actions, but a pointer, deletes them and the period.
        Some(b) if b.is_empty() => k.remove("FailureActions"),
        Some(b) => {
            let has = |v: &str| k.string(v).is_some_and(|s| !s.is_empty());
            let head = scm::failure_header(a.reset_period, has("RebootMessage"), has("FailureCommand"), a.count);
            let mut v = store::new_bytes();
            v.try_reserve_exact(head.len() + b.len()).map_err(|_| NO_MEMORY)?;
            v.extend_from_slice(&head);
            v.extend_from_slice(&b);
            k.set("FailureActions", store::REG_BINARY, &v)
        }
    }
}

fn change2(h: Ptr, l: u32, info: Ptr, ansi: bool) -> R<()> {
    let (name, _) = service(wide(h), scm::CHANGE_CONFIG)?;
    let info = wide(info);
    let known = word_level(l).is_some()
        || matches!(l, level::DESCRIPTION | level::FAILURE_ACTIONS | level::REQUIRED_PRIVILEGES);
    if !known {
        return Err(ERROR_INVALID_LEVEL);
    }
    let k = held(&name, true)?;
    if info == 0 {
        return Ok(());
    }
    if let Some((value, _)) = word_level(l) {
        let v = ptr::read_u32(info);
        let v = match l {
            level::DELAYED_AUTO_START | level::FAILURE_ACTIONS_FLAG => u32::from(v != 0),
            // `SERVICE_SID_TYPE_NONE`, `_UNRESTRICTED`, `_RESTRICTED`.
            level::SERVICE_SID if !matches!(v, 0 | 1 | 3) => return Err(ERROR_INVALID_PARAMETER),
            // Learn: a protected service's image is signed with a special
            // certificate, which nothing here checks.
            level::LAUNCH_PROTECTED if v != 0 => return Err(ERROR_INVALID_IMAGE_HASH),
            _ => v,
        };
        return k.set_dword(value, v);
    }
    let first = ptr::read_ptr(info);
    match l {
        level::DESCRIPTION => match text(first, ansi, MAX_TEXT, ERROR_INVALID_PARAMETER)? {
            Some(d) => write_text(&k, "Description", REG_SZ, &d),
            None => Ok(()),
        },
        level::REQUIRED_PRIVILEGES => match store::list(first, ansi, ERROR_INVALID_PARAMETER)? {
            Some(p) if !p.is_empty() => k.set_text("RequiredPrivileges", REG_MULTI_SZ, &p),
            _ => k.remove("RequiredPrivileges"),
        },
        _ => set_failure_actions(&k, with(wide(h), |o| o.access)?, info, ansi),
    }
}

/// `BOOL ChangeServiceConfig2W(SC_HANDLE hService, DWORD dwInfoLevel,
/// LPVOID lpInfo)` (Learn): a NULL `lpInfo` changes nothing. The levels for
/// triggers and the preferred node are `ERROR_INVALID_LEVEL` (`limit
/// services-config2`).
#[unsafe(no_mangle)]
pub extern "system" fn ChangeServiceConfig2W(service: Ptr, level: u32, info: Ptr) -> u32 {
    done(change2(service, level, info, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn ChangeServiceConfig2A(service: Ptr, level: u32, info: Ptr) -> u32 {
    done(change2(service, level, info, true))
}

fn query2(h: Ptr, l: u32, buf: Ptr, size: u32, needed: Ptr, ansi: bool) -> R<()> {
    within(size)?;
    let (name, _) = service(wide(h), scm::QUERY_CONFIG)?;
    if needed == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let k = held(&name, false)?;
    let mut p = Pack::new(ansi);
    if let Some((value, default)) = word_level(l) {
        p.u32(k.dword(value).unwrap_or(default));
        return store::answer(&p, wide(buf), size, wide(needed));
    }
    match l {
        level::DESCRIPTION => {
            p.maybe(k.string("Description").as_deref());
        }
        level::REQUIRED_PRIVILEGES => match k.strings("RequiredPrivileges") {
            Some(v) => put_list(&mut p, &v),
            None => {
                p.null();
            }
        },
        level::FAILURE_ACTIONS => {
            let stored = k.binary("FailureActions");
            let (reset, actions) = stored.as_deref().and_then(scm::failure_actions).unwrap_or((0, &[]));
            p.u32(reset);
            p.maybe(k.string("RebootMessage").as_deref());
            p.maybe(k.string("FailureCommand").as_deref());
            p.u32(actions.len() as u32 / 8);
            if actions.is_empty() {
                p.null()
            } else {
                p.data(actions, 4)
            };
        }
        _ => return Err(ERROR_INVALID_LEVEL),
    }
    store::answer(&p, wide(buf), size, wide(needed))
}

/// `BOOL QueryServiceConfig2W(SC_HANDLE hService, DWORD dwInfoLevel,
/// LPBYTE lpBuffer, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfig2W(service: Ptr, level: u32, buf: Ptr, size: u32, needed: Ptr) -> u32 {
    done(query2(service, level, buf, size, needed, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfig2A(service: Ptr, level: u32, buf: Ptr, size: u32, needed: Ptr) -> u32 {
    done(query2(service, level, buf, size, needed, true))
}

fn delete(h: Ptr) -> R<()> {
    let (name, _) = service(wide(h), scm::DELETE)?;
    if with(wide(h), |o| o.deleted)? {
        return Err(ERROR_SERVICE_MARKED_FOR_DELETE);
    }
    drop(held(&name, true)?);
    store::delete_tree(HKLM, &[Part::Text(SERVICES), Part::Text("\\"), Part::Units(&name)])?;
    OPEN.with(|t| {
        for o in t.iter_mut().flatten() {
            o.deleted |= o.service.as_ref().is_some_and(|s| scm::same(s, &name));
        }
    });
    announce(Some(&name), notify::DELETE_PENDING, &name);
    announce(None, notify::DELETED, &name);
    Ok(())
}

/// `BOOL DeleteService(SC_HANDLE hService)` (Learn). The registry key goes
/// at once, not when the last handle closes, so that a process that ends
/// with a handle open leaves nothing; until its handles are closed the name
/// cannot be created again in this process, and its configuration is
/// `ERROR_SERVICE_MARKED_FOR_DELETE` (`limit services-delete`).
#[unsafe(no_mangle)]
pub extern "system" fn DeleteService(service: Ptr) -> u32 {
    done(delete(service))
}

// ---------------------------------------------------------------------------
// Names.

/// Write `s` for `GetServiceDisplayName` and `GetServiceKeyName`: the count
/// is of characters without the NUL, and a buffer too small gets an empty
/// string.
fn put_name(s: &[u16], buf: u64, count: u64, ansi: bool) -> R<()> {
    let room = ptr::read_u32(count) as usize;
    ptr::write_u32(count, s.len() as u32);
    if buf == 0 || room <= s.len() {
        empty(buf, room, ansi);
        return Err(ERROR_INSUFFICIENT_BUFFER);
    }
    for (i, &u) in s.iter().chain(&[0]).enumerate() {
        if ansi {
            let b = rtl::cp1252::from_unicode(u).unwrap_or(rtl::cp1252::DEFAULT_CHAR);
            GuestPtr::<u8>::new(buf).add(i).write(b);
        } else {
            GuestPtr::<u16>::new(buf).add(i).write(u);
        }
    }
    Ok(())
}

fn empty(buf: u64, room: usize, ansi: bool) {
    if buf != 0 && room != 0 {
        if ansi { ptr::write_u8(buf, 0) } else { ptr::write_u16(buf, 0) }
    }
}

fn names(m: Ptr, name: Ptr, buf: Ptr, count: Ptr, ansi: bool, display: bool) -> R<()> {
    manager(wide(m), 0)?;
    let (buf, count) = (wide(buf), wide(count));
    if count == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let found = if display {
        name_arg(name, ansi).and_then(|n| Ok(read(&n, &key(&n, false)?)?.display))
    } else {
        text(wide(name), ansi, scm::MAX_NAME, ERROR_INVALID_NAME).and_then(|d| {
            let d = d.filter(|d| !d.is_empty()).ok_or(ERROR_INVALID_NAME)?;
            all()?
                .into_iter()
                .find(|e| scm::same(&e.config.display, &d))
                .map(|e| e.name)
                .ok_or(ERROR_SERVICE_DOES_NOT_EXIST)
        })
    };
    match found {
        Ok(s) => put_name(&s, buf, count, ansi),
        Err(e) => {
            empty(buf, ptr::read_u32(count) as usize, ansi);
            Err(e)
        }
    }
}

/// `BOOL GetServiceDisplayNameW(SC_HANDLE hSCManager, LPCWSTR
/// lpServiceName, LPWSTR lpDisplayName, LPDWORD lpcchBuffer)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetServiceDisplayNameW(manager: Ptr, name: Ptr, buf: Ptr, count: Ptr) -> u32 {
    done(names(manager, name, buf, count, false, true))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetServiceDisplayNameA(manager: Ptr, name: Ptr, buf: Ptr, count: Ptr) -> u32 {
    done(names(manager, name, buf, count, true, true))
}

/// `BOOL GetServiceKeyNameW(SC_HANDLE hSCManager, LPCWSTR lpDisplayName,
/// LPWSTR lpServiceName, LPDWORD lpcchBuffer)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetServiceKeyNameW(manager: Ptr, name: Ptr, buf: Ptr, count: Ptr) -> u32 {
    done(names(manager, name, buf, count, false, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetServiceKeyNameA(manager: Ptr, name: Ptr, buf: Ptr, count: Ptr) -> u32 {
    done(names(manager, name, buf, count, true, false))
}

// ---------------------------------------------------------------------------
// Enumeration.

/// `SERVICE_INACTIVE`, the state of every service, and `SERVICE_STATE_ALL`.
const INACTIVE: u32 = 2;
const STATE_ALL: u32 = 3;

/// Where an enumeration's answer goes.
struct Out {
    buf: u64,
    size: u32,
    needed: u64,
    returned: u64,
    resume: u64,
}

/// Write as many of `entries` as fit, and say what the rest needs. `words`
/// is how much of the status an entry has.
fn give<'a>(entries: impl Iterator<Item = &'a Entry>, out: &Out, words: usize, ansi: bool) -> R<()> {
    let put = |p: &mut Pack, e: &Entry| {
        p.string(&e.name).string(&e.config.display);
        status(e.config.ty)[..words].iter().for_each(|&w| {
            p.u32(w);
        });
        p.align(ptr::PTR_BYTES as usize);
    };
    let (mut p, mut rest) = (Pack::new(ansi), Pack::new(ansi));
    let (mut count, mut next) = (0, None);
    let room = if out.buf == 0 { 0 } else { out.size as usize };
    for e in entries {
        if next.is_none() {
            let m = p.mark();
            put(&mut p, e);
            if p.size().map_err(|e| e.0)? <= room {
                count += 1;
                continue;
            }
            p.back(m);
            next = Some(e.index);
        }
        put(&mut rest, e);
    }
    let needed = rest.size().map_err(|e| e.0)?;
    ptr::write_u32(out.needed, needed as u32);
    ptr::write_u32(out.returned, count);
    if count != 0 {
        p.write(GuestPtr::new(out.buf));
    }
    if out.resume != 0 {
        ptr::write_u32(out.resume, next.unwrap_or(0));
    }
    if next.is_some() { Err(ERROR_MORE_DATA) } else { Ok(()) }
}

fn enumerate(m: Ptr, ty: u32, state: u32, group: Option<Units>, out: &Out, words: usize, ansi: bool) -> R<()> {
    manager(wide(m), scm::MANAGER_ENUMERATE)?;
    if ty == 0 || ty & !scm::TYPE_ALL != 0 || !(1..=STATE_ALL).contains(&state) || out.needed == 0 || out.returned == 0
    {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let from = if out.resume == 0 { 0 } else { ptr::read_u32(out.resume) };
    let all = all()?;
    let wanted = |e: &&Entry| {
        e.index >= from
            && e.config.ty & ty & !scm::INTERACTIVE != 0
            && state & INACTIVE != 0
            && group.as_ref().is_none_or(|g| scm::same(g, &e.config.group))
    };
    give(all.iter().filter(wanted), out, words, ansi)
}

fn out(buf: Ptr, size: u32, needed: Ptr, returned: Ptr, resume: Ptr) -> Out {
    Out { buf: wide(buf), size, needed: wide(needed), returned: wide(returned), resume: wide(resume) }
}

/// `BOOL EnumServicesStatusW(SC_HANDLE hSCManager, DWORD dwServiceType,
/// DWORD dwServiceState, LPENUM_SERVICE_STATUSW lpServices, DWORD
/// cbBufSize, LPDWORD pcbBytesNeeded, LPDWORD lpServicesReturned, LPDWORD
/// lpResumeHandle)` (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusW(
    manager: Ptr,
    ty: u32,
    state: u32,
    buf: Ptr,
    size: u32,
    needed: Ptr,
    returned: Ptr,
    resume: Ptr,
) -> u32 {
    done(enumerate(manager, ty, state, None, &out(buf, size, needed, returned, resume), 7, false))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusA(
    manager: Ptr,
    ty: u32,
    state: u32,
    buf: Ptr,
    size: u32,
    needed: Ptr,
    returned: Ptr,
    resume: Ptr,
) -> u32 {
    done(enumerate(manager, ty, state, None, &out(buf, size, needed, returned, resume), 7, true))
}

fn enumerate_ex(m: Ptr, level: u32, ty: u32, state: u32, group: Ptr, out: &Out, ansi: bool) -> R<()> {
    // `SC_ENUM_PROCESS_INFO`.
    if level != 0 {
        manager(wide(m), 0)?;
        return Err(ERROR_INVALID_LEVEL);
    }
    enumerate(m, ty, state, arg(group, ansi, MAX_TEXT)?, out, 9, ansi)
}

/// `BOOL EnumServicesStatusExW(SC_HANDLE hSCManager, SC_ENUM_TYPE
/// InfoLevel, DWORD dwServiceType, DWORD dwServiceState, LPBYTE lpServices,
/// DWORD cbBufSize, LPDWORD pcbBytesNeeded, LPDWORD lpServicesReturned,
/// LPDWORD lpResumeHandle, LPCWSTR pszGroupName)` (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusExW(
    manager: Ptr,
    level: u32,
    ty: u32,
    state: u32,
    buf: Ptr,
    size: u32,
    needed: Ptr,
    returned: Ptr,
    resume: Ptr,
    group: Ptr,
) -> u32 {
    done(enumerate_ex(manager, level, ty, state, group, &out(buf, size, needed, returned, resume), false))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusExA(
    manager: Ptr,
    level: u32,
    ty: u32,
    state: u32,
    buf: Ptr,
    size: u32,
    needed: Ptr,
    returned: Ptr,
    resume: Ptr,
    group: Ptr,
) -> u32 {
    done(enumerate_ex(manager, level, ty, state, group, &out(buf, size, needed, returned, resume), true))
}

fn enumerate_dependents(h: Ptr, state: u32, out: &Out, ansi: bool) -> R<()> {
    let (name, _) = service(wide(h), scm::ENUMERATE_DEPENDENTS)?;
    if !(1..=STATE_ALL).contains(&state) || out.needed == 0 || out.returned == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    drop(held(&name, false)?);
    let all = all()?;
    let order = if state & INACTIVE != 0 { dependents(&all, &name)? } else { Vec::new_in(ProcessHeap::new()) };
    give(order.iter().map(|&i| &all[i]), out, 7, ansi)
}

/// `BOOL EnumDependentServicesW(SC_HANDLE hService, DWORD dwServiceState,
/// LPENUM_SERVICE_STATUSW lpServices, DWORD cbBufSize, LPDWORD
/// pcbBytesNeeded, LPDWORD lpServicesReturned)` (Learn). A service that
/// depends on the service's group does not count (native run 52106714478,
/// D1417).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDependentServicesW(
    service: Ptr,
    state: u32,
    buf: Ptr,
    size: u32,
    needed: Ptr,
    returned: Ptr,
) -> u32 {
    done(enumerate_dependents(service, state, &out(buf, size, needed, returned, 0), false))
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumDependentServicesA(
    service: Ptr,
    state: u32,
    buf: Ptr,
    size: u32,
    needed: Ptr,
    returned: Ptr,
) -> u32 {
    done(enumerate_dependents(service, state, &out(buf, size, needed, returned, 0), true))
}

// ---------------------------------------------------------------------------
// Status and control.

/// `BOOL QueryServiceStatus(SC_HANDLE hService, LPSERVICE_STATUS
/// lpServiceStatus)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceStatus(h: Ptr, out: Ptr) -> u32 {
    done(service(wide(h), scm::QUERY_STATUS).and_then(|(_, ty)| {
        if out == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        write_words(wide(out), &status(ty)[..7]);
        Ok(())
    }))
}

/// `BOOL QueryServiceStatusEx(SC_HANDLE hService, SC_STATUS_TYPE InfoLevel,
/// LPBYTE lpBuffer, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceStatusEx(h: Ptr, level: u32, buf: Ptr, size: u32, needed: Ptr) -> u32 {
    done(within(size).and_then(|()| service(wide(h), scm::QUERY_STATUS)).and_then(|(_, ty)| {
        // `SC_STATUS_PROCESS_INFO`.
        if level != 0 {
            return Err(ERROR_INVALID_LEVEL);
        }
        if needed == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let words = status(ty);
        ptr::write_u32(wide(needed), 4 * words.len() as u32);
        if buf == 0 || size < 4 * words.len() as u32 {
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        write_words(wide(buf), &words);
        Ok(())
    }))
}

/// `StartService`: the checks Learn's errors name, and then
/// `ERROR_SERVICE_NO_THREAD`: minwine has nothing that runs a service
/// (`limit services-start`). The refusal is logged.
fn start(h: Ptr) -> R<()> {
    let (name, _) = service(wide(h), scm::START)?;
    let c = read(&name, &held(&name, false)?).map_err(gone)?;
    if c.start == scm::DISABLED {
        return Err(ERROR_SERVICE_DISABLED);
    }
    let missing = |d: &[u16]| !d.starts_with(&[scm::GROUP]) && key(d, false).and_then(|k| read(d, &k)).is_err();
    if scm::strings(&c.dependencies).any(missing) {
        return Err(ERROR_SERVICE_DEPENDENCY_DELETED);
    }
    log(&name, b"not started: minwine runs no services");
    Err(ERROR_SERVICE_NO_THREAD)
}

/// `BOOL StartServiceW(SC_HANDLE hService, DWORD dwNumServiceArgs, LPCWSTR
/// *lpServiceArgVectors)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceW(service: Ptr, _argc: u32, _argv: Ptr) -> u32 {
    done(start(service))
}

/// `BOOL StartServiceA(SC_HANDLE hService, DWORD dwNumServiceArgs, LPCSTR
/// *lpServiceArgVectors)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceA(service: Ptr, _argc: u32, _argv: Ptr) -> u32 {
    done(start(service))
}

/// The status of a service that a control was sent to, and Learn's error
/// for one that is stopped.
fn control(h: Ptr, code: u32) -> R<([u32; 9], u32)> {
    let access = scm::control_access(code)?;
    let (_, ty) = service(wide(h), access)?;
    Ok((status(ty), scm::ERROR_SERVICE_NOT_ACTIVE))
}

/// `BOOL ControlService(SC_HANDLE hService, DWORD dwControl,
/// LPSERVICE_STATUS lpServiceStatus)` (Learn): the status is filled in, and
/// the service is `ERROR_SERVICE_NOT_ACTIVE`.
#[unsafe(no_mangle)]
pub extern "system" fn ControlService(service: Ptr, code: u32, out: Ptr) -> u32 {
    done(control(service, code).and_then(|(words, e)| {
        if out == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        write_words(wide(out), &words[..7]);
        Err(e)
    }))
}

fn control_ex(h: Ptr, code: u32, level: u32, params: Ptr, ansi: bool) -> R<()> {
    /// `SERVICE_CONTROL_STOP`, `SERVICE_CONTROL_STATUS_REASON_INFO`.
    const STOP: u32 = 1;
    const REASON_INFO: u32 = 1;
    /// Learn: a comment has at most 127 characters.
    const MAX_COMMENT: usize = 127;
    let (words, e) = control(h, code)?;
    if level != REASON_INFO {
        return Err(ERROR_INVALID_LEVEL);
    }
    if params == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let at = GuestPtr::<ServiceControlStatusReasonParams>::new(wide(params));
    let mut p = at.read();
    if code == STOP {
        if !scm::valid_stop_reason(p.reason) {
            return Err(ERROR_INVALID_PARAMETER);
        }
        arg(p.comment, ansi, MAX_COMMENT)?;
    }
    p.service_status = words;
    at.write(p);
    Err(e)
}

/// `BOOL ControlServiceExW(SC_HANDLE hService, DWORD dwControl, DWORD
/// dwInfoLevel, PVOID pControlParams)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn ControlServiceExW(service: Ptr, code: u32, level: u32, params: Ptr) -> u32 {
    done(control_ex(service, code, level, params, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn ControlServiceExA(service: Ptr, code: u32, level: u32, params: Ptr) -> u32 {
    done(control_ex(service, code, level, params, true))
}

// ---------------------------------------------------------------------------
// A service's own side: no process is a service's.

/// `BOOL StartServiceCtrlDispatcherW(const SERVICE_TABLE_ENTRYW
/// *lpServiceStartTable)` (Learn): `ERROR_FAILED_SERVICE_CONTROLLER_CONNECT`,
/// as for any program not started by the manager. A NULL table is
/// `ERROR_INVALID_PARAMETER` (inferred); a first entry without a name or a
/// function `ERROR_INVALID_DATA` (Learn). A process has one try: later calls
/// are `ERROR_SERVICE_ALREADY_RUNNING`, with whatever table (native run
/// 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn StartServiceCtrlDispatcherW(table: Ptr) -> u32 {
    static TRIED: AtomicBool = AtomicBool::new(false);
    if TRIED.load(Ordering::Relaxed) {
        return store::fail(ERROR_SERVICE_ALREADY_RUNNING);
    }
    let table = wide(table);
    if table == 0 {
        return store::fail(ERROR_INVALID_PARAMETER);
    }
    let entry = GuestPtr::<Ptr>::new(table);
    if entry.read() == 0 || entry.add(1).read() == 0 {
        return store::fail(scm::ERROR_INVALID_DATA);
    }
    TRIED.store(true, Ordering::Relaxed);
    store::fail(ERROR_FAILED_SERVICE_CONTROLLER_CONNECT)
}

#[unsafe(no_mangle)]
pub extern "system" fn StartServiceCtrlDispatcherA(table: Ptr) -> u32 {
    StartServiceCtrlDispatcherW(table)
}

/// The answer of the four functions that register a control handler:
/// `ERROR_SERVICE_NOT_IN_EXE` (Learn), as no `StartServiceCtrlDispatcher`
/// table names the service.
fn no_service_of_this_process() -> u64 {
    store::fail(ERROR_SERVICE_NOT_IN_EXE).into()
}

/// `SERVICE_STATUS_HANDLE RegisterServiceCtrlHandlerW(LPCWSTR
/// lpServiceName, LPHANDLER_FUNCTION lpHandlerProc)`.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerW(_name: Ptr, _handler: Ptr) -> u64 {
    no_service_of_this_process()
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerA(_name: Ptr, _handler: Ptr) -> u64 {
    no_service_of_this_process()
}

/// `SERVICE_STATUS_HANDLE RegisterServiceCtrlHandlerExW(LPCWSTR
/// lpServiceName, LPHANDLER_FUNCTION_EX lpHandlerProc, LPVOID lpContext)`.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerExW(_name: Ptr, _handler: Ptr, _context: Ptr) -> u64 {
    no_service_of_this_process()
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterServiceCtrlHandlerExA(_name: Ptr, _handler: Ptr, _context: Ptr) -> u64 {
    no_service_of_this_process()
}

/// `BOOL SetServiceStatus(SERVICE_STATUS_HANDLE hServiceStatus,
/// LPSERVICE_STATUS lpServiceStatus)` (Learn): every handle is
/// `ERROR_INVALID_HANDLE`, which comes before a structure that is not valid
/// (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn SetServiceStatus(_handle: Ptr, _status: Ptr) -> u32 {
    store::fail(ERROR_INVALID_HANDLE)
}

/// `BOOL SetServiceBits(SERVICE_STATUS_HANDLE hServiceStatus, DWORD
/// dwServiceBits, BOOL bSetBitsOn, BOOL bUpdateImmediately)` (Learn): the bits
/// Microsoft keeps for itself are `ERROR_INVALID_DATA`, whatever the handle
/// (native run 52106714478, D1417).
#[unsafe(no_mangle)]
pub extern "system" fn SetServiceBits(_handle: Ptr, bits: u32, _on: u32, _now: u32) -> u32 {
    const RESERVED: u32 = 0xC00F_3F7B;
    store::fail(if bits & RESERVED != 0 { scm::ERROR_INVALID_DATA } else { ERROR_INVALID_HANDLE })
}

/// `BOOL QueryServiceDynamicInformation(SERVICE_STATUS_HANDLE
/// hServiceStatus, DWORD dwInfoLevel, PVOID *ppDynamicInfo)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceDynamicInformation(_handle: Ptr, _level: u32, _info: Ptr) -> u32 {
    store::fail(ERROR_INVALID_HANDLE)
}

// ---------------------------------------------------------------------------
// The database lock, which has had no effect since Windows Vista (Learn).

/// What `LockServiceDatabase` returns. Windows' lock is a handle too; a
/// program only gives it back.
struct Lock(#[expect(dead_code, reason = "gives the lock an address")] u8);
static LOCKS: guest_common::handles::Table<Box<Lock, ProcessHeap>, 64> = guest_common::handles::Table::new();

/// `SC_LOCK LockServiceDatabase(SC_HANDLE hSCManager)` (Learn): "returns a
/// lock but has no other effect".
#[unsafe(no_mangle)]
pub extern "system" fn LockServiceDatabase(m: Ptr) -> u64 {
    handle(manager(wide(m), scm::MANAGER_LOCK).and_then(|()| {
        let b = guest_common::try_box!(Lock(0), ProcessHeap::new()).map_err(|_| NO_MEMORY)?;
        LOCKS.insert(b).map_err(|_| NO_MEMORY)
    }))
}

/// `BOOL UnlockServiceDatabase(SC_LOCK ScLock)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn UnlockServiceDatabase(lock: Ptr) -> u32 {
    done(LOCKS.remove(wide(lock)).map(drop).ok_or(ERROR_INVALID_SERVICE_LOCK))
}

fn lock_status(m: Ptr, buf: Ptr, size: u32, needed: Ptr, ansi: bool) -> R<()> {
    within(size)?;
    manager(wide(m), scm::MANAGER_QUERY_LOCK)?;
    if needed == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut p = Pack::new(ansi);
    p.u32(0).string(&[]).u32(0);
    store::answer(&p, wide(buf), size, wide(needed))
}

/// `BOOL QueryServiceLockStatusW(SC_HANDLE hSCManager,
/// LPQUERY_SERVICE_LOCK_STATUSW lpLockStatus, DWORD cbBufSize, LPDWORD
/// pcbBytesNeeded)` (Learn): never locked, as a lock has no effect.
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceLockStatusW(manager: Ptr, buf: Ptr, size: u32, needed: Ptr) -> u32 {
    done(lock_status(manager, buf, size, needed, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceLockStatusA(manager: Ptr, buf: Ptr, size: u32, needed: Ptr) -> u32 {
    done(lock_status(manager, buf, size, needed, true))
}

// ---------------------------------------------------------------------------
// Security descriptors.

/// Learn's table of the access a service's default descriptor grants to
/// administrators, LocalSystem and local users; its owner and group are
/// LocalSystem (inferred).
const SERVICE_SDDL: &str = "O:SYG:SYD:(A;;0xf01ff;;;BA)(A;;0x201fd;;;SY)(A;;0x2018d;;;AU)";
/// The same table for the manager.
const MANAGER_SDDL: &str = "O:SYG:SYD:(A;;0xf003f;;;BA)(A;;0x20035;;;SY)(A;;0x20015;;;AU)";
const CONTROL_SECURITY: &str = "SYSTEM\\CurrentControlSet\\Control\\ServiceGroupOrder\\Security";

/// What holds an object's descriptor.
fn secured<T>(name: Option<&[u16]>, f: impl FnOnce(&Secured) -> T) -> T {
    match name {
        Some(n) => f(&Secured {
            key: &[Part::Text(SERVICES), Part::Text("\\"), Part::Units(n), Part::Text("\\Security")],
            default: SERVICE_SDDL,
            mapping: &scm::SERVICE_MAPPING,
        }),
        None => {
            f(&Secured { key: &[Part::Text(CONTROL_SECURITY)], default: MANAGER_SDDL, mapping: &scm::MANAGER_MAPPING })
        }
    }
}

/// The parts Learn lets these functions name.
const SECURITY_INFO: u32 = objsec::PARTS;

/// The object behind `h`: a service's name, or the manager.
fn any(h: Ptr, access: u32) -> R<Option<Units>> {
    with(wide(h), |o| {
        if o.access & access != access {
            return Err(ERROR_ACCESS_DENIED);
        }
        o.service.as_deref().map(store::copy_units).transpose()
    })?
}

/// `BOOL QueryServiceObjectSecurity(SC_HANDLE hService,
/// SECURITY_INFORMATION dwSecurityInformation, PSECURITY_DESCRIPTOR
/// lpSecurityDescriptor, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceObjectSecurity(h: Ptr, info: u32, sd: Ptr, size: u32, needed: Ptr) -> u32 {
    done((|| {
        let name = any(h, descriptor::query_access(info & SECURITY_INFO))?;
        if info & SECURITY_INFO == 0 || info & descriptor::LABEL != 0 || needed == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if let Some(n) = &name {
            held(n, false)?;
        }
        let b = secured(name.as_deref(), |s| s.query(info & SECURITY_INFO))?;
        ptr::write_u32(wide(needed), b.len() as u32);
        if sd == 0 || (size as usize) < b.len() {
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        ptr::write_bytes(GuestPtr::new(wide(sd)), &b);
        Ok(())
    })())
}

/// `BOOL SetServiceObjectSecurity(SC_HANDLE hService, SECURITY_INFORMATION
/// dwSecurityInformation, PSECURITY_DESCRIPTOR lpSecurityDescriptor)`
/// (Learn): kept in the service's `Security` subkey. Nothing is checked
/// against it: every program is the prefix's administrator.
#[unsafe(no_mangle)]
pub extern "system" fn SetServiceObjectSecurity(h: Ptr, info: u32, sd: Ptr) -> u32 {
    done((|| {
        let info = info & SECURITY_INFO;
        let name = any(h, descriptor::set_access(info))?;
        if info == 0 || sd == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if let Some(n) = &name {
            held(n, false)?;
        }
        secured(name.as_deref(), |s| s.change(info, wide(sd)))
    })())
}

// ---------------------------------------------------------------------------
// Notifications.

/// `SERVICE_NOTIFY_*`.
mod notify {
    pub const STOPPED: u32 = 0x1;
    /// The seven states, `STOPPED` the first.
    pub const STATES: u32 = 0x7F;
    pub const CREATED: u32 = 0x80;
    pub const DELETED: u32 = 0x100;
    pub const DELETE_PENDING: u32 = 0x200;
}

/// Tell a request that `event` happened: fill its buffer and queue its
/// callback to the thread that asked (Learn: an APC).
fn tell(r: Request, event: u32, ty: u32, names: u64) {
    let at = GuestPtr::<ServiceNotify>::new(r.buffer);
    // Version 1 ends before the trigger and the names.
    let version = ptr::read_u32(r.buffer);
    let mut n = ServiceNotify::default();
    let head = core::mem::offset_of!(ServiceNotify, triggered);
    let whole = version >= 2;
    let size = if whole { core::mem::size_of::<ServiceNotify>() } else { head };
    ptr::copy(ptr::addr_of(&mut n), r.buffer, size as u64);
    n.notification_status = 0;
    n.service_status = status(ty);
    n.triggered = event;
    n.service_names = nt_types::narrow(names);
    ptr::copy(at.addr(), ptr::addr_of(&mut n), size as u64);
    if !whole && names != 0 {
        drop(LocalBlock::from_raw(names));
    }
    /// `THREAD_SET_CONTEXT`.
    const SET_CONTEXT: u32 = 0x10;
    let thread = k::OpenThread(SET_CONTEXT, 0, r.thread);
    if thread != 0 {
        k::QueueUserAPC(wide(n.callback), thread, r.buffer);
        k::CloseHandle(thread);
    }
}

/// Tell the requests of this process on service `of`, or on the manager,
/// about `event` (`limit services-notify`: another process's changes are
/// not seen).
fn announce(of: Option<&[u16]>, event: u32, name: &[u16]) {
    loop {
        let found = OPEN.with(|t| {
            t.iter_mut().flatten().find_map(|o| {
                let same = match (&o.service, of) {
                    (None, None) => true,
                    (Some(a), Some(b)) => scm::same(a, b),
                    _ => false,
                };
                if same && o.request.is_some_and(|r| r.mask & event != 0) {
                    o.request.take().map(|r| (r, o.ty))
                } else {
                    None
                }
            })
        });
        let Some((r, ty)) = found else { return };
        tell(r, event, ty, if of.is_none() { name_list(name, event) } else { 0 });
    }
}

/// `pszServiceNames` (Learn): a list in a `LocalAlloc` block, a created
/// service's name after `/`. 0 without memory.
fn name_list(name: &[u16], event: u32) -> u64 {
    let slash = (event == notify::CREATED).then_some(u16::from(b'/'));
    let Some(b) = LocalBlock::new(2 * (name.len() as u64 + 3)) else { return 0 };
    let out = GuestPtr::<u16>::new(b.addr());
    slash.into_iter().chain(name.iter().copied()).chain([0, 0]).enumerate().for_each(|(i, u)| out.add(i).write(u));
    b.into_raw()
}

/// `DWORD NotifyServiceStatusChangeW(SC_HANDLE hService, DWORD
/// dwNotifyMask, PSERVICE_NOTIFYW pNotifyBuffer)` (Learn): the error is
/// returned. An event of the other kind of handle is `ERROR_INVALID_HANDLE`
/// (native run 52106714478, D1417). A second request on a handle is `ERROR_ALREADY_REGISTERED`
/// (inferred). A service is stopped, so a request for that state is
/// answered at once, but only once for a handle.
#[unsafe(no_mangle)]
pub extern "system" fn NotifyServiceStatusChangeW(h: Ptr, mask: u32, buffer: Ptr) -> u32 {
    let r = (|| {
        let of_manager = with(wide(h), |o| o.service.is_none())?;
        let of_managers = notify::CREATED | notify::DELETED;
        let of_services = notify::STATES | notify::DELETE_PENDING;
        let (access, others) =
            if of_manager { (scm::MANAGER_ENUMERATE, of_services) } else { (scm::QUERY_STATUS, of_managers) };
        any(h, access)?;
        if mask == 0 || mask & !(of_managers | of_services) != 0 || buffer == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if mask & others != 0 {
            return Err(ERROR_INVALID_HANDLE);
        }
        let n = wide(buffer);
        if !matches!(ptr::read_u32(n), 1 | 2) || ptr::read_ptr(n + ptr::PTR_BYTES) == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let request = Request { buffer: n, mask, thread: k::GetCurrentThreadId() };
        let now = with(wide(h), |o| {
            if o.request.is_some() {
                return Err(ERROR_ALREADY_REGISTERED);
            }
            if o.deleted {
                return Err(ERROR_SERVICE_MARKED_FOR_DELETE);
            }
            if mask & notify::STOPPED != 0 && !o.told {
                o.told = true;
                return Ok(Some(o.ty));
            }
            o.request = Some(request);
            Ok(None)
        })??;
        if let Some(ty) = now {
            tell(request, notify::STOPPED, ty, 0);
        }
        Ok(())
    })();
    r.err().unwrap_or(0)
}

/// The A form: the structures are the same, and the names of
/// `SERVICE_NOTIFY_CREATED` and `_DELETED` stay UTF-16 (`limit
/// services-notify`).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyServiceStatusChangeA(h: Ptr, mask: u32, buffer: Ptr) -> u32 {
    NotifyServiceStatusChangeW(h, mask, buffer)
}

/// The name without a suffix, which no header has: the W form (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn NotifyServiceStatusChange(h: Ptr, mask: u32, buffer: Ptr) -> u32 {
    NotifyServiceStatusChangeW(h, mask, buffer)
}

/// `BOOL WaitServiceState(SC_HANDLE hService, DWORD dwNotify, DWORD
/// dwTimeout, HANDLE hCancelEvent)`: wait until the service is in a state of
/// the mask. It is stopped and stays so; any other state ends with the timeout
/// or the event. `winsvc.h` declares a DWORD, but it is TRUE for the state and
/// FALSE for a bad handle, the timeout and the event (native run 52106714478,
/// D1417). The last errors are inferred.
#[unsafe(no_mangle)]
pub extern "system" fn WaitServiceState(h: Ptr, mask: u32, timeout: u32, cancel: SPtr) -> u32 {
    done((|| {
        service(wide(h), scm::QUERY_STATUS)?;
        if mask == 0 || mask & !(notify::STATES | notify::DELETE_PENDING) != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if mask & notify::STOPPED != 0 {
            return Ok(());
        }
        if cancel == 0 {
            k::Sleep(timeout);
            return Err(ERROR_TIMEOUT);
        }
        Err(match k::WaitForSingleObject(wide_s(cancel), timeout) {
            0 => ERROR_CANCELLED,
            258 => ERROR_TIMEOUT,
            _ => ERROR_INVALID_HANDLE,
        })
    })())
}
