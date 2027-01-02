//! A minimal Wayland client for the target runner (M9 Task 45): it lists a
//! compositor's globals, waits for a toplevel window through
//! `ext_foreign_toplevel_list_v1`, holds a virtual pointer
//! (`zwlr_virtual_pointer_manager_v1`) so a headless seat has a pointer for
//! sway's cursor commands to drive (D733), and holds a virtual keyboard
//! (`zwp_virtual_keyboard_manager_v1`) whose keymap is the US layout with
//! the real evdev codes plus 8 as keycodes, as a physical keyboard's are, and
//! types the runner's keys through it (D734). The keymap travels as a memfd
//! passed with `SCM_RIGHTS`, through `rustix` (D734's one exception to D10);
//! every other message is plain bytes on a `std` socket.
//!
//! It speaks to the runner's own nested compositor only: the caller passes
//! the socket path inside the owned runtime directory, never the user's
//! `WAYLAND_DISPLAY`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::util::Result;

pub const DISPLAY: u32 = 1;
pub const REGISTRY: u32 = 2;
const CALLBACK: u32 = 3;
const LIST: u32 = 4;
pub const TOPLEVEL_LIST: &str = "ext_foreign_toplevel_list_v1";
pub const VIRTUAL_POINTER: &str = "zwlr_virtual_pointer_manager_v1";
pub const VIRTUAL_KEYBOARD: &str = "zwp_virtual_keyboard_manager_v1";
const SEAT: &str = "wl_seat";

/// A toplevel window as the compositor describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toplevel {
    pub title: String,
    pub app_id: String,
}

/// One message: `obj`, `opcode`, then the arguments.
pub fn message(obj: u32, opcode: u16, args: &[u8]) -> Vec<u8> {
    let size = 8 + args.len();
    let mut m = Vec::with_capacity(size);
    m.extend_from_slice(&obj.to_ne_bytes());
    m.extend_from_slice(&(((size as u32) << 16) | u32::from(opcode)).to_ne_bytes());
    m.extend_from_slice(args);
    m
}

pub fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_ne_bytes());
}

pub fn put_str(out: &mut Vec<u8>, s: &str) {
    put_u32(out, s.len() as u32 + 1);
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Reads arguments of one event.
pub struct Args<'a> {
    pub b: &'a [u8],
}

impl Args<'_> {
    pub fn u32(&mut self) -> Result<u32> {
        let (h, t) = self.b.split_at_checked(4).ok_or("wayland: short event")?;
        self.b = t;
        Ok(u32::from_ne_bytes(h.try_into().expect("four bytes")))
    }

    pub fn string(&mut self) -> Result<String> {
        let len = self.u32()? as usize;
        let padded = len.div_ceil(4) * 4;
        let (h, t) = self.b.split_at_checked(padded).ok_or("wayland: short string")?;
        self.b = t;
        let bytes = h.get(..len.saturating_sub(1)).unwrap_or_default();
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// A connection with an event buffer.
pub struct Conn {
    pub s: UnixStream,
    buf: Vec<u8>,
}

impl Conn {
    fn open(socket: &Path) -> Result<Conn> {
        let s = UnixStream::connect(socket).map_err(|e| format!("{}: {e}", socket.display()))?;
        s.set_read_timeout(Some(Duration::from_millis(100))).map_err(|e| e.to_string())?;
        Ok(Conn { s, buf: Vec::new() })
    }

    fn send(&mut self, m: &[u8]) -> Result<()> {
        self.s.write_all(m).map_err(|e| format!("wayland: {e}"))
    }

    /// Send one message with one file descriptor (`SCM_RIGHTS`) beside it.
    fn send_fd(&mut self, m: &[u8], fd: BorrowedFd<'_>) -> Result<()> {
        use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let fds = [fd];
        if !control.push(SendAncillaryMessage::ScmRights(&fds)) {
            return Err("wayland: no room for the descriptor".into());
        }
        let sent = sendmsg(&self.s, &[IoSlice::new(m)], &mut control, SendFlags::NOSIGNAL)
            .map_err(|e| format!("wayland: sendmsg: {e}"))?;
        // The descriptor went with the first byte; the rest is plain.
        self.send(&m[sent..])
    }

    /// The next whole event, or `None` when nothing arrived for a moment.
    fn next(&mut self) -> Result<Option<(u32, u16, Vec<u8>)>> {
        loop {
            if self.buf.len() >= 8 {
                let obj = u32::from_ne_bytes(self.buf[0..4].try_into().expect("four bytes"));
                let word = u32::from_ne_bytes(self.buf[4..8].try_into().expect("four bytes"));
                let size = (word >> 16) as usize;
                if size < 8 {
                    return Err(format!("wayland: bad event size {size}"));
                }
                if self.buf.len() >= size {
                    let args = self.buf[8..size].to_vec();
                    self.buf.drain(..size);
                    return Ok(Some((obj, (word & 0xffff) as u16, args)));
                }
            }
            let mut chunk = [0u8; 4096];
            match self.s.read(&mut chunk) {
                Ok(0) => return Err("wayland: the compositor closed the connection".into()),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    return Ok(None);
                }
                Err(e) => return Err(format!("wayland: {e}")),
            }
        }
    }
}

/// `wl_display.error`: the object, the code and the message.
pub fn display_error(args: &[u8]) -> String {
    let mut a = Args { b: args };
    let (obj, code) = (a.u32().unwrap_or(0), a.u32().unwrap_or(0));
    format!("wayland: protocol error on object {obj}, code {code}: {}", a.string().unwrap_or_default())
}

/// Connect, read the registry, and return the connection and its globals
/// (`(name, interface, version)`), in the order they were announced.
/// A global: its name, interface and version.
pub type Global = (u32, String, u32);

pub fn registry(socket: &Path, limit: Duration) -> Result<(Conn, Vec<Global>)> {
    let mut c = Conn::open(socket)?;
    let mut args = Vec::new();
    put_u32(&mut args, REGISTRY);
    c.send(&message(DISPLAY, 1, &args))?;
    let mut args = Vec::new();
    put_u32(&mut args, CALLBACK);
    c.send(&message(DISPLAY, 0, &args))?;
    let start = Instant::now();
    let mut globals = Vec::new();
    loop {
        if start.elapsed() > limit {
            return Err("wayland: the registry did not complete".into());
        }
        let Some((obj, op, args)) = c.next()? else { continue };
        match (obj, op) {
            (DISPLAY, 0) => return Err(display_error(&args)),
            (REGISTRY, 0) => {
                let mut a = Args { b: &args };
                let (name, iface, version) = (a.u32()?, a.string()?, a.u32()?);
                globals.push((name, iface, version));
            }
            (CALLBACK, 0) => return Ok((c, globals)),
            _ => {}
        }
    }
}

/// The globals the compositor at `socket` offers a plain client:
/// `(interface, version)`, sorted.
pub fn globals(socket: &Path, limit: Duration) -> Result<Vec<(String, u32)>> {
    let (_, g) = registry(socket, limit)?;
    let mut out: Vec<(String, u32)> = g.into_iter().map(|(_, i, v)| (i, v)).collect();
    out.sort();
    Ok(out)
}

