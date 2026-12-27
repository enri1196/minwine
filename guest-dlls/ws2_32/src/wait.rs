//! `select`, `WSAPoll` and the event calls (D749 items 5 to 7). Both
//! polls are one `op::POLL` request: the NT layer answers at once or waits
//! off its lock for any entry, the timeout or a close.

use alloc::vec::Vec;
use nt_types::{Ptr, SPtr};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{FD_SETSIZE, FdSet, Plain, TimeVal, WsaNetworkEvents, WsaPollFd};
use nt_types::socket::{self as ns, op, ready};
use winsock::{events, poll};

use crate::error::*;
use crate::handle::Handle;
use crate::imports::{self as im, ProcessHeap};
use crate::kernel::{self, EventKind};
use crate::{check, fail, gate, ptr, started};

/// A set's sockets: `fd_count` (at most `FD_SETSIZE`, else `WSAEINVAL`,
/// inferred) and the first `fd_count` of `fd_array`. NULL is empty.
fn read_set(at: u64) -> R<([u64; FD_SETSIZE], usize)> {
    let mut v = [0u64; FD_SETSIZE];
    if at == 0 {
        return Ok((v, 0));
    }
    let set = ptr::GuestPtr::<FdSet>::new(at);
    let n = field!(set, FdSet.count).read() as usize;
    if n > FD_SETSIZE {
        return Err(WSAEINVAL);
    }
    // Element by element: a program's own smaller `fd_set` ends after its
    // `fd_count` entries.
    let array = ptr::GuestSlice::from(field!(set, FdSet.array));
    for (i, s) in v.iter_mut().enumerate().take(n) {
        *s = nt_types::wide_s(array.get(i));
    }
    Ok((v, n))
}

/// The most distinct sockets of one `select`: three full sets.
const MAX_SELECT: usize = 3 * FD_SETSIZE;

fn select_(sets: [u64; 3], timeout: u64) -> R<i32> {
    started()?;
    let read = [read_set(sets[0])?, read_set(sets[1])?, read_set(sets[2])?];
    if read.iter().all(|(_, n)| *n == 0) {
        return Err(WSAEINVAL);
    }
    let timeout_us = if timeout == 0 {
        -1
    } else {
        let TimeVal { sec, usec } = ptr::GuestPtr::<TimeVal>::new(timeout).read();
        if sec < 0 || usec < 0 {
            return Err(WSAEINVAL);
        }
        i64::from(sec) * 1_000_000 + i64::from(usec)
    };
    // One entry per distinct socket, its interest the sets it is in.
    let mut unique = [(0u64, 0u32); MAX_SELECT];
    let mut count = 0;
    for ((sockets, n), bit) in read.iter().zip([ready::READ, ready::WRITE, ready::OOB]) {
        for &s in &sockets[..*n] {
            match unique[..count].iter_mut().find(|(h, _)| *h == s) {
                Some((_, i)) => *i |= bit,
                None => {
                    unique[count] = (s, bit);
                    count += 1;
                }
            }
        }
    }
    let mut input = [0u8; ns::PollHeader::SIZE + MAX_SELECT * ns::PollEntry::SIZE];
    input[..ns::PollHeader::SIZE].copy_from_slice(&ns::PollHeader { timeout_us, count: count as u32 }.encode());
    for (i, (h, interest)) in unique[..count].iter().enumerate() {
        let at = ns::PollHeader::SIZE + i * ns::PollEntry::SIZE;
        input[at..at + ns::PollEntry::SIZE].copy_from_slice(&ns::PollEntry { handle: *h, events: *interest }.encode());
    }
    let len = ns::PollHeader::SIZE + count * ns::PollEntry::SIZE;
    let mut out = [0u8; 4 * MAX_SELECT];
    check(gate(0, op::POLL, &input[..len], ptr::buf_addr_mut(&mut out), 4 * count as u32, 0))?;
    let result = |i: usize| u32::from_le_bytes([out[4 * i], out[4 * i + 1], out[4 * i + 2], out[4 * i + 3]]);
    if (0..count).any(|i| result(i) & ready::NVAL != 0) {
        return Err(WSAENOTSOCK);
    }
    // Each set keeps, in order, its ready sockets.
    let mut total = 0;
    for (k, (at, (sockets, n))) in sets.iter().zip(read.iter()).enumerate() {
        if *at == 0 {
            continue;
        }
        let set = ptr::GuestPtr::<FdSet>::new(*at);
        let array = ptr::GuestSlice::from(field!(set, FdSet.array));
        let mut kept = 0usize;
        for &s in &sockets[..*n] {
            let i = unique[..count].iter().position(|(h, _)| *h == s).unwrap_or(0);
            let (r, w, x) = poll::select_sets(result(i));
            if [r, w, x][k] {
                array.set(kept, nt_types::narrow(s));
                kept += 1;
            }
        }
        field!(set, FdSet.count).write(kept as u32);
        total += kept;
    }
    Ok(total as i32)
}

