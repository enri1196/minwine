//! One `MinwineSocket` request (syscall 157, `nt_types::socket`), with the
//! types of ws2_32 (D1441).

use nt_types::socket::{RecvHeader, op};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::error::{R, check};
use crate::handle::Socket;
use crate::ptr::{self, GuestPtr, GuestSlice};

/// The socket of a request that is about none.
const NO_SOCKET: Socket = Socket::from_wide(0);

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
    let (status, count) = request(s, operation, input, own(&mut []));
    check(status).map(|()| count)
}

/// A request of `s` whose answer goes to `answer`.
pub fn ask(s: Socket, operation: u32, input: &[u8], answer: &mut [u8]) -> R<()> {
    check(request(s, operation, input, own(answer)).0)
}

/// A request about no socket: its status, and the count.
pub fn ask_host(operation: u32, input: &[u8], answer: &mut [u8]) -> (NtStatus, u32) {
    request(NO_SOCKET, operation, input, own(answer))
}

/// An `op::RECV` into `output`: its result, and the bytes received, which a
/// datagram cut short (`WSAEMSGSIZE`) has too.
pub fn receive(s: Socket, header: &RecvHeader, output: GuestSlice<u8>) -> (R<()>, usize) {
    let (status, count) = request(s, op::RECV, &header.encode(), output);
    (check(status), count as usize)
}
