//! A minimal Wayland client for the target runner (M9 Task 45): it lists a
//! compositor's globals, waits for a toplevel window through
//! `ext_foreign_toplevel_list_v1`, and holds a virtual pointer
//! (`zwlr_virtual_pointer_manager_v1`) so a headless seat has a pointer for
//! sway's cursor commands to drive (D733). Only messages without file
//! descriptors are used, so plain `std` sockets suffice (D10: no new
//! dependencies).
//!
//! It speaks to the runner's own nested compositor only: the caller passes
//! the socket path inside the owned runtime directory, never the user's
//! `WAYLAND_DISPLAY`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::util::Result;

const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const CALLBACK: u32 = 3;
const LIST: u32 = 4;
pub const TOPLEVEL_LIST: &str = "ext_foreign_toplevel_list_v1";
pub const VIRTUAL_POINTER: &str = "zwlr_virtual_pointer_manager_v1";

/// A toplevel window as the compositor describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toplevel {
    pub title: String,
    pub app_id: String,
}

/// One message: `obj`, `opcode`, then the arguments.
fn message(obj: u32, opcode: u16, args: &[u8]) -> Vec<u8> {
    let size = 8 + args.len();
    let mut m = Vec::with_capacity(size);
    m.extend_from_slice(&obj.to_ne_bytes());
    m.extend_from_slice(&(((size as u32) << 16) | u32::from(opcode)).to_ne_bytes());
    m.extend_from_slice(args);
    m
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_ne_bytes());
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    put_u32(out, s.len() as u32 + 1);
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Reads arguments of one event.
struct Args<'a> {
    b: &'a [u8],
}

impl Args<'_> {
    fn u32(&mut self) -> Result<u32> {
        let (h, t) = self.b.split_at_checked(4).ok_or("wayland: short event")?;
        self.b = t;
        Ok(u32::from_ne_bytes(h.try_into().expect("four bytes")))
    }

    fn string(&mut self) -> Result<String> {
        let len = self.u32()? as usize;
        let padded = len.div_ceil(4) * 4;
        let (h, t) = self.b.split_at_checked(padded).ok_or("wayland: short string")?;
        self.b = t;
        let bytes = h.get(..len.saturating_sub(1)).unwrap_or_default();
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// A connection with an event buffer.
struct Conn {
    s: UnixStream,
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
fn display_error(args: &[u8]) -> String {
    let mut a = Args { b: args };
    let (obj, code) = (a.u32().unwrap_or(0), a.u32().unwrap_or(0));
    format!("wayland: protocol error on object {obj}, code {code}: {}", a.string().unwrap_or_default())
}

/// Connect, read the registry, and return the connection and its globals
/// (`(name, interface, version)`), in the order they were announced.
/// A global: its name, interface and version.
type Global = (u32, String, u32);

fn registry(socket: &Path, limit: Duration) -> Result<(Conn, Vec<Global>)> {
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
    _conn: Conn,
}

/// Create a virtual pointer on the default seat of the compositor at
/// `socket`, and hold it: the seat then has a pointer, so its clients bind
/// `wl_pointer` and receive the button events the compositor sends.
pub fn hold_pointer(socket: &Path, limit: Duration) -> Result<PointerHold> {
    // New ids follow the registry's (1 to 3), in order.
    const MANAGER: u32 = 4;
    const POINTER: u32 = 5;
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
            (SYNC, 0) => return Ok(PointerHold { _conn: c }),
            _ => {}
        }
    }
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
}