/// `select(nfds, readfds, writefds, exceptfds, timeout)`: `nfds` is
/// ignored (Learn).
pub extern "system" fn select(_nfds: i32, readfds: Ptr, writefds: Ptr, exceptfds: Ptr, timeout: Ptr) -> i32 {
    let readfds = nt_types::wide(readfds);
    let writefds = nt_types::wide(writefds);
    let exceptfds = nt_types::wide(exceptfds);
    let timeout = nt_types::wide(timeout);
    int(select_([readfds, writefds, exceptfds], timeout))
}

/// `__WSAFDIsSet(s, set)`: whether `s` is among the set's first
/// `fd_count` sockets.
pub extern "system" fn __WSAFDIsSet(s: SPtr, set: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let set = nt_types::wide(set);
    let set = ptr::GuestPtr::<FdSet>::new(set);
    let n = (field!(set, FdSet.count).read() as usize).min(FD_SETSIZE);
    let array = ptr::GuestSlice::from(field!(set, FdSet.array));
    i32::from((0..n).any(|i| nt_types::wide_s(array.get(i)) == s))
}

fn wsa_poll(fds: u64, n: u32, timeout_ms: i32) -> R<i32> {
    started()?;
    if n == 0 {
        return Err(WSAEINVAL);
    }
    if fds == 0 {
        return Err(WSAEFAULT);
    }
    let at = |i: usize| ptr::GuestPtr::<WsaPollFd>::new(fds).add(i);
    let max = (ns::MAX_TRANSFER as usize - ns::PollHeader::SIZE) / ns::PollEntry::SIZE;
    if n as usize > max {
        return Err(WSAEINVAL);
    }
    // Every entry's events are checked before anything waits.
    let mut active: Vec<(usize, i16), ProcessHeap> = Vec::new_in(ProcessHeap::new());
    active.try_reserve_exact(n as usize).map_err(|_| WSAENOBUFS)?;
    let mut input: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    input.try_reserve_exact(ns::PollHeader::SIZE + n as usize * ns::PollEntry::SIZE).map_err(|_| WSAENOBUFS)?;
    input.resize(ns::PollHeader::SIZE, 0);
    for i in 0..n as usize {
        let fd = nt_types::wide_s(field!(at(i), WsaPollFd.fd).read());
        let events = field!(at(i), WsaPollFd.events).read();
        let interest = poll::interest(events)?;
        field!(at(i), WsaPollFd.revents).write(0);
        // A negative fd is skipped, its revents cleared (Learn).
        if (fd as i64) < 0 {
            continue;
        }
        active.push((i, events));
        input.extend_from_slice(&ns::PollEntry { handle: fd, events: interest }.encode());
    }
    if active.is_empty() {
        return Ok(0);
    }
    let timeout_us = if timeout_ms < 0 { -1 } else { i64::from(timeout_ms) * 1000 };
    input[..ns::PollHeader::SIZE].copy_from_slice(&ns::PollHeader { timeout_us, count: active.len() as u32 }.encode());
    let mut out: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    out.try_reserve_exact(4 * active.len()).map_err(|_| WSAENOBUFS)?;
    out.resize(4 * active.len(), 0);
    let out_len = out.len() as u32;
    check(gate(0, op::POLL, &input, ptr::buf_addr_mut(&mut out), out_len, 0))?;
    let mut ready_count = 0;
    for (j, (i, events)) in active.iter().enumerate() {
        let r = u32::from_le_bytes([out[4 * j], out[4 * j + 1], out[4 * j + 2], out[4 * j + 3]]);
        let rev = poll::revents(*events, r);
        field!(at(*i), WsaPollFd.revents).write(rev);
        if rev != 0 {
            ready_count += 1;
        }
    }
    Ok(ready_count)
}

/// `WSAPoll(fdArray, fds, timeout)`: the number of entries with non-zero
/// `revents` (D749 item 6).
pub extern "system" fn WSAPoll(fds: Ptr, n: u32, timeout: i32) -> i32 {
    let fds = nt_types::wide(fds);
    int(wsa_poll(fds, n, timeout))
}

/// `WSAEventSelect(s, hEventObject, lNetworkEvents)` (D749 item 7).
pub extern "system" fn WSAEventSelect(s: SPtr, event: SPtr, mask: i32) -> i32 {
    let s = nt_types::wide_s(s);
    let event = nt_types::wide_s(event);
    int(started().and_then(|()| {
        let m = events::mask_from(mask)?;
        // Learn: it cancels an earlier WSAAsyncSelect of the socket.
        crate::asynch::forget(crate::handle::Socket::from_wide(s));
        let input: [u8; <ns::EventSelect as Plain>::SIZE] = ns::encoded(&ns::EventSelect { event, mask: m });
        check(gate(s, op::EVENT_SELECT, &input, 0, 0, 0)).map(|()| 0)
    }))
}

