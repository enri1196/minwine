//! The services' names, and which there are.

use rtl::scm;

use super::database::{self, Database, Entry};
use super::{INVALID_ADDRESS, INVALID_LEVEL, MAX_TEXT, SERVICE_DOES_NOT_EXIST, argument, control, service_name};
use crate::error::{Win32, done};
use crate::handle::ScHandle;
use crate::ptr::{GuestPtr, PTR_BYTES};
use crate::store::{Pack, Text, Units};

/// The program's buffer of `*count` characters for a name.
#[derive(Clone, Copy)]
struct Room {
    buf: Text,
    count: GuestPtr<u32>,
}

impl Room {
    /// Write `s`: the count is of characters without the NUL, and a buffer too
    /// small gets an empty string.
    fn put(self, s: &[u16]) -> Result<(), Win32> {
        let room = self.count.read_once();
        self.count.write(s.len() as u32);
        if self.buf.is_null() || room as usize <= s.len() {
            self.empty(room);
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        s.iter().chain(&[0]).enumerate().for_each(|(i, &u)| self.buf.put(i, u));
        Ok(())
    }

    fn empty(self, room: u32) {
        if !self.buf.is_null() && room != 0 {
            self.buf.put(0, 0);
        }
    }

    /// The name that was found, or an empty one.
    fn answer(self, found: Result<Units, Win32>) -> Result<(), Win32> {
        match found {
            Ok(s) => self.put(&s),
            Err(e) => {
                self.empty(self.count.read());
                Err(e)
            }
        }
    }
}

fn display_name(manager: ScHandle, name: Text, out: Room) -> Result<(), Win32> {
    manager.manager(0)?;
    if out.count.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    out.answer(service_name(name).and_then(|n| Ok(Database::lock()?.config(&n)?.display)))
}

fn key_name(manager: ScHandle, display: Text, out: Room) -> Result<(), Win32> {
    manager.manager(0)?;
    if out.count.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let find = |display: Option<Units>| {
        // As Windows: no name at all is an address that is none, and an empty one
        // is nobody's (native run 52146788941, D1421).
        let display = display.ok_or(INVALID_ADDRESS)?;
        let mut all = Database::lock()?.all()?.into_iter();
        all.find(|e| scm::same(&e.config.display, &display))
            .filter(|_| !display.is_empty())
            .map(|e| e.name)
            .ok_or(SERVICE_DOES_NOT_EXIST)
    };
    out.answer(display.copy(scm::MAX_NAME, Win32::INVALID_NAME).and_then(find))
}

/// `BOOL GetServiceDisplayNameW(SC_HANDLE hSCManager, LPCWSTR
/// lpServiceName, LPWSTR lpDisplayName, LPDWORD lpcchBuffer)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetServiceDisplayNameW(
    manager: ScHandle,
    name: GuestPtr<u16>,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
) -> u32 {
    done(display_name(manager, name.into(), Room { buf: buf.into(), count }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetServiceDisplayNameA(
    manager: ScHandle,
    name: GuestPtr<u8>,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
) -> u32 {
    done(display_name(manager, name.into(), Room { buf: buf.into(), count }))
}

/// `BOOL GetServiceKeyNameW(SC_HANDLE hSCManager, LPCWSTR lpDisplayName,
/// LPWSTR lpServiceName, LPDWORD lpcchBuffer)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetServiceKeyNameW(
    manager: ScHandle,
    display: GuestPtr<u16>,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
) -> u32 {
    done(key_name(manager, display.into(), Room { buf: buf.into(), count }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetServiceKeyNameA(
    manager: ScHandle,
    display: GuestPtr<u8>,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
) -> u32 {
    done(key_name(manager, display.into(), Room { buf: buf.into(), count }))
}

/// `SERVICE_INACTIVE`, the state of every service, and `SERVICE_STATE_ALL`.
const INACTIVE: u32 = 2;
const STATE_ALL: u32 = 3;

/// How an entry of the answer has the service's status.
#[derive(Clone, Copy)]
enum Status {
    /// `SERVICE_STATUS`, in an `ENUM_SERVICE_STATUS`.
    Plain,
    /// `SERVICE_STATUS_PROCESS`, in an `ENUM_SERVICE_STATUS_PROCESS`.
    Process,
}

/// Where an enumeration's answer goes, and in which form.
struct Out {
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
    /// NULL for a list that has none.
    resume: GuestPtr<u32>,
    status: Status,
    ansi: bool,
}

impl Out {
    fn valid(&self) -> bool {
        !self.needed.is_null() && !self.returned.is_null()
    }

    fn put(&self, p: &mut Pack, e: &Entry) {
        p.string(&e.name).string(&e.config.display);
        let s = control::stopped(e.config.ty);
        let t = s.status;
        for w in [t.ty, t.state, t.accepted, t.exit_code, t.specific_exit_code, t.check_point, t.wait_hint] {
            p.u32(w);
        }
        if let Status::Process = self.status {
            p.u32(s.process).u32(s.flags);
        }
        p.align(PTR_BYTES as usize);
    }

    /// Write as many of `entries` as fit, and say what the rest needs.
    fn give<'a>(&self, entries: impl Iterator<Item = &'a Entry>) -> Result<(), Win32> {
        let (mut p, mut rest) = (Pack::new(self.ansi), Pack::new(self.ansi));
        let (mut count, mut next) = (0, None);
        let room = if self.buf.is_null() { 0 } else { self.size as usize };
        for e in entries {
            if next.is_none() {
                let m = p.mark();
                self.put(&mut p, e);
                if p.size()? <= room {
                    count += 1;
                    continue;
                }
                p.back(m);
                next = Some(e.index);
            }
            self.put(&mut rest, e);
        }
        let needed = rest.size()?;
        self.needed.write(needed as u32);
        self.returned.write(count);
        if count != 0 {
            p.write(self.buf);
        }
        if !self.resume.is_null() {
            self.resume.write(next.unwrap_or(0));
        }
        if next.is_some() { Err(Win32::MORE_DATA) } else { Ok(()) }
    }
}

/// The services asked for.
struct Wanted {
    ty: u32,
    state: u32,
    group: Option<Units>,
}

fn enumerate(manager: ScHandle, wanted: &Wanted, out: &Out) -> Result<(), Win32> {
    manager.manager(scm::MANAGER_ENUMERATE)?;
    let Wanted { ty, state, ref group } = *wanted;
    if ty == 0 || ty & !scm::TYPE_ALL != 0 || !(1..=STATE_ALL).contains(&state) || !out.valid() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let from = if out.resume.is_null() { 0 } else { out.resume.read() };
    let all = Database::lock()?.all()?;
    let is_wanted = |e: &&Entry| {
        e.index >= from
            && e.config.ty & ty & !scm::INTERACTIVE != 0
            && state & INACTIVE != 0
            && group.as_ref().is_none_or(|g| scm::same(g, &e.config.group))
    };
    out.give(all.iter().filter(is_wanted))
}

/// `BOOL EnumServicesStatusW(SC_HANDLE hSCManager, DWORD dwServiceType,
/// DWORD dwServiceState, LPENUM_SERVICE_STATUSW lpServices, DWORD
/// cbBufSize, LPDWORD pcbBytesNeeded, LPDWORD lpServicesReturned, LPDWORD
/// lpResumeHandle)` (Learn). `buf` is a buffer of `size` bytes: the structures,
/// and their strings after them.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusW(
    manager: ScHandle,
    ty: u32,
    state: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
    resume: GuestPtr<u32>,
) -> u32 {
    let out = Out { buf, size, needed, returned, resume, status: Status::Plain, ansi: false };
    done(enumerate(manager, &Wanted { ty, state, group: None }, &out))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusA(
    manager: ScHandle,
    ty: u32,
    state: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
    resume: GuestPtr<u32>,
) -> u32 {
    let out = Out { buf, size, needed, returned, resume, status: Status::Plain, ansi: true };
    done(enumerate(manager, &Wanted { ty, state, group: None }, &out))
}

fn enumerate_ex(manager: ScHandle, level: u32, ty: u32, state: u32, group: Text, out: &Out) -> Result<(), Win32> {
    /// `SC_ENUM_PROCESS_INFO`.
    const PROCESS_INFO: u32 = 0;
    if level != PROCESS_INFO {
        manager.manager(0)?;
        return Err(INVALID_LEVEL);
    }
    enumerate(manager, &Wanted { ty, state, group: argument(group, MAX_TEXT)? }, out)
}

/// `BOOL EnumServicesStatusExW(SC_HANDLE hSCManager, SC_ENUM_TYPE
/// InfoLevel, DWORD dwServiceType, DWORD dwServiceState, LPBYTE lpServices,
/// DWORD cbBufSize, LPDWORD pcbBytesNeeded, LPDWORD lpServicesReturned,
/// LPDWORD lpResumeHandle, LPCWSTR pszGroupName)` (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusExW(
    manager: ScHandle,
    level: u32,
    ty: u32,
    state: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
    resume: GuestPtr<u32>,
    group: GuestPtr<u16>,
) -> u32 {
    let out = Out { buf, size, needed, returned, resume, status: Status::Process, ansi: false };
    done(enumerate_ex(manager, level, ty, state, group.into(), &out))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn EnumServicesStatusExA(
    manager: ScHandle,
    level: u32,
    ty: u32,
    state: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
    resume: GuestPtr<u32>,
    group: GuestPtr<u8>,
) -> u32 {
    let out = Out { buf, size, needed, returned, resume, status: Status::Process, ansi: true };
    done(enumerate_ex(manager, level, ty, state, group.into(), &out))
}

fn enumerate_dependents(h: ScHandle, state: u32, out: &Out) -> Result<(), Win32> {
    let name = h.service(scm::ENUMERATE_DEPENDENTS)?.name;
    if !(1..=STATE_ALL).contains(&state) || !out.valid() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let database = Database::lock()?;
    drop(database.held(&name, false)?);
    let all = database.all()?;
    drop(database);
    let order = database::dependents(&all, &name)?;
    let shown = if state & INACTIVE != 0 { &order[..] } else { &[] };
    out.give(shown.iter().map(|&i| &all[i]))
}

/// `BOOL EnumDependentServicesW(SC_HANDLE hService, DWORD dwServiceState,
/// LPENUM_SERVICE_STATUSW lpServices, DWORD cbBufSize, LPDWORD
/// pcbBytesNeeded, LPDWORD lpServicesReturned)` (Learn). A service that
/// depends on the service's group does not count (native run 52106714478,
/// D1417).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDependentServicesW(
    service: ScHandle,
    state: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
) -> u32 {
    let out = Out { buf, size, needed, returned, resume: GuestPtr::null(), status: Status::Plain, ansi: false };
    done(enumerate_dependents(service, state, &out))
}

#[unsafe(no_mangle)]
pub extern "system" fn EnumDependentServicesA(
    service: ScHandle,
    state: u32,
    buf: GuestPtr<u8>,
    size: u32,
    needed: GuestPtr<u32>,
    returned: GuestPtr<u32>,
) -> u32 {
    let out = Out { buf, size, needed, returned, resume: GuestPtr::null(), status: Status::Plain, ansi: true };
    done(enumerate_dependents(service, state, &out))
}