/// What minwine's own windows use of a compositor
/// (`docs/plans/wayland-without-sdl.md`, section 4), and whether there is no
/// window without it.
const USED: [(&str, bool); 22] = [
    ("wl_compositor", true),
    ("wl_shm", true),
    ("wl_seat", true),
    ("wl_output", true),
    ("xdg_wm_base", true),
    ("wl_subcompositor", false),
    ("wl_data_device_manager", false),
    ("zxdg_decoration_manager_v1", false),
    ("wp_viewporter", false),
    ("wp_fractional_scale_manager_v1", false),
    ("zxdg_output_manager_v1", false),
    ("zwp_relative_pointer_manager_v1", false),
    ("zwp_pointer_constraints_v1", false),
    ("wp_pointer_warp_v1", false),
    ("wp_cursor_shape_manager_v1", false),
    ("zwp_text_input_manager_v3", false),
    ("xdg_activation_v1", false),
    ("zwp_idle_inhibit_manager_v1", false),
    ("wp_alpha_modifier_v1", false),
    ("xdg_toplevel_icon_manager_v1", false),
    ("zwp_tablet_manager_v2", false),
    ("wp_fifo_manager_v1", false),
];

/// The list of `globals`: what minwine uses first, then the rest.
fn offer(globals: &[(String, u32)]) -> String {
    let mut out = String::from("# used by minwine's own windows\n");
    for (name, needed) in USED {
        // A compositor lists one wl_output for each monitor.
        let version = match globals.iter().filter(|(n, _)| n == name).map(|(_, v)| *v).max() {
            Some(v) => v.to_string(),
            None if needed => "MISSING, and needed".into(),
            None => "missing".into(),
        };
        out.push_str(&format!("{name}\t{version}\n"));
    }
    out.push_str("# others\n");
    for (name, version) in globals.iter().filter(|(n, _)| USED.iter().all(|(u, _)| u != n)) {
        out.push_str(&format!("{name}\t{version}\n"));
    }
    out
}

/// `cargo xtask wayland-globals [--socket PATH]`: what a compositor offers,
/// the session's own by default. It only reads.
pub fn globals_command(socket: Option<String>) -> Result<()> {
    let socket = match socket {
        Some(s) => PathBuf::from(s),
        None => {
            let display =
                std::env::var_os("WAYLAND_DISPLAY").ok_or("wayland-globals: no WAYLAND_DISPLAY; --socket?")?;
            // An absolute WAYLAND_DISPLAY replaces the directory.
            PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join(display)
        }
    };
    print!("{}", offer(&globals(&socket, Duration::from_secs(10))?));
    Ok(())
}

/// Wait until a toplevel for which `wanted` is true is listed, and return
/// it; an error once `limit` passes, naming the windows seen.
pub fn wait_window(socket: &Path, wanted: &dyn Fn(&Toplevel) -> bool, limit: Duration) -> Result<Toplevel> {
    let start = Instant::now();
    let (mut c, globals) = registry(socket, limit)?;
    let Some((name, _, _)) = globals.iter().find(|(_, i, _)| i == TOPLEVEL_LIST) else {
        return Err(format!("wayland: the compositor offers no {TOPLEVEL_LIST}"));
    };
    let mut args = Vec::new();
    put_u32(&mut args, *name);
    put_str(&mut args, TOPLEVEL_LIST);
    put_u32(&mut args, 1);
    put_u32(&mut args, LIST);
    c.send(&message(REGISTRY, 0, &args))?;
    // Pending state per handle, and its last complete state.
    let mut handles: BTreeMap<u32, (Toplevel, Option<Toplevel>)> = BTreeMap::new();
    loop {
        if start.elapsed() > limit {
            let seen: Vec<String> = handles
                .values()
                .filter_map(|(_, done)| done.as_ref())
                .map(|t| format!("{:?} ({})", t.title, t.app_id))
                .collect();
            return Err(format!(
                "no matching window within {} s; windows: {}",
                limit.as_secs(),
                if seen.is_empty() { "none".to_string() } else { seen.join(", ") }
            ));
        }
        let Some((obj, op, args)) = c.next()? else { continue };
        let mut a = Args { b: &args };
        match (obj, op) {
            (DISPLAY, 0) => return Err(display_error(&args)),
            (LIST, 0) => {
                handles.insert(a.u32()?, (Toplevel::default(), None));
            }
            (LIST, 1) => return Err("wayland: the toplevel list finished".into()),
            (h, op) => {
                let Some((pending, done)) = handles.get_mut(&h) else { continue };
                match op {
                    0 => {
                        handles.remove(&h);
                    }
                    1 => {
                        if wanted(pending) {
                            return Ok(pending.clone());
                        }
                        *done = Some(pending.clone());
                    }
                    2 => pending.title = a.string()?,
                    3 => pending.app_id = a.string()?,
                    _ => {}
                }
            }
        }
    }
}

/// A virtual pointer held on the compositor's default seat. Dropping it
/// closes the connection, which removes the device.
pub struct PointerHold {
    conn: Conn,
    next_id: u32,
    start: Instant,
}

/// The virtual pointer's object id (`hold_pointer`'s).
const POINTER_ID: u32 = 5;

/// The evdev code of a button name (`linux/input-event-codes.h`).
fn button_code(name: &str) -> Option<u32> {
    match name {
        "left" => Some(0x110),
        "right" => Some(0x111),
        "middle" => Some(0x112),
        _ => None,
    }
}

impl PointerHold {
    /// Button `code` (evdev) pressed or released, then `frame`.
    pub fn button(&mut self, code: u32, down: bool, limit: Duration) -> Result<()> {
        let mut args = Vec::new();
        put_u32(&mut args, self.start.elapsed().as_millis() as u32);
        put_u32(&mut args, code);
        put_u32(&mut args, u32::from(down));
        self.conn.send(&message(POINTER_ID, 2, &args))?;
        self.conn.send(&message(POINTER_ID, 4, &[]))?;
        self.roundtrip(limit)
    }

    /// Relative motion `dx`, `dy` (wl_fixed), then `frame`.
    pub fn motion(&mut self, dx: f64, dy: f64, limit: Duration) -> Result<()> {
        let mut args = Vec::new();
        put_u32(&mut args, self.start.elapsed().as_millis() as u32);
        put_u32(&mut args, (dx * 256.0) as i32 as u32);
        put_u32(&mut args, (dy * 256.0) as i32 as u32);
        self.conn.send(&message(POINTER_ID, 0, &args))?;
        self.conn.send(&message(POINTER_ID, 4, &[]))?;
        self.roundtrip(limit)
    }

    /// The wheel turned by `notches`, up positive, then `frame`.
    pub fn wheel(&mut self, notches: i32, limit: Duration) -> Result<()> {
        // axis_source(wheel), then axis_discrete(time, vertical, value,
        // steps): 15 a notch, as libinput has it; down is positive there.
        self.conn.send(&message(POINTER_ID, 5, &0u32.to_ne_bytes()))?;
        let mut args = Vec::new();
        put_u32(&mut args, self.start.elapsed().as_millis() as u32);
        put_u32(&mut args, 0);
        put_u32(&mut args, (-notches * 15 * 256) as u32);
        put_u32(&mut args, -notches as u32);
        self.conn.send(&message(POINTER_ID, 7, &args))?;
        self.conn.send(&message(POINTER_ID, 4, &[]))?;
        self.roundtrip(limit)
    }

