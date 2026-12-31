//! The data of one `WSARecv` or `WSASend` (D914, D1325, D1441), moved with
//! `MinwineSocket`'s receive and send, which `recv` and `send` make too.
//!
//! [`Transfer::attempt`] takes one step, waiting in the host as a blocking
//! socket does or, for an overlapped call, not at all (`msg::DONTWAIT`). It may
//! run while other threads
//! wait for this one, or on a thread of this DLL: the program's memory is read
//! and written through the kernel there, for a bad pointer to be an error and
//! not an exception.

use alloc::vec::Vec;

use nt_types::abi::WsaBuf;
use nt_types::socket::{self as ns, Addr, MAX_TRANSFER, msg, op, ready};
use winsock::overlapped::{self as ov, Ended};

use crate::address::Room;
use crate::completion::ended_with;
use crate::error::*;
use crate::handle::Socket;
use crate::imports::ProcessHeap;
use crate::kernel;
use crate::ptr::{self, CopyOut, GuestPtr, GuestSlice};
use crate::request::{ask_host, receive, tell};
use crate::sock::{self, End};
use crate::text::{Bytes, bytes};

/// What the calls of a socket wait for one behind the other: the bytes of a
/// stream go in the order of the calls (Learn, `WSASend` and `WSARecv`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lane {
    Receive,
    /// Receives of out-of-band data.
    Urgent,
    Send,
}

impl Lane {
    /// The lane of a receive with the neutral `flags`.
    pub fn of_receive(flags: u32) -> Lane {
        if flags & msg::OOB != 0 { Lane::Urgent } else { Lane::Receive }
    }

    /// The readiness its calls wait for.
    pub fn interest(self) -> u32 {
        match self {
            Lane::Receive => ready::READ,
            Lane::Urgent => ready::OOB,
            Lane::Send => ready::WRITE,
        }
    }
}

/// A step of a transfer.
pub enum Step {
    /// It ended: `Ok`, or its error (`WSAEMSGSIZE` with the bytes it did move).
    Done(R<()>),
    /// It would wait.
    Wait,
    /// It has moved much and can go on.
    More,
}

/// The buffers of a `WSABUF` array, copied at the call (Learn: the array may be
/// on the caller's stack).
pub struct Buffers(Vec<GuestSlice<u8>, ProcessHeap>);

impl Buffers {
    /// The `count` buffers at `array`. `look` touches each, so that a bad one
    /// faults before this DLL has memory of its own.
    pub fn read(array: GuestPtr<WsaBuf>, count: u32, look: impl Fn(GuestSlice<u8>)) -> R<Buffers> {
        if count == 0 {
            // Inferred: Learn names no error for a zero count.
            return Err(WSAEINVAL);
        }
        if array.is_null() {
            return Err(WSAEFAULT);
        }
        let buffer = |i: usize| {
            let b = array.add(i).read();
            let at = GuestPtr::new(nt_types::wide(b.buf));
            let len = usize::try_from(b.len).map_err(|_| WSAENOBUFS)?;
            if at.is_null() && len != 0 { Err(WSAEFAULT) } else { Ok(GuestSlice::new(at, len)) }
        };
        for i in 0..count as usize {
            look(buffer(i)?);
        }
        let mut list = Vec::new_in(ProcessHeap::new());
        list.try_reserve_exact(count as usize).map_err(|_| WSAENOBUFS)?;
        for i in 0..count as usize {
            list.push(buffer(i)?);
        }
        Ok(Buffers(list))
    }

    fn total(&self) -> R<usize> {
        self.0.iter().try_fold(0usize, |n, b| n.checked_add(b.len())).ok_or(WSAENOBUFS)
    }

    /// The places of the run of `n` bytes that starts `skip` bytes in, each with
    /// its offset in the run.
    fn pieces(&self, skip: usize, n: usize) -> impl Iterator<Item = (usize, GuestSlice<u8>)> {
        ov::pieces(self.0.iter().map(|b| b.len()), skip, n)
            .map(|p| (p.offset, GuestSlice::new(self.0[p.buffer].ptr().add(p.at), p.len)))
    }
}

