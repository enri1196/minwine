//! A touch screen and a pen for a headless sway, which can have neither: the
//! program's connection to the compositor runs through here, and what fingers
//! and a pen do is put into it. Everything else passes unchanged, but for the
//! seat, which gets a touch screen.
//!
//! Requests the compositor must not see, as those to the touch screen, stop
//! here. A new object among them is a callback for the compositor, so that the
//! ids stay in step.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags,
};

use crate::util::Result;
use crate::wayland::{Args, message, put_u32};

const DISPLAY: u32 = 1;
/// The compositor's own ids start here. sway makes none unless there is a
/// tablet or something to paste. Those it makes after ours follow them.
const TABLET: u32 = 0xFF00_0000;
const PEN: u32 = TABLET + 1;
const OURS: u32 = 2;
/// The serial of what we do. A program may keep the highest it has seen and
/// show it to the compositor, whose own are higher.
const SERIAL: u32 = 1;

/// What the program's ids stand for.
#[derive(Debug, Default)]
struct Ids {
    registries: BTreeSet<u32>,
    seats: BTreeSet<u32>,
    shapes: BTreeSet<u32>,
    shells: BTreeSet<u32>,
    tablets: BTreeSet<u32>,
    /// Those of `tablets` with a seat, and whether the pen is there.
    pens: BTreeMap<u32, bool>,
    /// The `wl_data_device_manager`s, and the devices made of them, whose offers
    /// have ids of the compositor's.
    managers: BTreeSet<u32>,
    devices: BTreeSet<u32>,
    /// Each `xdg_surface`'s `wl_surface`.
    roles: BTreeMap<u32, u32>,
    /// The toplevel's surface.
    window: Option<u32>,
    touch: Option<u32>,
    /// The objects the compositor does not know, with the opcode of the
    /// request that ends each.
    ours: BTreeMap<u32, u16>,
}

/// What becomes of a message.
#[derive(Debug, PartialEq, Eq)]
enum Pass {
    As(Vec<u8>),
    /// It stops; this goes back.
    Not(Vec<u8>),
}

impl Ids {
    /// The new object `id` is ours, and a callback for the compositor.
    fn take(&mut self, id: u32, ends: u16) -> Pass {
        self.ours.insert(id, ends);
        Pass::As(message(DISPLAY, 0, &id.to_ne_bytes()))
    }

    /// How far the compositor's own ids are moved for the program.
    fn moved(&self) -> u32 {
        if self.ours.contains_key(&TABLET) { OURS } else { 0 }
    }

    /// A request of the program's.
    fn request(&mut self, obj: u32, op: u16, args: &[u8]) -> Result<Pass> {
        let mut a = Args { b: args };
        if let Some(&ends) = self.ours.get(&obj) {
            let mut back = Vec::new();
            if op == ends {
                self.ours.remove(&obj);
                self.touch = self.touch.filter(|&t| t != obj);
                if obj < TABLET {
                    back = message(DISPLAY, 1, &obj.to_ne_bytes());
                }
            }
            return Ok(Pass::Not(back));
        }
        if obj >= TABLET {
            return Ok(Pass::As(message(obj - self.moved(), op, args)));
        }
        match op {
            1 if obj == DISPLAY => drop(self.registries.insert(a.u32()?)),
            0 if self.registries.contains(&obj) => {
                let (_, interface, _, id) = (a.u32()?, a.string()?, a.u32()?, a.u32()?);
                match interface.as_str() {
                    "wl_seat" => drop(self.seats.insert(id)),
                    "wp_cursor_shape_manager_v1" => drop(self.shapes.insert(id)),
                    "wl_data_device_manager" => drop(self.managers.insert(id)),
                    "xdg_wm_base" => drop(self.shells.insert(id)),
                    "zwp_tablet_manager_v2" => drop(self.tablets.insert(id)),
                    _ => {}
                }
            }
            2 if self.seats.contains(&obj) => {
                let id = a.u32()?;
                self.touch = Some(id);
                return Ok(self.take(id, 0));
            }
            2 if self.shapes.contains(&obj) => return Ok(self.take(a.u32()?, 0)),
            1 if self.managers.contains(&obj) => drop(self.devices.insert(a.u32()?)),
            0 if self.tablets.contains(&obj) => drop(self.pens.insert(a.u32()?, false)),
            2 if self.shells.contains(&obj) => drop(self.roles.insert(a.u32()?, a.u32()?)),
            1 if self.roles.contains_key(&obj) => self.window = self.roles.get(&obj).copied(),
            _ => {}
        }
        Ok(Pass::As(message(obj, op, args)))
    }

