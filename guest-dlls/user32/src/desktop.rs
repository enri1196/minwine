//! Window stations and desktops (M11, P13, D1317).
//!
//! They are named NT objects of the prefix, so that a name one process gives
//! is found by the others: each window station is an object directory in
//! [`ROOT`], and each desktop in it an event under the desktop's name; an
//! HWINSTA and an HDESK are those objects' handles, which programs can
//! duplicate and inherit. Each process has `WinSta0` and its desktop `Default`,
//! as the programs of a logged-on user have.
//!
//! `WinSta0\Default` is the only desktop with windows and input. Another one is
//! made, named, opened, listed and closed, but no thread can be put on it and
//! it can't be switched to: SetThreadDesktop and SwitchDesktop fail for it and
//! say so in the log. A process's window station can be another one; its
//! windows, clipboard and atoms stay where they are (`limit
//! user32-winsta-scope`). None of this is the host's session or its screen
//! lock.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{BuffPtr, ObjectAttributes, Plain, SecurityAttributes, UnicodeString};
use nt_types::token::{TokenStatistics, class as token_class};
use nt_types::{Ptr, SPtr};

use crate::old::dde::Units;
use crate::old::focus;
use crate::old::imports::{self as k, HeapBlock, ProcessHeap};
use crate::old::proc::{a_to_w, w_to_a};
use crate::old::ptr::{self, GuestFn, GuestPtr};

const ERROR_INVALID_FUNCTION: u32 = 1;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_INVALID_NAME: u32 = 123;
const ERROR_BAD_PATHNAME: u32 = 161;
const ERROR_BUSY: u32 = 170;

/// The directory of the window stations, minwine's own.
const ROOT: &str = r"\Sessions\1\BaseNamedObjects\MinwineWindowStations";
const INTERACTIVE: &str = "WinSta0";
const DEFAULT: &str = "Default";

const OBJ_INHERIT: u32 = 0x2;
const OBJ_CASE_INSENSITIVE: u32 = 0x40;
const OBJ_OPENIF: u32 = 0x80;
const DIRECTORY_ALL_ACCESS: u32 = 0xF_000F;
const EVENT_ALL_ACCESS: u32 = 0x1F_0003;

fn fail(e: u32) -> u64 {
    ptr::set_last_error(e);
    0
}

fn log(line: &[u8]) {
    guest_common::log::log(&[b"desktop: ", line]);
}

// ------------------------------------------------------------ the objects

/// What a call makes or opens of the NT object.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Open,
    Create,
    CreateOnly,
}

fn units(s: &str) -> Units {
    let mut v = Vec::new_in(ProcessHeap::new());
    if v.try_reserve(s.len()).is_ok() {
        v.extend(s.encode_utf16());
    }
    v
}

/// The object `name` in directory `root` (0: a full name): a window station
/// (`directory`) or a desktop. Names are case-insensitive (Learn).
fn object(root: u64, name: &[u16], directory: bool, how: How, inherit: bool) -> Result<u64, u32> {
    if name.len() > 0x7FFE {
        return Err(ERROR_INVALID_NAME);
    }
    let mut us = UnicodeString::counted(BuffPtr::new(name.as_ptr() as u64), name.len());
    let attributes =
        OBJ_CASE_INSENSITIVE | if inherit { OBJ_INHERIT } else { 0 } | if how == How::Create { OBJ_OPENIF } else { 0 };
    let mut oa = ObjectAttributes::new(ptr::addr_of(&mut us), attributes);
    oa.root_directory = nt_types::narrow(root);
    let mut h: SPtr = 0;
    let (out, oa) = (ptr::addr_of(&mut h), ptr::addr_of(&mut oa));
    let status = match (directory, how) {
        (true, How::Open) => k::NtOpenDirectoryObject(out, DIRECTORY_ALL_ACCESS, oa),
        (true, _) => k::NtCreateDirectoryObject(out, DIRECTORY_ALL_ACCESS, oa),
        (false, How::Open) => k::NtOpenEvent(out, EVENT_ALL_ACCESS, oa),
        // NotificationEvent; nothing signals it.
        (false, _) => k::NtCreateEvent(out, EVENT_ALL_ACCESS, oa, 0, 0),
    };
    if status & 0x8000_0000 != 0 {
        return Err(k::RtlNtStatusToDosError(status));
    }
    Ok(nt_types::wide_s(h))
}

