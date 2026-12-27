//! Connections with a choice (P17, D1325): `WSAAccept` and its condition
//! function, `WSAConnectByList`, `WSAConnectByName` and `WSAJoinLeaf`.

use core::mem::size_of;
use nt_types::{Ptr, SPtr, narrow};

use alloc::vec::Vec;

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::abi::{Linger, SocketAddress, SocketAddressList, TimeVal, WsaBuf};
use nt_types::socket::{self as ns, Addr, family, info_flags, kind, op};
use winsock::connect::{self, Verdict};
use winsock::error::*;
use winsock::proto::{self, SO_LINGER, SOL_SOCKET};

use crate::imports::{self as im, ProcessHeap};
use crate::names::{self, Bytes};
use crate::{INVALID_SOCKET, R, check, fail, gate, ptr, sock, started};

/// A connection a condition function deferred: its listening socket, its own
/// socket and its peer.
type Deferred = (u64, u64, Option<Addr>);

struct Waiting {
    /// The deferred connections. The host has completed them already, so they
    /// wait here and not in the listening socket: the next `accept` or
    /// `WSAAccept` takes them, but `select` does not show them.
    deferred: [Option<Deferred>; 64],
    /// The condition functions that run now: each one's listening socket, and
    /// whether that was closed since. A new socket may have its number by the
    /// time the function returns.
    asking: [Option<(u64, bool)>; 64],
}

static WAITING: SpinLock<Waiting> = SpinLock::new(Waiting { deferred: [None; 64], asking: [None; 64] });

/// The connection deferred on `s`, taken off the list.
pub fn take_deferred(s: u64) -> Option<(u64, Option<Addr>)> {
    let mut list = WAITING.lock();
    let slot = list.deferred.iter_mut().find(|d| d.is_some_and(|(l, _, _)| l == s))?;
    slot.take().map(|(_, h, a)| (h, a))
}

/// `s` is about to be closed: its deferred connections are refused, and a
/// condition function that runs for it defers no more.
pub fn drop_deferred(s: u64) {
    WAITING.lock().asking.iter_mut().flatten().filter(|(l, _)| *l == s).for_each(|(_, closed)| *closed = true);
    while let Some((h, _)) = take_deferred(s) {
        refuse(h);
    }
}

/// A condition function starts for `s`; its place in the list.
fn asking(s: u64) -> R<usize> {
    let mut list = WAITING.lock();
    let i = list.asking.iter().position(|a| a.is_none()).ok_or(WSAENOBUFS)?;
    list.asking[i] = Some((s, false));
    Ok(i)
}

/// The condition function at `place` has returned: was its socket closed? If
/// it was not, `keep` is deferred.
fn asked(place: usize, keep: Option<Deferred>) -> R<bool> {
    let mut list = WAITING.lock();
    let closed = list.asking[place].take().is_some_and(|(_, closed)| closed);
    if let Some(d) = keep.filter(|_| !closed) {
        *list.deferred.iter_mut().find(|d| d.is_none()).ok_or(WSAENOBUFS)? = Some(d);
    }
    Ok(closed)
}

/// Close a connection the program does not want so that its peer sees a
/// reset: no lingering.
fn refuse(h: u64) {
    let mut linger = Linger { onoff: 1, linger: 0 };
    let at = narrow(ptr::addr_of(&mut linger));
    sock::setsockopt(narrow(h), SOL_SOCKET, SO_LINGER, at, size_of::<Linger>() as i32);
    // Nobody else has the handle, so the close cannot fail.
    let _ = check(gate(h, op::CLOSE, &[], 0, 0, 0));
}