/// Touch a buffer that a receive will fill.
pub fn touch_room(buffer: GuestSlice<u8>) {
    if let Some(last) = buffer.len().checked_sub(1) {
        buffer.ptr().probe_write();
        buffer.ptr().add(last).probe_write();
    }
}

/// The call a transfer is of.
#[derive(Clone, Copy)]
pub struct Call {
    pub s: Socket,
    pub datagram: bool,
    /// Neutral [`msg`] flags.
    pub flags: u32,
    /// Whether it waits as the socket does. An overlapped one never waits.
    pub waits: bool,
}

impl Call {
    /// The flags of its requests.
    fn request_flags(self) -> u32 {
        if self.waits { self.flags } else { self.flags | msg::DONTWAIT }
    }
}

pub struct Transfer {
    call: Call,
    pub lane: Lane,
    buffers: Buffers,
    /// The bytes to move, and those moved so far.
    total: usize,
    pub done: usize,
    /// Who the stream of a transfer that waits is with.
    peer: Option<Addr>,
    data: Data,
}

enum Data {
    Receive {
        /// The bytes for more than one buffer; one buffer is filled in place.
        staged: Bytes,
        /// Where the sender goes, and the one the host gave.
        room: Option<Room>,
        sender: Option<Addr>,
    },
    Send(Outgoing),
    /// The end of the sending side, behind the sends.
    Shutdown,
}

/// The next bytes of a send, behind the request's header at `start`.
struct Outgoing {
    header: [u8; HEADER],
    staged: Bytes,
    start: usize,
    /// The bytes copied from the program's buffers so far.
    gathered: usize,
}

const HEADER: usize = ns::SendHeader::SIZE;
/// The most data of one request.
const CHUNK: usize = MAX_TRANSFER as usize - HEADER;
/// The requests of one [`Transfer::attempt`]: a peer that keeps up with a long
/// send does not keep the other calls waiting.
const MOST_REQUESTS: usize = 16;

impl Outgoing {
    fn left(&self) -> usize {
        self.staged.len() - self.start - HEADER
    }

    /// Append the next `n` bytes of `buffers`, each piece copied by `copy`.
    fn gather(&mut self, buffers: &Buffers, n: usize, copy: impl Fn(GuestPtr<u8>, &mut [u8]) -> bool) -> R<()> {
        let at = self.staged.len();
        self.staged.try_reserve_exact(n).map_err(|_| WSAENOBUFS)?;
        self.staged.resize(at + n, 0);
        let own = &mut self.staged[at..];
        if !buffers.pieces(self.gathered, n).all(|(i, from)| copy(from.ptr(), &mut own[i..i + from.len()])) {
            return Err(WSAEFAULT);
        }
        self.gathered += n;
        Ok(())
    }

    /// The next request: the header and up to a chunk of data.
    fn request(&self) -> &[u8] {
        let end = self.start + HEADER + self.left().min(CHUNK);
        &self.staged[self.start..end]
    }

    /// The host took `n` bytes: the header goes in front of the rest.
    fn took(&mut self, n: usize) {
        self.start += n;
        self.staged[self.start..self.start + HEADER].copy_from_slice(&self.header);
    }

    /// All of `staged` is sent: make room for the next chunk.
    fn restart(&mut self) {
        self.staged.truncate(HEADER);
        self.staged.copy_from_slice(&self.header);
        self.start = 0;
    }
}

impl Transfer {
    /// A receive into `buffers`, at most [`MAX_TRANSFER`] bytes.
    pub fn receive(call: Call, buffers: Buffers, room: Option<Room>) -> R<Transfer> {
        let total = buffers.0.iter().fold(0usize, |n, b| n.saturating_add(b.len())).min(MAX_TRANSFER as usize);
        let mut staged = bytes();
        if buffers.0.len() > 1 {
            staged.try_reserve_exact(total).map_err(|_| WSAENOBUFS)?;
            staged.resize(total, 0);
        }
        let data = Data::Receive { staged, room, sender: None };
        Ok(Transfer { call, lane: Lane::of_receive(call.flags), buffers, total, done: 0, peer: None, data })
    }

