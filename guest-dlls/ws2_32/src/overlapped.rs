//! `WSARecv`, `WSASend` and `WSAGetOverlappedResult` (D914), and with an
//! address `WSARecvFrom`, `WSASendTo` and `WSASendMsg` (D1325).
//!
//! The buffer arrays are read here (`winsock::overlapped`); the data moves
//! through the same `MinwineSocket` receive and send as `recv` and `send`.
//! A call without an overlapped structure is `recv` or `send` over the
//! array. An overlapped call first tries its operation without waiting
//! (`msg::DONTWAIT`): done, it completes at once (0, its `Internal` and
//! `InternalHigh` written, its event set or its completion routine queued
//! as an APC to the calling thread). Otherwise it answers
//! `WSA_IO_PENDING` and a worker thread of this DLL takes the operation:
//! it waits for the socket's readiness (`op::POLL`), tries again, and
//! completes it the same way. A socket closed under it ends it with
//! `STATUS_CANCELLED` (`WSA_OPERATION_ABORTED`).

use alloc::boxed::Box;
use alloc::vec::Vec;
use nt_types::{Ptr, SPtr};

use guest_common::field;
use guest_common::handles::Table;
use nt_types::abi::{Overlapped, WsaBuf, WsaMsg};
use nt_types::socket::{self as ns, Addr, MAX_TRANSFER, kind, msg, op, ready};
use winsock::overlapped::{self as ov, STATUS_PENDING};

use crate::error::*;
use crate::handle::Handle;
use crate::imports::{self as im, ProcessHeap};
use crate::ptr::GuestPtr;
use crate::{check, gate, ptr, started};

const INFINITE: u32 = u32::MAX;

/// One `WSARecv` or `WSASend`.
struct Op {
    s: u64,
    recv: bool,
    /// Neutral [`msg`] flags.
    flags: u32,
    datagram: bool,
    /// The `WSABUF`s as (length, address), copied at the call (Learn: the
    /// array may be on the caller's stack).
    bufs: Vec<(u32, u64), ProcessHeap>,
    /// A receive's staging bytes; a send's bytes, gathered at the call.
    data: Vec<u8, ProcessHeap>,
    /// The bytes moved so far.
    done: usize,
    overlapped: u64,
    routine: u64,
    /// The calling thread, for the completion routine's APC (0: none).
    thread: u64,
    /// The completion routine's `dwError`.
    error: u32,
    /// A send's destination.
    to: Option<Addr>,
    /// Where a receive's sender goes.
    from: Option<crate::address::Room>,
    /// The sender the host gave, as an [`Addr`]'s bytes.
    sender: [u8; Addr::SIZE],
}

impl Drop for Op {
    fn drop(&mut self) {
        if self.thread != 0 {
            im::NtClose(Handle::from_wide(self.thread));
        }
    }
}

type Owned = Box<Op, ProcessHeap>;

/// The operations between their call and their worker, or their completion
/// and its APC.
static OPS: Table<Owned, 1024> = Table::new();

/// The `WSABUF` array at `at`.
fn buffers(at: u64, count: u32) -> R<Vec<(u32, u64), ProcessHeap>> {
    if count == 0 {
        return Err(WSAEINVAL);
    }
    if at == 0 {
        return Err(WSAEFAULT);
    }
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(count as usize).map_err(|_| WSAENOBUFS)?;
    for b in ptr::GuestSlice::new(ptr::GuestPtr::<WsaBuf>::new(at), count as usize).iter() {
        v.push((b.len, nt_types::wide(b.buf)));
    }
    if v.iter().any(|&(len, b)| b == 0 && len != 0) {
        return Err(WSAEFAULT);
    }
    Ok(v)
}

fn zeroed(n: usize) -> R<Vec<u8, ProcessHeap>> {
    let mut v = Vec::new_in(ProcessHeap::new());
    v.try_reserve_exact(n).map_err(|_| WSAENOBUFS)?;
    v.resize(n, 0);
    Ok(v)
}

