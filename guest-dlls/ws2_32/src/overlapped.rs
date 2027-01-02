//! The overlapped calls (D914, D1325, D1657): `WSARecv`, `WSASend`, `WSARecvFrom`,
//! `WSASendTo`, `WSARecvMsg` and `WSASendMsg`, and `WSAGetOverlappedResult`.
//!
//! An overlapped call is one I/O request on the socket, `NtDeviceIoControlFile`
//! with [`ns::TRANSFER`], whose `IO_STATUS_BLOCK` is the program's `OVERLAPPED`.
//! The NT layer moves the data, writes the block, sets the event, queues the
//! APC of the completion routine or posts the packet, as for a file. A call
//! without an `OVERLAPPED` is `recv` or `send` over the buffer array
//! ([`crate::transfer`]).

use guest_common::field;
use nt_types::abi::{IoStatusBlock, Overlapped, Plain, WsaBuf, WsaMsg};
use nt_types::socket::{self as ns, Part, Transfer, transfer};
use nt_types::{NtStatus, Ptr};
use winsock::overlapped::{self as ov, STATUS_PENDING};
use winsock::proto::{self, SOCKADDR_IN6_SIZE};

use crate::address::{self, Room, SockAddr};
use crate::completion::{self, Routine};
use crate::error::*;
use crate::handle::{Handle, Socket};
use crate::imports as im;
use crate::kernel::{self, EventKind};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::sock;
use crate::started;
use crate::state;
use crate::text::bytes;
use crate::transfer::{self as data, Buffers, touch_room};

/// `PIO_APC_ROUTINE`.
pub type IoApc = extern "system" fn(FnPtr<Routine>, GuestPtr<Overlapped>, u32);

/// The APC of a completion routine. The program leaves the block alone until the
/// routine has run (Learn).
extern "system" fn run_routine(routine: FnPtr<Routine>, block: GuestPtr<Overlapped>, _: u32) {
    let error = completion::ended(block).map_or(0, |ended| ended.error());
    if let Some(routine) = routine.get() {
        routine.call((WsaError::new(error), completion::moved(block), block, 0));
    }
}

/// How the program hears of the end of an overlapped call.
#[derive(Clone, Copy)]
pub struct Told {
    pub block: GuestPtr<Overlapped>,
    /// With one, `hEvent` is the program's own (Learn).
    pub routine: FnPtr<Routine>,
}

impl Told {
    /// By `block` alone: its event or the socket's completion port.
    pub fn by(block: GuestPtr<Overlapped>) -> Told {
        Told { block, routine: FnPtr::null() }
    }