/// The handle `slot` keeps, made at the first call and never closed.
fn once(slot: &AtomicU64, make: impl FnOnce() -> Result<u64, u32>) -> Result<u64, u32> {
    let h = slot.load(Ordering::Acquire);
    if h != 0 {
        return Ok(h);
    }
    let made = make()?;
    Ok(match slot.compare_exchange(0, made, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => made,
        Err(first) => {
            k::CloseHandle(made);
            first
        }
    })
}

static ROOT_HANDLE: AtomicU64 = AtomicU64::new(0);
/// `WinSta0` and `Default`: the handles GetProcessWindowStation and
/// GetThreadDesktop give.
static WINSTA0: AtomicU64 = AtomicU64::new(0);
static DESKTOP: AtomicU64 = AtomicU64::new(0);
/// The window station SetProcessWindowStation set; 0 for `WinSta0`.
static STATION: AtomicU64 = AtomicU64::new(0);

fn root() -> Result<u64, u32> {
    once(&ROOT_HANDLE, || object(0, &units(ROOT), true, How::Create, false))
}

fn winsta0() -> Result<u64, u32> {
    once(&WINSTA0, || object(root()?, &units(INTERACTIVE), true, How::Create, false))
}

fn default_desktop() -> Result<u64, u32> {
    once(&DESKTOP, || object(winsta0()?, &units(DEFAULT), false, How::Create, false))
}

/// This process's window station.
fn station() -> Result<u64, u32> {
    match STATION.load(Ordering::Acquire) {
        0 => {
            // With its desktop, which is there from the start.
            default_desktop()?;
            winsta0()
        }
        h => Ok(h),
    }
}

/// A window station, or a desktop of one, by name.
struct Named {
    station: Units,
    desktop: Option<Units>,
}

fn same(a: &[u16], b: &str) -> bool {
    let lower = |u: u16| if (0x41..=0x5A).contains(&u) { u | 0x20 } else { u };
    a.len() == b.len() && a.iter().zip(b.bytes()).all(|(&x, y)| lower(x) == lower(u16::from(y)))
}

impl Named {
    fn interactive(&self) -> bool {
        same(&self.station, INTERACTIVE)
    }

    /// The desktop with the windows and the input.
    fn input(&self) -> bool {
        self.interactive() && self.desktop.as_deref().is_some_and(|d| same(d, DEFAULT))
    }
}

/// What handle `h` is; `None` for any other object, and for no handle.
fn named(h: u64) -> Option<Named> {
    const OBJECT_NAME_INFORMATION: u32 = 1;
    if h == 0 {
        return None;
    }
    let mut size = 1024u32;
    let block = loop {
        let block = HeapBlock::new(u64::from(size))?;
        let mut need = 0u32;
        let status = k::NtQueryObject(h, OBJECT_NAME_INFORMATION, block.addr(), size, ptr::addr_of(&mut need));
        if status == 0 {
            break block;
        }
        if need <= size {
            return None;
        }
        size = need;
    };
    let us = GuestPtr::<UnicodeString>::new(block.addr()).read();
    let full = copy(us)?;
    let below = full.get(ROOT.len()..)?;
    if !same(&full[..ROOT.len()], ROOT) || below.first() != Some(&u16::from(b'\\')) {
        return None;
    }
    let mut parts = below[1..].split(|&u| u == u16::from(b'\\'));
    let own = |s: &[u16]| {
        let mut v = Vec::new_in(ProcessHeap::new());
        v.try_reserve(s.len()).ok()?;
        v.extend_from_slice(s);
        Some(v)
    };
    let station = own(parts.next()?)?;
    let desktop = match parts.next() {
        Some(d) => Some(own(d)?),
        None => None,
    };
    parts.next().is_none().then_some(Named { station, desktop })
}

