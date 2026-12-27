//! One `MinwineSocket` request (syscall 157, `nt_types::socket`), with the
//! types of ws2_32 (D1441).

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::sync::NoStop;
use nt_types::socket::{RecvHeader, op};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::error::{R, WSAENOTSOCK, check};
use crate::handle::Socket;
use crate::imports::RwLock;
use crate::ptr::{self, GuestPtr, GuestSlice};

/// The socket of a request that is about none.
const NO_SOCKET: Socket = Socket::from_wide(0);

/// The number of a socket of this DLL's own, which the program does not know of;
/// 0 for none. It is likely a number that the program has just closed, and may
/// use by mistake once more.
static PRIVATE: AtomicU64 = AtomicU64::new(0);

/// [`PRIVATE`] while [`MAKING`] is held.
const UNKNOWN: u64 = u64::MAX;
static MAKING: RwLock<()> = RwLock::new(());

/// Make the private socket. A call that would use its number before that is known
/// waits.
pub fn make_private(make: impl FnOnce() -> R<Socket>) -> R<Socket> {
    let _stop = NoStop::new();
    let _making = MAKING.write();
    PRIVATE.store(UNKNOWN, Ordering::SeqCst);
    let made = make();
    PRIVATE.store(made.map_or(0, Socket::wide), Ordering::SeqCst);
    made
}

/// The private socket is about to be closed.
pub fn end_private() {
    PRIVATE.store(0, Ordering::SeqCst);
}

/// `s` as the program's calls may use it: no private socket.
fn public(s: Socket) -> R<Socket> {
    let mut private = PRIVATE.load(Ordering::SeqCst);
    if private == UNKNOWN {
        drop(MAKING.read());
        private = PRIVATE.load(Ordering::SeqCst);
    }
    if s.wide() == private && s != NO_SOCKET { Err(WSAENOTSOCK) } else { Ok(s) }
}

/// The same for an entry of a poll, which says itself that a socket is none.
pub fn polled(s: Socket) -> u64 {
    public(s).unwrap_or(Socket::INVALID).wide()
}

/// The start of `b`; NULL for nothing.
fn start<T: ptr::Pod>(at: GuestPtr<T>, len: usize) -> u64 {
    if len == 0 { 0 } else { at.addr() }
}

/// The request: its status and the count it gives.
fn request(s: Socket, operation: u32, input: &[u8], output: GuestSlice<u8>) -> (NtStatus, u32) {
    let mut count = 0u32;
    let args = [
        s.wide(),
        u64::from(operation),
        start(ptr::start_of(input), input.len()),
        input.len() as u64,
        start(output.ptr(), output.len()),
        output.len() as u64,
        ptr::addr_of(&mut count),
    ];
    (ptr::gate_call(&RawCall::new(Sysno::MinwineSocket, &args)), count)
}

/// `answer` as the place of an answer.
fn own(answer: &mut [u8]) -> GuestSlice<u8> {
    GuestSlice::new(ptr::start_of_mut(answer), answer.len())
}

/// A request of `s` without an answer: the count.
pub fn tell(s: Socket, operation: u32, input: &[u8]) -> R<u32> {
    tell_private(public(s)?, operation, input)
}

/// As [`tell`], of a private socket too.
pub fn tell_private(s: Socket, operation: u32, input: &[u8]) -> R<u32> {
    let (status, count) = request(s, operation, input, own(&mut []));
    check(status).map(|()| count)
}

/// A request of `s` whose answer goes to `answer`.
pub fn ask(s: Socket, operation: u32, input: &[u8], answer: &mut [u8]) -> R<()> {
    check(request(public(s)?, operation, input, own(answer)).0)
}

/// A request about no socket: its status, and the count.
pub fn ask_host(operation: u32, input: &[u8], answer: &mut [u8]) -> (NtStatus, u32) {
    request(NO_SOCKET, operation, input, own(answer))
}

/// An `op::RECV` into `output`: its result, and the bytes received, which a
/// datagram cut short (`WSAEMSGSIZE`) has too.
pub fn receive(s: Socket, header: &RecvHeader, output: GuestSlice<u8>) -> (R<()>, usize) {
    let s = match public(s) {
        Ok(s) => s,
        Err(e) => return (Err(e), 0),
    };
    let (status, count) = request(s, op::RECV, &header.encode(), output);
    (check(status), count as usize)
}
