//! What a debugger and its debuggee say to each other (D1326): frames of a
//! fixed head and some bytes over one stream socket for each debuggee.
//!
//! The debugger listens on a socket in the abstract namespace, whose name
//! holds a number nobody guesses, and takes only processes of its own user.

use std::io::{self, Read};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::sync::{Mutex, PoisonError};

use guest_mem::to_bytes;
use nt_types::NtStatus;
use nt_types::abi::Plain;

use crate::family::DebuggerPlace;

/// What a frame is. The requests go to the debuggee, which gives an
/// [`ANSWER`](op::ANSWER) to each from [`DETACH`](op::DETACH) on, in order;
/// the events come from it.
pub mod op {
    /// The debugger takes the debuggee; `args`: the kill-on-close flag.
    pub const WELCOME: u32 = 1;
    /// Thread `tid`'s event is dealt with; `args`: the continue status.
    pub const CONTINUE: u32 = 2;
    /// `args`: the kill-on-close flag.
    pub const KILL_ON_CLOSE: u32 = 3;
    /// End the process; `args`: the exit status.
    pub const TERMINATE_PROCESS: u32 = 4;

    /// Let go of the debuggee, which goes on.
    pub const DETACH: u32 = 16;
    /// `args`: address, length, and the length of the piece of the read, all of
    /// which must be readable. Answers the bytes, as many as there are.
    pub const READ_MEMORY: u32 = 17;
    /// `args`: address and length. Answers how many bytes were written, up to
    /// the first page that takes no write.
    pub const WRITE_MEMORY: u32 = 18;
    /// `args`: address, class, length of the caller's buffer. Answers the
    /// length needed, with the bytes.
    pub const QUERY_MEMORY: u32 = 19;
    /// `args`: base, size, type, protection, zero bits. Answers base and size.
    pub const ALLOCATE: u32 = 20;
    /// `args`: base, size, type. Answers base and size.
    pub const FREE: u32 = 21;
    /// `args`: base, size, protection. Answers base, size, old protection.
    pub const PROTECT: u32 = 22;
    /// `args`: start, argument, flags, stack size. Answers the thread's id
    /// and TEB.
    pub const CREATE_THREAD: u32 = 23;
    /// Answers the ids of the threads, 4 bytes each.
    pub const THREADS: u32 = 24;
    pub const SUSPEND_THREAD: u32 = 25;
    pub const RESUME_THREAD: u32 = 26;
    /// `args`: the exit status.
    pub const TERMINATE_THREAD: u32 = 27;
    /// The bytes are the caller's `CONTEXT`, and so is the answer.
    pub const GET_CONTEXT: u32 = 28;
    pub const SET_CONTEXT: u32 = 29;
    /// `args`: class, length and address of the caller's buffer. Answers
    /// the length needed, with the bytes.
    pub const QUERY_THREAD: u32 = 30;
    /// `args`: class. The bytes are the value, or the name.
    pub const SET_THREAD: u32 = 31;
    pub const SUSPEND_PROCESS: u32 = 32;
    pub const RESUME_PROCESS: u32 = 33;
    /// Answers the PEB and whether it is a 32-bit program, once the process
    /// is built: a request after it finds its memory and first thread.
    pub const READY: u32 = 34;
    /// `args`: address. Answers the device path of the file mapped there,
    /// UTF-16.
    pub const MAPPED_NAME: u32 = 35;
    /// [`CREATE_THREAD`] at the debuggee's own `DbgUiRemoteBreakin`, whatever
    /// the start says.
    pub const BREAK_IN: u32 = 36;

    /// The answer to a request: `tid` is the status.
    pub const ANSWER: u32 = 64;
    /// The debuggee's first frame; `tid`: its first thread; `args`: its
    /// Windows and its host process id, the number of the debugger's place.
    pub const HELLO: u32 = 65;

    /// The events, each this much above its `nt_types::debug::state`.
    pub const EVENT: u32 = 128;
}