/// What keeps the security descriptor of `h` apart from the others': its
/// name, as the object has it, and whether it is a desktop.
pub(crate) fn identity(h: u64) -> Option<(Units, bool)> {
    let n = named(h)?;
    let mut name = n.station;
    if let Some(d) = &n.desktop {
        name.try_reserve(d.len() + 1).ok()?;
        name.push(u16::from(b'\\'));
        name.extend_from_slice(d);
    }
    Some((name, n.desktop.is_some()))
}

/// The units of `us`.
fn copy(us: UnicodeString) -> Option<Units> {
    let n = usize::from(us.length) / 2;
    let at = GuestPtr::<u16>::new(us.buffer.addr());
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve(n).ok()?;
    v.extend((0..n).map(|i| at.add(i).read()));
    Some(v)
}

fn station_of(h: u64) -> Option<Named> {
    named(h).filter(|n| n.desktop.is_none())
}

fn desktop_of(h: u64) -> Option<Named> {
    named(h).filter(|n| n.desktop.is_some())
}

/// The name at `p`, without its NUL; empty for NULL. A backslash is
/// ERROR_BAD_PATHNAME (native run r2 for CreateDesktop, D1419; inferred for the
/// others: Learn only says there can be none).
fn name_at(p: u64) -> Result<Units, u32> {
    let mut v = Vec::new_in(ProcessHeap::new());
    if p == 0 {
        return Ok(v);
    }
    let n = ptr::wcslen(p);
    v.try_reserve(n).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    v.extend((0..n).map(|i| GuestPtr::<u16>::new(p).add(i).read()));
    if v.contains(&u16::from(b'\\')) { Err(ERROR_BAD_PATHNAME) } else { Ok(v) }
}

fn inherits(sa: u64) -> bool {
    let sa = GuestPtr::<SecurityAttributes>::new(sa);
    !sa.is_null() && field!(sa, SecurityAttributes.inherit_handle).read() != 0
}

/// `f` with the ANSI string at `s` in UTF-16.
fn widened(s: u64, f: impl FnOnce(u64) -> u64) -> u64 {
    if s == 0 {
        return f(0);
    }
    match a_to_w(s) {
        Some(w) => f(w.addr()),
        None => fail(ERROR_NOT_ENOUGH_MEMORY),
    }
}

fn answer(r: Result<u64, u32>) -> u64 {
    r.unwrap_or_else(fail)
}

// ------------------------------------------------------------ window stations

/// This process token's logon session, and whether it is elevated.
fn token() -> Result<([u32; 2], bool), u32> {
    const TOKEN_QUERY: u32 = 8;
    let mut token: SPtr = 0;
    let status = k::NtOpenProcessToken(u64::MAX, TOKEN_QUERY, ptr::addr_of(&mut token));
    if status != 0 {
        return Err(k::RtlNtStatusToDosError(status));
    }
    let token = nt_types::wide_s(token);
    let (mut s, mut elevated, mut need) = (TokenStatistics::default(), 0u32, 0u32);
    let size = TokenStatistics::SIZE as u32;
    let mut status =
        k::NtQueryInformationToken(token, token_class::STATISTICS, ptr::addr_of(&mut s), size, ptr::addr_of(&mut need));
    if status == 0 {
        status = k::NtQueryInformationToken(
            token,
            token_class::ELEVATION,
            ptr::addr_of(&mut elevated),
            4,
            ptr::addr_of(&mut need),
        );
    }
    k::CloseHandle(token);
    if status != 0 { Err(k::RtlNtStatusToDosError(status)) } else { Ok((s.authentication_id, elevated != 0)) }
}

fn create_station(name: u64, flags: u32, sa: u64) -> Result<u64, u32> {
    const CWF_CREATE_ONLY: u32 = 1;
    if flags & !CWF_CREATE_ONLY != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut name = name_at(name)?;
    let (session, elevated) = token()?;
    if name.is_empty() {
        name = service_name(session);
    } else if !elevated {
        // Learn: "Only members of the Administrators group are allowed to
        // specify a name."
        return Err(ERROR_ACCESS_DENIED);
    }
    let how = if flags & CWF_CREATE_ONLY != 0 { How::CreateOnly } else { How::Create };
    object(root()?, &name, true, how, inherits(sa))
}

