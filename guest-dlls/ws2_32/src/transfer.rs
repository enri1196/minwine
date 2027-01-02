//! The data of a call that is not overlapped: `recv` and `send`, and `WSARecv`
//! and `WSASend` without an `OVERLAPPED`, which are the same over the buffers
//! of an array. The NT layer waits as the socket does, and behind the
//! overlapped calls before this one (D1657).

use alloc::vec::Vec;

use nt_types::abi::WsaBuf;
use nt_types::socket::{self as ns, Addr, MAX_TRANSFER, op, ready};
use winsock::overlapped as ov;

use crate::address::Room;
use crate::error::*;
use crate::handle::Socket;
use crate::imports::ProcessHeap;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::request::{self, ask_host, tell};
use crate::sock;
use crate::text::bytes;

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

    pub fn all(&self) -> &[GuestSlice<u8>] {
        &self.0
    }
}

/// Touch a buffer that a receive will fill.
pub fn touch_room(buffer: GuestSlice<u8>) {
    if let Some(last) = buffer.len().checked_sub(1) {
        buffer.ptr().probe_write();
        buffer.ptr().add(last).probe_write();
    }
}

/// The places in `buffers` of the run of `n` bytes that starts `skip` bytes in,
/// each with its offset in the run.
fn pieces(buffers: &[GuestSlice<u8>], skip: usize, n: usize) -> impl Iterator<Item = (usize, GuestSlice<u8>)> {
    ov::pieces(buffers.iter().map(|b| b.len()), skip, n)
        .map(|p| (p.offset, GuestSlice::new(buffers[p.buffer].ptr().add(p.at), p.len)))
}

/// Receive at most [`MAX_TRANSFER`] bytes into `buffers`, and the sender into
/// `room`: the result and the count, which a datagram cut short (`WSAEMSGSIZE`,
/// Learn) has too. One buffer is filled in place.
pub fn receive(s: Socket, flags: u32, buffers: &[GuestSlice<u8>], room: Option<Room>) -> (R<()>, usize) {
    let total = buffers.iter().fold(0usize, |n, b| n.saturating_add(b.len())).min(MAX_TRANSFER as usize);
    let mut staged = bytes();
    let into = match buffers {
        [only] => GuestSlice::new(only.ptr(), total),
        _ => {
            if staged.try_reserve_exact(total).is_err() {
                return (Err(WSAENOBUFS), 0);
            }
            staged.resize(total, 0);
            GuestSlice::new(ptr::start_of_mut(&mut staged), total)
        }
    };
    let mut sender = [0u8; Addr::SIZE];
    let addr_out = if room.is_some() { ptr::start_of_mut(&mut sender).addr() } else { 0 };
    let (r, got) = request::receive(s, &ns::RecvHeader { flags, len: total as u32, addr_out }, into);
    match r {
        Ok(()) | Err(WSAEMSGSIZE) => {}
        // Nobody has the port that a datagram went to: Windows' error for it is
        // another than for a connection (native run B6).
        Err(WSAECONNREFUSED) if sock::is_datagram(s) == Ok(true) => return (Err(WSAECONNRESET), 0),
        Err(_) => return (r, 0),
    }
    // The host leaves the address of a stream socket's peer unspecified.
    if let (Some(room), Some(a)) = (room, Addr::decode(&sender)) {
        room.write(&a);
    }
    if !staged.is_empty() {
        for (i, to) in pieces(buffers, 0, got) {
            ptr::write_bytes(to.ptr(), &staged[i..i + to.len()]);
        }
    }
    (r, got)
}

/// Send `buffers` in pieces of at most [`MAX_TRANSFER`] with the header. A
/// blocking socket's request sends all of its piece; a non-blocking one's may
/// take less, which ends the call (D749 item 3).
pub fn send(s: Socket, flags: u32, to: Option<Addr>, buffers: &[GuestSlice<u8>]) -> R<usize> {
    let header = ns::SendHeader { flags, to }.encode();
    let chunk = MAX_TRANSFER as usize - header.len();
    let total = buffers.iter().try_fold(0usize, |n, b| n.checked_add(b.len())).ok_or(WSAENOBUFS)?;
    let mut v = bytes();
    v.try_reserve_exact(header.len() + total.min(chunk)).map_err(|_| WSAENOBUFS)?;
    let mut sent = 0usize;
    loop {
        let n = (total - sent).min(chunk);
        v.clear();
        v.extend_from_slice(&header);
        v.resize(header.len() + n, 0);
        for (i, from) in pieces(buffers, sent, n) {
            ptr::read_bytes_into(from.ptr(), &mut v[header.len() + i..][..from.len()]);
        }
        match tell(s, op::SEND, &v) {
            Ok(got) => {
                sent += got as usize;
                if got as usize != n || sent >= total {
                    return Ok(sent);
                }
            }
            Err(e) if sent == 0 => return Err(e),
            Err(_) => return Ok(sent),
        }
    }
}

/// The readiness of `s` for out-of-band data, now.
pub fn is_urgent(s: Socket) -> R<bool> {
    let mut input = [0u8; ns::PollHeader::SIZE + ns::PollEntry::SIZE];
    let (header, entry) = input.split_at_mut(ns::PollHeader::SIZE);
    header.copy_from_slice(&ns::PollHeader { timeout_us: 0, count: 1 }.encode());
    entry.copy_from_slice(&ns::PollEntry { handle: s.wide(), events: ready::OOB }.encode());
    let mut out = [0u8; 4];
    check(ask_host(op::POLL, &input, &mut out).0)?;
    Ok(u32::from_le_bytes(out) & ready::OOB != 0)
}