/// Ask the condition function at `f` about the connection `h` from `peer`:
/// both addresses, no caller data, no quality of service and no room for
/// callee data, which TCP/IP does not carry (Learn). The group it may set is
/// not looked at: minwine has no socket groups.
fn ask(f: u64, data: u64, h: u64, peer: Option<Addr>) -> R<Verdict> {
    let text = |a: Option<Addr>| a.map_or(([0u8; proto::SOCKADDR_IN6_SIZE], 0), |a| proto::sockaddr_to(&a));
    let (mut caller, caller_len) = text(peer);
    let (mut callee, callee_len) = text(Some(sock::address(h, 0)?));
    let buffer =
        |b: &mut [u8], len: usize| WsaBuf { len: len as u32, buf: narrow(ptr::buf_addr_mut(b)), ..WsaBuf::default() };
    let mut caller_id = buffer(&mut caller, caller_len);
    let mut callee_id = buffer(&mut callee, callee_len);
    let mut callee_data = WsaBuf::default();
    let mut group = 0u32;
    let args = [
        ptr::addr_of(&mut caller_id),
        0,
        0,
        0,
        ptr::addr_of(&mut callee_id),
        ptr::addr_of(&mut callee_data),
        ptr::addr_of(&mut group),
        data,
    ];
    Ok(connect::verdict(ptr::condition(f, args)))
}

/// `SOCKET WSAAccept(SOCKET s, struct sockaddr *addr, LPINT addrlen,
/// LPCONDITIONPROC lpfnCondition, DWORD_PTR dwCallbackData)`: `accept` with
/// a condition function (Learn). The host has completed the connection by
/// then, as Learn says of current Windows: a refused peer sees a reset.
pub extern "system" fn WSAAccept(s: SPtr, addr: Ptr, addrlen: Ptr, condition: Ptr, data: Ptr) -> u64 {
    let r = accept(
        nt_types::wide_s(s),
        nt_types::wide(addr),
        nt_types::wide(addrlen),
        nt_types::wide(condition),
        nt_types::wide(data),
    );
    r.unwrap_or_else(|e| {
        fail(e);
        INVALID_SOCKET
    })
}

fn accept(s: u64, addr: u64, addrlen: u64, condition: u64, data: u64) -> R<u64> {
    started()?;
    if sock::info(s)?.kind != kind::STREAM {
        return Err(WSAEOPNOTSUPP);
    }
    sock::accept_room(s, addr, addrlen)?;
    let (h, peer) = sock::take_connection(s)?;
    let mut closed = false;
    if condition != 0 {
        let place = asking(s).inspect_err(|_| refuse(h))?;
        let verdict = ask(condition, data, h, peer).unwrap_or(Verdict::Reject);
        let e = match verdict {
            Verdict::Accept => 0,
            Verdict::Reject => WSAECONNREFUSED,
            Verdict::Defer => WSATRY_AGAIN,
            // Learn: a value that is not valid is WSAEINVAL. The connection
            // stays for the next call (inferred).
            Verdict::Invalid => WSAEINVAL,
        };
        let stays = matches!(verdict, Verdict::Defer | Verdict::Invalid);
        closed = asked(place, stays.then_some((s, h, peer))).inspect_err(|_| refuse(h))?;
        if verdict == Verdict::Reject || (stays && closed) {
            refuse(h);
        }
        if e != 0 {
            // Nothing is left to defer on (the code is inferred).
            return Err(if stays && closed { WSAENOTSOCK } else { e });
        }
    }
    if !closed {
        crate::asynch::accepted(s, h);
    }
    if addr != 0
        && let Some(a) = peer
    {
        sock::sockaddr_out(&a, addr, addrlen)?;
    }
    Ok(h)
}

/// The two address buffers and the time limit of the two connect calls.
struct Wanted {
    local: (u64, u64),
    remote: (u64, u64),
    /// Milliseconds.
    limit: Option<u32>,
}

impl Wanted {
    /// The arguments, checked for a socket of family `fam` before anything
    /// is connected: a buffer too small for it is `WSAEFAULT` (inferred).
    fn new(fam: u32, local: (u64, u64), remote: (u64, u64), timeout: u64) -> R<Wanted> {
        for (at, len) in [local, remote] {
            if at != 0 {
                sock::room_for(fam, len)?;
            }
        }
        let limit = match timeout {
            0 => None,
            t => Some(connect::millis(ptr::GuestPtr::<TimeVal>::new(t).read())?),
        };
        Ok(Wanted { local, remote, limit })
    }