/// `Service-0x<high>-<low>$`, the name of a logon session's window station
/// (Learn, "Window Station and Desktop Creation").
fn service_name(session: [u32; 2]) -> Units {
    let mut v = units("Service-0x");
    let mut hex = |x: u32, end: u8| {
        let digits = (32 - x.leading_zeros()).div_ceil(4).max(1);
        v.extend((0..digits).rev().map(|i| u16::from(b"0123456789abcdef"[(x >> (4 * i)) as usize & 15])));
        v.push(u16::from(end));
    };
    hex(session[1], b'-');
    hex(session[0], b'$');
    v
}

/// `HWINSTA CreateWindowStationW(LPCWSTR, DWORD flags, ACCESS_MASK,
/// LPSECURITY_ATTRIBUTES)`. The new station has no windows and no input. It is
/// the process's only after SetProcessWindowStation (inferred: Learn says that
/// this function "associates it with the calling process").
#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowStationW(name: Ptr, flags: u32, _access: u32, sa: Ptr) -> u64 {
    answer(create_station(nt_types::wide(name), flags, nt_types::wide(sa)))
}

/// `HWINSTA CreateWindowStationA(LPCSTR, DWORD, ACCESS_MASK,
/// LPSECURITY_ATTRIBUTES)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowStationA(name: Ptr, flags: u32, access: u32, sa: Ptr) -> u64 {
    widened(nt_types::wide(name), |w| CreateWindowStationW(nt_types::narrow(w), flags, access, sa))
}

/// `HWINSTA OpenWindowStationW(LPCWSTR, BOOL inherit, ACCESS_MASK)`:
/// ERROR_FILE_NOT_FOUND for no such name (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenWindowStationW(name: Ptr, inherit: u32, _access: u32) -> u64 {
    let open = || {
        let name = name_at(nt_types::wide(name))?;
        if name.is_empty() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        station()?;
        object(root()?, &name, true, How::Open, inherit != 0)
    };
    answer(open())
}

/// `HWINSTA OpenWindowStationA(LPCSTR, BOOL, ACCESS_MASK)`.
#[unsafe(no_mangle)]
pub extern "system" fn OpenWindowStationA(name: Ptr, inherit: u32, access: u32) -> u64 {
    widened(nt_types::wide(name), |w| OpenWindowStationW(nt_types::narrow(w), inherit, access))
}

/// `HWINSTA GetProcessWindowStation(void)`: the same handle at every call; the
/// caller does not close it (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWindowStation() -> u64 {
    answer(station())
}

/// `BOOL SetProcessWindowStation(HWINSTA)`: the station whose desktops
/// CreateDesktop, OpenDesktop and EnumDesktops mean. The handle stays the
/// caller's, who can't close it while it is the process's.
#[unsafe(no_mangle)]
pub extern "system" fn SetProcessWindowStation(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let Some(n) = station_of(h) else { return fail(ERROR_INVALID_HANDLE) as u32 };
    if !n.interactive() {
        log(b"the process is on another window station; its windows, clipboard and atoms stay on WinSta0");
    }
    STATION.store(h, Ordering::Release);
    1
}

/// `BOOL CloseWindowStation(HWINSTA)`: not the process's own (Learn;
/// ERROR_BUSY is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CloseWindowStation(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if station_of(h).is_none() {
        return fail(ERROR_INVALID_HANDLE) as u32;
    }
    if h == STATION.load(Ordering::Acquire) || h == WINSTA0.load(Ordering::Acquire) {
        return fail(ERROR_BUSY) as u32;
    }
    k::CloseHandle(h)
}

// ------------------------------------------------------------ desktops

const DF_ALLOWOTHERACCOUNTHOOK: u32 = 1;