/// A step of an operation.
enum Step {
    /// Ended: `Ok`, or its Winsock error (`WSAEMSGSIZE` with the bytes it
    /// did move).
    Done(R<()>),
    /// It would wait.
    Wait,
}

/// The socket's readiness for `interest`: `timeout_us` 0 looks, -1 waits.
fn readiness(s: u64, interest: u32, timeout_us: i64) -> R<u32> {
    let mut input = [0u8; ns::PollHeader::SIZE + ns::PollEntry::SIZE];
    input[..ns::PollHeader::SIZE].copy_from_slice(&ns::PollHeader { timeout_us, count: 1 }.encode());
    input[ns::PollHeader::SIZE..].copy_from_slice(&ns::PollEntry { handle: s, events: interest }.encode());
    let mut out = [0u8; 4];
    check(gate(0, op::POLL, &input, ptr::buf_addr_mut(&mut out), 4, 0))?;
    Ok(u32::from_le_bytes(out))
}

fn interest(o: &Op) -> u32 {
    if !o.recv {
        ready::WRITE
    } else if o.flags & msg::OOB != 0 {
        ready::OOB
    } else {
        ready::READ
    }
}

/// Try the operation: waiting in the host as a blocking socket does
/// (`dontwait` false, the non-overlapped call), or never (`dontwait`).
fn attempt(o: &mut Op, dontwait: bool) -> Step {
    let extra = if dontwait { msg::DONTWAIT } else { 0 };
    if o.recv {
        let len = o.data.len();
        // A zero-length stream receive completes when data can be read
        // (inferred from Learn's zero-byte receive idiom); the host's own
        // zero-length receive answers at once.
        let zero_wait = dontwait && len == 0 && !o.datagram;
        let waitall = dontwait && o.flags & msg::WAITALL != 0 && !o.datagram && o.flags & msg::PEEK == 0;
        loop {
            let want = len - o.done;
            let addr_out = if o.from.is_none() { 0 } else { ptr::buf_addr_mut(&mut o.sender) };
            let hdr = ns::RecvHeader { flags: o.flags | extra, len: want as u32, addr_out };
            let mut got = 0u32;
            let out = if want == 0 { 0 } else { ptr::buf_addr_mut(&mut o.data[o.done..]) };
            let r = check(gate(o.s, op::RECV, &hdr.encode(), out, want as u32, ptr::addr_of(&mut got)));
            match r {
                Ok(()) => {
                    o.done += got as usize;
                    if zero_wait {
                        return match readiness(o.s, interest(o), 0) {
                            Ok(bits) if bits & (ready::CLOSED | ready::NVAL) != 0 => Step::Done(Err(WSAENOTSOCK)),
                            Ok(0) => Step::Wait,
                            Ok(_) => Step::Done(Ok(())),
                            Err(e) => Step::Done(Err(e)),
                        };
                    }
                    if !(waitall && got != 0 && o.done < len) {
                        return Step::Done(Ok(()));
                    }
                }
                Err(WSAEWOULDBLOCK) if dontwait => return Step::Wait,
                Err(WSAEMSGSIZE) => {
                    o.done += got as usize;
                    return Step::Done(Err(WSAEMSGSIZE));
                }
                Err(e) => return Step::Done(Err(e)),
            }
        }
    }
    let header = ns::SendHeader { flags: o.flags | extra, to: o.to }.encode();
    let chunk = MAX_TRANSFER as usize - header.len();
    let total = o.data.len();
    let mut v: Vec<u8, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    if v.try_reserve_exact(header.len() + total.saturating_sub(o.done).min(chunk)).is_err() {
        return Step::Done(Err(WSAENOBUFS));
    }
    loop {
        let n = (total - o.done).min(chunk);
        v.clear();
        v.extend_from_slice(&header);
        v.extend_from_slice(&o.data[o.done..o.done + n]);
        let mut got = 0u32;
        match check(gate(o.s, op::SEND, &v, 0, 0, ptr::addr_of(&mut got))) {
            Ok(()) => {
                o.done += got as usize;
                // A non-blocking socket's non-overlapped send may take part
                // of the data (Learn), as `send`'s does (D749 item 3).
                if o.done >= total || o.datagram || (!dontwait && got as usize != n) {
                    return Step::Done(Ok(()));
                }
            }
            Err(WSAEWOULDBLOCK) if dontwait => return Step::Wait,
            Err(_) if !dontwait && o.done > 0 => return Step::Done(Ok(())),
            Err(e) => return Step::Done(Err(e)),
        }
    }
}