/// `WSAEnumNetworkEvents(s, hEventObject, lpNetworkEvents)`: the record,
/// cleared, and the event reset if given.
pub extern "system" fn WSAEnumNetworkEvents(s: SPtr, event: SPtr, out: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let event = nt_types::wide_s(event);
    let out = nt_types::wide(out);
    int(started().and_then(|()| {
        if out == 0 {
            return Err(WSAEFAULT);
        }
        let mut got = [0u8; ns::NETWORK_EVENTS_SIZE];
        check(gate(s, op::ENUM_EVENTS, &event.to_le_bytes(), ptr::buf_addr_mut(&mut got), got.len() as u32, 0))?;
        let ns::NetworkEvents { events: posted, errors } = ns::NetworkEvents::read_from(&got).ok_or(WSAEFAULT)?;
        let (network_events, error_code) = events::network_events_to(posted, &errors);
        ptr::GuestPtr::<WsaNetworkEvents>::new(out).write(WsaNetworkEvents { network_events, error_code });
        Ok(0)
    }))
}

/// The error of a failed event call: `WSA_INVALID_HANDLE` for a handle
/// that is not an event, `WSA_NOT_ENOUGH_MEMORY` without memory, else
/// `WSA_INVALID_PARAMETER`.
fn event_error(status: NtStatus) -> WsaError {
    match status {
        NtStatus::INVALID_HANDLE | NtStatus::OBJECT_TYPE_MISMATCH => WSA_INVALID_HANDLE,
        NtStatus::NO_MEMORY | NtStatus::INSUFFICIENT_RESOURCES => WSA_NOT_ENOUGH_MEMORY,
        _ => WSA_INVALID_PARAMETER,
    }
}

/// A `BOOL` result of an event call.
fn event_bool(status: NtStatus) -> i32 {
    if status.is_success() {
        1
    } else {
        fail(event_error(status));
        0
    }
}

/// `WSACreateEvent()`: a manual-reset, non-signalled, unnamed event;
/// `WSA_INVALID_EVENT` (NULL) on failure.
pub extern "system" fn WSACreateEvent() -> Handle {
    kernel::event(EventKind::Manual).map_or_else(
        |status| {
            event_error(status).set();
            Handle::NULL
        },
        kernel::Owned::into_handle,
    )
}

pub extern "system" fn WSASetEvent(h: SPtr) -> i32 {
    let h = nt_types::wide_s(h);
    event_bool(im::NtSetEvent(crate::handle::Handle::from_wide(h), ptr::GuestPtr::null()))
}

pub extern "system" fn WSAResetEvent(h: SPtr) -> i32 {
    let h = nt_types::wide_s(h);
    event_bool(im::NtResetEvent(crate::handle::Handle::from_wide(h), ptr::GuestPtr::null()))
}

pub extern "system" fn WSACloseEvent(h: SPtr) -> i32 {
    let h = nt_types::wide_s(h);
    event_bool(im::NtClose(crate::handle::Handle::from_wide(h)))
}

const WSA_MAXIMUM_WAIT_EVENTS: u32 = 64;
const WSA_WAIT_FAILED: u32 = u32::MAX;
const INFINITE: u32 = u32::MAX;
/// `WAIT_TYPE`'s `WaitAll` and `WaitAny`.
const WAIT_ALL: u32 = 0;
const WAIT_ANY: u32 = 1;

/// `WSAWaitForMultipleEvents(cEvents, lphEvents, fWaitAll, dwTimeout,
/// fAlertable)`: `NtWaitForMultipleObjects`. `WSA_WAIT_EVENT_0 + i`,
/// `WSA_WAIT_IO_COMPLETION` (0xC0) and `WSA_WAIT_TIMEOUT` (0x102) are the
/// wait's own statuses (SDK).
pub extern "system" fn WSAWaitForMultipleEvents(
    count: u32,
    handles: Ptr,
    all: i32,
    timeout: u32,
    alertable: i32,
) -> u32 {
    let handles = nt_types::wide(handles);
    if count == 0 || count > WSA_MAXIMUM_WAIT_EVENTS || handles == 0 {
        fail(WSA_INVALID_PARAMETER);
        return WSA_WAIT_FAILED;
    }
    let mut relative = -(i64::from(timeout) * 10_000);
    let at = if timeout == INFINITE { 0 } else { ptr::addr_of(&mut relative) };
    let wait = if all != 0 { WAIT_ALL } else { WAIT_ANY };
    let st = im::NtWaitForMultipleObjects(
        count,
        ptr::GuestPtr::new(handles),
        wait,
        u8::from(alertable != 0),
        ptr::GuestPtr::new(at),
    );
    match st.0 {
        0..=0x3F | 0x80..=0xBF | 0xC0 | 0x102 => st.0,
        _ => {
            fail(event_error(st));
            WSA_WAIT_FAILED
        }
    }
}
