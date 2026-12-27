//! `select`, `WSAPoll` and the event calls (D749 items 5 to 7). Both
//! polls are one `op::POLL` request: the NT layer answers at once or waits
//! off its lock for any entry, the timeout or a close.

use alloc::vec::Vec;

use guest_common::field;
use nt_types::abi::{FD_SETSIZE, FdSet, Plain, TimeVal, WsaNetworkEvents, WsaPollFd};
use nt_types::socket::{self as ns, op, ready};
use nt_types::{NtStatus, Ptr};
use winsock::{events, poll};

use crate::asynch;
use crate::error::*;
use crate::handle::{Handle, Socket};
use crate::imports::{self as im, ProcessHeap};
use crate::kernel::{self, EventKind};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::request::{ask, ask_host, polled, tell};
use crate::started;
use crate::text::bytes;

/// The sockets of one set.
struct Sockets {
    all: [Socket; FD_SETSIZE],
    count: usize,
}

impl Sockets {
    /// `fd_count` (at most `FD_SETSIZE`, else `WSAEINVAL`, inferred) and the
    /// first `fd_count` of `fd_array`. NULL is empty.
    fn read(set: GuestPtr<FdSet>) -> R<Sockets> {
        let mut sockets = Sockets { all: [Socket::INVALID; FD_SETSIZE], count: 0 };
        if set.is_null() {
            return Ok(sockets);
        }
        let count = field!(set, FdSet.count).read() as usize;
        if count > FD_SETSIZE {
            return Err(WSAEINVAL);
        }
        // Element by element: a program's own smaller `fd_set` ends after its
        // `fd_count` entries.
        let array = array_of(set);
        for (i, s) in sockets.all.iter_mut().enumerate().take(count) {
            *s = array.get(i);
        }
        sockets.count = count;
        Ok(sockets)
    }

    fn get(&self) -> &[Socket] {
        &self.all[..self.count]
    }
}

/// The `fd_array` of a set.
fn array_of(set: GuestPtr<FdSet>) -> GuestSlice<Socket> {
    GuestSlice::new(field!(set, FdSet.array).cast(), FD_SETSIZE)
}

/// The most distinct sockets of one `select`: three full sets.
const MAX_SELECT: usize = 3 * FD_SETSIZE;

/// The answer to entry `i` of a poll.
fn answer(out: &[u8], i: usize) -> u32 {
    out.as_chunks::<4>().0.get(i).map_or(0, |b| u32::from_le_bytes(*b))
}