    /// A send of `buffers`; the first chunk is copied here.
    pub fn send(call: Call, buffers: Buffers, to: Option<Addr>) -> R<Transfer> {
        let total = buffers.total()?;
        let header = ns::SendHeader { flags: call.request_flags(), to }.encode();
        let mut out = Outgoing { header, staged: bytes(), start: 0, gathered: 0 };
        let first = total.min(CHUNK);
        out.staged.try_reserve_exact(HEADER + first).map_err(|_| WSAENOBUFS)?;
        out.staged.extend_from_slice(&out.header);
        out.gather(&buffers, first, |from, own| {
            ptr::read_bytes_into(from, own);
            true
        })?;
        Ok(Transfer { call, lane: Lane::Send, buffers, total, done: 0, peer: None, data: Data::Send(out) })
    }

    /// The end of the sending side of `s`, behind the sends that wait.
    pub fn shutdown(s: Socket) -> Transfer {
        let buffers = Buffers(Vec::new_in(ProcessHeap::new()));
        let call = Call { s, datagram: false, flags: 0, waits: false };
        Transfer { call, lane: Lane::Send, buffers, total: 0, done: 0, peer: None, data: Data::Shutdown }
    }

    pub fn socket(&self) -> Socket {
        self.call.s
    }

    /// The transfer waits: note who the stream is with.
    pub fn know_its_peer(&mut self) {
        if !self.call.datagram {
            self.peer = sock::end(self.call.s, End::Peer).ok();
        }
    }

    /// Whether the socket's number is that of a stream with another peer now.
    pub fn is_with_another(&self) -> bool {
        self.peer.is_some() && sock::end(self.call.s, End::Peer).is_ok_and(|now| Some(now) != self.peer)
    }

    /// Its end when its socket is closed.
    pub fn closed(&self) -> Ended {
        match self.lane {
            _ if self.call.datagram => Ended::CANCELLED,
            Lane::Send => Ended::DISCONNECTED,
            Lane::Receive | Lane::Urgent => Ended::ABORTED,
        }
    }

    /// Its end with the result `r`.
    pub fn ended(&self, r: R<()>) -> Ended {
        match r {
            Err(WSAENOTSOCK) => self.closed(),
            Err(WSAECONNRESET) if self.call.datagram => Ended::PORT_UNREACHABLE,
            Err(WSAECONNRESET) if self.lane == Lane::Send => Ended::REMOTE_DISCONNECT,
            r => ended_with(r),
        }
    }

    /// Whether it is a receive of datagrams.
    pub fn takes_datagrams(&self) -> bool {
        self.call.datagram && self.lane != Lane::Send
    }

    /// Whether it is a send on a stream.
    pub fn is_of_a_stream_out(&self) -> bool {
        self.lane == Lane::Send && !self.call.datagram
    }

    /// Whether some of a send is on its way: the stream needs the rest.
    pub fn is_partly_sent(&self) -> bool {
        self.lane == Lane::Send && self.done != 0
    }

    /// Take a step.
    pub fn attempt(&mut self) -> Step {
        match self.data {
            Data::Receive { .. } => self.take(),
            Data::Send(_) => self.give(),
            Data::Shutdown => Step::Done(sock::shut_now(self.call.s, ns::SHUT_SEND)),
        }
    }

