//! Another program with a clipboard, for the scripted desktop: it copies text
//! and pastes what minwine's program copied. It has no window, so it goes
//! through `zwlr_data_control_manager_v1`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::hands::{Way, send};
use crate::util::Result;
use crate::wayland::{Args, DISPLAY, REGISTRY, display_error, message, put_str, put_u32, registry};

const CONTROL: &str = "zwlr_data_control_manager_v1";
const SEAT_ID: u32 = 4;
const MANAGER: u32 = 5;
const DEVICE: u32 = 6;
const SOURCES: u32 = 7;
const TEXT: &str = "text/plain;charset=utf-8";

#[derive(Debug, Default)]
struct Board {
    /// The offers' MIME types.
    offers: BTreeMap<u32, Vec<String>>,
    selection: Option<u32>,
    /// What this program copied.
    copied: Option<String>,
    /// Those that wait for an answer they never get.
    waiting: Vec<OwnedFd>,
}

impl Board {
    fn event(&mut self, obj: u32, op: u16, args: &[u8], fds: &mut Vec<OwnedFd>) -> Result<()> {
        let mut a = Args { b: args };
        match (obj, op) {
            (DISPLAY, 0) => return Err(display_error(args)),
            (DEVICE, 0) => drop(self.offers.insert(a.u32()?, Vec::new())),
            (DEVICE, 1) => self.selection = Some(a.u32()?).filter(|&id| id != 0),
            (SOURCES..0xFF00_0000, 0) if !fds.is_empty() => {
                let to = fds.remove(0);
                match &self.copied {
                    Some(text) => {
                        let _ = std::fs::File::from(to).write_all(text.as_bytes());
                    }
                    None => self.waiting.push(to),
                }
            }
            (0xFF00_0000.., 0) => self.offers.entry(obj).or_default().push(a.string()?),
            _ => {}
        }
        Ok(())
    }
}

pub struct Peer {
    socket: UnixStream,
    next: u32,
    board: Arc<Mutex<Board>>,
}

impl Peer {
    /// A program of the compositor at `compositor`.
    pub fn new(compositor: &Path, limit: Duration) -> Result<Peer> {
        let (conn, globals) = registry(compositor, limit)?;
        let socket = conn.s;
        let mut m = Vec::new();
        for (interface, id) in [("wl_seat", SEAT_ID), (CONTROL, MANAGER)] {
            let global = globals.iter().find(|(_, i, _)| i == interface);
            let (name, ..) = global.ok_or_else(|| format!("peer: the compositor offers no {interface}"))?;
            let mut args = Vec::new();
            put_u32(&mut args, *name);
            put_str(&mut args, interface);
            put_u32(&mut args, 1);
            put_u32(&mut args, id);
            m.extend(message(REGISTRY, 0, &args));
        }
        let args: Vec<u8> = [DEVICE, SEAT_ID].iter().flat_map(|v| v.to_ne_bytes()).collect();
        m.extend(message(MANAGER, 1, &args));
        send(&socket, &m, &mut Vec::new())?;
        socket.set_read_timeout(None).map_err(|e| e.to_string())?;
        let board = Arc::new(Mutex::new(Board::default()));
        let (from, seen) = (socket.try_clone().map_err(|e| e.to_string())?, board.clone());
        std::thread::spawn(move || {
            let mut way = Way::default();
            while way.read(&from) {
                while let Some((obj, op, args)) = way.next() {
                    if let Err(e) = seen.lock().expect("no panic").event(obj, op, &args, &mut way.fds) {
                        eprintln!("peer: {e}");
                    }
                }
            }
        });
        Ok(Peer { socket, next: SOURCES, board })
    }

    /// Copy `text`, or with `None` offer a text and never give it.
    pub fn copy(&mut self, text: Option<&str>) -> Result<()> {
        self.board.lock().expect("no panic").copied = text.map(String::from);
        let id = self.next;
        self.next += 1;
        let mut m = message(MANAGER, 0, &id.to_ne_bytes());
        for mime in [TEXT, "UTF8_STRING", "text/html"] {
            let mut args = Vec::new();
            put_str(&mut args, mime);
            m.extend(message(id, 0, &args));
        }
        m.extend(message(DEVICE, 0, &id.to_ne_bytes()));
        send(&self.socket, &m, &mut Vec::new())
    }

    /// The text that is on the clipboard.
    pub fn paste(&self, limit: Duration) -> Result<String> {
        let start = Instant::now();
        let offer = loop {
            let board = self.board.lock().expect("no panic");
            let offer = board.selection.filter(|id| board.offers.get(id).is_some_and(|m| m.iter().any(|m| m == TEXT)));
            drop(board);
            match offer {
                Some(id) => break id,
                None if start.elapsed() > limit => return Err("peer: no text on the clipboard".into()),
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        let (mut read, write) = std::io::pipe().map_err(|e| format!("peer: {e}"))?;
        let mut args = Vec::new();
        put_str(&mut args, TEXT);
        send(&self.socket, &message(offer, 0, &args), &mut vec![write.into()])?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = String::new();
            let r = read.read_to_string(&mut text).map(|_| text);
            let _ = tx.send(r);
        });
        let text = rx.recv_timeout(limit).map_err(|_| "peer: the clipboard's text does not come")?;
        text.map_err(|e| format!("peer: {e}"))
    }
}