    /// Make the call `t` of `s` with `parts`: the bytes that it moved if it has
    /// ended, `WSA_IO_PENDING` if it will, and any other error for one of which
    /// the program hears nothing more.
    pub fn start(self, s: Socket, t: Transfer, parts: &[GuestSlice<u8>]) -> R<u32> {
        let mut moved = 0u32;
        let t = Transfer { parts: parts.len() as u32, moved: ptr::addr_of(&mut moved), ..t };
        let mut input = bytes();
        let size = Transfer::SIZE + parts.len() * Part::SIZE;
        input.try_reserve_exact(size).map_err(|_| WSAENOBUFS)?;
        input.resize(size, 0);
        t.write_to(&mut input);
        for (part, to) in parts.iter().zip(input[Transfer::SIZE..].as_chunks_mut::<{ Part::SIZE }>().0) {
            Part { at: part.ptr().addr(), len: part.len() as u64 }.write_to(to); // raw-address: the request has it as a number
        }

        let Told { block, routine } = self;
        let named = nt_types::wide_s(field!(block, Overlapped.event).read()); // raw-address: its low bit is a flag
        let (event, apc, context) = match routine.get() {
            Some(routine) => {
                // The APC runs code of this DLL after the call.
                kernel::pin();
                (0, FnPtr::of(run_routine as IoApc), routine.addr()) // raw-address: the request has it as a number
            }
            // The low bit of the event keeps the completion packet away (Learn).
            None => (named & !1, FnPtr::null(), if named & 1 == 0 { block.addr() } else { 0 }), // raw-address: the request has it as a number
        };
        // Nobody may look at a block before the call that it was given to returns.
        field!(block, Overlapped.internal_high).write(0);
        field!(block, Overlapped.internal).store(nt_types::narrow(STATUS_PENDING.into()));
        let status = im::NtDeviceIoControlFile(
            s.object(),
            Handle::from_wide(event),
            apc,
            context,
            block.cast::<IoStatusBlock>(),
            ns::TRANSFER,
            ptr::start_of(&input),
            size as u32,
            GuestPtr::null(),
            0,
        );
        match status {
            // A datagram cut short: only the completion has the error (native run
            // B6).
            NtStatus::PENDING | NtStatus::BUFFER_OVERFLOW => Err(WSA_IO_PENDING),
            // The event's, or a file's, if the socket is one.
            NtStatus::INVALID_HANDLE | NtStatus::OBJECT_TYPE_MISMATCH if sock::info(s).is_ok() => {
                Err(WSA_INVALID_HANDLE)
            }
            status => check(status).map(|()| moved),
        }
    }

    /// As [`start`](Self::start), or without a block until the call has ended.
    pub fn start_or_wait(self, s: Socket, t: Transfer, parts: &[GuestSlice<u8>]) -> R<u32> {
        if !self.block.is_null() {
            return self.start(s, t, parts);
        }
        let event = kernel::event(EventKind::Manual).map_err(|_| WSAENOBUFS)?;
        let mut own = Overlapped::default();
        let block = GuestPtr::of(&mut own);
        // No packet comes to the socket's port of a call that waits.
        field!(block, Overlapped.event).write(nt_types::narrow(event.handle().wide() | 1)); // raw-address: its low bit is a flag
        match Told::by(block).start(s, t, parts) {
            Err(WSA_IO_PENDING) => {
                event.wait(kernel::INFINITE);
                result(block)
            }
            r => r,
        }
    }

    /// A call that has ended already, with 0 bytes.
    pub fn at_once(self, s: Socket) -> R<()> {
        self.start(s, Transfer { kind: transfer::NOTHING, ..Transfer::default() }, &[]).map(|_| ())
    }
}

/// The result that the ended call of `block` left.
fn result(block: GuestPtr<Overlapped>) -> R<u32> {
    match completion::ended(block).ok_or(WSA_IO_INCOMPLETE)?.error() {
        0 => Ok(completion::moved(block)),
        e => Err(e.into()),
    }
}

/// The arguments that every call here has.
struct Arguments {
    s: Socket,
    buffers: GuestPtr<WsaBuf>,
    count: u32,
    /// Where the number of bytes goes when the call ends in itself.
    moved: GuestPtr<u32>,
    /// `NULL` for a call that is not overlapped, whose routine is ignored then
    /// (Learn).
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
}

impl Arguments {
    /// The number of bytes may have no place only for an overlapped call
    /// (Learn). A place that cannot be written faults here, before anything is
    /// moved.
    fn look(&self) -> R<()> {
        if !self.moved.is_null() {
            self.moved.probe_write();
        } else if self.block.is_null() {
            return Err(WSAEFAULT);
        }
        if !self.block.is_null() {
            self.block.probe_write();
        }
        Ok(())
    }

    /// The call ended in itself, with `count` bytes.
    fn tell(&self, count: u32) {
        if !self.moved.is_null() {
            self.moved.write(count);
        }
    }

    fn told(&self) -> Told {
        Told { block: self.block, routine: self.routine }
    }