    /// An event of the compositor's.
    fn event(&mut self, obj: u32, op: u16, args: &[u8]) -> Result<Option<Vec<u8>>> {
        let first = Args { b: args }.u32().unwrap_or(0);
        if obj >= TABLET {
            return Ok(Some(message(obj + self.moved(), op, args)));
        }
        // A new offer, and the one that is the selection. Nothing is dragged.
        if matches!(op, 0 | 5) && self.devices.contains(&obj) && first >= TABLET {
            return Ok(Some(message(obj, op, &(first + self.moved()).to_ne_bytes())));
        }
        // The callback that stands for an object of ours, and its end.
        if self.ours.contains_key(&obj) || (obj, op) == (DISPLAY, 1) && self.ours.contains_key(&first) {
            return Ok(None);
        }
        if op == 0 && self.seats.contains(&obj) {
            return Ok(Some(message(obj, op, &(first | 4).to_ne_bytes())));
        }
        Ok(Some(message(obj, op, args)))
    }
}

/// One way of a connection: what came of it and has not gone on.
#[derive(Debug, Default)]
pub struct Way {
    bytes: Vec<u8>,
    pub fds: Vec<OwnedFd>,
}

impl Way {
    /// Wait for more; false at the end.
    pub fn read(&mut self, from: &UnixStream) -> bool {
        let mut chunk = [0; 4096];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(28))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let got = rustix::net::recvmsg(from, &mut [IoSliceMut::new(&mut chunk)], &mut control, RecvFlags::CMSG_CLOEXEC);
        for m in control.drain() {
            if let RecvAncillaryMessage::ScmRights(fds) = m {
                self.fds.extend(fds);
            }
        }
        let n = got.map_or(0, |r| r.bytes);
        self.bytes.extend_from_slice(&chunk[..n]);
        n > 0
    }

    /// The next whole message: its object, its opcode and its arguments.
    pub fn next(&mut self) -> Option<(u32, u16, Vec<u8>)> {
        let word = |at: usize| Some(u32::from_ne_bytes(self.bytes.get(at..at + 4)?.try_into().ok()?));
        let (obj, w) = (word(0)?, word(4)?);
        let args = self.bytes.get(8..(w >> 16) as usize)?.to_vec();
        self.bytes.drain(..8 + args.len());
        Some((obj, w as u16, args))
    }
}

/// Send all of it. The error is empty when the other side has ended.
pub fn send(to: &UnixStream, mut bytes: &[u8], fds: &mut Vec<OwnedFd>) -> Result<()> {
    while !bytes.is_empty() {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(28))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let some: Vec<OwnedFd> = fds.drain(..fds.len().min(28)).collect();
        let some: Vec<_> = some.iter().map(|f| f.as_fd()).collect();
        if !some.is_empty() {
            control.push(SendAncillaryMessage::ScmRights(&some));
        }
        let n = rustix::net::sendmsg(to, &[IoSlice::new(bytes)], &mut control, SendFlags::NOSIGNAL);
        let ended = |e| matches!(e, rustix::io::Errno::PIPE | rustix::io::Errno::CONNRESET);
        bytes = &bytes[n.map_err(|e| if ended(e) { String::new() } else { format!("hands: {e}") })?..];
    }
    Ok(())
}

/// A connection of the program's.
#[derive(Debug)]
struct Program {
    socket: UnixStream,
    ids: Mutex<Ids>,
    /// Held while whole messages go to the program.
    writing: Mutex<()>,
}

impl Program {
    fn tell(&self, bytes: &[u8], fds: &mut Vec<OwnedFd>) -> Result<()> {
        let _whole = self.writing.lock().expect("no panic");
        send(&self.socket, bytes, fds)
    }

