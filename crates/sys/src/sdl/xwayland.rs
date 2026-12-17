//! XWayland's primary output (D950): compositors that keep a primary
//! output tell Xwayland which one it is, as X11's RandR primary, for X11
//! programs. COSMIC sets the one chosen in its settings
//! (`cosmic-output-management-unstable-v1`), KWin the first of its output
//! order and Mutter its primary monitor, each by the output's name. Read
//! here when KWin's order ([`super::output_order`], D947) gives no answer.
//!
//! One query per display enumeration on SDL's owner thread: a connection
//! with no window, RandR's version and monitor list, the monitors' names,
//! then the disconnection. libxcb and libxcb-randr are opened with
//! `dlopen` (no crate dependency, no link-time need for X11 libraries).
//! Every failure answers `None`.
//!
//! KWin and Mutter start Xwayland on demand: they listen on the X11 sockets
//! themselves and start the server when a client connects. Connecting would
//! then start an X server for this query alone, so the query runs only
//! while an Xwayland process serving `DISPLAY` already runs.

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::sync::OnceLock;

use super::output_order::{self, OutputInfo};

/// One RandR monitor as Xwayland reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Monitor {
    /// The monitor's name: the output's (`DP-1`), or `XWAYLAND<n>` from an
    /// Xwayland that does not name outputs after the compositor's.
    pub name: String,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
}

/// The display number of X11 display name `display` when it names a local
/// display (`:1`, `:1.0`, `unix:1`); `None` for a remote or other form.
pub(crate) fn display_number(display: &str) -> Option<u32> {
    let (host, rest) = display.split_once(':')?;
    if !(host.is_empty() || host == "unix") {
        return None;
    }
    let number = rest.split_once('.').map_or(rest, |(n, _)| n);
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    number.parse().ok()
}

/// Whether a process's NUL-separated `cmdline` serves display `:n` (one of
/// its arguments is `:n`, as Mutter, KWin and COSMIC start Xwayland).
pub(crate) fn serves(cmdline: &[u8], n: u32) -> bool {
    let want = format!(":{n}");
    cmdline.split(|&b| b == 0).skip(1).any(|a| a == want.as_bytes())
}

/// Whether an Xwayland process serving display `:n` runs.
fn xwayland_runs(n: u32) -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    dir.flatten().any(|e| {
        let name = e.file_name();
        if !name.as_encoded_bytes().iter().all(u8::is_ascii_digit) {
            return false;
        }
        let at = e.path();
        std::fs::read(at.join("comm")).is_ok_and(|c| c.trim_ascii_end() == b"Xwayland")
            && std::fs::read(at.join("cmdline")).is_ok_and(|c| serves(&c, n))
    })
}

/// A generic name Xwayland gives an output when the compositor gives none
/// (`XWAYLAND0`).
fn generic(name: &str) -> bool {
    name.strip_prefix("XWAYLAND").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Which of SDL's `displays` (name, logical x, y) is XWayland's primary
/// among `monitors`, with `outputs` the compositor's `wl_output`s. By the
/// primary's name as a `wl_output` name (as [`output_order::primary_index`]
/// matches KWin's), else by position, only when Xwayland's monitors sit
/// exactly where SDL's displays do (a scaled X11 layout answers nothing).
/// `None` unless exactly one monitor is primary and one display matches.
pub(crate) fn primary_index(
    displays: &[(&str, i32, i32)],
    outputs: &[OutputInfo],
    monitors: &[Monitor],
) -> Option<usize> {
    let p = match monitors.iter().filter(|m| m.primary).collect::<Vec<_>>()[..] {
        [p] => p,
        _ => return None,
    };
    if !generic(&p.name)
        && let Some(i) = output_order::primary_index(displays, outputs, &p.name)
    {
        return Some(i);
    }
    let mut x11: Vec<(i32, i32)> = monitors.iter().map(|m| (m.x, m.y)).collect();
    let mut sdl: Vec<(i32, i32)> = displays.iter().map(|d| (d.1, d.2)).collect();
    x11.sort_unstable();
    sdl.sort_unstable();
    if x11 != sdl {
        return None;
    }
    match (0..displays.len()).filter(|&i| (displays[i].1, displays[i].2) == (p.x, p.y)).collect::<Vec<_>>()[..] {
        [i] => Some(i),
        _ => None,
    }
}

/// `xcb_*_cookie_t`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Cookie {
    sequence: c_uint,
}

/// `xcb_screen_iterator_t`; a screen starts with its root window.
#[repr(C)]
struct ScreenIter {
    data: *const u32,
    rem: c_int,
    index: c_int,
}