    fn fill(&self, s: u64) -> R<()> {
        for ((at, len), which) in [(self.local, 0), (self.remote, 1)] {
            if at != 0 {
                sock::sockaddr_out(&sock::address(s, which)?, at, len)?;
            }
        }
        Ok(())
    }
}

/// Connect `s` to the first of `to` that takes it, one after the other. Both
/// callers block even on a non-blocking socket, the time limit is looked at
/// between two attempts, not in one, and the error is the last attempt's
/// (all Learn).
fn connect_any(s: u64, to: &[Addr], wanted: &Wanted) -> R<()> {
    let begin = im::GetTickCount64();
    let nonblocking = sock::info(s)?.flags & info_flags::NONBLOCKING != 0;
    if nonblocking {
        sock::ioctl(s, ns::ioctl::NONBLOCK, 0)?;
    }
    let mut r = Err(WSAEHOSTUNREACH);
    for a in to {
        r = check(gate(s, op::CONNECT, &a.encode(), 0, 0, 0));
        if r.is_ok() {
            break;
        }
        if wanted.limit.is_some_and(|ms| im::GetTickCount64().wrapping_sub(begin) >= u64::from(ms)) {
            r = Err(WSAETIMEDOUT);
            break;
        }
    }
    if nonblocking {
        let back = sock::ioctl(s, ns::ioctl::NONBLOCK, 1);
        if r.is_ok() {
            back?;
        }
    }
    r?;
    wanted.fill(s)
}

fn boolean(r: R<()>) -> i32 {
    r.map_or_else(
        |e| {
            fail(e);
            0
        },
        |()| 1,
    )
}

/// The family of the stream socket `s`; Learn: the calls work "only for
/// connection-oriented sockets", another is `WSAEINVAL` (inferred).
fn stream_family(s: u64) -> R<u32> {
    let i = sock::info(s)?;
    if i.kind == kind::STREAM { Ok(i.family) } else { Err(WSAEINVAL) }
}

/// `BOOL WSAConnectByList(SOCKET s, PSOCKET_ADDRESS_LIST SocketAddress,
/// LPDWORD LocalAddressLength, LPSOCKADDR LocalAddress, LPDWORD
/// RemoteAddressLength, LPSOCKADDR RemoteAddress, const struct timeval
/// *timeout, LPWSAOVERLAPPED Reserved)`. The host picks the source address of
/// each destination.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAConnectByList(
    s: SPtr,
    list: Ptr,
    local_len: Ptr,
    local: Ptr,
    remote_len: Ptr,
    remote: Ptr,
    timeout: Ptr,
    reserved: Ptr,
) -> i32 {
    let s = nt_types::wide_s(s);
    let list = nt_types::wide(list);
    boolean((|| {
        started()?;
        let fam = stream_family(s)?;
        if list == 0 || nt_types::wide(reserved) != 0 {
            return Err(WSAEINVAL);
        }
        let head = ptr::GuestPtr::<SocketAddressList>::new(list);
        let count = usize::try_from(field!(head, SocketAddressList.count).read()).map_err(|_| WSAEINVAL)?;
        if count == 0 {
            return Err(WSAEINVAL);
        }
        let wanted = Wanted::new(
            fam,
            (nt_types::wide(local), nt_types::wide(local_len)),
            (nt_types::wide(remote), nt_types::wide(remote_len)),
            nt_types::wide(timeout),
        )?;
        let mut to = addresses(count)?;
        let first = field!(head, SocketAddressList.first).cast::<SocketAddress>();
        for i in 0..count {
            let a = first.add(i).read();
            to.push(sock::sockaddr_in(nt_types::wide(a.sockaddr), a.length)?);
        }
        connect_any(s, &to, &wanted)
    })())
}

fn addresses(count: usize) -> R<Vec<Addr, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(count).map_err(|_| WSAENOBUFS)?;
    Ok(v)
}