    /// Receive with the neutral `flags`. An overlapped call has its own flags at
    /// `received` when it has ended.
    fn take(&self, flags: u32, room: Option<Room>, received: GuestPtr<u32>) -> R<()> {
        let buffers = Buffers::read(self.buffers, self.count, touch_room)?;
        if self.block.is_null() {
            let (r, count) = data::receive(self.s, flags, buffers.all(), room);
            if r.is_ok() || r == Err(WSAEMSGSIZE) {
                self.tell(count as u32);
            }
            return r;
        }
        let (from, from_length) = room.map_or((0, 0), Room::place);
        let t = Transfer {
            kind: transfer::RECEIVE,
            flags,
            from,
            from_length,
            from_room: SOCKADDR_IN6_SIZE as u32,
            received: received.addr(), // raw-address: the request has it as a number
            ..Transfer::default()
        };
        self.told().start(self.s, t, buffers.all()).map(|count| self.tell(count))
    }

    /// Send: a stream socket ignores the destination `to` (Learn, `WSASendTo`).
    fn give(&self, flags: impl FnOnce(bool) -> R<u32>, to: (GuestPtr<SockAddr>, i32)) -> R<()> {
        self.look()?;
        let datagram = sock::is_datagram(self.s)?;
        let flags = flags(datagram)?;
        let addressed = !to.0.is_null() && datagram;
        let sent = Buffers::read(self.buffers, self.count, sock::touch).and_then(|buffers| {
            let to = if addressed { Some(address::read(to.0, to.1)?) } else { None };
            if self.block.is_null() {
                return data::send(self.s, flags, to, buffers.all()).map(|n| n as u32);
            }
            let t = Transfer { kind: transfer::SEND, flags, address: to.unwrap_or_default(), ..Transfer::default() };
            self.told().start(self.s, t, buffers.all())
        });
        sent.map(|count| self.tell(count)).map_err(|e| {
            state::sending(self.s, addressed, if addressed { state::addressing(self.s, to.1, e) } else { e })
        })
    }
}

/// `WSARecv`'s and `WSARecvFrom`'s work; `room` finds where a datagram's sender
/// goes. The flags are 0 also when the call fails, unless there is no socket
/// (native run B15), and no `MSG_PARTIAL` otherwise: TCP and UDP are not
/// message-oriented.
fn receive(call: Arguments, flags: GuestPtr<u32>, room: impl FnOnce() -> R<Option<Room>>) -> i32 {
    done(started().and_then(|()| {
        // lpFlags is never NULL (inferred).
        if flags.is_null() {
            return Err(WSAEFAULT);
        }
        call.look()?;
        flags.probe_write();
        let s = call.s;
        let received = sock::is_datagram(s).and_then(|datagram| {
            let asked = flags.read() as i32;
            let asked = proto::recv_flags(asked, || if datagram { state::is_datagram_for_all(s) } else { Ok(false) })?;
            let room = if datagram { room()? } else { None };
            call.take(asked, room, GuestPtr::null())
        });
        if !matches!(received, Err(WSA_IO_PENDING | WSAENOTSOCK)) {
            flags.write(0);
        }
        received.map_err(|e| state::receiving(s, false, e))
    }))
}

/// `int WSARecv(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesRecvd, LPDWORD lpFlags, LPWSAOVERLAPPED lpOverlapped,
/// LPWSAOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`.
pub extern "system" fn WSARecv(
    s: Socket,
    buffers: GuestPtr<WsaBuf>,
    count: u32,
    moved: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
) -> i32 {
    receive(Arguments { s, buffers, count, moved, block, routine }, flags, || Ok(None))
}

/// `int WSASend(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesSent, DWORD dwFlags, LPWSAOVERLAPPED lpOverlapped,
/// LPWSAOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`.
pub extern "system" fn WSASend(
    s: Socket,
    buffers: GuestPtr<WsaBuf>,
    count: u32,
    moved: GuestPtr<u32>,
    flags: u32,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
) -> i32 {
    done(started().and_then(|()| {
        let call = Arguments { s, buffers, count, moved, block, routine };
        call.give(|_| proto::send_flags(flags as i32, || Ok(false)), (GuestPtr::null(), 0))
    }))
}