    /// `wl_display.sync`, and wait for its `done`; a protocol error ends it.
    fn roundtrip(&mut self, limit: Duration) -> Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        let mut args = Vec::new();
        put_u32(&mut args, id);
        self.conn.send(&message(DISPLAY, 0, &args))?;
        let start = Instant::now();
        loop {
            if start.elapsed() > limit {
                return Err("wayland: the virtual pointer's requests were not confirmed".into());
            }
            let Some((obj, op, args)) = self.conn.next()? else { continue };
            match (obj, op) {
                (DISPLAY, 0) => return Err(display_error(&args)),
                (o, 0) if o == id => return Ok(()),
                _ => {}
            }
        }
    }
}

/// Create a virtual pointer on the default seat of the compositor at
/// `socket`, and hold it: the seat then has a pointer, so its clients bind
/// `wl_pointer` and receive the button events the compositor sends.
pub fn hold_pointer(socket: &Path, limit: Duration) -> Result<PointerHold> {
    // New ids follow the registry's (1 to 3), in order.
    const MANAGER: u32 = 4;
    const POINTER: u32 = POINTER_ID;
    const SYNC: u32 = 6;
    let start = Instant::now();
    let (mut c, globals) = registry(socket, limit)?;
    let Some((name, _, _)) = globals.iter().find(|(_, i, _)| i == VIRTUAL_POINTER) else {
        return Err(format!("wayland: the compositor offers no {VIRTUAL_POINTER}"));
    };
    let mut args = Vec::new();
    put_u32(&mut args, *name);
    put_str(&mut args, VIRTUAL_POINTER);
    put_u32(&mut args, 1);
    put_u32(&mut args, MANAGER);
    c.send(&message(REGISTRY, 0, &args))?;
    // create_virtual_pointer(seat: null, the default seat; id).
    let mut args = Vec::new();
    put_u32(&mut args, 0);
    put_u32(&mut args, POINTER);
    c.send(&message(MANAGER, 0, &args))?;
    let mut args = Vec::new();
    put_u32(&mut args, SYNC);
    c.send(&message(DISPLAY, 0, &args))?;
    loop {
        if start.elapsed() > limit {
            return Err("wayland: the virtual pointer was not confirmed".into());
        }
        let Some((obj, op, args)) = c.next()? else { continue };
        match (obj, op) {
            (DISPLAY, 0) => return Err(display_error(&args)),
            (SYNC, 0) => return Ok(PointerHold { conn: c, next_id: 7, start }),
            _ => {}
        }
    }
}

// ------------------------------------------------------------ keyboard

/// One key of the US layout: its evdev code, its keysyms without and with
/// Shift (`""`: one level), and the characters those type (`""`: none).
struct Key {
    code: u16,
    base: &'static str,
    shifted: &'static str,
    chars: &'static str,
}

const fn k(code: u16, base: &'static str, shifted: &'static str, chars: &'static str) -> Key {
    Key { code, base, shifted, chars }
}

/// The keys the runner can press, by evdev code (`linux/input-event-codes.h`),
/// on the US layout. The one table behind the uploaded keymap, the step
/// grammar's key names (each key's unshifted keysym) and `text`'s
/// characters (D734).
const KEYS: &[Key] = &[
    k(1, "Escape", "", ""),
    k(2, "1", "exclam", "1!"),
    k(3, "2", "at", "2@"),
    k(4, "3", "numbersign", "3#"),
    k(5, "4", "dollar", "4$"),
    k(6, "5", "percent", "5%"),
    k(7, "6", "asciicircum", "6^"),
    k(8, "7", "ampersand", "7&"),
    k(9, "8", "asterisk", "8*"),
    k(10, "9", "parenleft", "9("),
    k(11, "0", "parenright", "0)"),
    k(12, "minus", "underscore", "-_"),
    k(13, "equal", "plus", "=+"),
    k(14, "BackSpace", "", ""),
    k(15, "Tab", "", ""),
    k(16, "q", "Q", "qQ"),
    k(17, "w", "W", "wW"),
    k(18, "e", "E", "eE"),
    k(19, "r", "R", "rR"),
    k(20, "t", "T", "tT"),
    k(21, "y", "Y", "yY"),
    k(22, "u", "U", "uU"),
    k(23, "i", "I", "iI"),
    k(24, "o", "O", "oO"),
    k(25, "p", "P", "pP"),
    k(26, "bracketleft", "braceleft", "[{"),
    k(27, "bracketright", "braceright", "]}"),
    k(28, "Return", "", ""),
    k(29, "Control_L", "", ""),
    k(30, "a", "A", "aA"),
    k(31, "s", "S", "sS"),
    k(32, "d", "D", "dD"),
    k(33, "f", "F", "fF"),
    k(34, "g", "G", "gG"),
    k(35, "h", "H", "hH"),
    k(36, "j", "J", "jJ"),
    k(37, "k", "K", "kK"),
    k(38, "l", "L", "lL"),
    k(39, "semicolon", "colon", ";:"),
    k(40, "apostrophe", "quotedbl", "'\""),
    k(41, "grave", "asciitilde", "`~"),
    k(42, "Shift_L", "", ""),
    k(43, "backslash", "bar", "\\|"),
    k(44, "z", "Z", "zZ"),
    k(45, "x", "X", "xX"),
    k(46, "c", "C", "cC"),
    k(47, "v", "V", "vV"),
    k(48, "b", "B", "bB"),
    k(49, "n", "N", "nN"),
    k(50, "m", "M", "mM"),
    k(51, "comma", "less", ",<"),
    k(52, "period", "greater", ".>"),
    k(53, "slash", "question", "/?"),
    k(56, "Alt_L", "", ""),
    k(57, "space", "", " "),
    k(59, "F1", "", ""),
    k(60, "F2", "", ""),
    k(61, "F3", "", ""),
    k(62, "F4", "", ""),
    k(63, "F5", "", ""),
    k(64, "F6", "", ""),
    k(65, "F7", "", ""),
    k(66, "F8", "", ""),
    k(67, "F9", "", ""),
    k(68, "F10", "", ""),
    k(87, "F11", "", ""),
    k(88, "F12", "", ""),
    k(102, "Home", "", ""),
    k(103, "Up", "", ""),
    k(104, "Prior", "", ""),
    k(105, "Left", "", ""),
    k(106, "Right", "", ""),
    k(107, "End", "", ""),
    k(108, "Down", "", ""),
    k(109, "Next", "", ""),
    k(110, "Insert", "", ""),
    k(111, "Delete", "", ""),
    k(125, "Super_L", "", ""),
];

/// XKB keycodes are evdev codes plus 8.
const EVDEV_OFFSET: u16 = 8;

/// The step grammar's modifiers: name, the modifier key's keysym, and its
/// mask in the keymap (the real modifiers' bits: Shift 0, Control 2, Mod1
/// 3, Mod4 6).
const MODIFIERS: [(&str, &str, u32); 4] =
    [("shift", "Shift_L", 1), ("ctrl", "Control_L", 1 << 2), ("alt", "Alt_L", 1 << 3), ("super", "Super_L", 1 << 6)];

/// The evdev code of the key whose unshifted keysym is `sym`.
pub fn key_code(sym: &str) -> Option<u16> {
    KEYS.iter().find(|k| k.base == sym).map(|k| k.code)
}

