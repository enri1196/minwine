//! `WSARecv`, `WSASend` and `WSAGetOverlappedResult` (D914), and with an
//! address `WSARecvFrom`, `WSASendTo` and `WSASendMsg` (D1325).
//!
//! A call without an overlapped structure is `recv` or `send` over the buffer
//! array. An overlapped call first tries its transfer without waiting: done, it
//! completes at once (0, its `Internal` and `InternalHigh` written, its event
//! set or its completion routine queued as an APC to the calling thread).
//! Otherwise, and behind other calls of the socket that wait, it answers
//! `WSA_IO_PENDING`, and [`crate::pending`] goes on with it.

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{Overlapped, WsaBuf, WsaMsg};
use nt_types::socket::{Addr, kind};
use winsock::overlapped::{self as ov, STATUS_PENDING};

use crate::address::{self, Room, SockAddr};
use crate::completion::{self, Completion};
use crate::error::*;
use crate::handle::Socket;
use crate::imports as im;
use crate::kernel;
use crate::pending::{self, Waiting};
use crate::ptr::{self, GuestPtr};
use crate::sock;
use crate::started;
use crate::transfer::{Buffers, Call, Step, Transfer, touch_room};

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
    routine: Ptr,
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
        Ok(())
    }

    /// The call as a transfer of its socket.
    fn call(&self, flags: u32) -> R<Call> {
        let datagram = sock::info(self.s)?.kind == kind::DGRAM;
        Ok(Call { s: self.s, datagram, flags, waits: self.block.is_null() })
    }

    /// Make the transfer. `flags`, a receive's, is 0 afterwards (no
    /// `MSG_PARTIAL`: TCP and UDP are not message-oriented) when it ends in the
    /// call.
    fn run(&self, transfer: Transfer, flags: GuestPtr<u32>) -> R<()> {
        let told = |moved: usize| {
            if !self.moved.is_null() {
                self.moved.write(moved as u32);
            }
            if !flags.is_null() {
                flags.write(0);
            }
        };
        if self.block.is_null() { waiting(transfer, told) } else { self.overlapped(transfer, told) }
    }

    fn overlapped(&self, mut transfer: Transfer, told: impl Fn(usize)) -> R<()> {
        let completion = Completion::new(self.block, self.routine)?;
        let Some(turn) = pending::turn(self.s, transfer.lane)? else {
            pending::wait_behind(Waiting::of(transfer, completion)?)?;
            return Err(WSA_IO_PENDING);
        };
        loop {
            match transfer.attempt() {
                Step::More => {}
                Step::Wait => {
                    return match Waiting::of(transfer, completion) {
                        Ok(call) => {
                            turn.wait(call);
                            Err(WSA_IO_PENDING)
                        }
                        Err(e) => {
                            turn.end();
                            Err(e)
                        }
                    };
                }
                Step::Done(r) => {
                    turn.end();
                    // A datagram cut short completes too, with its error
                    // (inferred); any other error ends the call with no
                    // completion (Learn).
                    if r.is_ok() || r == Err(WSAEMSGSIZE) {
                        transfer.deliver(ptr::copy_out);
                        told(transfer.done);
                        completion.now(transfer.done, r);
                    }
                    return r;
                }
            }
        }
    }
}

/// A call that is not overlapped: `recv` or `send` over the buffers.
fn waiting(mut transfer: Transfer, told: impl Fn(usize)) -> R<()> {
    pending::wait_turn(transfer.socket(), transfer.lane)?;
    loop {
        let r = match transfer.attempt() {
            Step::More => continue,
            Step::Wait => Err(WSAEWOULDBLOCK),
            Step::Done(r) => r,
        };
        if r.is_ok() || r == Err(WSAEMSGSIZE) {
            transfer.deliver(ptr::copy_out);
            told(transfer.done);
        }
        return r;
    }
}

