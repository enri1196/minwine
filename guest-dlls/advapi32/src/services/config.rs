//! Making, changing and deleting services, and their configuration.

use nt_types::abi::ServiceFailureActions;
use rtl::scm::{self, Account};

use super::database::{self, Database, Entry};
use super::notify::{self, event};
use super::{
    INVALID_IMAGE_HASH, INVALID_LEVEL, MAX_TEXT, OPEN, SERVICE_EXISTS, SERVICE_MARKED_FOR_DELETE, Service, argument,
    handle, service_name, within,
};
use crate::account::Names;
use crate::error::{Win32, done};
use crate::handle::ScHandle;
use crate::imports as k;
use crate::ptr::{self, GuestPtr, GuestSlice, ScAction};
use crate::store::{self, Bytes, Key, Pack, REG_BINARY, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ, Text, Units};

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
    fn new(path: Text, group: Text, dependencies: Text, account: Text, display: Text) -> Result<Texts, Win32> {
        // Any text may be a dependency's name, but a slash is as good as a NUL:
        // it ends one, and at the start of one the list (native runs
        // 52144912557 and 52150693778, D1421).
        const SLASH: u16 = b'/' as u16;
        // A text that ends in a fault ends the call before any is copied.
        [path, group, account].into_iter().for_each(|t| t.touch(MAX_TEXT));
        display.touch(scm::MAX_NAME);
        let mut dependencies = dependencies.list(Win32::INVALID_PARAMETER)?;
        if let Some(list) = &mut dependencies {
            list.iter_mut().filter(|u| **u == SLASH).for_each(|u| *u = 0);
            let empty = (0..list.len()).find(|&i| list[i] == 0 && (i == 0 || list[i - 1] == 0));
            list.truncate(empty.unwrap_or(list.len()));
        }
        Ok(Texts {
            path: argument(path, MAX_TEXT)?,
            group: argument(group, MAX_TEXT)?,
            dependencies,
            account: argument(account, MAX_TEXT)?,
            display: argument(display, scm::MAX_NAME)?,
        })
    }

    /// Store the strings that are given; `ImagePath` may name variables.
    fn write(&self, k: &Key) -> Result<(), Win32> {
        if let Some(p) = &self.path {
            k.set_text("ImagePath", REG_EXPAND_SZ, p)?;
        }
        if let Some(g) = &self.group {
            database::write_text(k, "Group", REG_SZ, g)?;
        }
        if let Some(d) = &self.dependencies {
            database::write_dependencies(k, d)?;
        }
        if let Some(a) = &self.account {
            database::write_text(k, "ObjectName", REG_SZ, a)?;
        }
        match &self.display {
            Some(d) => database::write_text(k, "DisplayName", REG_SZ, d),
            None => Ok(()),
        }
    }
}

/// A new tag in `group` for the service `name`, for `lpdwTagId`:
/// `ERROR_INVALID_PARAMETER` without a group (native run 52144912557,
/// D1421).
fn new_tag(all: &[Entry], name: &[u16], group: &[u16]) -> Result<u32, Win32> {
    if group.is_empty() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let others = all.iter().filter(|e| scm::same(&e.config.group, group) && !scm::same(&e.name, name));
    Ok(scm::next_tag(others.map(|e| e.config.tag)))
}

/// The numbers `CreateService` and `ChangeServiceConfig` take, and where the
/// tag goes that they may ask for.
struct Numbers {
    ty: u32,
    start: u32,
    error: u32,
    tag: GuestPtr<u32>,
}

/// Has a handle of this process deleted the service `name`, and is a handle to
/// it open still?
fn is_marked(name: &[u16]) -> bool {
    OPEN.lock().iter_mut().any(|o| o.deleted && o.is(name))
}