/// The key typing `c`, and whether it needs Shift.
pub fn char_key(c: char) -> Option<(u16, bool)> {
    KEYS.iter().find_map(|k| {
        let mut chars = k.chars.chars();
        match (chars.next(), chars.next()) {
            (Some(b), _) if b == c => Some((k.code, false)),
            (_, Some(s)) if s == c => Some((k.code, true)),
            _ => None,
        }
    })
}

/// The keymap the virtual keyboard uploads: XKB text v1, written from
/// [`KEYS`]. Key `<K<code>>` has keycode `code + 8`.
pub fn keymap() -> String {
    let mut s = String::from("xkb_keymap {\nxkb_keycodes \"minwine-us\" {\n    minimum = 8;\n    maximum = 255;\n");
    for k in KEYS {
        let _ = writeln!(s, "    <K{}> = {};", k.code, k.code + EVDEV_OFFSET);
    }
    s.push_str(
        "};\n\
         xkb_types \"minwine-us\" {\n\
         \x20   virtual_modifiers Alt,Super;\n\
         \x20   type \"ONE_LEVEL\" {\n\
         \x20       modifiers = none;\n\
         \x20       level_name[Level1] = \"Any\";\n\
         \x20   };\n\
         \x20   type \"TWO_LEVEL\" {\n\
         \x20       modifiers = Shift;\n\
         \x20       map[Shift] = Level2;\n\
         \x20       level_name[Level1] = \"Base\";\n\
         \x20       level_name[Level2] = \"Shift\";\n\
         \x20   };\n\
         \x20   type \"ALPHABETIC\" {\n\
         \x20       modifiers = Shift+Lock;\n\
         \x20       map[Shift] = Level2;\n\
         \x20       map[Lock] = Level2;\n\
         \x20       level_name[Level1] = \"Base\";\n\
         \x20       level_name[Level2] = \"Caps\";\n\
         \x20   };\n\
         };\n\
         xkb_compat \"minwine-us\" {\n\
         \x20   virtual_modifiers Alt,Super;\n\
         \x20   interpret Shift_L { action = SetMods(modifiers = Shift, clearLocks); };\n\
         \x20   interpret Control_L { action = SetMods(modifiers = Control, clearLocks); };\n\
         \x20   interpret Alt_L { virtualModifier = Alt; action = SetMods(modifiers = modMapMods, clearLocks); };\n\
         \x20   interpret Super_L { virtualModifier = Super; action = SetMods(modifiers = modMapMods, clearLocks); };\n\
         };\n\
         xkb_symbols \"minwine-us\" {\n\
         \x20   name[Group1] = \"English (US)\";\n",
    );
    for k in KEYS {
        let ty = match k.shifted {
            "" => "ONE_LEVEL",
            _ if k.chars.starts_with(|c: char| c.is_ascii_lowercase()) => "ALPHABETIC",
            _ => "TWO_LEVEL",
        };
        let syms = if k.shifted.is_empty() { k.base.to_string() } else { format!("{}, {}", k.base, k.shifted) };
        let _ = writeln!(s, "    key <K{}> {{ type = \"{ty}\", symbols[Group1] = [ {syms} ] }};", k.code);
    }
    for (real, sym) in [("Shift", "Shift_L"), ("Control", "Control_L"), ("Mod1", "Alt_L"), ("Mod4", "Super_L")] {
        let code = key_code(sym).expect("a modifier key");
        let _ = writeln!(s, "    modifier_map {real} {{ <K{code}> }};");
    }
    s.push_str("};\n};\n");
    s
}

/// One event the virtual keyboard sends: a key (evdev code, pressed) or
/// the depressed modifiers' mask, or the locked ones' or the layout, which
/// stay for the events after them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    Key(u16, bool),
    Mods(u32),
    Locks(u32),
    Group(u32),
}

/// A keymap with the layouts of xkb's `symbols` (`pc+de+inet(evdev)`), whose
/// files the compositor reads.
pub fn layouts_keymap(symbols: &str) -> String {
    format!(
        "xkb_keymap {{\n\
         xkb_keycodes {{ include \"evdev\" }};\n\
         xkb_types {{ include \"complete\" }};\n\
         xkb_compat {{ include \"complete\" }};\n\
         xkb_symbols {{ include \"{symbols}\" }};\n\
         }};\n"
    )
}

/// The events of key `code` with the keys `mods` held, by evdev codes: Shift
/// and AltGr have the masks of [`layouts_keymap`].
pub fn chord_events(mods: &[u16], code: u16) -> Vec<KeyEvent> {
    let mods: Vec<(u16, u32)> = mods.iter().map(|&m| (m, if m == 100 { 1 << 7 } else { 1 })).collect();
    with_modifiers(&mods, &[KeyEvent::Key(code, true), KeyEvent::Key(code, false)])
}

/// Press and release around `inner`: each modifier key goes down and the
/// depressed mask follows it, as a physical keyboard's state would, and
/// both come back in reverse order.
fn with_modifiers(mods: &[(u16, u32)], inner: &[KeyEvent]) -> Vec<KeyEvent> {
    let mut ev = Vec::new();
    let mut mask = 0;
    for &(code, m) in mods {
        mask |= m;
        ev.extend([KeyEvent::Key(code, true), KeyEvent::Mods(mask)]);
    }
    ev.extend_from_slice(inner);
    for &(code, m) in mods.iter().rev() {
        mask &= !m;
        ev.extend([KeyEvent::Key(code, false), KeyEvent::Mods(mask)]);
    }
    ev
}