/// `xcb_randr_monitor_info_t`, its outputs following it.
#[repr(C)]
struct MonitorInfo {
    name: u32,
    primary: u8,
    automatic: u8,
    n_output: u16,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    width_mm: u32,
    height_mm: u32,
}

/// `xcb_randr_monitor_info_iterator_t`.
#[repr(C)]
struct MonitorIter {
    data: *const MonitorInfo,
    rem: c_int,
    index: c_int,
}

type Connect = unsafe extern "C" fn(*const c_char, *mut c_int) -> *mut c_void;
type HasError = unsafe extern "C" fn(*mut c_void) -> c_int;
type Disconnect = unsafe extern "C" fn(*mut c_void);
type GetSetup = unsafe extern "C" fn(*mut c_void) -> *const c_void;
type RootsIterator = unsafe extern "C" fn(*const c_void) -> ScreenIter;
type ScreenNext = unsafe extern "C" fn(*mut ScreenIter);
type Request2 = unsafe extern "C" fn(*mut c_void, u32, u32) -> Cookie;
type GetMonitors = unsafe extern "C" fn(*mut c_void, u32, u8) -> Cookie;
type GetAtomName = unsafe extern "C" fn(*mut c_void, u32) -> Cookie;
type Reply = unsafe extern "C" fn(*mut c_void, Cookie, *mut *mut c_void) -> *mut c_void;
type MonitorsIterator = unsafe extern "C" fn(*const c_void) -> MonitorIter;
type MonitorNext = unsafe extern "C" fn(*mut MonitorIter);
type AtomName = unsafe extern "C" fn(*const c_void) -> *const c_char;
type AtomNameLength = unsafe extern "C" fn(*const c_void) -> c_int;

/// The libxcb and libxcb-randr functions used here.
struct Xcb {
    connect: Connect,
    has_error: HasError,
    disconnect: Disconnect,
    get_setup: GetSetup,
    roots_iterator: RootsIterator,
    screen_next: ScreenNext,
    get_atom_name: GetAtomName,
    get_atom_name_reply: Reply,
    atom_name: AtomName,
    atom_name_length: AtomNameLength,
    query_version: Request2,
    query_version_reply: Reply,
    get_monitors: GetMonitors,
    get_monitors_reply: Reply,
    monitors_iterator: MonitorsIterator,
    monitor_next: MonitorNext,
}

fn open_library(name: &CStr) -> Option<*mut c_void> {
    // SAFETY: a constant SONAME. The handle is never closed.
    let h = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    (!h.is_null()).then_some(h)
}

fn symbol(handle: *mut c_void, name: &CStr) -> Option<*mut c_void> {
    // SAFETY: a live library handle and a NUL-terminated name.
    let p = unsafe { libc::dlsym(handle, name.as_ptr()) };
    (!p.is_null()).then_some(p)
}

macro_rules! function {
    ($handle:expr, $name:literal, $ty:ty) => {{
        let p = symbol($handle, $name)?;
        // SAFETY: the library's exported function of that name, whose C
        // signature `$ty` is.
        unsafe { std::mem::transmute::<*mut c_void, $ty>(p) }
    }};
}

/// libxcb and libxcb-randr, looked up once; `None` without them.
fn library() -> Option<&'static Xcb> {
    static XCB: OnceLock<Option<Xcb>> = OnceLock::new();
    XCB.get_or_init(open).as_ref()
}

fn open() -> Option<Xcb> {
    let x = open_library(c"libxcb.so.1")?;
    let r = open_library(c"libxcb-randr.so.0")?;
    Some(Xcb {
        connect: function!(x, c"xcb_connect", Connect),
        has_error: function!(x, c"xcb_connection_has_error", HasError),
        disconnect: function!(x, c"xcb_disconnect", Disconnect),
        get_setup: function!(x, c"xcb_get_setup", GetSetup),
        roots_iterator: function!(x, c"xcb_setup_roots_iterator", RootsIterator),
        screen_next: function!(x, c"xcb_screen_next", ScreenNext),
        get_atom_name: function!(x, c"xcb_get_atom_name", GetAtomName),
        get_atom_name_reply: function!(x, c"xcb_get_atom_name_reply", Reply),
        atom_name: function!(x, c"xcb_get_atom_name_name", AtomName),
        atom_name_length: function!(x, c"xcb_get_atom_name_name_length", AtomNameLength),
        query_version: function!(r, c"xcb_randr_query_version", Request2),
        query_version_reply: function!(r, c"xcb_randr_query_version_reply", Reply),
        get_monitors: function!(r, c"xcb_randr_get_monitors", GetMonitors),
        get_monitors_reply: function!(r, c"xcb_randr_get_monitors_reply", Reply),
        monitors_iterator: function!(r, c"xcb_randr_get_monitors_monitors_iterator", MonitorsIterator),
        monitor_next: function!(r, c"xcb_randr_monitor_info_next", MonitorNext),
    })
}

