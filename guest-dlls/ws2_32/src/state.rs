//! What a call says that failed (D1441). Windows judges the state of the socket
//! before the call's arguments and before it would wait (native run B15), and
//! knows a stream that never had a connection from one that has lost it. A call
//! that succeeds asks nothing of this.

use nt_types::socket::{RecvHeader, family, kind, msg};
use winsock::proto::SOCKADDR_IN6_SIZE;

use crate::error::*;
use crate::handle::Socket;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::request::receive;
use crate::sock::{self, End};

/// Whether `s` has an address of its own: bound, or used already.
fn is_bound(s: Socket) -> bool {
    sock::end(s, End::Own).is_ok_and(|a| a.port != 0)
}

/// Whether `s` is a stream without a connection. One whose connection both sides
/// have ended still has it for Windows (native run B8), not for the host.
fn is_apart(s: Socket) -> bool {
    sock::info(s).is_ok_and(|i| i.kind == kind::STREAM)
        && sock::end(s, End::Peer) == Err(WSAENOTCONN)
        && look(s).is_err()
}

/// What a receive of the stream `s` would say, which takes nothing.
fn look(s: Socket) -> R<()> {
    let look = RecvHeader { flags: msg::PEEK | msg::DONTWAIT, len: 0, addr_out: 0 };
    receive(s, &look, GuestSlice::new(GuestPtr::null(), 0)).0
}

/// Whether `s` refuses `MSG_WAITALL`, which is for a stream. Other flags that a
/// receive does not have are refused before the state is looked at, this one not
/// (native run B15).
pub fn is_datagram_for_all(s: Socket) -> R<bool> {
    let datagram = sock::is_datagram(s)?;
    if datagram && !is_bound(s) { Err(WSAEINVAL) } else { Ok(datagram) }
}

/// The error of a receive that `e` stopped. `named`: it is `recvfrom`, for which
/// a stream needs an address too.
pub fn receiving(s: Socket, named: bool, e: WsaError) -> WsaError {
    if ![WSAEWOULDBLOCK, WSAEINVAL, WSAEFAULT, WSAENOTCONN].contains(&e) {
        return e;
    }
    if !is_bound(s) && (named || sock::is_datagram(s) == Ok(true)) {
        return WSAEINVAL;
    }
    // A stream that is being connected would wait.
    if [WSAEINVAL, WSAEFAULT].contains(&e) && is_apart(s) { WSAENOTCONN } else { e }
}

/// The error of a send that `e` stopped. `addressed`: a datagram with a
/// destination, for which no connection is missing.
pub fn sending(s: Socket, addressed: bool, e: WsaError) -> WsaError {
    match e {
        // The host says no more than that nothing can be sent any more.
        WSAECONNRESET if sock::is_datagram(s) != Ok(false) => e,
        // The program has ended the sending side (Learn, `send`).
        WSAECONNRESET if sock::end(s, End::Peer).is_ok() => WSAESHUTDOWN,
        WSAECONNRESET if never_connected(s) => WSAENOTCONN,
        WSAEINVAL | WSAEFAULT | WSAEAFNOSUPPORT if !addressed && sock::end(s, End::Peer) == Err(WSAENOTCONN) => {
            WSAENOTCONN
        }
        e => e,
    }
}

/// Whether the stream `s`, which has no peer, never had one: the host lets
/// nothing be read then, where a connection that is over has its end to read.
fn never_connected(s: Socket) -> bool {
    look(s) == Err(WSAENOTCONN)
}

/// The error of a call that gives `s` an address of `len` bytes: for an IPv6
/// socket a short one is that before it is one of another family.
pub fn addressing(s: Socket, len: i32, e: WsaError) -> WsaError {
    let short = usize::try_from(len).map_or(true, |len| len < SOCKADDR_IN6_SIZE);
    if e == WSAEAFNOSUPPORT && short && sock::info(s).is_ok_and(|i| i.family == family::V6) { WSAEFAULT } else { e }
}

/// The error of `bind`: a socket is bound once, whatever the address.
pub fn binding(s: Socket, len: i32, e: WsaError) -> WsaError {
    match addressing(s, len, e) {
        WSAEFAULT | WSAEAFNOSUPPORT if is_bound(s) => WSAEINVAL,
        e => e,
    }
}

/// The error of an accept: only a stream can do it, and only one that listens.
pub fn accepting(s: Socket, e: WsaError) -> WsaError {
    match e {
        WSAEINVAL | WSAEFAULT | WSAEOPNOTSUPP if sock::is_datagram(s) == Ok(true) => WSAEOPNOTSUPP,
        WSAEFAULT if sock::listens(s) == Ok(false) => WSAEINVAL,
        e => e,
    }
}

/// The error of `shutdown` for a direction that there is not.
pub fn shutting(s: Socket, e: WsaError) -> WsaError {
    if e == WSAEINVAL && is_apart(s) { WSAENOTCONN } else { e }
}