/// `HDESK CreateDesktopExW(LPCWSTR, LPCWSTR device, DEVMODEW *, DWORD flags,
/// ACCESS_MASK, LPSECURITY_ATTRIBUTES, ULONG heap, PVOID)`: in the process's
/// window station; one that exists is opened. The calling thread stays on its
/// own desktop. The errors are inferred: Learn names none.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDesktopExW(
    name: Ptr,
    device: Ptr,
    mode: Ptr,
    flags: u32,
    access: u32,
    sa: Ptr,
    _heap: u32,
    reserved: Ptr,
) -> u64 {
    // DESKTOP_CREATEWINDOW, by itself or in GENERIC_WRITE, GENERIC_ALL and
    // MAXIMUM_ALLOWED (Learn, "Desktop Security and Access Rights"). Without
    // it the error is ERROR_NOT_ENOUGH_MEMORY (native run r2, D1419).
    const MAY_CREATE_WINDOWS: u32 = 0x2 | 0x4000_0000 | 0x1000_0000 | 0x0200_0000;
    let create = || {
        let name = name_at(nt_types::wide(name))?;
        if name.is_empty() || device != 0 || mode != 0 || reserved != 0 || flags & !DF_ALLOWOTHERACCOUNTHOOK != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        if access & MAY_CREATE_WINDOWS == 0 {
            return Err(ERROR_NOT_ENOUGH_MEMORY);
        }
        let h = object(station()?, &name, false, How::Create, inherits(nt_types::wide(sa)))?;
        if !desktop_of(h).is_some_and(|n| n.input()) {
            log(b"a desktop was made; it has no windows and can't be shown");
        }
        Ok(h)
    };
    answer(create())
}

/// `HDESK CreateDesktopExA(LPCSTR, LPCSTR, DEVMODEA *, DWORD, ACCESS_MASK,
/// LPSECURITY_ATTRIBUTES, ULONG, PVOID)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDesktopExA(
    name: Ptr,
    device: Ptr,
    mode: Ptr,
    flags: u32,
    access: u32,
    sa: Ptr,
    heap: u32,
    reserved: Ptr,
) -> u64 {
    widened(nt_types::wide(name), |w| {
        CreateDesktopExW(nt_types::narrow(w), device, mode, flags, access, sa, heap, reserved)
    })
}

/// `HDESK CreateDesktopW(LPCWSTR, LPCWSTR, DEVMODEW *, DWORD, ACCESS_MASK,
/// LPSECURITY_ATTRIBUTES)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDesktopW(name: Ptr, device: Ptr, mode: Ptr, flags: u32, access: u32, sa: Ptr) -> u64 {
    CreateDesktopExW(name, device, mode, flags, access, sa, 0, 0)
}

/// `HDESK CreateDesktopA(LPCSTR, LPCSTR, DEVMODEA *, DWORD, ACCESS_MASK,
/// LPSECURITY_ATTRIBUTES)`.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDesktopA(name: Ptr, device: Ptr, mode: Ptr, flags: u32, access: u32, sa: Ptr) -> u64 {
    CreateDesktopExA(name, device, mode, flags, access, sa, 0, 0)
}

/// `HDESK OpenDesktopW(LPCWSTR, DWORD flags, BOOL inherit, ACCESS_MASK)`: a
/// desktop of the process's window station; ERROR_FILE_NOT_FOUND for no such
/// name (inferred), the secure desktop `Winlogon` too: minwine has none.
#[unsafe(no_mangle)]
pub extern "system" fn OpenDesktopW(name: Ptr, flags: u32, inherit: u32, _access: u32) -> u64 {
    let open = || {
        let name = name_at(nt_types::wide(name))?;
        if name.is_empty() || flags & !DF_ALLOWOTHERACCOUNTHOOK != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        object(station()?, &name, false, How::Open, inherit != 0)
    };
    answer(open())
}

/// `HDESK OpenDesktopA(LPCSTR, DWORD, BOOL, ACCESS_MASK)`.
#[unsafe(no_mangle)]
pub extern "system" fn OpenDesktopA(name: Ptr, flags: u32, inherit: u32, access: u32) -> u64 {
    widened(nt_types::wide(name), |w| OpenDesktopW(nt_types::narrow(w), flags, inherit, access))
}