/// A receive's bytes spread over its buffers, and its sender. The room for
/// the sender was checked at the call.
fn scatter(o: &Op) {
    if !o.recv {
        return;
    }
    if let Some(room) = o.from
        && let Some(a) = Addr::decode(&o.sender)
    {
        room.write(&a);
    }
    let mut lens: Vec<u32, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    if lens.try_reserve_exact(o.bufs.len()).is_err() {
        return;
    }
    lens.extend(o.bufs.iter().map(|&(len, _)| len));
    for (i, at, n) in ov::pieces(&lens, o.done) {
        ptr::write_out(o.bufs[i].1, &o.data[at..at + n]);
    }
}

/// The operation ended (`Err(None)`: its socket closed under it): its
/// `WSAOVERLAPPED` written, `InternalHigh` before `Internal` (D263), then
/// its completion routine queued to the calling thread, or else its event
/// set.
fn complete(mut o: Owned, r: Result<(), Option<WsaError>>) {
    scatter(&o);
    let ovp = GuestPtr::<Overlapped>::new(o.overlapped);
    field!(ovp, Overlapped.internal_high).write(nt_types::narrow(o.done as u64));
    ptr::store_ptr_release(
        field!(ovp, Overlapped.internal).addr(),
        u64::from(ov::completion_status(r.map_err(|e| e.map(WsaError::code)))),
    );
    if o.routine == 0 {
        let event = nt_types::wide_s(field!(ovp, Overlapped.event).read()) & !1;
        if event != 0 {
            im::NtSetEvent(Handle::from_wide(event), GuestPtr::null());
        }
        return;
    }
    o.error = match r {
        Ok(()) => 0,
        Err(None) => ov::WSA_OPERATION_ABORTED,
        Err(Some(e)) => e.code(),
    };
    let thread = o.thread;
    if let Ok(h) = OPS.insert(o)
        && im::QueueUserAPC(ptr::fn_addr(routine_apc as *const ()), Handle::from_wide(thread), h) == 0
    {
        // The thread is gone: nobody to call.
        drop(OPS.remove(h));
    }
}

/// The completion routine's APC on the calling thread: `void
/// CompletionRoutine(DWORD dwError, DWORD cbTransferred, LPWSAOVERLAPPED
/// lpOverlapped, DWORD dwFlags)`.
extern "system" fn routine_apc(h: Ptr) {
    let h = nt_types::wide(h);
    let Some(o) = OPS.remove(h) else { return };
    let (routine, error, n, ovp) = (o.routine, o.error, o.done as u64, o.overlapped);
    drop(o);
    ptr::call4(routine, u64::from(error), n, ovp, 0);
}

/// The worker thread of a pending operation.
extern "system" fn worker(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let Some(mut o) = OPS.remove(h) else { return 0 };
    loop {
        if let Step::Done(r) = attempt(&mut o, true) {
            complete(o, r.map_err(Some));
            return 0;
        }
        match readiness(o.s, interest(&o), -1) {
            Ok(bits) if bits & (ready::CLOSED | ready::NVAL) != 0 => {
                complete(o, Err(None));
                return 0;
            }
            Ok(_) => {}
            Err(e) => {
                complete(o, Err(Some(e)));
                return 0;
            }
        }
    }
}