/// The events of one step key combination, `[ctrl+|alt+|shift+|super+]...<key>`.
pub fn combo_events(combo: &str) -> Result<Vec<KeyEvent>> {
    let mut parts: Vec<&str> = combo.split('+').collect();
    let key = parts.pop().unwrap_or_default();
    let code = key_code(key).ok_or_else(|| format!("key {combo:?}: no key {key:?} in the keymap"))?;
    let mods = parts
        .iter()
        .map(|m| {
            let (_, sym, mask) =
                MODIFIERS.iter().find(|(n, _, _)| n == m).ok_or_else(|| format!("key {combo:?}: no modifier {m:?}"))?;
            Ok((key_code(sym).expect("a modifier key"), *mask))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(with_modifiers(&mods, &[KeyEvent::Key(code, true), KeyEvent::Key(code, false)]))
}

/// The events of key `sym` alone, `down` or up; no other modifier is held.
pub fn half_events(sym: &str, down: bool) -> Result<Vec<KeyEvent>> {
    let code = key_code(sym).ok_or_else(|| format!("no key {sym:?} in the keymap"))?;
    let mask = MODIFIERS.iter().find(|(_, s, _)| *s == sym).map(|(_, _, mask)| KeyEvent::Mods(mask * u32::from(down)));
    Ok(std::iter::once(KeyEvent::Key(code, down)).chain(mask).collect())
}

/// The events typing `text` on the US layout, Shift where a character
/// needs it.
pub fn text_events(text: &str) -> Result<Vec<KeyEvent>> {
    let shift = (key_code("Shift_L").expect("Shift_L"), MODIFIERS[0].2);
    let mut ev = Vec::new();
    for c in text.chars() {
        let (code, shifted) = char_key(c).ok_or_else(|| format!("text: no key types {c:?} on the US layout"))?;
        let press = [KeyEvent::Key(code, true), KeyEvent::Key(code, false)];
        ev.extend(if shifted { with_modifiers(&[shift], &press) } else { press.to_vec() });
    }
    Ok(ev)
}

/// Events as the log shows them: `+16` pressed, `-16` released, `m4` the
/// depressed mask (evdev codes; the keycodes are 8 more).
pub fn describe(events: &[KeyEvent]) -> String {
    let words: Vec<String> = events
        .iter()
        .map(|e| match e {
            KeyEvent::Key(c, true) => format!("+{c}"),
            KeyEvent::Key(c, false) => format!("-{c}"),
            KeyEvent::Mods(m) => format!("m{m}"),
            KeyEvent::Locks(m) => format!("l{m}"),
            KeyEvent::Group(g) => format!("g{g}"),
        })
        .collect();
    words.join(" ")
}

/// `cargo xtask keys --socket <path> [--pause-ms N] [--hold-ms H] <key>...`
/// or `--stdin`, which keeps one keyboard and reads `<key> [hold-ms]` lines
/// (and, through a virtual pointer, `button:<left|right|middle> [hold-ms]`
/// and `move <dx> <dy>` lines, D810):
/// each key combination typed through a [`Keyboard`] held on the compositor
/// at `path`, `N` ms apart (default 300), its key held `H` ms (default 0)
/// before its release, for driving a program in a nested
/// compositor the caller owns. The caller's own display socket
/// (`$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY`, or `WAYLAND_DISPLAY` when it is a
/// path) is refused, so input never reaches the user's session.
pub fn keys_command(args: &[String]) -> Result<()> {
    let mut socket = None;
    let mut pause = Duration::from_millis(300);
    let mut hold = Duration::ZERO;
    let mut stdin = false;
    let mut keys = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--socket" => socket = Some(PathBuf::from(it.next().ok_or("keys: --socket needs a path")?)),
            "--pause-ms" => {
                let n: u64 = it.next().and_then(|v| v.parse().ok()).ok_or("keys: --pause-ms needs a number")?;
                pause = Duration::from_millis(n);
            }
            "--stdin" => stdin = true,
            "--hold-ms" => {
                let n: u64 = it.next().and_then(|v| v.parse().ok()).ok_or("keys: --hold-ms needs a number")?;
                hold = Duration::from_millis(n);
            }
            k => keys.push(k.to_string()),
        }
    }
    let socket = socket.ok_or("keys: --socket <path> is required")?;
    if is_user_display(&socket) {
        return Err(format!(
            "keys: {} may be the caller's own display; use a nested compositor's socket in its own runtime directory",
            socket.display()
        ));
    }
    let mut events = Vec::new();
    for k in &keys {
        events.push(combo_events(k)?);
    }
    let mut kb = Keyboard::hold(&socket, Duration::from_secs(10))?;
    if stdin {
        // One keyboard for the whole session: lines `<key> [hold-ms]`,
        // until end of input.
        let mut pointer: Option<PointerHold> = None;
        for line in std::io::stdin().lines() {
            let line = line.map_err(|e| format!("keys: stdin: {e}"))?;
            let mut words = line.split_whitespace();
            let Some(k) = words.next() else { continue };
            // The pointer (D810): `button:<left|right|middle> [hold-ms]`
            // and `move <dx> <dy>`, through a virtual pointer made at its
            // first use and held for the session.
            if let Some(b) = k.strip_prefix("button:") {
                let code = button_code(b).ok_or_else(|| format!("keys: no button {b:?}"))?;
                let held = Duration::from_millis(words.next().and_then(|w| w.parse().ok()).unwrap_or(0));
                if pointer.is_none() {
                    pointer = Some(hold_pointer(&socket, Duration::from_secs(10))?);
                }
                let p = pointer.as_mut().expect("held");
                p.button(code, true, Duration::from_secs(10))?;
                std::thread::sleep(held);
                p.button(code, false, Duration::from_secs(10))?;
                println!("keys: button {b} held {} ms", held.as_millis());
                continue;
            }
            if k == "move" {
                let mut n = || words.next().and_then(|w| w.parse::<f64>().ok());
                let (Some(dx), Some(dy)) = (n(), n()) else {
                    return Err("keys: move needs <dx> <dy>".into());
                };
                if pointer.is_none() {
                    pointer = Some(hold_pointer(&socket, Duration::from_secs(10))?);
                }
                pointer.as_mut().expect("held").motion(dx, dy, Duration::from_secs(10))?;
                println!("keys: move {dx} {dy}");
                continue;
            }
            let held = Duration::from_millis(words.next().and_then(|w| w.parse().ok()).unwrap_or(0));
            let ev = combo_events(k)?;
            let split = ev.iter().position(|e| matches!(e, KeyEvent::Key(_, false))).unwrap_or(ev.len());
            kb.send(&ev[..split], Duration::from_millis(30), Duration::from_secs(10))?;
            std::thread::sleep(held);
            kb.send(&ev[split..], Duration::from_millis(30), Duration::from_secs(10))?;
            println!("keys: {k} held {} ms ({})", held.as_millis(), describe(&ev));
        }
        return Ok(());
    }
    for (k, ev) in keys.iter().zip(&events) {
        // Up to the first release, the hold, then the rest.
        let split = ev.iter().position(|e| matches!(e, KeyEvent::Key(_, false))).unwrap_or(ev.len());
        kb.send(&ev[..split], Duration::from_millis(30), Duration::from_secs(10))?;
        std::thread::sleep(hold);
        kb.send(&ev[split..], Duration::from_millis(30), Duration::from_secs(10))?;
        println!("keys: {k} ({})", describe(ev));
        std::thread::sleep(pause);
    }
    Ok(())
}

/// Whether `socket` may be the caller's own Wayland display.
fn is_user_display(socket: &Path) -> bool {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let display = std::env::var_os("WAYLAND_DISPLAY").map(PathBuf::from);
    may_be_display(socket, runtime.as_deref(), display.as_deref())
}

/// Whether `socket` is the display `display` names (absolute, or in
/// `runtime`), or lies in `runtime` at all, where a session's displays live
/// (a nested compositor gets a runtime directory of its own). Paths are
/// compared after resolving links.
fn may_be_display(socket: &Path, runtime: Option<&Path>, display: Option<&Path>) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let socket = canon(socket);
    let runtime = runtime.map(canon);
    if runtime.as_deref().is_some_and(|d| socket.parent() == Some(d)) {
        return true;
    }
    let user = match (display, runtime) {
        (Some(d), _) if d.is_absolute() => d.to_path_buf(),
        (Some(d), Some(dir)) => dir.join(d),
        _ => return false,
    };
    canon(&user) == socket
}

/// A virtual keyboard held on the compositor's seat, with the US keymap.
/// Dropping it closes the connection, which removes the device.
pub struct Keyboard {
    conn: Conn,
    next_id: u32,
    start: Instant,
    /// The locked modifiers and the layout.
    locked: u32,
    group: u32,
}

/// The keyboard's object id; new ids follow the registry's (1 to 3).
const KEYBOARD: u32 = 6;