/// `HDESK OpenInputDesktop(DWORD flags, BOOL inherit, ACCESS_MASK)`: always
/// `WinSta0\Default`. A process on another window station, which gets no
/// input, is refused (Learn; ERROR_INVALID_FUNCTION is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenInputDesktop(flags: u32, inherit: u32, _access: u32) -> u64 {
    let open = || {
        if flags & !DF_ALLOWOTHERACCOUNTHOOK != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        default_desktop()?;
        if !station_of(station()?).is_some_and(|n| n.interactive()) {
            return Err(ERROR_INVALID_FUNCTION);
        }
        object(winsta0()?, &units(DEFAULT), false, How::Create, inherit != 0)
    };
    answer(open())
}

/// `HDESK GetInputDesktop(void)`: phnt declares it, Learn has no page. The
/// handle the threads have, which the caller does not close (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetInputDesktop() -> u64 {
    answer(default_desktop())
}

/// `HDESK GetThreadDesktop(DWORD thread)`: `WinSta0\Default` for every
/// thread, the same handle at every call; the caller does not close it
/// (Learn). For no thread it is NULL, and the last error stays (native run r2,
/// D1419).
#[unsafe(no_mangle)]
pub extern "system" fn GetThreadDesktop(thread: u32) -> u64 {
    const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x800;
    if thread != k::GetCurrentThreadId() {
        let error = ptr::last_error();
        let t = k::OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, thread);
        if t == 0 {
            ptr::set_last_error(error);
            return 0;
        }
        k::CloseHandle(t);
    }
    answer(default_desktop())
}

/// Only the desktop with the windows will do: `what` fails for another one
/// with ERROR_NOT_SUPPORTED.
fn only_default(h: SPtr, what: &[u8]) -> u32 {
    let Some(n) = desktop_of(nt_types::wide_s(h)) else { return fail(ERROR_INVALID_HANDLE) as u32 };
    if n.input() {
        return 1;
    }
    log(what);
    fail(ERROR_NOT_SUPPORTED) as u32
}

/// `BOOL SetThreadDesktop(HDESK)`: TRUE for `WinSta0\Default`, where every
/// thread is. A thread with a window can change to none, its own included:
/// ERROR_BUSY (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDesktop(h: SPtr) -> u32 {
    if desktop_of(nt_types::wide_s(h)).is_some() {
        let me = u64::from(k::GetCurrentThreadId());
        if focus::snapshot(0, nt_types::window::relation::TOP_LEVEL, me).is_some_and(|(_b, l)| !l.is_empty()) {
            return fail(ERROR_BUSY) as u32;
        }
    }
    only_default(h, b"SetThreadDesktop: a thread can only be on WinSta0\\Default")
}

/// `BOOL SwitchDesktop(HDESK)`: TRUE for `WinSta0\Default`, the one that is
/// shown. The host's screen is never switched. A desktop of an invisible
/// window station is ERROR_ACCESS_DENIED (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn SwitchDesktop(h: SPtr) -> u32 {
    if desktop_of(nt_types::wide_s(h)).is_some_and(|n| !n.interactive()) {
        return fail(ERROR_ACCESS_DENIED) as u32;
    }
    only_default(h, b"SwitchDesktop: only WinSta0\\Default can be shown")
}

/// `BOOL CloseDesktop(HDESK)`: not the handle of the threads' own desktop
/// (Learn; ERROR_BUSY is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn CloseDesktop(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if desktop_of(h).is_none() {
        return fail(ERROR_INVALID_HANDLE) as u32;
    }
    if h == DESKTOP.load(Ordering::Acquire) {
        return fail(ERROR_BUSY) as u32;
    }
    k::CloseHandle(h)
}

// ------------------------------------------------------------ enumerations