/// A block libxcb allocated with `malloc` (a reply or an error), freed on
/// drop.
struct Malloced(*mut c_void);

impl Drop for Malloced {
    fn drop(&mut self) {
        // SAFETY: a pointer libxcb returned for the caller to free, or NULL.
        unsafe { libc::free(self.0) };
    }
}

/// The connection, closed on drop.
struct Connection<'a> {
    xcb: &'a Xcb,
    c: *mut c_void,
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        // SAFETY: the connection `xcb_connect` returned, not used again;
        // a connection in error is closed the same way.
        unsafe { (self.xcb.disconnect)(self.c) };
    }
}

impl Connection<'_> {
    /// The reply to `cookie` through `reply`, `None` on an error (freed).
    fn reply(&self, reply: Reply, cookie: Cookie) -> Option<Malloced> {
        let mut error: *mut c_void = std::ptr::null_mut();
        // SAFETY: a live connection and a cookie of the request `reply`
        // belongs to; libxcb gives the reply and the error to the caller.
        let r = Malloced(unsafe { reply(self.c, cookie, &mut error) });
        drop(Malloced(error));
        (!r.0.is_null()).then_some(r)
    }
}

/// The RandR monitors of the X server `DISPLAY` names, when it is a
/// running Xwayland; `None` otherwise or on any failure.
pub(crate) fn query() -> Option<Vec<Monitor>> {
    let display = std::env::var("DISPLAY").ok()?;
    let n = display_number(&display)?;
    if !xwayland_runs(n) {
        return None;
    }
    read()
}

/// The RandR monitors of the X server `DISPLAY` names.
fn read() -> Option<Vec<Monitor>> {
    let xcb = library()?;
    let mut screen: c_int = 0;
    // SAFETY: NULL names `DISPLAY`; `screen` receives its screen number.
    let c = unsafe { (xcb.connect)(std::ptr::null(), &mut screen) };
    if c.is_null() {
        return None;
    }
    let conn = Connection { xcb, c };
    // SAFETY: the connection `xcb_connect` returned.
    if unsafe { (xcb.has_error)(c) } != 0 {
        return None;
    }
    monitors(&conn, screen)
}