/// The arguments of the events.
pub mod event {
    /// Of a process: its image, its first thread's start, where the debug
    /// information is and how long. The bytes are the image's path, UTF-16.
    pub const BASE: usize = 0;
    pub const START: usize = 1;
    pub const DEBUG_INFO: usize = 2;
    /// Of a process: what [`op::READY`](super::op::READY) answers.
    pub const PEB: usize = 3;
    pub const WOW64: usize = 4;
    /// Of a DLL, besides those: the address of a pointer to its name.
    pub const NAME: usize = 3;
    /// Of an exception, whose bytes are the x64 `EXCEPTION_RECORD`.
    pub const FIRST_CHANCE: usize = 0;
    /// Set on the debugger's side: a breakpoint of a 32-bit debuggee that its
    /// 64-bit debugger finds as one of 64-bit code (D1417).
    pub const NATIVE: usize = 1;
}

/// A frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub op: u32,
    pub tid: u32,
    pub args: [u64; 6],
    pub data: Vec<u8>,
}

impl Message {
    pub fn new(op: u32, tid: u32, args: &[u64]) -> Message {
        let mut all = [0; 6];
        all.iter_mut().zip(args).for_each(|(to, &from)| *to = from);
        Message { op, tid, args: all, data: Vec::new() }
    }

    pub fn with(mut self, data: Vec<u8>) -> Message {
        self.data = data;
        self
    }

    /// An event of thread `tid`: `state` of `nt_types::debug::state`.
    pub fn event(state: u32, tid: u32, args: &[u64]) -> Message {
        Message::new(op::EVENT + state, tid, args)
    }

    pub fn answer(status: NtStatus, args: &[u64], data: Vec<u8>) -> Message {
        Message::new(op::ANSWER, status.to_raw(), args).with(data)
    }

    /// The state an event is about, if this is one.
    pub fn state(&self) -> Option<u32> {
        self.op.checked_sub(op::EVENT)
    }

    /// An answer's status.
    pub fn status(&self) -> NtStatus {
        NtStatus(self.tid)
    }
}

const HEAD: usize = Head::SIZE;

nt_types::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// What a frame begins with.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct Head {
        op: u32 = 0,
        tid: u32 = 4,
        /// The bytes that follow.
        length: u32 = 8,
        _zero: u32 = 12,
        args: [u64; 6] = 16,
    }
}

/// The most bytes in one frame: more ends the connection.
pub const MAX_DATA: usize = 0x10_0000;
/// The memory one request reads or writes.
pub const MAX_COPY: usize = 0x8000;

/// One end of a debuggee's connection.
#[derive(Debug)]
pub struct Connection {
    stream: UnixStream,
    /// One frame at a time.
    sending: Mutex<()>,
}

fn name(p: &DebuggerPlace) -> io::Result<SocketAddr> {
    SocketAddr::from_abstract_name(format!("minwine-debug-{}-{:016x}", p.host_pid, p.nonce))
}

/// A new listener of the debugger `pid`, and where it is.
pub fn listen(pid: u32) -> io::Result<(UnixListener, DebuggerPlace)> {
    let mut nonce = [0u8; 8];
    sys::random::fill(&mut nonce)?;
    let place = DebuggerPlace { pid, host_pid: std::process::id(), nonce: u64::from_le_bytes(nonce) };
    Ok((UnixListener::bind_addr(&name(&place)?)?, place))
}

/// How long the next try to take in a debuggee waits after one that failed.
const AGAIN: std::time::Duration = std::time::Duration::from_millis(20);

/// The next debuggee that comes, `None` once the listener is shut. One of
/// another user is turned away.
pub fn accept(listener: &UnixListener) -> Option<Connection> {
    loop {
        match listener.accept() {
            Ok((stream, _)) if sys::socket::peer_is_this_user(&stream) => return Some(Connection::new(stream)),
            Ok(_) => {}
            // Shut (`accept(2)`).
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => return None,
            Err(e) if e.kind() == io::ErrorKind::ConnectionAborted => {}
            // Without a descriptor or memory for it, the debuggee waits.
            Err(_) => std::thread::sleep(AGAIN),
        }
    }
}