/// The names in directory `h`. The object namespace lists what this process
/// has open (D1300 `limit directory-listing`), so a station or desktop only
/// another process has is not in it.
fn names(h: u64) -> Result<Vec<Units, ProcessHeap>, u32> {
    const SIZE: u32 = 0x1_0400;
    const STATUS_NO_MORE_ENTRIES: u32 = 0x8000_001A;
    let block = HeapBlock::new(u64::from(SIZE)).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut list = Vec::new_in(ProcessHeap::new());
    let (mut context, mut need) = (0u32, 0u32);
    loop {
        // One entry: an OBJECT_DIRECTORY_INFORMATION, the name first.
        let status = k::NtQueryDirectoryObject(
            h,
            block.addr(),
            SIZE,
            1,
            u8::from(list.is_empty()),
            ptr::addr_of(&mut context),
            ptr::addr_of(&mut need),
        );
        if status == STATUS_NO_MORE_ENTRIES {
            return Ok(list);
        }
        if status & 0x8000_0000 != 0 {
            return Err(k::RtlNtStatusToDosError(status));
        }
        let name = copy(GuestPtr::<UnicodeString>::new(block.addr()).read()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        list.try_reserve(1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        list.push(name);
    }
}

/// Call `BOOL proc(name, lparam)` for each of `list` until it answers FALSE;
/// the last answer.
fn call_each(list: Result<Vec<Units, ProcessHeap>, u32>, proc: Ptr, lparam: SPtr, ansi: bool) -> u32 {
    type EnumProc = GuestFn<extern "system" fn(Ptr, SPtr) -> u32>;
    let mut list = match list {
        Ok(l) => l,
        Err(e) => return fail(e) as u32,
    };
    let mut last = 0;
    for name in &mut list {
        if name.try_reserve(1).is_err() {
            return fail(ERROR_NOT_ENOUGH_MEMORY) as u32;
        }
        name.push(0);
        let text = name.as_ptr() as u64;
        let narrow = if ansi {
            match w_to_a(text) {
                Some(a) => Some(a),
                None => return fail(ERROR_NOT_ENOUGH_MEMORY) as u32,
            }
        } else {
            None
        };
        let text = narrow.as_ref().map_or(text, HeapBlock::addr);
        last = EnumProc::new(nt_types::wide(proc)).call((nt_types::narrow(text), lparam));
        if last == 0 {
            break;
        }
    }
    last
}

fn enum_stations(proc: Ptr, lparam: SPtr, ansi: bool) -> u32 {
    if proc == 0 {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    call_each(station().and_then(|_| names(root()?)), proc, lparam, ansi)
}

fn enum_desktops(h: SPtr, proc: Ptr, lparam: SPtr, ansi: bool) -> u32 {
    if proc == 0 {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    let list = || {
        let own = station()?;
        let h = if h == 0 { own } else { nt_types::wide_s(h) };
        station_of(h).ok_or(ERROR_INVALID_HANDLE)?;
        names(h)
    };
    call_each(list(), proc, lparam, ansi)
}

/// `BOOL EnumWindowStationsW(WINSTAENUMPROCW, LPARAM)`: the callback's last
/// answer (Learn); ERROR_INVALID_PARAMETER without one (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EnumWindowStationsW(proc: Ptr, lparam: SPtr) -> u32 {
    enum_stations(proc, lparam, false)
}

/// `BOOL EnumWindowStationsA(WINSTAENUMPROCA, LPARAM)`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumWindowStationsA(proc: Ptr, lparam: SPtr) -> u32 {
    enum_stations(proc, lparam, true)
}

/// `BOOL EnumDesktopsW(HWINSTA, DESKTOPENUMPROCW, LPARAM)`: of the process's
/// window station for NULL. The callback's last answer; FALSE for a station
/// without desktops (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDesktopsW(station: SPtr, proc: Ptr, lparam: SPtr) -> u32 {
    enum_desktops(station, proc, lparam, false)
}

/// `BOOL EnumDesktopsA(HWINSTA, DESKTOPENUMPROCA, LPARAM)`.
#[unsafe(no_mangle)]
pub extern "system" fn EnumDesktopsA(station: SPtr, proc: Ptr, lparam: SPtr) -> u32 {
    enum_desktops(station, proc, lparam, true)
}

/// `BOOL EnumDesktopWindows(HDESK, WNDENUMPROC, LPARAM)`: EnumWindows' for
/// `WinSta0\Default` and NULL; another desktop has no windows, which is TRUE
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn EnumDesktopWindows(h: SPtr, proc: Ptr, lparam: SPtr) -> u32 {
    if proc == 0 {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    if h == 0 {
        return focus::EnumWindows(proc, lparam);
    }
    match desktop_of(nt_types::wide_s(h)) {
        Some(n) if n.input() => focus::EnumWindows(proc, lparam),
        Some(_) => 1,
        None => fail(ERROR_INVALID_HANDLE) as u32,
    }
}

// ------------------------------------------------------------ information

nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `USEROBJECTFLAGS` (`winuser.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) struct UserObjectFlags {
        inherit: u32 = 0,
        reserved: u32 = 4,
        flags: u32 = 8,
    }
}

/// `UOI_*` of GetUserObjectInformation.
mod uoi {
    pub const FLAGS: u32 = 1;
    pub const NAME: u32 = 2;
    pub const TYPE: u32 = 3;
    pub const USER_SID: u32 = 4;
    pub const HEAPSIZE: u32 = 5;
    pub const IO: u32 = 6;
}

/// GetUserObjectInformation of a window station or a desktop (D905, D1317),
/// its strings ANSI for `ansi`. A buffer shorter than the data is
/// ERROR_INSUFFICIENT_BUFFER with the size in `needed` (optional).
/// `UOI_USER_SID`, the logon session's SID, is ERROR_NOT_SUPPORTED, and an
/// unknown index or a desktop's for a station ERROR_INVALID_PARAMETER
/// (inferred).
pub(crate) fn information(h: u64, index: u32, info: u64, length: u32, needed: u64, ansi: bool) -> u32 {
    /// `WSF_VISIBLE`: the window station has visible display surfaces.
    const WSF_VISIBLE: u32 = 1;
    const HANDLE_FLAG_INHERIT: u32 = 1;
    let Some(n) = named(h) else { return fail(ERROR_INVALID_HANDLE) as u32 };
    let mut small = [0u8; 12];
    let mut text = None;
    let size = match index {
        uoi::FLAGS => {
            let mut handle = 0u32;
            k::GetHandleInformation(h, ptr::addr_of(&mut handle));
            let visible = n.desktop.is_none() && n.interactive();
            let flags = UserObjectFlags {
                inherit: handle & HANDLE_FLAG_INHERIT,
                flags: if visible { WSF_VISIBLE } else { 0 },
                ..UserObjectFlags::default()
            };
            flags.write_to(&mut small);
            UserObjectFlags::SIZE
        }
        uoi::NAME | uoi::TYPE => {
            let mut s = match (index, &n.desktop) {
                (uoi::TYPE, Some(_)) => units("Desktop"),
                (uoi::TYPE, None) => units("WindowStation"),
                (_, Some(_)) => n.desktop.unwrap_or_else(|| units("")),
                (_, None) => n.station,
            };
            s.push(0);
            let block = if ansi { w_to_a(s.as_ptr() as u64) } else { crate::old::proc::w_copy(s.as_ptr() as u64) };
            let Some(block) = block else { return fail(ERROR_NOT_ENOUGH_MEMORY) as u32 };
            let size = if ansi { ptr::strlen(block.addr()) as usize + 1 } else { 2 * s.len() };
            text = Some(block);
            size
        }
        uoi::USER_SID => return fail(ERROR_NOT_SUPPORTED) as u32,
        // In KiB: what Windows gives a desktop of WinSta0 and of another
        // station by default (inferred; minwine's have no heap to fill).
        uoi::HEAPSIZE if n.desktop.is_some() => {
            let size: u32 = if n.interactive() { 20480 } else { 768 };
            size.write_to(&mut small);
            4
        }
        uoi::IO if n.desktop.is_some() => {
            small[0] = u8::from(n.input());
            4
        }
        _ => return fail(ERROR_INVALID_PARAMETER) as u32,
    };
    if needed != 0 {
        ptr::write_u32(needed, size as u32);
    }
    if (length as usize) < size {
        return fail(ERROR_INSUFFICIENT_BUFFER) as u32;
    }
    match text {
        Some(block) => ptr::copy(info, block.addr(), size as u64),
        None => ptr::write_bytes(GuestPtr::new(info), &small[..size]),
    }
    1
}