/// The common part: the operation `o`, overlapped (`ovl`) or not. `count`
/// gets the bytes moved and `flags_out` 0 (no `MSG_PARTIAL`: TCP and UDP
/// are not message-oriented) when it ends in the call.
fn run(mut o: Op, count: u64, flags_out: u64) -> R<i32> {
    let finish = |o: &Op, r: R<()>| {
        if count != 0 {
            ptr::write_u32(count, o.done as u32);
        }
        if flags_out != 0 {
            ptr::write_u32(flags_out, 0);
        }
        r
    };
    if o.overlapped == 0 {
        let r = match attempt(&mut o, false) {
            Step::Done(r) => r,
            Step::Wait => Err(WSAEWOULDBLOCK),
        };
        if r.is_err() && r != Err(WSAEMSGSIZE) {
            return r.map(|()| 0);
        }
        scatter(&o);
        return finish(&o, r).map(|()| 0);
    }
    let ovp = GuestPtr::<Overlapped>::new(o.overlapped);
    if o.routine != 0 {
        let t = crate::kernel::duplicate(crate::kernel::CURRENT_THREAD).map_err(WsaError::of)?;
        o.thread = t.into_handle().wide();
    } else {
        // The event starts unsignaled, as an overlapped file call's does
        // (inferred for a socket).
        let event = nt_types::wide_s(field!(ovp, Overlapped.event).read()) & !1;
        if event != 0 {
            im::NtResetEvent(Handle::from_wide(event), GuestPtr::null());
        }
    }
    let mut o = Box::new_in(o, ProcessHeap::new());
    match attempt(&mut o, true) {
        Step::Done(r) => {
            // A datagram cut short completes too, with its error (inferred);
            // any other error ends the call with no completion (Learn).
            if r.is_err() && r != Err(WSAEMSGSIZE) {
                return r.map(|()| 0);
            }
            let r = finish(&o, r);
            complete(o, r.map_err(Some));
            r.map(|()| 0)
        }
        Step::Wait => {
            field!(ovp, Overlapped.internal_high).write(0);
            ptr::store_ptr_release(field!(ovp, Overlapped.internal).addr(), u64::from(STATUS_PENDING));
            let h = OPS.insert(o).map_err(|_| WSAENOBUFS)?;
            crate::kernel::pin();
            if crate::kernel::thread(worker, h).is_none() {
                drop(OPS.remove(h));
                return Err(WSAENOBUFS);
            }
            Err(WSA_IO_PENDING)
        }
    }
}

/// An operation on `s` over the `WSABUF`s at `bufs`.
fn new_op(s: u64, recv: bool, flags: u32, bufs: u64, n: u32, ovl: u64, routine: u64) -> R<Op> {
    let info = crate::sock::info(crate::handle::Socket::from_wide(s))?;
    let list = buffers(bufs, n)?;
    let total = ov::total(list.iter().map(|&(len, _)| len), n)?;
    let data = if recv {
        zeroed(total.min(u64::from(MAX_TRANSFER)) as usize)?
    } else {
        let mut d = zeroed(usize::try_from(total).map_err(|_| WSAENOBUFS)?)?;
        let mut at = 0usize;
        for &(len, b) in list.iter() {
            ptr::read_in(b, &mut d[at..at + len as usize]);
            at += len as usize;
        }
        d
    };
    Ok(Op {
        s,
        recv,
        flags,
        datagram: info.kind == kind::DGRAM,
        bufs: list,
        data,
        done: 0,
        overlapped: ovl,
        // Learn: without an overlapped structure the routine is ignored.
        routine: if ovl != 0 { routine } else { 0 },
        thread: 0,
        error: 0,
        to: None,
        from: None,
        sender: [0; Addr::SIZE],
    })
}

/// `int WSARecv(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesRecvd, LPDWORD lpFlags, LPWSAOVERLAPPED lpOverlapped,
/// LPWSAOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`.
pub extern "system" fn WSARecv(s: SPtr, bufs: Ptr, n: u32, recvd: Ptr, flags: Ptr, ovl: Ptr, routine: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let bufs = nt_types::wide(bufs);
    let recvd = nt_types::wide(recvd);
    let flags = nt_types::wide(flags);
    let ovl = nt_types::wide(ovl);
    let routine = nt_types::wide(routine);
    int(started().and_then(|()| {
        // lpNumberOfBytesRecvd may be NULL only for an overlapped call
        // (Learn); lpFlags never (inferred).
        if flags == 0 || (ovl == 0 && recvd == 0) {
            return Err(WSAEFAULT);
        }
        let f = ov::recv_flags(ptr::read_u32(flags) as i32)?;
        run(new_op(s, true, f, bufs, n, ovl, routine)?, recvd, flags)
    }))
}