/// `int WSARecvFrom(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesRecvd, LPDWORD lpFlags, struct sockaddr *lpFrom, LPINT
/// lpFromlen, LPWSAOVERLAPPED lpOverlapped, LPWSAOVERLAPPED_COMPLETION_ROUTINE
/// lpCompletionRoutine)`: `WSARecv` with the sender, written when the
/// receive completes and not for a stream socket (Learn).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSARecvFrom(
    s: Socket,
    buffers: GuestPtr<WsaBuf>,
    count: u32,
    moved: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    from: GuestPtr<SockAddr>,
    fromlen: GuestPtr<i32>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
) -> i32 {
    let call = Arguments { s, buffers, count, moved, block, routine };
    receive(call, flags, || sock::sender_room(s, from, fromlen))
}

/// `int WSASendTo(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesSent, DWORD dwFlags, const struct sockaddr *lpTo, int
/// iTolen, LPWSAOVERLAPPED lpOverlapped, LPWSAOVERLAPPED_COMPLETION_ROUTINE
/// lpCompletionRoutine)`.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSASendTo(
    s: Socket,
    buffers: GuestPtr<WsaBuf>,
    count: u32,
    moved: GuestPtr<u32>,
    flags: u32,
    to: GuestPtr<SockAddr>,
    tolen: i32,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
) -> i32 {
    done(started().and_then(|()| {
        let call = Arguments { s, buffers, count, moved, block, routine };
        call.give(|datagram| proto::send_flags(flags as i32, || Ok(datagram && !to.is_null())), (to, tolen))
    }))
}

/// The `WSAMSG` at `at`: `WSAEFAULT` for none, and for a length without a buffer
/// (Learn).
fn message(at: GuestPtr<WsaMsg>) -> R<WsaMsg> {
    if at.is_null() {
        return Err(WSAEFAULT);
    }
    let m = at.read();
    if (m.name == 0 && m.namelen != 0) || (m.control.buf == 0 && m.control.len != 0) {
        return Err(WSAEFAULT);
    }
    Ok(m)
}

/// `WSACMSGHDR`: a length as wide as a pointer, a level and a type.
const CONTROL_HEADER: usize = size_of::<Ptr>() + 8;

/// `int WSASendMsg(SOCKET Handle, LPWSAMSG lpMsg, DWORD dwFlags, LPDWORD
/// lpNumberOfBytesSent, LPWSAOVERLAPPED lpOverlapped,
/// LPWSAOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`: `WSASendTo` with
/// the arguments in a `WSAMSG`. Control data (a source address, ...) cannot
/// be passed on: `WSAEOPNOTSUPP` (minwine's own) rather than a send without it.
/// The structure's own flags are not looked at: only `dwFlags` is documented
/// for a send.
pub extern "system" fn WSASendMsg(
    s: Socket,
    at: GuestPtr<WsaMsg>,
    flags: u32,
    moved: GuestPtr<u32>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
) -> i32 {
    done(started().and_then(|()| {
        let m = message(at)?;
        if m.control.len != 0 {
            sock::info(s)?;
            // A record that is none (native run B12).
            let record = if m.control.len as usize >= CONTROL_HEADER {
                GuestPtr::<Ptr>::new(nt_types::wide(m.control.buf)).read() as usize
            } else {
                0
            };
            if record < CONTROL_HEADER || record > m.control.len as usize {
                return Err(WSAEINVAL);
            }
            return Err(WSAEOPNOTSUPP);
        }
        let buffers = GuestPtr::new(nt_types::wide(m.buffers));
        let call = Arguments { s, buffers, count: m.buffer_count, moved, block, routine };
        let to = (GuestPtr::new(nt_types::wide(m.name)), m.namelen);
        call.give(|datagram| ov::message_flags(flags as i32, || Ok(datagram && !to.0.is_null())), to)
    }))
}