/// The two names of a `WSAConnectByName` and where its other arguments are.
struct ByName {
    s: u64,
    names: R<(Bytes, Bytes)>,
    local: (u64, u64),
    remote: (u64, u64),
    timeout: u64,
    reserved: u64,
}

fn by_name(c: ByName) -> i32 {
    boolean((|| {
        started()?;
        let fam = stream_family(c.s)?;
        if c.reserved != 0 {
            return Err(WSAEINVAL);
        }
        let (node, service) = c.names?;
        let wanted = Wanted::new(fam, c.local, c.remote, c.timeout)?;
        let r = names::resolve(Some(&node), Some(&service), (0, family::UNSPEC, kind::STREAM, ns::proto::TCP))?;
        let mut to = addresses(r.count)?;
        to.extend((0..r.count).filter_map(|i| connect::reachable(fam, r.entry(i)?.3)));
        connect_any(c.s, &to, &wanted)
    })())
}

/// Both names of a `WSAConnectByName`: neither may be NULL (Learn).
fn both(node: u64, service: u64, read: fn(u64) -> R<Bytes>) -> R<(Bytes, Bytes)> {
    if node == 0 || service == 0 { Err(WSAEINVAL) } else { Ok((read(node)?, read(service)?)) }
}

/// `BOOL WSAConnectByNameW(SOCKET s, LPWSTR nodename, LPWSTR servicename,
/// LPDWORD LocalAddressLength, LPSOCKADDR LocalAddress, LPDWORD
/// RemoteAddressLength, LPSOCKADDR RemoteAddress, const struct timeval
/// *timeout, LPWSAOVERLAPPED Reserved)`: connect to the addresses of a name.
/// A name with none the socket can reach is `WSAEHOSTUNREACH`.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAConnectByNameW(
    s: SPtr,
    node: Ptr,
    service: Ptr,
    local_len: Ptr,
    local: Ptr,
    remote_len: Ptr,
    remote: Ptr,
    timeout: Ptr,
    reserved: Ptr,
) -> i32 {
    by_name(ByName {
        s: nt_types::wide_s(s),
        names: both(nt_types::wide(node), nt_types::wide(service), names::wide_string),
        local: (nt_types::wide(local), nt_types::wide(local_len)),
        remote: (nt_types::wide(remote), nt_types::wide(remote_len)),
        timeout: nt_types::wide(timeout),
        reserved: nt_types::wide(reserved),
    })
}

#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAConnectByNameA(
    s: SPtr,
    node: Ptr,
    service: Ptr,
    local_len: Ptr,
    local: Ptr,
    remote_len: Ptr,
    remote: Ptr,
    timeout: Ptr,
    reserved: Ptr,
) -> i32 {
    by_name(ByName {
        s: nt_types::wide_s(s),
        names: both(nt_types::wide(node), nt_types::wide(service), names::c_string),
        local: (nt_types::wide(local), nt_types::wide(local_len)),
        remote: (nt_types::wide(remote), nt_types::wide(remote_len)),
        timeout: nt_types::wide(timeout),
        reserved: nt_types::wide(reserved),
    })
}

/// `WSAJoinLeaf(s, name, namelen, lpCallerData, lpCalleeData, lpSQOS, lpGQOS,
/// dwFlags)`: `WSASocket` makes no multipoint sockets here (their flags are
/// `WSAEINVAL`), and Learn's answer for a socket made without them is
/// `WSAEINVAL`. Programs join a group with `IP_ADD_MEMBERSHIP` too.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSAJoinLeaf(
    s: SPtr,
    _name: Ptr,
    _namelen: i32,
    _caller: Ptr,
    _callee: Ptr,
    _sqos: Ptr,
    _gqos: Ptr,
    _flags: u32,
) -> u64 {
    fail(started().and_then(|()| sock::info(nt_types::wide_s(s))).err().unwrap_or(WSAEINVAL));
    INVALID_SOCKET
}