fn select_sets(sets: [GuestPtr<FdSet>; 3], timeout: GuestPtr<TimeVal>) -> R<i32> {
    started()?;
    let read = [Sockets::read(sets[0])?, Sockets::read(sets[1])?, Sockets::read(sets[2])?];
    if read.iter().all(|s| s.count == 0) {
        return Err(WSAEINVAL);
    }
    let timeout_us = if timeout.is_null() {
        -1
    } else {
        // The sum counts, and less than nothing is no wait (native run B9).
        let TimeVal { sec, usec } = timeout.read();
        (i64::from(sec) * 1_000_000 + i64::from(usec)).max(0)
    };
    // One entry per distinct socket, its interest the sets it is in.
    let mut unique = [(Socket::INVALID, 0u32); MAX_SELECT];
    let mut count = 0;
    for (sockets, bit) in read.iter().zip([ready::READ, ready::WRITE, ready::OOB]) {
        for &s in sockets.get() {
            match unique[..count].iter_mut().find(|(h, _)| *h == s) {
                Some((_, interest)) => *interest |= bit,
                None => {
                    unique[count] = (s, bit);
                    count += 1;
                }
            }
        }
    }
    let unique = &unique[..count];
    let mut input = [0u8; ns::PollHeader::SIZE + MAX_SELECT * ns::PollEntry::SIZE];
    let (header, entries) = input.split_at_mut(ns::PollHeader::SIZE);
    header.copy_from_slice(&ns::PollHeader { timeout_us, count: count as u32 }.encode());
    for (to, (s, interest)) in entries.as_chunks_mut::<{ ns::PollEntry::SIZE }>().0.iter_mut().zip(unique) {
        *to = ns::PollEntry { handle: polled(*s), events: *interest }.encode();
    }
    let len = ns::PollHeader::SIZE + count * ns::PollEntry::SIZE;
    let mut out = [0u8; 4 * MAX_SELECT];
    check(ask_host(op::POLL, &input[..len], &mut out[..4 * count]).0)?;
    if (0..count).any(|i| answer(&out, i) & ready::NVAL != 0) {
        return Err(WSAENOTSOCK);
    }
    // Each set keeps, in order, its ready sockets.
    let mut total = 0;
    for (k, (set, sockets)) in sets.into_iter().zip(&read).enumerate() {
        if set.is_null() {
            continue;
        }
        let array = array_of(set);
        let mut kept = 0usize;
        for &s in sockets.get() {
            let i = unique.iter().position(|(h, _)| *h == s).unwrap_or(0);
            let (r, w, x) = poll::select_sets(answer(&out, i));
            if [r, w, x][k] {
                array.set(kept, s);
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
pub extern "system" fn select(
    _nfds: i32,
    readfds: GuestPtr<FdSet>,
    writefds: GuestPtr<FdSet>,
    exceptfds: GuestPtr<FdSet>,
    timeout: GuestPtr<TimeVal>,
) -> i32 {
    int(select_sets([readfds, writefds, exceptfds], timeout))
}

/// `__WSAFDIsSet(s, set)`: whether `s` is among the set's first
/// `fd_count` sockets.
pub extern "system" fn __WSAFDIsSet(s: Socket, set: GuestPtr<FdSet>) -> i32 {
    let n = (field!(set, FdSet.count).read() as usize).min(FD_SETSIZE);
    let array = array_of(set);
    i32::from((0..n).any(|i| array.get(i) == s))
}

/// An entry of a `WSAPOLLFD` array.
struct Entry {
    at: GuestPtr<WsaPollFd>,
    socket: Socket,
    events: i16,
}

impl Entry {
    /// Whether the program gave no number of a socket, as `INVALID_SOCKET` is
    /// none.
    fn is_below_zero(&self) -> bool {
        self.socket.wide() >> (Ptr::BITS - 1) != 0
    }
}

fn poll_array(fds: GuestPtr<WsaPollFd>, n: u32, timeout_ms: i32) -> R<i32> {
    started()?;
    if n == 0 {
        return Err(WSAEINVAL);
    }
    if fds.is_null() {
        return Err(WSAEFAULT);
    }
    let n = n as usize;
    if n > (ns::MAX_TRANSFER as usize - ns::PollHeader::SIZE) / ns::PollEntry::SIZE {
        return Err(WSAEINVAL);
    }
    // Every entry is looked at in its turn before anything waits (native runs B15
    // and B16): a number below 0 is told that it is no socket, whatever its
    // events, and events that there are not end the call. A bad array faults
    // before this call has memory of its own.
    let entry = |i: usize| {
        let at = fds.add(i);
        let socket: Socket = field!(at, WsaPollFd.fd).cast().read();
        Entry { at, socket, events: field!(at, WsaPollFd.events).read() }
    };
    for e in (0..n).map(entry) {
        let revents = field!(e.at, WsaPollFd.revents);
        revents.write(0);
        if e.is_below_zero() {
            revents.write(poll::POLLNVAL);
        } else {
            poll::interest(e.events)?;
        }
    }
    let mut entries: Vec<Entry, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    entries.try_reserve_exact(n).map_err(|_| WSAENOBUFS)?;
    entries.extend((0..n).map(entry).filter(|e| poll::interest(e.events).is_ok()));
    if entries.is_empty() {
        return Err(WSAENOTSOCK);
    }
    let mut input = bytes();
    input.try_reserve_exact(ns::PollHeader::SIZE + n * ns::PollEntry::SIZE).map_err(|_| WSAENOBUFS)?;
    let mut out = bytes();
    out.try_reserve_exact(4 * n).map_err(|_| WSAENOBUFS)?;
    let begin = im::GetTickCount64();
    let mut left = u32::try_from(timeout_ms).ok();
    loop {
        let timeout_us = left.map_or(-1, |ms| i64::from(ms) * 1000);
        input.clear();
        input.extend_from_slice(&ns::PollHeader { timeout_us, count: entries.len() as u32 }.encode());
        for e in &entries {
            let entry = ns::PollEntry { handle: polled(e.socket), events: poll::interest(e.events)? };
            input.extend_from_slice(&entry.encode());
        }
        out.clear();
        out.resize(4 * entries.len(), 0);
        check(ask_host(op::POLL, &input, &mut out).0)?;
        let mut ready_count = 0;
        let mut answers = (0..entries.len()).map(|i| answer(&out, i));
        let asked = entries.len();
        entries.retain(|e| {
            let r = answers.next().unwrap_or(0);
            let revents = poll::revents(e.events, r);
            field!(e.at, WsaPollFd.revents).write(revents);
            let is_socket = r & ready::NVAL == 0;
            ready_count += i32::from(is_socket && revents != 0);
            is_socket
        });
        if entries.is_empty() {
            return Err(WSAENOTSOCK);
        }
        if ready_count != 0 || entries.len() == asked {
            return Ok(ready_count);
        }
        // What is no socket ended the host's wait, and does not end this one.
        if let Some(ms) = &mut left {
            let passed = im::GetTickCount64().wrapping_sub(begin);
            *ms = u32::try_from(timeout_ms).unwrap_or(0).saturating_sub(u32::try_from(passed).unwrap_or(u32::MAX));
        }
    }
}

/// `WSAPoll(fdArray, fds, timeout)`: the number of entries with non-zero
/// `revents` (D749 item 6). An entry that is no socket, a negative one too, has
/// `POLLNVAL`, is not counted and does not end the wait; without any socket the
/// call is `WSAENOTSOCK` (native run B8).
pub extern "system" fn WSAPoll(fds: GuestPtr<WsaPollFd>, n: u32, timeout: i32) -> i32 {
    int(poll_array(fds, n, timeout))
}

/// Record the network events of `mask` of `s`, and set `event` for each.
pub fn event_select(s: Socket, event: Handle, mask: u32) -> R<()> {
    let input: [u8; <ns::EventSelect as Plain>::SIZE] = ns::encoded(&ns::EventSelect { event: event.wide(), mask });
    tell(s, op::EVENT_SELECT, &input).map(drop)
}

/// The recorded events of `s` and their errors, in Windows' numbers, cleared;
/// `event`, unless it is NULL, is reset.
pub fn take_events(s: Socket, event: Handle) -> R<WsaNetworkEvents> {
    let mut got = [0u8; ns::NETWORK_EVENTS_SIZE];
    ask(s, op::ENUM_EVENTS, &event.wide().to_le_bytes(), &mut got)?;
    let ns::NetworkEvents { events, errors } = ns::NetworkEvents::read_from(&got).ok_or(WSAEFAULT)?;
    let (network_events, error_code) = events::network_events_to(events, &errors);
    Ok(WsaNetworkEvents { network_events, error_code })
}

/// `WSAEventSelect(s, hEventObject, lNetworkEvents)` (D749 item 7). Learn: it
/// cancels an earlier `WSAAsyncSelect` of the socket; also when it fails (native
/// run B6), while an earlier `WSAEventSelect` goes on then. An event that is none
/// is `WSAENOTSOCK` (B4), but NULL with events to record `WSAEINVAL` (B8).
pub extern "system" fn WSAEventSelect(s: Socket, event: Handle, mask: i32) -> i32 {
    done(started().and_then(|()| {
        asynch::forget(s);
        let mask = events::mask_from(mask)?;
        // The host's word for an event that is none.
        event_select(s, event, mask).map_err(|e| if e == WSAEINVAL && !event.is_null() { WSAENOTSOCK } else { e })
    }))
}

/// `WSAEnumNetworkEvents(s, hEventObject, lpNetworkEvents)`: the record,
/// cleared, and the event reset if given.
pub extern "system" fn WSAEnumNetworkEvents(s: Socket, event: Handle, out: GuestPtr<WsaNetworkEvents>) -> i32 {
    done(started().and_then(|()| {
        if out.is_null() {
            return Err(WSAEFAULT);
        }
        // A bad pointer faults before the record is taken.
        out.probe_write();
        out.write(take_events(s, event)?);
        Ok(())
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
    boolean(kernel::success(status).map_err(event_error))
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

pub extern "system" fn WSASetEvent(h: Handle) -> i32 {
    event_bool(im::NtSetEvent(h, GuestPtr::null()))
}

pub extern "system" fn WSAResetEvent(h: Handle) -> i32 {
    event_bool(im::NtResetEvent(h, GuestPtr::null()))
}

pub extern "system" fn WSACloseEvent(h: Handle) -> i32 {
    event_bool(im::NtClose(h))
}

const WSA_MAXIMUM_WAIT_EVENTS: u32 = 64;
const WSA_WAIT_FAILED: u32 = u32::MAX;
/// `WAIT_TYPE`'s `WaitAll` and `WaitAny`.
const WAIT_ALL: u32 = 0;
const WAIT_ANY: u32 = 1;

/// `WSAWaitForMultipleEvents(cEvents, lphEvents, fWaitAll, dwTimeout,
/// fAlertable)`: `NtWaitForMultipleObjects`. `WSA_WAIT_EVENT_0 + i`,
/// `WSA_WAIT_IO_COMPLETION` (0xC0) and `WSA_WAIT_TIMEOUT` (0x102) are the
/// wait's own statuses (SDK).
pub extern "system" fn WSAWaitForMultipleEvents(
    count: u32,
    handles: GuestPtr<Handle>,
    all: i32,
    timeout: u32,
    alertable: i32,
) -> u32 {
    if count == 0 || count > WSA_MAXIMUM_WAIT_EVENTS || handles.is_null() {
        WSA_INVALID_PARAMETER.set();
        return WSA_WAIT_FAILED;
    }
    // In units of 100 ns, from now.
    let mut relative = -(i64::from(timeout) * 10_000);
    let limit = if timeout == kernel::INFINITE { GuestPtr::null() } else { GuestPtr::of(&mut relative) };
    let kind = if all != 0 { WAIT_ALL } else { WAIT_ANY };
    let status = im::NtWaitForMultipleObjects(count, handles, kind, u8::from(alertable != 0), limit);
    match status.to_raw() {
        n @ (0..=0x3F | 0x80..=0xBF | 0xC0 | 0x102) => n,
        _ => {
            event_error(status).set();
            WSA_WAIT_FAILED
        }
    }
}