impl Keyboard {
    /// Create a virtual keyboard on the first seat of the compositor at
    /// `socket`, upload [`keymap`] and wait until the compositor has
    /// processed both.
    pub fn hold(socket: &Path, limit: Duration) -> Result<Keyboard> {
        Keyboard::with_keymap(socket, keymap(), limit)
    }

    /// The same with keymap `text`.
    pub fn with_keymap(socket: &Path, text: String, limit: Duration) -> Result<Keyboard> {
        const SEAT_ID: u32 = 4;
        const MANAGER: u32 = 5;
        let start = Instant::now();
        let (mut c, globals) = registry(socket, limit)?;
        let find = |iface: &str| {
            globals
                .iter()
                .find(|(_, i, _)| i == iface)
                .map(|(n, _, _)| *n)
                .ok_or_else(|| format!("wayland: the compositor offers no {iface}"))
        };
        let (seat, manager) = (find(SEAT)?, find(VIRTUAL_KEYBOARD)?);
        for (name, iface, id) in [(seat, SEAT, SEAT_ID), (manager, VIRTUAL_KEYBOARD, MANAGER)] {
            let mut args = Vec::new();
            put_u32(&mut args, name);
            put_str(&mut args, iface);
            put_u32(&mut args, 1);
            put_u32(&mut args, id);
            c.send(&message(REGISTRY, 0, &args))?;
        }
        // create_virtual_keyboard(seat, id).
        let mut args = Vec::new();
        put_u32(&mut args, SEAT_ID);
        put_u32(&mut args, KEYBOARD);
        c.send(&message(MANAGER, 0, &args))?;
        // keymap(format 1 = xkb_v1, fd, size): the text and its NUL, in a
        // sealed memfd.
        let mut text = text.into_bytes();
        text.push(0);
        let file = keymap_file(&text)?;
        let mut args = Vec::new();
        put_u32(&mut args, 1);
        put_u32(&mut args, text.len() as u32);
        c.send_fd(&message(KEYBOARD, 0, &args), std::os::fd::AsFd::as_fd(&file))?;
        drop(file);
        let mut kb = Keyboard { conn: c, next_id: 7, start, locked: 0, group: 0 };
        kb.roundtrip(limit.saturating_sub(start.elapsed()))?;
        Ok(kb)
    }

    /// Send `events`, `pause` apart, then wait (at most `limit`) until the
    /// compositor has processed them.
    pub fn send(&mut self, events: &[KeyEvent], pause: Duration, limit: Duration) -> Result<()> {
        for e in events {
            let mut args = Vec::new();
            let m = match *e {
                KeyEvent::Key(code, down) => {
                    put_u32(&mut args, self.start.elapsed().as_millis() as u32);
                    put_u32(&mut args, u32::from(code));
                    put_u32(&mut args, u32::from(down));
                    message(KEYBOARD, 1, &args)
                }
                KeyEvent::Mods(_) | KeyEvent::Locks(_) | KeyEvent::Group(_) => {
                    let mut depressed = 0;
                    match *e {
                        KeyEvent::Locks(m) => self.locked = m,
                        KeyEvent::Group(g) => self.group = g,
                        KeyEvent::Mods(m) => depressed = m,
                        KeyEvent::Key(..) => {}
                    }
                    // depressed, latched, locked, group.
                    for v in [depressed, 0, self.locked, self.group] {
                        put_u32(&mut args, v);
                    }
                    message(KEYBOARD, 2, &args)
                }
            };
            self.conn.send(&m)?;
            std::thread::sleep(pause);
        }
        self.roundtrip(limit)
    }

    /// `wl_display.sync`, and wait for its `done`; a protocol error ends it.
    fn roundtrip(&mut self, limit: Duration) -> Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        let mut args = Vec::new();
        put_u32(&mut args, id);
        self.conn.send(&message(DISPLAY, 0, &args))?;
        let start = Instant::now();
        loop {
            if start.elapsed() > limit {
                return Err("wayland: the virtual keyboard's requests were not confirmed".into());
            }
            let Some((obj, op, args)) = self.conn.next()? else { continue };
            match (obj, op) {
                (DISPLAY, 0) => return Err(display_error(&args)),
                (o, 0) if o == id => return Ok(()),
                _ => {}
            }
        }
    }
}