/// `INT WSARecvMsg(SOCKET s, LPWSAMSG lpMsg, LPDWORD lpdwNumberOfBytesRecvd,
/// LPWSAOVERLAPPED lpOverlapped, LPWSAOVERLAPPED_COMPLETION_ROUTINE
/// lpCompletionRoutine)`, which a program has from `WSAIoctl` alone (D1657):
/// `WSARecvFrom` with the arguments in a `WSAMSG`, for a datagram socket
/// (Learn). Its flags become `MSG_TRUNC` for a datagram cut short. minwine has
/// no control data to give: their length is 0.
pub extern "system" fn WSARecvMsg(
    s: Socket,
    at: GuestPtr<WsaMsg>,
    moved: GuestPtr<u32>,
    block: GuestPtr<Overlapped>,
    routine: FnPtr<Routine>,
) -> i32 {
    done(started().and_then(|()| {
        // Learn names no error for a stream socket (inferred).
        if !sock::is_datagram(s)? {
            return Err(WSAEOPNOTSUPP);
        }
        let m = message(at)?;
        at.probe_write();
        let buffers = GuestPtr::new(nt_types::wide(m.buffers));
        let call = Arguments { s, buffers, count: m.buffer_count, moved, block, routine };
        call.look()?;
        let (flags, control) = (field!(at, WsaMsg.flags), field!(field!(at, WsaMsg.control), WsaBuf.len));
        let asked = proto::recv_flags(m.flags as i32, || state::is_datagram_for_all(s))?;
        let room = sock::sender_room(s, GuestPtr::new(nt_types::wide(m.name)), field!(at, WsaMsg.namelen))?; // raw-address: the SDK's structure has it as a number
        // What an overlapped call gives is the program's from its end on.
        control.write(0);
        let received = call.take(asked, room, flags);
        match received {
            Err(WSA_IO_PENDING) => {}
            Ok(()) if block.is_null() => flags.write(0),
            Err(WSAEMSGSIZE) => flags.write(ov::MSG_TRUNC),
            Ok(()) => {}
            Err(_) => control.write(m.control.len),
        }
        received.map_err(|e| state::receiving(s, false, e))
    }))
}

/// `BOOL WSAGetOverlappedResult(SOCKET s, LPWSAOVERLAPPED lpOverlapped,
/// LPDWORD lpcbTransfer, BOOL fWait, LPDWORD lpdwFlags)`: the result an
/// overlapped `WSARecv` or `WSASend` left. `fWait` waits on the
/// structure's event, which Learn requires for it; without one it is
/// `WSA_INVALID_PARAMETER` (inferred).
pub extern "system" fn WSAGetOverlappedResult(
    s: Socket,
    block: GuestPtr<Overlapped>,
    moved: GuestPtr<u32>,
    wait: u32,
    flags: GuestPtr<u32>,
) -> i32 {
    boolean(started().and_then(|()| {
        if block.is_null() || moved.is_null() || flags.is_null() {
            return Err(WSAEFAULT);
        }
        // One that `CloseHandle` closed still has its results (native run B5).
        if !sock::is_given(s) {
            sock::info(s)?;
        }
        if completion::ended(block).is_none() {
            if wait == 0 {
                return Err(WSA_IO_INCOMPLETE);
            }
            let event = completion::event_of(block);
            if event.is_null() {
                return Err(WSA_INVALID_PARAMETER);
            }
            im::WaitForSingleObject(event, kernel::INFINITE);
        }
        let ended = completion::ended(block).ok_or(WSA_IO_INCOMPLETE)?;
        moved.write(completion::moved(block));
        flags.write(0);
        match ended.error() {
            0 => Ok(()),
            e => Err(e.into()),
        }
    }))
}