fn monitors(conn: &Connection, screen: c_int) -> Option<Vec<Monitor>> {
    let xcb = conn.xcb;
    // SAFETY: a connection without error; the setup is libxcb's.
    let setup = unsafe { (xcb.get_setup)(conn.c) };
    if setup.is_null() {
        return None;
    }
    // SAFETY: the connection's setup.
    let mut it = unsafe { (xcb.roots_iterator)(setup) };
    for _ in 0..screen {
        if it.rem <= 0 {
            return None;
        }
        // SAFETY: an iterator over the setup's screens with screens left.
        unsafe { (xcb.screen_next)(&mut it) };
    }
    if it.rem <= 0 || it.data.is_null() {
        return None;
    }
    // SAFETY: `xcb_screen_t` starts with its root window, a CARD32.
    let root = unsafe { it.data.read_unaligned() };
    // RandR 1.5 has the monitor list (with the primary flag).
    // SAFETY: a live connection; the request is sent, its reply read below.
    let version = unsafe { (xcb.query_version)(conn.c, 1, 5) };
    // SAFETY: as above, on the screen's root window, active monitors only.
    let list = unsafe { (xcb.get_monitors)(conn.c, root, 1) };
    let v = conn.reply(xcb.query_version_reply, version)?;
    let words = v.0.cast::<u32>();
    // SAFETY: a query-version reply: header (8 bytes), major, minor.
    let major = unsafe { words.wrapping_add(2).read_unaligned() };
    // SAFETY: as above.
    let minor = unsafe { words.wrapping_add(3).read_unaligned() };
    let l = conn.reply(xcb.get_monitors_reply, list)?;
    if (major, minor) < (1, 5) {
        return None;
    }
    // SAFETY: a get-monitors reply, alive while `l` is.
    let mut it = unsafe { (xcb.monitors_iterator)(l.0) };
    let mut found = Vec::new();
    while it.rem > 0 && !it.data.is_null() && found.len() < 64 {
        // SAFETY: the iterator's current monitor inside the reply.
        let m = unsafe { it.data.read_unaligned() };
        found.push((m.name, m.primary != 0, i32::from(m.x), i32::from(m.y)));
        // SAFETY: an iterator with monitors left.
        unsafe { (xcb.monitor_next)(&mut it) };
    }
    drop(l);
    let cookies: Vec<Cookie> = found
        .iter()
        .map(|m| {
            // SAFETY: a live connection; the reply is read below.
            unsafe { (xcb.get_atom_name)(conn.c, m.0) }
        })
        .collect();
    let mut out = Vec::new();
    for (m, cookie) in found.into_iter().zip(cookies) {
        let r = conn.reply(xcb.get_atom_name_reply, cookie)?;
        // SAFETY: a get-atom-name reply, alive while `r` is.
        let at = unsafe { (xcb.atom_name)(r.0) };
        // SAFETY: as above.
        let len = unsafe { (xcb.atom_name_length)(r.0) };
        let name = if at.is_null() || len <= 0 {
            String::new()
        } else {
            // SAFETY: the reply's name, `len` bytes inside it.
            let bytes = unsafe { std::slice::from_raw_parts(at.cast::<u8>(), len as usize) };
            String::from_utf8_lossy(bytes).into_owned()
        };
        out.push(Monitor { name, primary: m.1, x: m.2, y: m.3 });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_give_local_numbers_only() {
        assert_eq!(display_number(":0"), Some(0));
        assert_eq!(display_number(":1.0"), Some(1));
        assert_eq!(display_number("unix:12"), Some(12));
        assert_eq!(display_number("host:1"), None);
        assert_eq!(display_number(":"), None);
        assert_eq!(display_number(":x"), None);
        assert_eq!(display_number("/tmp/.X11-unix/X1"), None);
    }

    #[test]
    fn an_xwayland_serves_the_display_its_arguments_name() {
        let cosmic = b"Xwayland\0:1\0-verbose\0-rootless\0-terminate\0-wm\x0073\0";
        assert!(serves(cosmic, 1));
        assert!(!serves(cosmic, 0));
        assert!(!serves(cosmic, 11));
        // The program's own name is not an argument.
        assert!(!serves(b":1\0-rootless\0", 1));
    }

    fn info(name: &str, description: &str, x: i32, y: i32) -> OutputInfo {
        OutputInfo { name: name.into(), description: description.into(), x, y }
    }

    fn mon(name: &str, primary: bool, x: i32, y: i32) -> Monitor {
        Monitor { name: name.into(), primary, x, y }
    }

    #[test]
    fn the_x11_primary_is_matched_by_name_then_by_an_identical_layout() {
        let outs = [info("HDMI-A-1", "Dell U2720Q", 0, 0), info("DP-1", "Gigabyte GBT274E", 2160, 1020)];
        let shown = [("Dell U2720Q", 0, 0), ("Gigabyte GBT274E", 2160, 1020)];
        // Named after the wl_output (recent Xwayland).
        let x11 = [mon("HDMI-A-1", false, 0, 0), mon("DP-1", true, 2160, 1020)];
        assert_eq!(primary_index(&shown, &outs, &x11), Some(1));
        // Generic names: the position, when the layouts are the same.
        let x11 = [mon("XWAYLAND0", false, 0, 0), mon("XWAYLAND1", true, 2160, 1020)];
        assert_eq!(primary_index(&shown, &outs, &x11), Some(1));
        assert_eq!(primary_index(&shown, &[], &x11), Some(1));
        // A scaled X11 layout: no answer rather than a guess.
        let x11 = [mon("XWAYLAND0", false, 0, 0), mon("XWAYLAND1", true, 4320, 2040)];
        assert_eq!(primary_index(&shown, &outs, &x11), None);
        let x11 = [mon("XWAYLAND0", true, 0, 0), mon("XWAYLAND1", false, 4320, 2040)];
        assert_eq!(primary_index(&shown, &outs, &x11), None);
        // No primary set (COSMIC's default), or two: no answer.
        let x11 = [mon("HDMI-A-1", false, 0, 0), mon("DP-1", false, 2160, 1020)];
        assert_eq!(primary_index(&shown, &outs, &x11), None);
        let x11 = [mon("HDMI-A-1", true, 0, 0), mon("DP-1", true, 2160, 1020)];
        assert_eq!(primary_index(&shown, &outs, &x11), None);
        // A name no output has, the layout deciding.
        let x11 = [mon("Virtual-1", false, 0, 0), mon("Virtual-2", true, 2160, 1020)];
        assert_eq!(primary_index(&shown, &outs, &x11), Some(1));
        // Mirrored outputs at one position: ambiguous.
        let shown = [("A", 0, 0), ("B", 0, 0)];
        let x11 = [mon("XWAYLAND0", true, 0, 0), mon("XWAYLAND1", false, 0, 0)];
        assert_eq!(primary_index(&shown, &[], &x11), None);
    }

    #[test]
    fn generic_names_are_xwayland_and_a_number() {
        assert!(generic("XWAYLAND0"));
        assert!(generic("XWAYLAND12"));
        assert!(!generic("XWAYLAND"));
        assert!(!generic("DP-1"));
    }
}