/// A sealed memfd holding `bytes`.
fn keymap_file(bytes: &[u8]) -> Result<std::fs::File> {
    use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};
    let fd = memfd_create("minwine-keymap", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)
        .map_err(|e| format!("memfd_create: {e}"))?;
    let mut f = std::fs::File::from(fd);
    f.write_all(bytes).map_err(|e| format!("keymap memfd: {e}"))?;
    // The receiver shares the file offset; a reader (not only `mmap`) starts at 0.
    std::io::Seek::rewind(&mut f).map_err(|e| format!("keymap memfd: {e}"))?;
    fcntl_add_seals(&f, SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE | SealFlags::SEAL)
        .map_err(|e| format!("keymap memfd seals: {e}"))?;
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-wayland-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_offer_names_what_is_missing_and_what_is_not_used() {
        let g = [("wl_output", 4), ("wl_output", 4), ("wl_shm", 2), ("zzz", 1)].map(|(n, v)| (n.to_string(), v));
        let text = offer(&g);
        assert!(text.contains("\nwl_shm\t2\n") && text.contains("\nwl_seat\tMISSING, and needed\n"), "{text}");
        assert!(text.contains("\nwp_viewporter\tmissing\n") && text.ends_with("# others\nzzz\t1\n"), "{text}");
        assert_eq!(text.matches("wl_output").count(), 1);
    }

    #[test]
    fn keys_refuse_the_session_s_displays() {
        let d = scratch("display");
        let (session, nested) = (d.join("run"), d.join("nested"));
        std::fs::create_dir_all(&session).unwrap();
        std::fs::create_dir_all(&nested).unwrap();
        let mine = session.join("wayland-1");
        std::fs::write(&mine, b"").unwrap();
        // The session's display, by name or path, and any socket beside it.
        assert!(may_be_display(&mine, Some(&session), Some(Path::new("wayland-1"))));
        assert!(may_be_display(&mine, None, Some(&mine)));
        assert!(may_be_display(&session.join("wayland-9"), Some(&session), None));
        // A link to it is the same socket.
        let link = nested.join("link-to-session");
        std::os::unix::fs::symlink(&mine, &link).unwrap();
        assert!(may_be_display(&link, Some(&session), Some(Path::new("wayland-1"))));
        // A nested compositor's own runtime directory is not.
        assert!(!may_be_display(&nested.join("wayland-1"), Some(&session), Some(Path::new("wayland-1"))));
        assert!(!may_be_display(&nested.join("wayland-1"), None, None));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn event_str(obj: u32, op: u16, s: &str) -> Vec<u8> {
        let mut a = Vec::new();
        put_str(&mut a, s);
        message(obj, op, &a)
    }

    /// A stand-in compositor: reads the client's requests, answers with
    /// the registry, then lists two toplevels.
    fn serve(listener: UnixListener, with_list: bool) {
        let (mut s, _) = listener.accept().unwrap();
        let mut req = [0u8; 256];
        let _ = s.read(&mut req).unwrap();
        let mut out = Vec::new();
        let mut g = Vec::new();
        put_u32(&mut g, 7);
        put_str(&mut g, "wl_compositor");
        put_u32(&mut g, 5);
        out.extend(message(REGISTRY, 0, &g));
        if with_list {
            let mut g = Vec::new();
            put_u32(&mut g, 9);
            put_str(&mut g, TOPLEVEL_LIST);
            put_u32(&mut g, 1);
            out.extend(message(REGISTRY, 0, &g));
        }
        let mut d = Vec::new();
        put_u32(&mut d, 0);
        out.extend(message(CALLBACK, 0, &d));
        s.write_all(&out).unwrap();
        if !with_list {
            return;
        }
        let _ = s.read(&mut req).unwrap();
        let mut out = Vec::new();
        for (id, title) in [(0xff00_0000u32, "other"), (0xff00_0001, "m9_keyboard A")] {
            let mut a = Vec::new();
            put_u32(&mut a, id);
            out.extend(message(LIST, 0, &a));
            out.extend(event_str(id, 3, "minwine.m9_keyboard"));
            out.extend(event_str(id, 2, title));
            out.extend(message(id, 1, &[]));
        }
        // Split the stream mid-message: the client must reassemble it.
        let (a, b) = out.split_at(out.len() / 2 + 3);
        s.write_all(a).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        s.write_all(b).unwrap();
        // Hold the connection until the client goes.
        while s.read(&mut req).is_ok_and(|n| n > 0) {}
    }

    #[test]
    fn strings_are_padded_and_messages_sized() {
        let mut a = Vec::new();
        put_str(&mut a, "abc");
        assert_eq!(a, [4, 0, 0, 0, b'a', b'b', b'c', 0]);
        let mut a = Vec::new();
        put_str(&mut a, "abcd");
        assert_eq!(a.len(), 12);
        let m = message(2, 0, &a);
        assert_eq!(u32::from_ne_bytes(m[4..8].try_into().unwrap()) >> 16, 20);
        assert_eq!(Args { b: &a }.string().unwrap(), "abcd");
        assert!(Args { b: &a[..6] }.string().is_err(), "short string");
    }

    #[test]
    fn waits_for_the_matching_toplevel() {
        let dir = scratch("wait");
        let sock = dir.join("wayland-0");
        let l = UnixListener::bind(&sock).unwrap();
        let t = std::thread::spawn(move || serve(l, true));
        let got =
            wait_window(&sock, &|t| crate::util::glob("m9_keyboard*", &t.title), Duration::from_secs(10)).unwrap();
        assert_eq!(got, Toplevel { title: "m9_keyboard A".into(), app_id: "minwine.m9_keyboard".into() });
        t.join().unwrap();

        let sock = dir.join("wayland-1");
        let l = UnixListener::bind(&sock).unwrap();
        let t = std::thread::spawn(move || serve(l, false));
        let e = wait_window(&sock, &|_| true, Duration::from_secs(10)).unwrap_err();
        assert!(e.contains("offers no ext_foreign_toplevel_list_v1"), "{e}");
        t.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_window_that_never_comes_times_out_and_names_what_was_seen() {
        let dir = scratch("timeout");
        let sock = dir.join("wayland-0");
        let l = UnixListener::bind(&sock).unwrap();
        let t = std::thread::spawn(move || serve(l, true));
        let e = wait_window(&sock, &|t| t.title == "absent", Duration::from_secs(1)).unwrap_err();
        assert!(e.contains("no matching window") && e.contains("\"m9_keyboard A\""), "{e}");
        t.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_character_and_key_name_has_one_key_and_the_keymap_lists_them() {
        // Printable ASCII is the US layout's: each character has a key.
        for c in ' '..='~' {
            assert!(char_key(c).is_some(), "{c:?}");
        }
        assert_eq!(char_key('q'), Some((16, false)));
        assert_eq!(char_key('Q'), Some((16, true)));
        assert_eq!(char_key('-'), Some((12, false)));
        assert_eq!(char_key('_'), Some((12, true)));
        assert_eq!(char_key('é'), None);
        let mut codes: Vec<u16> = KEYS.iter().map(|k| k.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), KEYS.len(), "one row per key");
        // Real evdev codes, and keycodes 8 more.
        assert_eq!((key_code("Next"), key_code("q"), key_code("Prior")), (Some(109), Some(16), Some(104)));
        let map = keymap();
        assert!(map.contains("<K109> = 117;") && map.contains("<K16> = 24;"), "{map}");
        assert!(map.contains("key <K109> { type = \"ONE_LEVEL\", symbols[Group1] = [ Next ] };"));
        assert!(map.contains("key <K16> { type = \"ALPHABETIC\", symbols[Group1] = [ q, Q ] };"));
        assert!(map.contains("key <K2> { type = \"TWO_LEVEL\", symbols[Group1] = [ 1, exclam ] };"));
        assert!(map.contains("modifier_map Control { <K29> };") && map.contains("modifier_map Mod4 { <K125> };"));
        assert_eq!(map.matches('{').count(), map.matches('}').count());
    }

    #[test]
    fn combinations_and_text_become_presses_with_their_modifier_masks() {
        assert_eq!(describe(&combo_events("Next").unwrap()), "+109 -109");
        assert_eq!(describe(&combo_events("ctrl+q").unwrap()), "+29 m4 +16 -16 -29 m0");
        assert_eq!(describe(&combo_events("alt+F4").unwrap()), "+56 m8 +62 -62 -56 m0");
        assert_eq!(
            describe(&combo_events("ctrl+shift+super+z").unwrap()),
            "+29 m4 +42 m5 +125 m69 +44 -44 -125 m5 -42 m4 -29 m0"
        );
        assert!(combo_events("hyper+a").is_err() && combo_events("F13").is_err());
        assert_eq!(describe(&text_events("aB-").unwrap()), "+30 -30 +42 m1 +48 -48 -42 m0 +12 -12");
        assert!(text_events("é").unwrap_err().contains("no key types"));
    }

    /// The keymap compiles with libxkbcommon, when its `xkbcli` is on the
    /// host (not required); the compiled map keeps the real keycodes.
    #[test]
    fn the_keymap_compiles_with_xkbcli_when_present() {
        let Some(xkbcli) = crate::m9check::on_path("xkbcli") else {
            eprintln!("xkbcli not on PATH: skipped");
            return;
        };
        let dir = scratch("xkbcli");
        let file = dir.join("keymap.xkb");
        std::fs::write(&file, keymap()).unwrap();
        let out = std::process::Command::new(xkbcli)
            .args(["compile-keymap", "--format", "1", "--keymap"])
            .arg(&file)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(
            String::from_utf8_lossy(&out.stderr).trim().is_empty(),
            "warnings: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let compact: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for want in
            ["<K109> = 117;", "<K16> = 24;", "<K29> = 37;", "[ Next ]", "[ q, Q ]", "modifier_map Control { <K29> };"]
        {
            assert!(compact.contains(want), "{want}: {text}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_keyboard_uploads_a_sealed_keymap_then_sends_keys_and_modifiers() {
        let dir = scratch("keyboard");
        let comp = fake::Compositor::start(&dir, &[SEAT, VIRTUAL_KEYBOARD]);
        let mut kb = Keyboard::hold(&comp.socket, Duration::from_secs(10)).unwrap();
        kb.send(&combo_events("ctrl+q").unwrap(), Duration::ZERO, Duration::from_secs(10)).unwrap();
        drop(kb);
        let log = comp.stop();
        let want = [
            "bind wl_seat 1",
            "bind zwp_virtual_keyboard_manager_v1 1",
            "create_virtual_keyboard wl_seat",
            "keymap 1 sealed",
            "sync",
            "key 29 1",
            "modifiers 4 0 0 0",
            "key 16 1",
            "key 16 0",
            "key 29 0",
            "modifiers 0 0 0 0",
            "sync",
        ];
        assert_eq!(log.requests, want, "{log:?}");
        let mut text = keymap().into_bytes();
        text.push(0);
        assert_eq!(log.keymap, text, "the keymap and its NUL arrive whole");
        // A compositor without the manager: an error naming it.
        let comp = fake::Compositor::start(&dir, &[SEAT]);
        let e = Keyboard::hold(&comp.socket, Duration::from_secs(10)).err().unwrap();
        assert!(e.contains("offers no zwp_virtual_keyboard_manager_v1"), "{e}");
        comp.stop();
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// A stand-in compositor for tests: it announces the globals it is given,
/// answers `sync`, and records the requests of every connection, with the
/// keymap passed by descriptor.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Default)]
    pub struct Log {
        pub requests: Vec<String>,
        pub keymap: Vec<u8>,
    }

    pub struct Compositor {
        pub socket: PathBuf,
        log: Arc<Mutex<Log>>,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Compositor {
        /// Listen on `dir/wayland-fake`, offering `globals` (version 1 each).
        pub fn start(dir: &Path, globals: &[&str]) -> Compositor {
            let socket = dir.join("wayland-fake");
            let _ = std::fs::remove_file(&socket);
            let l = UnixListener::bind(&socket).unwrap();
            l.set_nonblocking(true).unwrap();
            let log = Arc::new(Mutex::new(Log::default()));
            let stop = Arc::new(AtomicBool::new(false));
            let globals: Vec<String> = globals.iter().map(|s| s.to_string()).collect();
            let (log2, stop2) = (log.clone(), stop.clone());
            let thread = std::thread::spawn(move || {
                let mut conns = Vec::new();
                while !stop2.load(Ordering::SeqCst) {
                    match l.accept() {
                        Ok((s, _)) => {
                            let (log, stop, globals) = (log2.clone(), stop2.clone(), globals.clone());
                            conns.push(std::thread::spawn(move || serve(s, &globals, &log, &stop)));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(5)),
                    }
                }
                for c in conns {
                    c.join().unwrap();
                }
            });
            Compositor { socket, log, stop, thread: Some(thread) }
        }

        /// Stop serving and return what was recorded.
        pub fn stop(mut self) -> Log {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(t) = self.thread.take() {
                t.join().unwrap();
            }
            std::mem::take(&mut *self.log.lock().unwrap())
        }
    }

    impl Drop for Compositor {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn serve(mut s: UnixStream, globals: &[String], log: &Mutex<Log>, stop: &AtomicBool) {
        use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
        use std::io::IoSliceMut;
        s.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
        let mut objects: BTreeMap<u32, String> = BTreeMap::from([(DISPLAY, "wl_display".to_string())]);
        let mut buf = Vec::new();
        let mut fds = Vec::new();
        let record = |r: String| log.lock().unwrap().requests.push(r);
        while !stop.load(Ordering::SeqCst) {
            let mut chunk = [0u8; 4096];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            match recvmsg(&s, &mut [IoSliceMut::new(&mut chunk)], &mut control, RecvFlags::empty()) {
                Ok(r) if r.bytes == 0 => return,
                Ok(r) => buf.extend_from_slice(&chunk[..r.bytes]),
                Err(_) => continue,
            }
            for m in control.drain() {
                if let RecvAncillaryMessage::ScmRights(got) = m {
                    fds.extend(got);
                }
            }
            while buf.len() >= 8 {
                let obj = u32::from_ne_bytes(buf[0..4].try_into().unwrap());
                let word = u32::from_ne_bytes(buf[4..8].try_into().unwrap());
                let size = (word >> 16) as usize;
                if buf.len() < size {
                    break;
                }
                let args: Vec<u8> = buf[8..size].to_vec();
                buf.drain(..size);
                let mut a = Args { b: &args };
                let iface = objects.get(&obj).cloned().unwrap_or_default();
                match (iface.as_str(), word & 0xffff) {
                    ("wl_display", 1) => {
                        let id = a.u32().unwrap();
                        objects.insert(id, "wl_registry".into());
                        let mut out = Vec::new();
                        for (n, g) in globals.iter().enumerate() {
                            let mut e = Vec::new();
                            put_u32(&mut e, n as u32 + 1);
                            put_str(&mut e, g);
                            put_u32(&mut e, 1);
                            out.extend(message(id, 0, &e));
                        }
                        s.write_all(&out).unwrap();
                    }
                    ("wl_display", 0) => {
                        let id = a.u32().unwrap();
                        if objects.contains_key(&REGISTRY) && objects.len() > 2 {
                            record("sync".into());
                        }
                        let mut d = Vec::new();
                        put_u32(&mut d, 0);
                        s.write_all(&message(id, 0, &d)).unwrap();
                    }
                    ("wl_registry", 0) => {
                        let (_, iface, version, id) =
                            (a.u32().unwrap(), a.string().unwrap(), a.u32().unwrap(), a.u32().unwrap());
                        record(format!("bind {iface} {version}"));
                        objects.insert(id, iface);
                    }
                    (VIRTUAL_KEYBOARD, 0) => {
                        let (seat, id) = (a.u32().unwrap(), a.u32().unwrap());
                        record(format!("create_virtual_keyboard {}", objects.get(&seat).cloned().unwrap_or_default()));
                        objects.insert(id, "keyboard".into());
                    }
                    (VIRTUAL_POINTER, 0) => {
                        let (_, id) = (a.u32().unwrap(), a.u32().unwrap());
                        record("create_virtual_pointer".into());
                        objects.insert(id, "pointer".into());
                    }
                    ("keyboard", 0) => {
                        let (format, size) = (a.u32().unwrap(), a.u32().unwrap());
                        let fd: std::os::fd::OwnedFd = fds.remove(0);
                        let seals = rustix::fs::fcntl_get_seals(&fd).unwrap();
                        let f = std::fs::File::from(fd);
                        let mut bytes = vec![0u8; size as usize];
                        std::os::unix::fs::FileExt::read_exact_at(&f, &mut bytes, 0).unwrap();
                        assert_eq!(f.metadata().unwrap().len(), u64::from(size));
                        let sealed = seals.contains(rustix::fs::SealFlags::WRITE | rustix::fs::SealFlags::SHRINK);
                        record(format!("keymap {format} {}", if sealed { "sealed" } else { "unsealed" }));
                        log.lock().unwrap().keymap = bytes;
                    }
                    ("keyboard", 1) => {
                        let (_, key, state) = (a.u32().unwrap(), a.u32().unwrap(), a.u32().unwrap());
                        record(format!("key {key} {state}"));
                    }
                    ("keyboard", 2) => {
                        let v: Vec<String> = (0..4).map(|_| a.u32().unwrap().to_string()).collect();
                        record(format!("modifiers {}", v.join(" ")));
                    }
                    (i, op) => record(format!("request {i}.{op}")),
                }
            }
        }
    }
}