fn create(
    manager: ScHandle,
    name: Text,
    access: u32,
    n: &Numbers,
    texts: Result<Texts, Win32>,
) -> Result<ScHandle, Win32> {
    manager.manager(scm::MANAGER_CREATE)?;
    let name = service_name(name)?;
    let mut texts = texts?;
    let account = texts.account.as_deref().unwrap_or(&[]);
    let local = scm::account(account) == Account::LocalSystem;
    if !scm::valid_config(n.ty, n.start, n.error, local)
        || (texts.path.as_ref().is_none_or(|p| p.is_empty()) && !scm::is_driver(n.ty))
    {
        return Err(Win32::INVALID_PARAMETER);
    }
    if scm::account(account) == Account::Other {
        database::check_account(n.ty, account, &Names::now())?;
    }
    if texts.account.as_ref().is_none_or(|a| a.is_empty()) && !scm::is_driver(n.ty) {
        texts.account = Some(database::local_system()?);
    }
    let database = Database::lock()?;
    if is_marked(&name) {
        return Err(SERVICE_MARKED_FOR_DELETE);
    }
    let all = database.all()?;
    if all.iter().any(|e| scm::same(&e.name, &name)) {
        return Err(SERVICE_EXISTS);
    }
    let display = texts.display.as_deref().filter(|d| !d.is_empty()).unwrap_or(&name);
    database::unique(&all, &name, display)?;
    let group = texts.group.as_deref().unwrap_or(&[]);
    database::no_circle(&all, &name, texts.dependencies.as_deref().unwrap_or(&[]))?;
    let tag = if n.tag.is_null() { None } else { Some(new_tag(&all, &name, group)?) };
    let (k, made) = database.create(&name)?;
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
    let access = scm::granted(access, &scm::SERVICE_MAPPING);
    let opened = write().and_then(|()| ScHandle::open(Some(&name), n.ty, access));
    let h = match opened {
        Ok(h) => h,
        Err(e) => {
            let _ = if made { database.delete(&name) } else { k.remove("Type") };
            return Err(e);
        }
    };
    notify::announce(None, event::CREATED, &name, n.ty);
    drop(database);
    if let Some(t) = tag {
        n.tag.write(t);
    }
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
    manager: ScHandle,
    name: GuestPtr<u16>,
    display: GuestPtr<u16>,
    access: u32,
    ty: u32,
    start: u32,
    error: u32,
    path: GuestPtr<u16>,
    group: GuestPtr<u16>,
    tag: GuestPtr<u32>,
    dependencies: GuestPtr<u16>,
    account: GuestPtr<u16>,
    _password: GuestPtr<u16>,
) -> ScHandle {
    let n = Numbers { ty, start, error, tag };
    Text::from(name).touch(scm::MAX_NAME);
    let texts = Texts::new(path.into(), group.into(), dependencies.into(), account.into(), display.into());
    handle(create(manager, name.into(), access, &n, texts))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn CreateServiceA(
    manager: ScHandle,
    name: GuestPtr<u8>,
    display: GuestPtr<u8>,
    access: u32,
    ty: u32,
    start: u32,
    error: u32,
    path: GuestPtr<u8>,
    group: GuestPtr<u8>,
    tag: GuestPtr<u32>,
    dependencies: GuestPtr<u8>,
    account: GuestPtr<u8>,
    _password: GuestPtr<u8>,
) -> ScHandle {
    let n = Numbers { ty, start, error, tag };
    Text::from(name).touch(scm::MAX_NAME);
    let texts = Texts::new(path.into(), group.into(), dependencies.into(), account.into(), display.into());
    handle(create(manager, name.into(), access, &n, texts))
}

fn change(h: ScHandle, n: &Numbers, texts: Result<Texts, Win32>) -> Result<(), Win32> {
    let name = h.service(scm::CHANGE_CONFIG)?.name;
    let texts = texts?;
    // The names are read before the lock, and only for an account that needs
    // them: a program may call with its heap locked, which reading them waits
    // for (D1421). The service's own account was checked when it was set, but
    // not a driver's.
    let named = |a: &[u16]| scm::account(a) == Account::Other;
    let names = texts.account.as_deref().map_or(n.ty != scm::NO_CHANGE, named).then(Names::now);
    let database = Database::lock()?;
    let (old, k) = database.held_config(&name, true)?;
    let or = |new: u32, old: u32| if new == scm::NO_CHANGE { old } else { new };
    let (ty, start, error) = (or(n.ty, old.ty), or(n.start, old.start), or(n.error, old.error));
    let account = texts.account.as_deref().unwrap_or(&old.account);
    if !scm::valid_config(ty, start, error, scm::account(account) == Account::LocalSystem)
        || texts.path.as_ref().is_some_and(|p| p.is_empty() && !scm::is_driver(ty))
    {
        return Err(Win32::INVALID_PARAMETER);
    }
    if let Some(names) = &names {
        database::check_account(ty, account, names)?;
    }
    let all = database.all()?;
    if let Some(d) = texts.display.as_deref().filter(|d| !d.is_empty()) {
        database::unique(&all, &name, d)?;
    }
    let group = texts.group.as_deref().unwrap_or(&old.group);
    database::no_circle(&all, &name, texts.dependencies.as_deref().unwrap_or(&old.dependencies))?;
    let tag = if n.tag.is_null() { None } else { Some(new_tag(&all, &name, group)?) };
    for (value, new) in [("Type", n.ty), ("Start", n.start), ("ErrorControl", n.error)] {
        if new != scm::NO_CHANGE {
            k.set_dword(value, new)?;
        }
    }
    texts.write(&k)?;
    if let Some(t) = tag {
        k.set_dword("Tag", t)?;
    }
    OPEN.lock().iter_mut().filter(|o| o.is(&name)).for_each(|o| o.ty = ty);
    drop(database);
    if let Some(t) = tag {
        n.tag.write(t);
    }
    Ok(())
}

/// `BOOL ChangeServiceConfigW(SC_HANDLE hService, DWORD dwServiceType,
/// DWORD dwStartType, DWORD dwErrorControl, LPCWSTR lpBinaryPathName,
/// LPCWSTR lpLoadOrderGroup, LPDWORD lpdwTagId, LPCWSTR lpDependencies,
/// LPCWSTR lpServiceStartName, LPCWSTR lpPassword, LPCWSTR lpDisplayName)`
/// (Learn): `SERVICE_NO_CHANGE` and NULL leave a setting as it is.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ChangeServiceConfigW(
    service: ScHandle,
    ty: u32,
    start: u32,
    error: u32,
    path: GuestPtr<u16>,
    group: GuestPtr<u16>,
    tag: GuestPtr<u32>,
    dependencies: GuestPtr<u16>,
    account: GuestPtr<u16>,
    _password: GuestPtr<u16>,
    display: GuestPtr<u16>,
) -> u32 {
    let n = Numbers { ty, start, error, tag };
    let texts = Texts::new(path.into(), group.into(), dependencies.into(), account.into(), display.into());
    done(change(service, &n, texts))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ChangeServiceConfigA(
    service: ScHandle,
    ty: u32,
    start: u32,
    error: u32,
    path: GuestPtr<u8>,
    group: GuestPtr<u8>,
    tag: GuestPtr<u32>,
    dependencies: GuestPtr<u8>,
    account: GuestPtr<u8>,
    _password: GuestPtr<u8>,
    display: GuestPtr<u8>,
) -> u32 {
    let n = Numbers { ty, start, error, tag };
    let texts = Texts::new(path.into(), group.into(), dependencies.into(), account.into(), display.into());
    done(change(service, &n, texts))
}

/// `s` with its environment variables expanded.
fn expand(s: &[u16]) -> Result<Units, Win32> {
    let mut src = store::copy_units(s)?;
    src.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    src.push(0);
    let mut v = store::new_units();
    let mut n = k::ExpandEnvironmentStringsW(ptr::start_of(&src), GuestPtr::null(), 0);
    for _ in 0..4 {
        v.clear();
        v.try_reserve(n as usize).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.resize(n as usize, 0);
        let got = k::ExpandEnvironmentStringsW(ptr::start_of(&src), ptr::start_of_mut(&mut v), n);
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
    p.string(if list.is_empty() { &[0] } else { list });
}

fn query_config(h: ScHandle, buf: GuestPtr<u8>, size: u32, needed: GuestPtr<u32>, ansi: bool) -> Result<(), Win32> {
    within(size)?;
    let name = h.service(scm::QUERY_CONFIG)?.name;
    if needed.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let (c, _) = Database::lock()?.held_config(&name, false)?;
    let mut p = Pack::new(ansi);
    p.u32(c.ty).u32(c.start).u32(c.error).string(&expand(&c.path)?).string(&c.group).u32(c.tag);
    put_list(&mut p, &c.dependencies);
    p.string(&c.account).string(&c.display);
    p.answer(buf, size, needed)
}

/// `BOOL QueryServiceConfigW(SC_HANDLE hService, LPQUERY_SERVICE_CONFIGW
/// lpServiceConfig, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn). The
/// path's variables are expanded (native run 52144912557, D1421). `config` is a buffer of `size`
/// bytes: the structure, and its strings after it.
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfigW(
    service: ScHandle,
    config: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(query_config(service, config, size, needed, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfigA(
    service: ScHandle,
    config: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(query_config(service, config, size, needed, true))
}

/// `SERVICE_CONFIG_*`: what `ChangeServiceConfig2` and `QueryServiceConfig2`
/// are about.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Description,
    FailureActions,
    RequiredPrivileges,
    DelayedAutoStart,
    FailureActionsFlag,
    ServiceSid,
    Preshutdown,
    LaunchProtected,
}

impl Level {
    /// The levels for triggers and the preferred node are
    /// `ERROR_INVALID_LEVEL` (`limit services-config2`).
    fn new(level: u32) -> Result<Level, Win32> {
        Ok(match level {
            1 => Level::Description,
            2 => Level::FailureActions,
            3 => Level::DelayedAutoStart,
            4 => Level::FailureActionsFlag,
            5 => Level::ServiceSid,
            6 => Level::RequiredPrivileges,
            7 => Level::Preshutdown,
            12 => Level::LaunchProtected,
            _ => return Err(INVALID_LEVEL),
        })
    }

    /// The registry value of a level that is one word, and the word of a
    /// service without it (Learn: 10 seconds before a shutdown).
    fn word(self) -> Option<(&'static str, u32)> {
        Some(match self {
            Level::DelayedAutoStart => ("DelayedAutostart", 0),
            Level::FailureActionsFlag => ("FailureActionsOnNonCrashFailures", 0),
            Level::ServiceSid => ("ServiceSidType", 0),
            Level::Preshutdown => ("PreshutdownTimeout", 10_000),
            Level::LaunchProtected => ("LaunchProtected", 0),
            Level::Description | Level::FailureActions | Level::RequiredPrivileges => return None,
        })
    }
}

/// `SERVICE_FAILURE_ACTIONS`, copied. A string or a list that is `None` stays
/// as it is.
struct Failure {
    reset: u32,
    message: Option<Units>,
    command: Option<Units>,
    /// Each action's type and delay.
    actions: Option<Bytes>,
}

impl Failure {
    /// `rights` are those of the handle: an action that restarts the service
    /// needs the right to start it.
    fn copy(at: GuestPtr<ServiceFailureActions>, rights: u32, ansi: bool) -> Result<Failure, Win32> {
        /// `SC_ACTION_RESTART`, `SC_ACTION_OWN_RESTART` the last.
        const RESTART: u32 = 1;
        const LAST: u32 = 4;
        let a = at.read_once();
        let text = |p| Text::of(ptr::field_at::<u8>(p), ansi);
        [a.reboot_message, a.command].into_iter().for_each(|p| text(p).touch(MAX_TEXT));
        if a.count as usize <= scm::MAX_ACTIONS {
            let size = size_of::<ScAction>() * a.count as usize;
            store::touch(GuestSlice::new(ptr::field_at::<u8>(a.actions), size));
        }
        let text = |p| argument(text(p), MAX_TEXT);
        let (message, command) = (text(a.reboot_message)?, text(a.command)?);
        let mut actions = None;
        if a.actions != 0 {
            if a.count as usize > scm::MAX_ACTIONS {
                return Err(Win32::INVALID_PARAMETER);
            }
            let given = GuestSlice::new(ptr::field_at::<ScAction>(a.actions), a.count as usize);
            let mut v = store::new_bytes();
            v.try_reserve_exact(size_of::<ScAction>() * given.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            for ScAction { kind, delay } in given.iter() {
                match kind {
                    RESTART if rights & scm::START == 0 => return Err(Win32::ACCESS_DENIED),
                    0..=LAST => v.extend([kind, delay].iter().flat_map(|w| w.to_le_bytes())),
                    _ => return Err(Win32::INVALID_PARAMETER),
                }
            }
            actions = Some(v);
        }
        Ok(Failure { reset: a.reset_period, message, command, actions })
    }

    fn write(&self, k: &Key) -> Result<(), Win32> {
        if let Some(m) = &self.message {
            database::write_text(k, "RebootMessage", REG_SZ, m)?;
        }
        if let Some(c) = &self.command {
            database::write_text(k, "FailureCommand", REG_SZ, c)?;
        }
        let Some(actions) = &self.actions else { return Ok(()) };
        // Learn: no actions, but a pointer, deletes them and the period.
        if actions.is_empty() {
            return k.remove("FailureActions");
        }
        let has = |v: &str| Ok::<_, Win32>(k.string(v)?.is_some_and(|s| !s.is_empty()));
        let count = (actions.len() / size_of::<ScAction>()) as u32;
        let head = scm::failure_header(self.reset, has("RebootMessage")?, has("FailureCommand")?, count);
        let mut v = store::new_bytes();
        v.try_reserve_exact(head.len() + actions.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.extend_from_slice(&head);
        v.extend_from_slice(actions);
        k.set("FailureActions", REG_BINARY, &v)
    }
}

/// What `ChangeServiceConfig2` is to change, copied from the program.
enum Change {
    Nothing,
    Word(&'static str, u32),
    Description(Units),
    /// `None` takes the list away.
    Privileges(Option<Units>),
    Failure(Failure),
}

impl Change {
    /// `info` is a structure that `level` names; each but `Failure`'s begins
    /// with its only field.
    fn copy(level: Level, info: GuestPtr<u8>, rights: u32, ansi: bool) -> Result<Change, Win32> {
        if info.is_null() {
            return Ok(Change::Nothing);
        }
        if let Some((value, _)) = level.word() {
            let v = info.cast::<u32>().read_once();
            return Ok(Change::Word(
                value,
                match level {
                    Level::DelayedAutoStart | Level::FailureActionsFlag => u32::from(v != 0),
                    // `SERVICE_SID_TYPE_NONE`, `_UNRESTRICTED`, `_RESTRICTED`.
                    Level::ServiceSid if !matches!(v, 0 | 1 | 3) => return Err(Win32::INVALID_PARAMETER),
                    // Learn: a protected service's image is signed with a special
                    // certificate, which nothing here checks.
                    Level::LaunchProtected if v != 0 => return Err(INVALID_IMAGE_HASH),
                    _ => v,
                },
            ));
        }
        let text = || Text::of(info.cast::<GuestPtr<u8>>().read(), ansi);
        Ok(match level {
            Level::Description => argument(text(), MAX_TEXT)?.map_or(Change::Nothing, Change::Description),
            Level::RequiredPrivileges => {
                Change::Privileges(text().list(Win32::INVALID_PARAMETER)?.filter(|p| !p.is_empty()))
            }
            _ => Change::Failure(Failure::copy(info.cast(), rights, ansi)?),
        })
    }

    fn write(&self, k: &Key) -> Result<(), Win32> {
        match self {
            Change::Nothing => Ok(()),
            Change::Word(value, v) => k.set_dword(value, *v),
            Change::Description(d) => database::write_text(k, "Description", REG_SZ, d),
            Change::Privileges(Some(p)) => k.set_text("RequiredPrivileges", REG_MULTI_SZ, p),
            Change::Privileges(None) => k.remove("RequiredPrivileges"),
            Change::Failure(f) => f.write(k),
        }
    }
}

fn change2(h: ScHandle, level: u32, info: GuestPtr<u8>, ansi: bool) -> Result<(), Win32> {
    let Service { name, access, .. } = h.service(scm::CHANGE_CONFIG)?;
    let change = Change::copy(Level::new(level)?, info, access, ansi);
    let database = Database::lock()?;
    // A deleted service comes before what is wrong with the change.
    let k = database.held(&name, true)?;
    change?.write(&k)
}

/// `BOOL ChangeServiceConfig2W(SC_HANDLE hService, DWORD dwInfoLevel,
/// LPVOID lpInfo)` (Learn): a NULL `lpInfo` changes nothing.
#[unsafe(no_mangle)]
pub extern "system" fn ChangeServiceConfig2W(service: ScHandle, level: u32, info: GuestPtr<u8>) -> u32 {
    done(change2(service, level, info, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn ChangeServiceConfig2A(service: ScHandle, level: u32, info: GuestPtr<u8>) -> u32 {
    done(change2(service, level, info, true))
}

/// The structure of `level` for the service that `k` is the key of.
fn describe(k: &Key, level: Level, ansi: bool) -> Result<Pack, Win32> {
    let mut p = Pack::new(ansi);
    if let Some((value, default)) = level.word() {
        p.u32(k.dword(value)?.unwrap_or(default));
        return Ok(p);
    }
    match level {
        Level::Description => {
            p.maybe(k.string("Description")?.as_deref());
        }
        Level::RequiredPrivileges => match k.strings("RequiredPrivileges")? {
            Some(v) => put_list(&mut p, &v),
            None => {
                p.null();
            }
        },
        _ => {
            let stored = k.binary("FailureActions")?;
            let (reset, actions) = stored.as_deref().and_then(scm::failure_actions).unwrap_or((0, &[]));
            p.u32(reset);
            p.maybe(k.string("RebootMessage")?.as_deref());
            p.maybe(k.string("FailureCommand")?.as_deref());
            p.u32((actions.len() / size_of::<ScAction>()) as u32);
            if actions.is_empty() {
                p.null()
            } else {
                p.data(actions, align_of::<ScAction>())
            };
        }
    }
    Ok(p)
}

fn query2(
    h: ScHandle,
    level: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    ansi: bool,
) -> Result<(), Win32> {
    within(size)?;
    let name = h.service(scm::QUERY_CONFIG)?.name;
    if needed.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let database = Database::lock()?;
    let k = database.held(&name, false)?;
    let answer = describe(&k, Level::new(level)?, ansi)?;
    drop(database);
    answer.answer(buf, size, needed)
}

/// `BOOL QueryServiceConfig2W(SC_HANDLE hService, DWORD dwInfoLevel,
/// LPBYTE lpBuffer, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfig2W(
    service: ScHandle,
    level: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(query2(service, level, buf, size, needed, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn QueryServiceConfig2A(
    service: ScHandle,
    level: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(query2(service, level, buf, size, needed, true))
}

fn delete(h: ScHandle) -> Result<(), Win32> {
    let service = h.service(scm::DELETE)?;
    let name = &service.name;
    let database = Database::lock()?;
    if is_marked(name) {
        return Err(SERVICE_MARKED_FOR_DELETE);
    }
    let ty = database.held(name, true)?.dword("Type")?.unwrap_or(service.ty);
    database.delete(name)?;
    OPEN.lock().iter_mut().filter(|o| o.is(name)).for_each(|o| o.deleted = true);
    notify::announce(Some(name), event::DELETE_PENDING, name, ty);
    notify::announce(None, event::DELETED, name, ty);
    Ok(())
}

/// `BOOL DeleteService(SC_HANDLE hService)` (Learn). The registry key goes
/// at once, not when the last handle closes, so that a process that ends
/// with a handle open leaves nothing; until its handles are closed the name
/// cannot be created again in this process, and its configuration is
/// `ERROR_SERVICE_MARKED_FOR_DELETE` (`limit services-delete`).
#[unsafe(no_mangle)]
pub extern "system" fn DeleteService(service: ScHandle) -> u32 {
    done(delete(service))
}