/// `int WSASend(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesSent, DWORD dwFlags, LPWSAOVERLAPPED lpOverlapped,
/// LPWSAOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`.
pub extern "system" fn WSASend(s: SPtr, bufs: Ptr, n: u32, sent: Ptr, flags: u32, ovl: Ptr, routine: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let bufs = nt_types::wide(bufs);
    let sent = nt_types::wide(sent);
    let ovl = nt_types::wide(ovl);
    let routine = nt_types::wide(routine);
    int(started().and_then(|()| {
        if ovl == 0 && sent == 0 {
            return Err(WSAEFAULT);
        }
        let f = ov::send_flags(flags as i32)?;
        run(new_op(s, false, f, bufs, n, ovl, routine)?, sent, 0)
    }))
}

/// `int WSARecvFrom(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesRecvd, LPDWORD lpFlags, struct sockaddr *lpFrom, LPINT
/// lpFromlen, LPWSAOVERLAPPED lpOverlapped, LPWSAOVERLAPPED_COMPLETION_ROUTINE
/// lpCompletionRoutine)`: `WSARecv` with the sender, written when the
/// receive completes and not for a stream socket (Learn).
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSARecvFrom(
    s: SPtr,
    bufs: Ptr,
    n: u32,
    recvd: Ptr,
    flags: Ptr,
    from: Ptr,
    fromlen: Ptr,
    ovl: Ptr,
    routine: Ptr,
) -> i32 {
    let s = nt_types::wide_s(s);
    let (recvd, flags, ovl) = (nt_types::wide(recvd), nt_types::wide(flags), nt_types::wide(ovl));
    let (from, fromlen) = (nt_types::wide(from), nt_types::wide(fromlen));
    int(started().and_then(|()| {
        if flags == 0 || (ovl == 0 && recvd == 0) {
            return Err(WSAEFAULT);
        }
        let f = ov::recv_flags(ptr::read_u32(flags) as i32)?;
        let mut o = new_op(s, true, f, nt_types::wide(bufs), n, ovl, nt_types::wide(routine))?;
        if from != 0 && o.datagram {
            o.from = crate::sock::sender_room(
                crate::handle::Socket::from_wide(s),
                GuestPtr::new(from),
                GuestPtr::new(fromlen),
            )?;
        }
        run(o, recvd, flags)
    }))
}

/// `WSASendTo`'s and `WSASendMsg`'s work: a stream socket ignores the
/// destination (Learn, `WSASendTo`).
#[allow(clippy::too_many_arguments)]
fn send_to(s: u64, bufs: u64, n: u32, sent: u64, f: u32, to: (u64, i32), ovl: u64, routine: u64) -> R<i32> {
    if ovl == 0 && sent == 0 {
        return Err(WSAEFAULT);
    }
    let mut o = new_op(s, false, f, bufs, n, ovl, routine)?;
    if to.0 != 0 && o.datagram {
        o.to = Some(crate::address::read(GuestPtr::new(to.0), to.1)?);
    }
    run(o, sent, 0)
}

/// `int WSASendTo(SOCKET s, LPWSABUF lpBuffers, DWORD dwBufferCount, LPDWORD
/// lpNumberOfBytesSent, DWORD dwFlags, const struct sockaddr *lpTo, int
/// iTolen, LPWSAOVERLAPPED lpOverlapped, LPWSAOVERLAPPED_COMPLETION_ROUTINE
/// lpCompletionRoutine)`.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn WSASendTo(
    s: SPtr,
    bufs: Ptr,
    n: u32,
    sent: Ptr,
    flags: u32,
    to: Ptr,
    tolen: i32,
    ovl: Ptr,
    routine: Ptr,
) -> i32 {
    let (s, bufs, sent) = (nt_types::wide_s(s), nt_types::wide(bufs), nt_types::wide(sent));
    let (to, ovl, routine) = (nt_types::wide(to), nt_types::wide(ovl), nt_types::wide(routine));
    int(started().and_then(|()| {
        let f = ov::send_flags(flags as i32)?;
        send_to(s, bufs, n, sent, f, (to, tolen), ovl, routine)
    }))
}