    fn take(&mut self) -> Step {
        let Call { s, datagram, flags, waits } = self.call;
        let Data::Receive { staged, room, sender } = &mut self.data else { return Step::Done(Ok(())) };
        // A zero-length stream receive completes when data can be read
        // (inferred from Learn's zero-byte receive idiom); the host's own
        // zero-length receive answers at once.
        let until_readable = !waits && self.total == 0 && !datagram;
        let all = !waits && flags & (msg::WAITALL | msg::PEEK) == msg::WAITALL && !datagram;
        loop {
            let want = self.total - self.done;
            let mut from = [0u8; Addr::SIZE];
            let addr_out = if room.is_some() { ptr::start_of_mut(&mut from).addr() } else { 0 };
            let header = ns::RecvHeader { flags: self.call.request_flags(), len: want as u32, addr_out };
            let into = match self.buffers.0[..] {
                [only] => GuestSlice::new(only.ptr().add(self.done), want),
                _ => GuestSlice::new(ptr::start_of_mut(&mut staged[self.done..]), want),
            };
            let (r, got) = receive(s, &header, into);
            if r.is_ok() || r == Err(WSAEMSGSIZE) {
                self.done += got;
                *sender = if room.is_some() { Addr::decode(&from) } else { None };
            }
            return match r {
                Ok(()) if until_readable => match readiness(s, self.lane.interest()) {
                    Ok(bits) if bits & (ready::CLOSED | ready::NVAL) != 0 => Step::Done(Err(WSAENOTSOCK)),
                    Ok(0) => Step::Wait,
                    Ok(_) => Step::Done(Ok(())),
                    Err(e) => Step::Done(Err(e)),
                },
                Ok(()) if all && got != 0 && self.done < self.total => continue,
                Err(WSAEWOULDBLOCK) if !waits => Step::Wait,
                // As in `recv`.
                Err(WSAECONNREFUSED) if datagram => Step::Done(Err(WSAECONNRESET)),
                r => Step::Done(r),
            };
        }
    }

    fn give(&mut self) -> Step {
        let Data::Send(out) = &mut self.data else { return Step::Done(Ok(())) };
        let Call { s, datagram, waits, .. } = self.call;
        for _ in 0..MOST_REQUESTS {
            if out.left() == 0 && self.done < self.total {
                out.restart();
                if let Err(e) = out.gather(&self.buffers, (self.total - self.done).min(CHUNK), kernel::read) {
                    return Step::Done(if waits && self.done > 0 { Ok(()) } else { Err(e) });
                }
            }
            let n = out.request().len() - HEADER;
            match tell(s, op::SEND, out.request()) {
                Ok(got) => {
                    let got = got as usize;
                    self.done += got;
                    out.took(got);
                    // A non-blocking socket's non-overlapped send may take part
                    // of the data (Learn), as `send`'s does (D749 item 3).
                    if self.done >= self.total || datagram || (waits && got != n) {
                        return Step::Done(Ok(()));
                    }
                }
                Err(WSAEWOULDBLOCK) if !waits => return Step::Wait,
                Err(_) if waits && self.done > 0 => return Step::Done(Ok(())),
                Err(e) => return Step::Done(Err(e)),
            }
        }
        Step::More
    }

    /// The transfer outlives its call: copy what is left of a send.
    pub fn outlive_the_call(&mut self) -> R<()> {
        match &mut self.data {
            Data::Send(out) => {
                let rest = self.total - out.gathered;
                if rest == 0 { Ok(()) } else { out.gather(&self.buffers, rest, kernel::read) }
            }
            _ => Ok(()),
        }
    }

    /// Give the program what a receive took: the bytes, spread over the buffers,
    /// and the sender. Whether all of it was still there.
    pub fn deliver(&self, copy: CopyOut) -> bool {
        let Data::Receive { staged, room, sender } = &self.data else { return true };
        let addressed = match (room, sender) {
            (Some(room), Some(sender)) => room.write_by(sender, copy),
            _ => true,
        };
        // One buffer has its bytes already.
        let spread = staged.is_empty()
            || self.buffers.pieces(0, self.done).all(|(i, to)| copy(to.ptr(), &staged[i..i + to.len()]));
        addressed && spread
    }
}

/// The readiness of `s` for `interest`, now.
pub fn readiness(s: Socket, interest: u32) -> R<u32> {
    let mut input = [0u8; ns::PollHeader::SIZE + ns::PollEntry::SIZE];
    let (header, entry) = input.split_at_mut(ns::PollHeader::SIZE);
    header.copy_from_slice(&ns::PollHeader { timeout_us: 0, count: 1 }.encode());
    entry.copy_from_slice(&ns::PollEntry { handle: s.wide(), events: interest }.encode());
    let mut out = [0u8; 4];
    check(ask_host(op::POLL, &input, &mut out).0)?;
    Ok(u32::from_le_bytes(out))
}