/// `WSARecv`'s and `WSARecvFrom`'s work; `room` finds where the sender goes.
fn receive(call: Arguments, flags: GuestPtr<u32>, room: impl FnOnce(&Call) -> R<Option<Room>>) -> i32 {
    done(started().and_then(|()| {
        // lpFlags is never NULL (inferred).
        if flags.is_null() {
            return Err(WSAEFAULT);
        }
        call.look()?;
        flags.probe_write();
        let of = call.call(ov::recv_flags(flags.read() as i32)?)?;
        let buffers = Buffers::read(call.buffers, call.count, touch_room)?;
        let room = room(&of)?;
        call.run(Transfer::receive(of, buffers, room)?, flags)
    }))
}

/// `WSASend`'s, `WSASendTo`'s and `WSASendMsg`'s work: a stream socket ignores
/// the destination `to` (Learn, `WSASendTo`).
fn send(call: Arguments, flags: u32, to: (GuestPtr<SockAddr>, i32)) -> R<()> {
    let of = call.call(flags)?;
    let buffers = Buffers::read(call.buffers, call.count, sock::touch)?;
    let to: Option<Addr> = if to.0.is_null() || !of.datagram { None } else { Some(address::read(to.0, to.1)?) };
    call.run(Transfer::send(of, buffers, to)?, GuestPtr::null())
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
    routine: Ptr,
) -> i32 {
    receive(Arguments { s, buffers, count, moved, block, routine }, flags, |_| Ok(None))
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
    routine: Ptr,
) -> i32 {
    done(started().and_then(|()| {
        let call = Arguments { s, buffers, count, moved, block, routine };
        call.look()?;
        send(call, ov::send_flags(flags as i32)?, (GuestPtr::null(), 0))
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
    routine: Ptr,
) -> i32 {
    receive(Arguments { s, buffers, count, moved, block, routine }, flags, |call| {
        if call.datagram { sock::sender_room(s, from, fromlen) } else { Ok(None) }
    })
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
    routine: Ptr,
) -> i32 {
    done(started().and_then(|()| {
        let call = Arguments { s, buffers, count, moved, block, routine };
        let flags = ov::send_flags(flags as i32)?;
        call.look()?;
        send(call, flags, (to, tolen))
    }))
}

/// `int WSASendMsg(SOCKET Handle, LPWSAMSG lpMsg, DWORD dwFlags, LPDWORD
/// lpNumberOfBytesSent, LPWSAOVERLAPPED lpOverlapped,
/// LPWSAOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`: `WSASendTo` with
/// the arguments in a `WSAMSG`. Control data (a source address, ...) cannot
/// be passed on: `WSAEOPNOTSUPP` (inferred) rather than a send without it.
/// The structure's own flags are not looked at: only `dwFlags` is documented
/// for a send.
pub extern "system" fn WSASendMsg(
    s: Socket,
    message: GuestPtr<WsaMsg>,
    flags: u32,
    moved: GuestPtr<u32>,
    block: GuestPtr<Overlapped>,
    routine: Ptr,
) -> i32 {
    done(started().and_then(|()| {
        if message.is_null() {
            return Err(WSAEFAULT);
        }
        let m = message.read();
        if (m.name == 0 && m.namelen != 0) || (m.control.buf == 0 && m.control.len != 0) {
            return Err(WSAEFAULT);
        }
        let flags = ov::message_flags(flags as i32)?;
        sock::info(s)?;
        if m.control.len != 0 {
            return Err(WSAEOPNOTSUPP);
        }
        let buffers = GuestPtr::new(nt_types::wide(m.buffers));
        let call = Arguments { s, buffers, count: m.buffer_count, moved, block, routine };
        call.look()?;
        send(call, flags, (GuestPtr::new(nt_types::wide(m.name)), m.namelen))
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
        sock::info(s)?;
        let mut status = completion::status(block);
        if status == STATUS_PENDING {
            if wait == 0 {
                return Err(WSA_IO_INCOMPLETE);
            }
            let event = completion::event_of(block);
            if event.is_null() {
                return Err(WSA_INVALID_PARAMETER);
            }
            im::WaitForSingleObject(event, kernel::INFINITE);
            status = completion::status(block);
            if status == STATUS_PENDING {
                return Err(WSA_IO_INCOMPLETE);
            }
        }
        moved.write(field!(block, Overlapped.internal_high).read() as u32);
        flags.write(0);
        match ov::completion_error(status) {
            0 => Ok(()),
            e => Err(e.into()),
        }
    }))
}