impl Connection {
    pub fn new(stream: UnixStream) -> Connection {
        Connection { stream, sending: Mutex::new(()) }
    }

    /// Go to the debugger at `p`.
    pub fn to(p: &DebuggerPlace) -> io::Result<Connection> {
        let stream = UnixStream::connect_addr(&name(p)?)?;
        if !sys::socket::peer_is_this_user(&stream) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Connection::new(stream))
    }

    pub fn send(&self, m: &Message) -> io::Result<()> {
        if m.data.len() > MAX_DATA {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let head = to_bytes(&Head { op: m.op, tid: m.tid, length: m.data.len() as u32, _zero: 0, args: m.args });
        let _one = self.sending.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut a, mut b): (&[u8], &[u8]) = (&head, &m.data);
        while !(a.is_empty() && b.is_empty()) {
            let n = sys::socket::send_parts(&self.stream, &[a, b], true)?;
            let of_a = n.min(a.len());
            a = &a[of_a..];
            b = &b[n - of_a..];
        }
        Ok(())
    }

    /// The next frame, `None` once the other end is gone.
    pub fn receive(&self) -> Option<Message> {
        let mut stream = &self.stream;
        let mut head = [0u8; HEAD];
        stream.read_exact(&mut head).ok()?;
        let head = Head::read_from(&head)?;
        let len = head.length as usize;
        if len > MAX_DATA {
            return None;
        }
        let mut data = vec![0; len];
        stream.read_exact(&mut data).ok()?;
        Some(Message { op: head.op, tid: head.tid, args: head.args, data })
    }

    /// End the connection: both ends' [`Connection::receive`] come back.
    pub fn close(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

/// UTF-16 text as a frame's bytes, and back.
pub fn text(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

pub fn units(data: &[u8]) -> Vec<u16> {
    data.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_arrive_whole_and_in_order() {
        let (listener, place) = listen(8).unwrap();
        let to = std::thread::spawn(move || accept(&listener).unwrap());
        let there = Connection::to(&place).unwrap();
        let here = to.join().unwrap();
        let big = Message::event(6, 12, &[1, u64::MAX]).with((0..200_000u32).map(|i| i as u8).collect());
        std::thread::scope(|s| {
            s.spawn(|| {
                there.send(&big).unwrap();
                there.send(&Message::answer(NtStatus::ACCESS_DENIED, &[], Vec::new())).unwrap();
            });
            let first = here.receive().unwrap();
            assert_eq!((first.state(), &first), (Some(6), &big));
            let second = here.receive().unwrap();
            assert_eq!((second.op, second.status(), second.state()), (op::ANSWER, NtStatus::ACCESS_DENIED, None));
        });
        there.close();
        assert!(here.receive().is_none());
        assert!(here.send(&big).is_err());
    }

    #[test]
    fn a_frame_too_long_ends_the_connection() {
        let (a, b) = UnixStream::pair().unwrap();
        let mut head = [0u8; HEAD];
        head[8..12].copy_from_slice(&(MAX_DATA as u32 + 1).to_le_bytes());
        std::io::Write::write_all(&mut (&a), &head).unwrap();
        assert!(Connection::new(b).receive().is_none());
        let whole = Message::new(1, 0, &[]).with(vec![0; MAX_DATA + 1]);
        assert!(Connection::new(a).send(&whole).is_err());
        assert_eq!(units(&text(&[0x41, 0xD800])), [0x41, 0xD800]);
    }

    #[test]
    fn a_shut_listener_takes_nobody() {
        let (listener, place) = listen(8).unwrap();
        sys::socket::shut_listener(&listener);
        assert!(accept(&listener).is_none());
        assert!(Connection::to(&place).is_err());
    }
}