/// `int WSASendMsg(SOCKET Handle, LPWSAMSG lpMsg, DWORD dwFlags, LPDWORD
/// lpNumberOfBytesSent, LPWSAOVERLAPPED lpOverlapped,
/// LPWSAOVERLAPPED_COMPLETION_ROUTINE lpCompletionRoutine)`: `WSASendTo` with
/// the arguments in a `WSAMSG`. Control data (a source address, ...) cannot
/// be passed on: `WSAEOPNOTSUPP` (inferred) rather than a send without it.
/// The structure's own flags are not looked at: only `dwFlags` is documented
/// for a send.
pub extern "system" fn WSASendMsg(s: SPtr, message: Ptr, flags: u32, sent: Ptr, ovl: Ptr, routine: Ptr) -> i32 {
    let (s, message, sent) = (nt_types::wide_s(s), nt_types::wide(message), nt_types::wide(sent));
    let (ovl, routine) = (nt_types::wide(ovl), nt_types::wide(routine));
    int(started().and_then(|()| {
        if message == 0 {
            return Err(WSAEFAULT);
        }
        let m = GuestPtr::<WsaMsg>::new(message).read();
        if (m.name == 0 && m.namelen != 0) || (m.control.buf == 0 && m.control.len != 0) {
            return Err(WSAEFAULT);
        }
        let f = ov::message_flags(flags as i32)?;
        crate::sock::info(crate::handle::Socket::from_wide(s))?;
        if m.control.len != 0 {
            return Err(WSAEOPNOTSUPP);
        }
        let to = (nt_types::wide(m.name), m.namelen);
        send_to(s, nt_types::wide(m.buffers), m.buffer_count, sent, f, to, ovl, routine)
    }))
}

/// `BOOL WSAGetOverlappedResult(SOCKET s, LPWSAOVERLAPPED lpOverlapped,
/// LPDWORD lpcbTransfer, BOOL fWait, LPDWORD lpdwFlags)`: the result an
/// overlapped `WSARecv` or `WSASend` left. `fWait` waits on the
/// structure's event, which Learn requires for it; without one it is
/// `WSA_INVALID_PARAMETER` (inferred).
pub extern "system" fn WSAGetOverlappedResult(s: SPtr, ovl: Ptr, cb: Ptr, wait: u32, flags: Ptr) -> i32 {
    let s = nt_types::wide_s(s);
    let ovl = nt_types::wide(ovl);
    let cb = nt_types::wide(cb);
    let flags = nt_types::wide(flags);
    let r = started().and_then(|()| {
        if ovl == 0 || cb == 0 || flags == 0 {
            return Err(WSAEFAULT);
        }
        crate::sock::info(crate::handle::Socket::from_wide(s))?;
        let o = GuestPtr::<Overlapped>::new(ovl);
        let status = || ptr::load_ptr(field!(o, Overlapped.internal).addr()) as u32;
        let mut st = status();
        if st == STATUS_PENDING {
            if wait == 0 {
                return Err(WSA_IO_INCOMPLETE);
            }
            let event = nt_types::wide_s(field!(o, Overlapped.event).read()) & !1;
            if event == 0 {
                return Err(WSA_INVALID_PARAMETER);
            }
            im::WaitForSingleObject(Handle::from_wide(event), INFINITE);
            st = status();
            if st == STATUS_PENDING {
                return Err(WSA_IO_INCOMPLETE);
            }
        }
        ptr::write_u32(cb, field!(o, Overlapped.internal_high).read() as u32);
        ptr::write_u32(flags, 0);
        match ov::completion_error(st) {
            0 => Ok(()),
            e => Err(e.into()),
        }
    });
    match r {
        Ok(()) => 1,
        Err(e) => {
            crate::fail(e);
            0
        }
    }
}