    fn requests(&self, compositor: &UnixStream) -> Result<()> {
        let mut way = Way::default();
        while way.read(&self.socket) {
            let mut on = Vec::new();
            while let Some((obj, op, args)) = way.next() {
                let pass = self.ids.lock().expect("no panic").request(obj, op, &args)?;
                match pass {
                    Pass::As(m) => on.extend(m),
                    Pass::Not(back) => self.tell(&back, &mut Vec::new())?,
                }
            }
            send(compositor, &on, &mut way.fds)?;
        }
        Ok(())
    }

    fn events(&self, compositor: &UnixStream) -> Result<()> {
        let mut way = Way::default();
        while way.read(compositor) {
            let mut on = Vec::new();
            while let Some((obj, op, args)) = way.next() {
                on.extend(self.ids.lock().expect("no panic").event(obj, op, &args)?.unwrap_or_default());
            }
            self.tell(&on, &mut way.fds)?;
        }
        Ok(())
    }
}

/// The hands at every program that connects through [`Hands::socket`].
pub struct Hands {
    socket: PathBuf,
    programs: Arc<Mutex<Vec<Arc<Program>>>>,
    start: Instant,
}

impl Hands {
    /// Listen at `socket` for programs of the compositor at `compositor`.
    pub fn new(socket: PathBuf, compositor: &Path) -> Result<Hands> {
        let listener = UnixListener::bind(&socket).map_err(|e| format!("{}: {e}", socket.display()))?;
        let programs = Arc::new(Mutex::new(Vec::new()));
        let (list, compositor) = (programs.clone(), compositor.to_path_buf());
        std::thread::spawn(move || {
            for socket in listener.incoming().map_while(|s| s.ok()) {
                let Ok(other) = UnixStream::connect(&compositor) else { return };
                let Ok(same) = other.try_clone() else { return };
                let program = Arc::new(Program { socket, ids: Mutex::default(), writing: Mutex::default() });
                list.lock().expect("no panic").push(program.clone());
                let reader = program.clone();
                // An end of either side ends both.
                let end = |r: Result<()>, program: &Program, other: &UnixStream| {
                    if let Err(e) = r
                        && !e.is_empty()
                    {
                        eprintln!("{e}");
                    }
                    let _ = program.socket.shutdown(std::net::Shutdown::Both);
                    let _ = other.shutdown(std::net::Shutdown::Both);
                };
                std::thread::spawn(move || end(reader.requests(&other), &reader, &other));
                std::thread::spawn(move || end(program.events(&same), &program, &same));
            }
        });
        Ok(Hands { socket, programs, start: Instant::now() })
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The program that has a window, and what `find` finds of its ids.
    fn at<T>(&self, what: &str, find: impl Fn(&mut Ids) -> Option<T>) -> Result<(Arc<Program>, u32, T)> {
        let programs = self.programs.lock().expect("no panic");
        let one = |p: &Arc<Program>| {
            let mut ids = p.ids.lock().expect("no panic");
            Some((p.clone(), ids.window?, find(&mut ids)?))
        };
        programs.iter().rev().find_map(one).ok_or_else(|| format!("hands: no window that takes a {what}"))
    }

    fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    /// `finger` comes down at a place of the window's, moves there, or goes up.
    pub fn finger(&self, finger: u32, does: Does) -> Result<()> {
        let (program, window, touch) = self.at("finger", |ids| ids.touch)?;
        let mut m = match does {
            Does::Down(x, y) => event(touch, 0, &[SERIAL, self.time(), window, finger, fixed(x), fixed(y)]),
            Does::Up => event(touch, 1, &[SERIAL, self.time(), finger]),
            Does::Move(x, y) => event(touch, 2, &[self.time(), finger, fixed(x), fixed(y)]),
        };
        m.extend(event(touch, 3, &[]));
        program.tell(&m, &mut Vec::new())
    }

    /// The pen touches the tablet at a place of the window's, hovers there, or
    /// goes up from the tablet and away.
    pub fn pen(&self, does: Does) -> Result<()> {
        let (program, window, new) = self.at("pen", |ids| {
            let (&seat, there) = ids.pens.iter_mut().next()?;
            let new = !std::mem::replace(there, true);
            ids.ours.extend([(TABLET, 0), (PEN, 1)]);
            Some(new.then_some(seat))
        })?;
        let mut m = Vec::new();
        if let Some(seat) = new {
            m.extend(event(seat, 0, &[TABLET]));
            m.extend(event(TABLET, 3, &[]));
            m.extend(event(seat, 1, &[PEN]));
            // A pen, and that is all of its description.
            m.extend(event(PEN, 0, &[0x140]));
            m.extend(event(PEN, 4, &[]));
        }
        match does {
            Does::Move(x, y) => {
                m.extend(event(PEN, 6, &[SERIAL, TABLET, window]));
                m.extend(event(PEN, 10, &[fixed(x), fixed(y)]));
            }
            Does::Down(x, y) => {
                m.extend(event(PEN, 8, &[SERIAL]));
                m.extend(event(PEN, 10, &[fixed(x), fixed(y)]));
            }
            Does::Up => {
                m.extend(event(PEN, 9, &[]));
                m.extend(event(PEN, 18, &[self.time()]));
                m.extend(event(PEN, 7, &[]));
            }
        }
        m.extend(event(PEN, 18, &[self.time()]));
        program.tell(&m, &mut Vec::new())
    }
}

/// What a finger or a pen does.
#[derive(Clone, Copy, Debug)]
pub enum Does {
    Down(f64, f64),
    Move(f64, f64),
    Up,
}

fn fixed(v: f64) -> u32 {
    (v * 256.0) as i32 as u32
}

fn event(obj: u32, op: u16, args: &[u32]) -> Vec<u8> {
    let mut b = Vec::new();
    args.iter().for_each(|&v| put_u32(&mut b, v));
    message(obj, op, &b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wayland::put_str;

    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }

    fn with_seat() -> Ids {
        let mut ids = Ids::default();
        ids.request(DISPLAY, 1, &words(&[2])).unwrap();
        let mut bind = words(&[7]);
        put_str(&mut bind, "wl_seat");
        bind.extend(words(&[9, 3]));
        ids.request(2, 0, &bind).unwrap();
        ids
    }

    #[test]
    fn the_seat_gets_a_touch_screen_that_the_compositor_does_not_see() {
        let mut ids = with_seat();
        assert_eq!(ids.event(3, 0, &words(&[3])).unwrap(), Some(event(3, 0, &[7])));
        assert_eq!(ids.request(3, 2, &words(&[4])).unwrap(), Pass::As(event(DISPLAY, 0, &[4])));
        assert_eq!(ids.touch, Some(4));
        assert_eq!(ids.event(4, 0, &words(&[1])).unwrap(), None, "the callback's end");
        assert_eq!(ids.event(DISPLAY, 1, &words(&[4])).unwrap(), None);
        assert_eq!(ids.request(4, 0, &[]).unwrap(), Pass::Not(event(DISPLAY, 1, &[4])), "released");
        assert_eq!(ids.touch, None);
    }

    #[test]
    fn the_compositor_s_offers_come_after_the_pen() {
        let mut ids = with_seat();
        ids.managers.insert(8);
        ids.request(8, 1, &words(&[9, 3])).unwrap();
        assert_eq!(ids.event(9, 0, &words(&[TABLET])).unwrap(), Some(event(9, 0, &[TABLET])));
        ids.ours.extend([(TABLET, 0), (PEN, 1)]);
        let theirs = PEN + 1;
        assert_eq!(ids.event(9, 0, &words(&[TABLET])).unwrap(), Some(event(9, 0, &[theirs])));
        assert_eq!(ids.event(TABLET, 0, &[]).unwrap(), Some(event(theirs, 0, &[])));
        assert_eq!(ids.event(9, 5, &words(&[TABLET])).unwrap(), Some(event(9, 5, &[theirs])));
        assert_eq!(ids.event(9, 5, &words(&[0])).unwrap(), Some(event(9, 5, &[0])), "no selection");
        assert_eq!(ids.request(theirs, 2, &[]).unwrap(), Pass::As(event(TABLET, 2, &[])));
    }

    #[test]
    fn whole_messages_go_on() {
        let mut way = Way { bytes: event(5, 1, &[8, 9]), ..Way::default() };
        way.bytes.extend_from_slice(&event(6, 2, &[1])[..10]);
        assert_eq!(way.next(), Some((5, 1, words(&[8, 9]))));
        assert_eq!((way.next(), way.bytes.len()), (None, 10));
    }
}
