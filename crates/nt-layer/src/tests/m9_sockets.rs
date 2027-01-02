//! M9 Task 46 (D749): Winsock sockets through `MinwineSocket`, on
//! loopback only, with a host socket as the peer where one is needed.
//! Calls go through the real decoder over mock memory. Without an
//! executor, waits poll on a timer (D749 item 3); the reactor's polls are
//! covered by the guest conformance case.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nt_types::abi::Plain;
use nt_types::socket::{self as ns, Addr, family, kind, op, opt, proto, ready};
use nt_types::sync::event;

use super::*;

const IN: u64 = BUF;
const OUTB: u64 = BUF + 0x8000;
const RET: u64 = OUT + 8;

fn wsa(e: u32) -> NtStatus {
    ns::wsa_status(e)
}

/// `v`'s record bytes.
fn bytes<T: Plain>(v: T) -> Vec<u8> {
    let mut b = vec![0; T::SIZE];
    v.write_to(&mut b);
    b
}

/// One `MinwineSocket` call: the status, the output bytes up to the return
/// length (or `out_len` when the call sets none) and the return length.
fn call(t: &mut T, h: Handle, operation: u32, input: &[u8], out_len: u32) -> (NtStatus, Vec<u8>) {
    t.m.write(IN, input).unwrap();
    t.m.write(OUTB, &vec![0xEE; out_len as usize]).unwrap();
    t.m.write_u32(RET, u32::MAX).unwrap();
    let a = [h.0, u64::from(operation), IN, input.len() as u64, OUTB, u64::from(out_len), RET];
    let s = t.call(RawCall::new(Sysno::MinwineSocket, &a));
    let ret = t.m.read_u32(RET).unwrap();
    let n = if ret == u32::MAX { out_len } else { ret.min(out_len) };
    let mut out = vec![0u8; n as usize];
    t.m.read(OUTB, &mut out).unwrap();
    (s, out)
}

fn create(t: &mut T, fam: u32, k: u32, protocol: u32) -> Handle {
    let c = ns::Create { family: fam, kind: k, protocol, flags: ns::create_flags::INHERIT };
    let (s, out) = call(t, Handle(0), op::CREATE, &c.encode(), 8);
    assert_eq!(s, NtStatus::SUCCESS);
    Handle(u64::from_le_bytes(out[..8].try_into().unwrap()))
}

fn name(t: &mut T, h: Handle, which: u32) -> Addr {
    let (s, out) = call(t, h, op::NAME, &which.to_le_bytes(), Addr::SIZE as u32);
    assert_eq!(s, NtStatus::SUCCESS);
    Addr::decode(&out).unwrap()
}

/// A listening TCP socket on 127.0.0.1 and its port.
fn listener(t: &mut T) -> (Handle, u16) {
    let l = create(t, family::V4, kind::STREAM, proto::TCP);
    assert_eq!(call(t, l, op::BIND, &Addr::v4([127, 0, 0, 1], 0).encode(), 0).0, NtStatus::SUCCESS);
    assert_eq!(call(t, l, op::LISTEN, &5u32.to_le_bytes(), 0).0, NtStatus::SUCCESS);
    let port = name(t, l, 0).port;
    (l, port)
}

fn send(t: &mut T, h: Handle, data: &[u8]) -> (NtStatus, u32) {
    let mut input = ns::SendHeader { flags: 0, to: None }.encode().to_vec();
    input.extend_from_slice(data);
    let s = call(t, h, op::SEND, &input, 0).0;
    (s, t.m.read_u32(RET).unwrap())
}

fn recv(t: &mut T, h: Handle, len: u32) -> (NtStatus, Vec<u8>) {
    call(t, h, op::RECV, &ns::RecvHeader { flags: 0, len, addr_out: 0 }.encode(), len)
}

fn ioctl(t: &mut T, h: Handle, cmd: u32, arg: u32) -> (NtStatus, u32) {
    let input = bytes(ns::IoctlRequest { command: cmd, argument: arg });
    let (s, out) = call(t, h, op::IOCTL, &input, 4);
    (s, u32::from_le_bytes(out[..4].try_into().unwrap()))
}

fn get_int(t: &mut T, h: Handle, o: u32) -> (NtStatus, u32) {
    let (s, out) = call(t, h, op::GET_OPTION, &o.to_le_bytes(), 4);
    (s, u32::from_le_bytes(out[..4].try_into().unwrap()))
}

fn poll(t: &mut T, entries: &[(Handle, u32)], timeout_us: i64) -> (NtStatus, Vec<u32>) {
    let mut input = ns::PollHeader { timeout_us, count: entries.len() as u32 }.encode().to_vec();
    for (h, e) in entries {
        input.extend_from_slice(&ns::PollEntry { handle: h.0, events: *e }.encode());
    }
    let (s, out) = call(t, Handle(0), op::POLL, &input, 4 * entries.len() as u32);
    (s, out.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect())
}

#[test]
fn tcp_echo_with_a_host_peer() {
    let mut t = T::new("sock-echo");
    let (l, port) = listener(&mut t);
    let peer = std::thread::spawn(move || {
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(b"ping").unwrap();
        let mut b = [0u8; 4];
        c.read_exact(&mut b).unwrap();
        b
    });
    // A blocking accept waits for the peer.
    let (s, out) = call(&mut t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    assert_eq!(s, NtStatus::SUCCESS);
    let a = Handle(u64::from_le_bytes(out[..8].try_into().unwrap()));
    assert_eq!(Addr::decode(&out[8..]).unwrap().v4_ip(), [127, 0, 0, 1]);
    assert_eq!(name(&mut t, a, 1).v4_ip(), [127, 0, 0, 1]);
    let (s, data) = recv(&mut t, a, 4);
    assert_eq!((s, data.as_slice()), (NtStatus::SUCCESS, b"ping".as_slice()));
    assert_eq!(send(&mut t, a, b"pong"), (NtStatus::SUCCESS, 4));
    assert_eq!(&peer.join().unwrap(), b"pong");
    // The peer closed: a recv gives 0 bytes.
    assert_eq!(recv(&mut t, a, 4), (NtStatus::SUCCESS, Vec::new()));
    // A listening socket's FIONREAD is 0, SO_ACCEPTCONN is TRUE.
    assert_eq!(ioctl(&mut t, l, ns::ioctl::NREAD, 0), (NtStatus::SUCCESS, 0));
    assert_eq!(get_int(&mut t, l, opt::ACCEPTCONN), (NtStatus::SUCCESS, 1));
    assert_eq!(get_int(&mut t, a, opt::TYPE), (NtStatus::SUCCESS, kind::STREAM));
    assert_eq!(call(&mut t, a, op::CLOSE, &[], 0).0, NtStatus::SUCCESS);
    // The handle is gone: not a socket any more.
    assert_eq!(call(&mut t, a, op::CLOSE, &[], 0).0, NtStatus::INVALID_HANDLE);
}

/// D1203: `shutdown(SD_SEND)` ends the sending side only, and a send after
/// it is `WSAESHUTDOWN` (Learn), not a reset.
#[test]
fn a_send_after_shutdown_is_wsaeshutdown() {
    let mut t = T::new("sock-shutdown");
    let (l, port) = listener(&mut t);
    let mut peer = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (s, out) = call(&mut t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    assert_eq!(s, NtStatus::SUCCESS);
    let a = Handle(u64::from_le_bytes(out[..8].try_into().unwrap()));
    assert_eq!(call(&mut t, a, op::SHUTDOWN, &ns::SHUT_RECV.to_le_bytes(), 0).0, NtStatus::SUCCESS);
    assert_eq!(send(&mut t, a, b"last"), (NtStatus::SUCCESS, 4), "only receiving is shut");
    assert_eq!(call(&mut t, a, op::SHUTDOWN, &ns::SHUT_SEND.to_le_bytes(), 0).0, NtStatus::SUCCESS);
    let mut b = Vec::new();
    peer.read_to_end(&mut b).unwrap();
    assert_eq!(b, b"last");
    assert_eq!(send(&mut t, a, b"x").0, wsa(10058));
    // Not connected: nothing to shut down.
    let c = create(&mut t, family::V4, kind::STREAM, proto::TCP);
    assert_eq!(call(&mut t, c, op::SHUTDOWN, &ns::SHUT_SEND.to_le_bytes(), 0).0, wsa(10057));
}

#[test]
fn nonblocking_connect_refused_shows_in_exceptfds() {
    let mut t = T::new("sock-refused");
    // A port nobody listens on refuses.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let c = create(&mut t, family::V4, kind::STREAM, proto::TCP);
    assert_eq!(ioctl(&mut t, c, ns::ioctl::NONBLOCK, 1).0, NtStatus::SUCCESS);
    let s = call(&mut t, c, op::CONNECT, &Addr::v4([127, 0, 0, 1], port).encode(), 0).0;
    if s == wsa(10035) {
        let (s, r) = poll(&mut t, &[(c, ready::WRITE)], 5_000_000);
        assert_eq!(s, NtStatus::SUCCESS);
        assert_ne!(r[0] & ready::CONNECT_FAILED, 0, "{:#x}", r[0]);
        assert_eq!(r[0] & ready::WRITE, 0);
        assert_eq!(get_int(&mut t, c, opt::ERROR), (NtStatus::SUCCESS, 10061));
        assert_eq!(get_int(&mut t, c, opt::ERROR), (NtStatus::SUCCESS, 0), "SO_ERROR clears");
    } else {
        assert_eq!(s, wsa(10061));
    }
}

#[test]
fn blocking_connect_refused_and_wrong_family() {
    let mut t = T::new("sock-refused-blocking");
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let c = create(&mut t, family::V4, kind::STREAM, proto::TCP);
    assert_eq!(call(&mut t, c, op::CONNECT, &Addr::v4([127, 0, 0, 1], port).encode(), 0).0, wsa(10061));
    let v6 = Addr::v6([0; 16], 1, 0, 0);
    assert_eq!(call(&mut t, c, op::CONNECT, &v6.encode(), 0).0, wsa(10047));
    // Not connected: recv is WSAENOTCONN, getsockname of an unbound socket
    // WSAEINVAL.
    assert_eq!(recv(&mut t, c, 4).0, wsa(10057));
    let u = create(&mut t, family::V4, kind::STREAM, proto::TCP);
    assert_eq!(call(&mut t, u, op::NAME, &0u32.to_le_bytes(), Addr::SIZE as u32).0, wsa(10022));
}

#[test]
fn a_refused_socket_connects_elsewhere() {
    let mut t = T::new("sock-refused-again");
    let (_l, port) = listener(&mut t);
    let refusing = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let c = create(&mut t, family::V4, kind::STREAM, proto::TCP);
    let mut connect = |port| call(&mut t, c, op::CONNECT, &Addr::v4([127, 0, 0, 1], port).encode(), 0).0;
    assert_eq!(connect(refusing), wsa(10061));
    assert_eq!(connect(refusing), wsa(10061));
    assert_eq!(connect(port), NtStatus::SUCCESS);
    assert_eq!(name(&mut t, c, 1).port, port);
}

/// A non-blocking socket sees each refusal, does not wait in any connect, and
/// connects at last.
#[test]
fn a_nonblocking_socket_is_refused_twice_and_connects() {
    let mut t = T::new("sock-refused-nonblocking");
    let (_l, port) = listener(&mut t);
    let refusing = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let c = create(&mut t, family::V4, kind::STREAM, proto::TCP);
    assert_eq!(ioctl(&mut t, c, ns::ioctl::NONBLOCK, 1).0, NtStatus::SUCCESS);
    let to = |port| Addr::v4([127, 0, 0, 1], port).encode();
    for _ in 0..2 {
        let s = call(&mut t, c, op::CONNECT, &to(refusing), 0).0;
        // The host may know the refusal before the call returns.
        if s == wsa(10035) {
            let (_, r) = poll(&mut t, &[(c, ready::WRITE)], 5_000_000);
            assert_ne!(r[0] & ready::CONNECT_FAILED, 0, "{:#x}", r[0]);
            assert_eq!(get_int(&mut t, c, opt::ERROR), (NtStatus::SUCCESS, 10061));
        } else {
            assert_eq!(s, wsa(10061));
        }
    }
    let s = call(&mut t, c, op::CONNECT, &to(port), 0).0;
    assert!(s == wsa(10035) || s == NtStatus::SUCCESS, "{s:?}");
    assert_eq!(poll(&mut t, &[(c, ready::WRITE)], 5_000_000).1, vec![ready::WRITE]);
    assert_eq!(name(&mut t, c, 1).port, port);
}

#[test]
fn udp_send_recvfrom_and_poll() {
    let mut t = T::new("sock-udp");
    let a = create(&mut t, family::V4, kind::DGRAM, proto::UDP);
    assert_eq!(call(&mut t, a, op::BIND, &Addr::v4([127, 0, 0, 1], 0).encode(), 0).0, NtStatus::SUCCESS);
    let at = name(&mut t, a, 0);
    // Nothing yet: a poll with a timeout times out with no entry ready.
    let start = Instant::now();
    assert_eq!(poll(&mut t, &[(a, ready::READ)], 50_000), (NtStatus::SUCCESS, vec![0]));
    assert!(start.elapsed() >= Duration::from_millis(45));
    // A handle that is not a socket is NVAL at once.
    assert_eq!(
        poll(&mut t, &[(a, ready::READ), (Handle(0x7770), ready::READ)], -1),
        (NtStatus::SUCCESS, vec![0, ready::NVAL])
    );
    let b = create(&mut t, family::V4, kind::DGRAM, proto::UDP);
    let mut input = ns::SendHeader { flags: 0, to: Some(at) }.encode().to_vec();
    input.extend_from_slice(b"0123456789");
    assert_eq!(call(&mut t, b, op::SEND, &input, 0).0, NtStatus::SUCCESS);
    assert_eq!(
        poll(&mut t, &[(a, ready::READ | ready::WRITE)], -1),
        (NtStatus::SUCCESS, vec![ready::READ | ready::WRITE])
    );
    assert_eq!(ioctl(&mut t, a, ns::ioctl::NREAD, 0), (NtStatus::SUCCESS, 10));
    // recvfrom into 4 bytes: the buffer filled, WSAEMSGSIZE, the sender.
    let from = BUF + 0xC000;
    let (s, data) = call(&mut t, a, op::RECV, &ns::RecvHeader { flags: 0, len: 4, addr_out: from }.encode(), 4);
    assert_eq!((s, data.as_slice()), (wsa(10040), b"0123".as_slice()));
    let mut buf = [0u8; Addr::SIZE];
    t.m.read(from, &mut buf).unwrap();
    assert_eq!(Addr::decode(&buf).unwrap().v4_ip(), [127, 0, 0, 1]);
    // An unconnected datagram socket's send has no destination.
    assert_eq!(send(&mut t, b, b"x").0, wsa(10057));
    // Non-blocking with nothing to read: WSAEWOULDBLOCK.
    assert_eq!(ioctl(&mut t, a, ns::ioctl::NONBLOCK, 1).0, NtStatus::SUCCESS);
    assert_eq!(recv(&mut t, a, 4).0, wsa(10035));
}

#[test]
fn event_select_forces_nonblocking_and_enum_clears() {
    let mut t = T::new("sock-event");
    let a = create(&mut t, family::V4, kind::DGRAM, proto::UDP);
    t.m.write_u64(OUT, 0).unwrap();
    let s =
        t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, event::ALL_ACCESS as u64, 0, event::NOTIFICATION as u64, 0]));
    assert_eq!(s, NtStatus::SUCCESS);
    let ev = t.m.read_u64(OUT).unwrap();
    let input = bytes(ns::EventSelect { event: ev, mask: ns::fd::READ | ns::fd::WRITE });
    assert_eq!(call(&mut t, a, op::EVENT_SELECT, &input, 0).0, NtStatus::SUCCESS);
    assert_eq!(ioctl(&mut t, a, ns::ioctl::NONBLOCK, 0).0, wsa(10022), "FIONBIO 0 while selected");
    let (s, out) = call(&mut t, a, op::ENUM_EVENTS, &ev.to_le_bytes(), ns::NETWORK_EVENTS_SIZE as u32);
    assert_eq!((s, out.len()), (NtStatus::SUCCESS, 44));
    // A non-event handle is WSAEINVAL.
    let bad = bytes(ns::EventSelect { event: a.0, mask: ns::fd::READ });
    assert_eq!(call(&mut t, a, op::EVENT_SELECT, &bad, 0).0, wsa(10022));
    // Cancelling leaves the socket non-blocking, and FIONBIO works again.
    let cancel = bytes(ns::EventSelect { event: 0, mask: 0 });
    assert_eq!(call(&mut t, a, op::EVENT_SELECT, &cancel, 0).0, NtStatus::SUCCESS);
    assert_eq!(recv(&mut t, a, 4).0, wsa(10035));
    assert_eq!(ioctl(&mut t, a, ns::ioctl::NONBLOCK, 0).0, NtStatus::SUCCESS);
}

/// D1454: `NtCancelIoFileEx` for all calls ends a blocked `accept` and a blocked
/// receive with `WSAEINTR`, and finds nothing else.
#[test]
fn a_cancel_of_all_ends_blocked_accepts_and_receives() {
    let mut t = T::new("sock-cancel");
    let (l, port) = listener(&mut t);
    let cancel =
        |t: &mut T, h: Handle, request: u64| t.call(RawCall::new(Sysno::NtCancelIoFileEx, &[h.0, request, OUTB]));
    assert_eq!(cancel(&mut t, l, 0), NtStatus::NOT_FOUND);
    let ends = |t: &mut T, h: Handle, call: Blocking| {
        let waiter = std::thread::spawn(move || call.run());
        std::thread::sleep(Duration::from_millis(50));
        // A blocked call has no OVERLAPPED.
        assert_eq!(cancel(t, h, BUF), NtStatus::NOT_FOUND);
        let start = Instant::now();
        while cancel(t, h, 0) == NtStatus::NOT_FOUND {
            assert!(start.elapsed() < Duration::from_secs(5), "the call never waits");
            std::thread::sleep(Duration::from_millis(5));
        }
        match waiter.join().unwrap() {
            Unblocked::Reply(NtReply::Status(s)) => assert_eq!(s, wsa(10004)),
            other => panic!("{other:?}"),
        }
    };
    let blocked = dispatched(&mut t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    ends(&mut t, l, blocked);
    let mut peer = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (s, out) = call(&mut t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    assert_eq!(s, NtStatus::SUCCESS);
    let a = Handle(u64::from_le_bytes(out[..8].try_into().unwrap()));
    let header = ns::RecvHeader { flags: 0, len: 4, addr_out: 0 }.encode();
    let blocked = dispatched(&mut t, a, op::RECV, &header, 4);
    ends(&mut t, a, blocked);
    // The socket goes on.
    peer.write_all(b"ping").unwrap();
    assert_eq!(recv(&mut t, a, 4), (NtStatus::SUCCESS, b"ping".to_vec()));
}

/// D1454: an aborted connection is reset for the peer, and every data call here is
/// `WSAECONNABORTED`.
#[test]
fn an_aborted_connection_is_a_reset_for_the_peer() {
    let mut t = T::new("sock-abort");
    let (l, port) = listener(&mut t);
    let abort = ns::SHUT_ABORT.to_le_bytes();
    assert_eq!(call(&mut t, l, op::SHUTDOWN, &abort, 0).0, wsa(10057));
    let mut peer = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (s, out) = call(&mut t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    assert_eq!(s, NtStatus::SUCCESS);
    let a = Handle(u64::from_le_bytes(out[..8].try_into().unwrap()));
    assert_eq!(call(&mut t, a, op::SHUTDOWN, &abort, 0).0, NtStatus::SUCCESS);
    for _ in 0..2 {
        assert_eq!(send(&mut t, a, b"x").0, wsa(10053));
        assert_eq!(recv(&mut t, a, 4).0, wsa(10053));
    }
    assert_eq!(peer.read(&mut [0; 4]).unwrap_err().kind(), std::io::ErrorKind::ConnectionReset);
}

#[test]
fn closesocket_wakes_a_blocked_recv_with_wsaeintr() {
    let mut t = T::new("sock-close-wakes");
    let (l, port) = listener(&mut t);
    let peer = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (s, out) = call(&mut t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    assert_eq!(s, NtStatus::SUCCESS);
    let a = Handle(u64::from_le_bytes(out[..8].try_into().unwrap()));
    // The recv blocks without the NT-layer lock, as the gateway runs it.
    t.m.write(IN, &ns::RecvHeader { flags: 0, len: 4, addr_out: 0 }.encode()).unwrap();
    let call = RawCall::new(Sysno::MinwineSocket, &[a.0, u64::from(op::RECV), IN, 16, OUTB, 4, RET]);
    let req = nt_abi::decode(&call, &t.m, &Limits { max_io_len: 0x1_0000, max_info_len: 64 }).unwrap();
    let b = Arc::new(Mutex::new(std::mem::replace(
        &mut t.b,
        NtLayer::new(
            Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink())),
            t._dirs.vfs(),
            SYSTEM,
        ),
    )));
    let blocked = match b.lock().unwrap().dispatch(&CTX, req) {
        Handled::Block(op) => op,
        Handled::Reply(r) => panic!("recv did not block: {r:?}"),
    };
    let waiter = std::thread::spawn(move || blocked.run());
    std::thread::sleep(Duration::from_millis(100));
    let other = CallCtx { pid: CTX.pid, tid: CTX.tid + 4 };
    t.m.write_u32(RET, 0).unwrap();
    let close = RawCall::new(Sysno::MinwineSocket, &[a.0, u64::from(op::CLOSE), 0, 0, 0, 0, 0]);
    let req = nt_abi::decode(&close, &t.m, &Limits { max_io_len: 0x1_0000, max_info_len: 64 }).unwrap();
    let r = b.lock().unwrap().handle(&other, req);
    assert!(matches!(r, NtReply::Status(NtStatus::SUCCESS)), "{r:?}");
    match waiter.join().unwrap() {
        Unblocked::Reply(NtReply::Status(s)) => assert_eq!(s, wsa(10004)),
        other => panic!("{other:?}"),
    }
    drop(peer);
}

/// The request decoded and dispatched, as under the gateway's lock; not run.
fn dispatched(t: &mut T, h: Handle, operation: u32, input: &[u8], out_len: u32) -> Blocking {
    t.m.write(IN, input).unwrap();
    let a = [h.0, u64::from(operation), IN, input.len() as u64, OUTB, u64::from(out_len), RET];
    let raw = RawCall::new(Sysno::MinwineSocket, &a);
    let req = nt_abi::decode(&raw, &t.m, &Limits { max_io_len: 0x1_0000, max_info_len: 64 }).unwrap();
    match t.b.dispatch(&CTX, req) {
        Handled::Block(op) => op,
        Handled::Reply(r) => panic!("operation {operation} answered under the lock: {r:?}"),
    }
}

/// D95, D749 item 3: with data already waiting, recv, send and select make
/// no host call under the NT-layer lock. The dispatch only finds the socket;
/// the host call runs when the gateway runs the wait without the lock.
#[test]
fn data_calls_make_their_host_calls_off_the_lock() {
    let mut t = T::new("sock-off-lock");
    let (l, port) = listener(&mut t);
    let mut peer = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    peer.write_all(b"ping").unwrap();
    // A pending connection: the accept is still dispatched as a wait.
    let accept = dispatched(&mut t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    let a = match accept.run() {
        Unblocked::Finish(f) => match t.b.finish(&CTX, f) {
            NtReply::Out { status: NtStatus::SUCCESS, outputs } => {
                Handle(u64::from_le_bytes(outputs[0].data[..8].try_into().unwrap()))
            }
            r => panic!("{r:?}"),
        },
        other => panic!("{other:?}"),
    };
    let start = Instant::now();
    while ioctl(&mut t, a, ns::ioctl::NREAD, 0).1 < 4 {
        assert!(start.elapsed() < Duration::from_secs(5), "the peer's bytes never arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
    // select: readable, but the check waits for the run.
    let mut input = ns::PollHeader { timeout_us: 0, count: 1 }.encode().to_vec();
    input.extend_from_slice(&ns::PollEntry { handle: a.0, events: ready::READ }.encode());
    let select = dispatched(&mut t, Handle(0), op::POLL, &input, 4);
    match select.run() {
        Unblocked::Reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }) => {
            assert_eq!(u32::from_le_bytes(outputs[0].data[..4].try_into().unwrap()), ready::READ);
        }
        other => panic!("{other:?}"),
    }
    // recv: the bytes stay in the host socket until the run.
    let recv = dispatched(&mut t, a, op::RECV, &ns::RecvHeader { flags: 0, len: 4, addr_out: 0 }.encode(), 4);
    assert_eq!(ioctl(&mut t, a, ns::ioctl::NREAD, 0), (NtStatus::SUCCESS, 4));
    match recv.run() {
        Unblocked::Reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }) => {
            assert_eq!(outputs[0].data, b"ping");
        }
        other => panic!("{other:?}"),
    }
    // send: nothing reaches the peer until the run.
    let mut input = ns::SendHeader { flags: 0, to: None }.encode().to_vec();
    input.extend_from_slice(b"pong");
    let send = dispatched(&mut t, a, op::SEND, &input, 0);
    peer.set_nonblocking(true).unwrap();
    let mut got = [0u8; 4];
    assert_eq!(peer.read(&mut got).unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    assert!(matches!(send.run(), Unblocked::Reply(NtReply::Out { status: NtStatus::SUCCESS, .. })));
    peer.set_nonblocking(false).unwrap();
    peer.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"pong");
}

// ------------------------------------------------- overlapped calls (D1657)

const BLOCK: u64 = BUF + 0x7000;
const DATA: u64 = BUF + 0xC000;
const MOVED: u64 = BUF + 0xD000;
const PORT_INFO: u64 = BUF + 0xD010;
const CTX_OF_CALL: u64 = 0x1234_5678;

/// The record of `x` with its `parts`.
fn record(x: ns::Transfer, parts: &[(u64, u64)]) -> Vec<u8> {
    let mut input = bytes(ns::Transfer { parts: parts.len() as u32, moved: MOVED, ..x });
    for &(at, len) in parts {
        input.extend_from_slice(&bytes(ns::Part { at, len }));
    }
    input
}

/// `NtDeviceIoControlFile` with [`ns::TRANSFER`].
fn start(t: &mut T, h: Handle, event: u64, input: &[u8]) -> NtStatus {
    t.m.write(IN, input).unwrap();
    t.m.write(BLOCK, &[0xEE; 16]).unwrap();
    t.m.write_u32(MOVED, u32::MAX).unwrap();
    let a = [h.0, event, 0, CTX_OF_CALL, BLOCK, ns::TRANSFER.into(), IN, input.len() as u64, 0, 0];
    t.call_within(&CTX, RawCall::new(Sysno::NtDeviceIoControlFile, &a), &Limits::default())
}

/// What the call left: its status, its bytes and those of a call that ended in
/// itself.
fn block(t: &T) -> (NtStatus, u32, u32) {
    let at = |a: u64| t.m.read_u32(a).unwrap();
    (NtStatus(at(BLOCK)), at(BLOCK + 8), at(MOVED))
}

const UNTOUCHED: (NtStatus, u32, u32) = (NtStatus(0xEEEE_EEEE), 0xEEEE_EEEE, u32::MAX);

/// A connection to a host peer.
fn accepted(t: &mut T) -> (Handle, std::net::TcpStream) {
    let (l, port) = listener(t);
    let peer = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (s, out) = call(t, l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
    assert_eq!(s, NtStatus::SUCCESS);
    (Handle(u64::from_le_bytes(out[..8].try_into().unwrap())), peer)
}

fn of_kind(kind: u32) -> ns::Transfer {
    ns::Transfer { kind, ..ns::Transfer::default() }
}

/// A new port with `h` on it, and its packets' contexts and statuses.
fn port_of(t: &mut T, h: Handle) -> Handle {
    let all = nt_types::sync::io_completion::ALL_ACCESS;
    assert_eq!(t.call(RawCall::new(Sysno::NtCreateIoCompletion, &[OUT, all.into(), 0, 0])), NtStatus::SUCCESS);
    let port = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(associate(t, h, port), NtStatus::SUCCESS);
    port
}

fn associate(t: &mut T, h: Handle, port: Handle) -> NtStatus {
    use nt_types::abi::FileCompletionInformation;
    use nt_types::file::info_class::FILE_COMPLETION_INFORMATION;
    t.m.write_pod(GuestPtr::new(PORT_INFO), &FileCompletionInformation { port: port.0, key: 77 }).unwrap();
    let a = [h.0, IOSB, PORT_INFO, 16, FILE_COMPLETION_INFORMATION.into()];
    t.call(RawCall::new(Sysno::NtSetInformationFile, &a))
}

/// The next packet: its key, context and status.
fn packet(t: &mut T, port: Handle) -> Option<(u64, u64, NtStatus)> {
    let (key, ctx, iosb, time) = (PORT_INFO, PORT_INFO + 8, PORT_INFO + 16, PORT_INFO + 32);
    t.m.write_u64(time, 0).unwrap();
    let s = t.call(RawCall::new(Sysno::NtRemoveIoCompletion, &[port.0, key, ctx, iosb, time]));
    (s == NtStatus::SUCCESS).then(|| {
        let at = |a: u64| t.m.read_u64(a).unwrap();
        (at(key), at(ctx), NtStatus(t.m.read_u32(iosb).unwrap()))
    })
}

#[test]
fn an_overlapped_call_that_need_not_wait_ends_as_any_request() {
    let mut t = T::new("sock-overlapped");
    let (a, mut peer) = accepted(&mut t);
    let port = port_of(&mut t, a);
    assert_eq!(associate(&mut t, a, port), NtStatus::INVALID_PARAMETER, "once");
    t.m.write(DATA, b"pong").unwrap();
    let send = record(of_kind(ns::transfer::SEND), &[(DATA, 2), (DATA + 2, 2)]);
    assert_eq!(start(&mut t, a, 0, &send), NtStatus::SUCCESS);
    assert_eq!(block(&t), (NtStatus::SUCCESS, 4, 4));
    assert_eq!(packet(&mut t, port), Some((77, CTX_OF_CALL, NtStatus::SUCCESS)));
    let mut got = [0u8; 4];
    peer.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"pong");

    peer.write_all(b"ping").unwrap();
    assert_eq!(poll(&mut t, &[(a, ready::READ)], 5_000_000), (NtStatus::SUCCESS, vec![ready::READ]));
    let receive = record(of_kind(ns::transfer::RECEIVE), &[(DATA, 1), (DATA + 8, 16)]);
    assert_eq!(start(&mut t, a, 0, &receive), NtStatus::SUCCESS);
    assert_eq!(block(&t), (NtStatus::SUCCESS, 4, 4));
    assert_eq!((t.m.read_vec(DATA, 1).unwrap(), t.m.read_vec(DATA + 8, 3).unwrap()), (b"p".to_vec(), b"ing".to_vec()));
    assert_eq!(packet(&mut t, port), Some((77, CTX_OF_CALL, NtStatus::SUCCESS)));

    // Skip on success.
    use nt_types::file::{completion_modes as modes, info_class as ic};
    t.m.write_u32(PORT_INFO, modes::SKIP_COMPLETION_PORT_ON_SUCCESS).unwrap();
    let class = ic::FILE_IO_COMPLETION_NOTIFICATION_INFORMATION;
    let set = [a.0, IOSB, PORT_INFO, 4, class.into()];
    assert_eq!(t.call(RawCall::new(Sysno::NtSetInformationFile, &set)), NtStatus::SUCCESS);
    assert_eq!(start(&mut t, a, 0, &send), NtStatus::SUCCESS);
    assert_eq!(packet(&mut t, port), None);
    assert_eq!(start(&mut t, a, 0, &record(of_kind(ns::transfer::NOTHING), &[])), NtStatus::SUCCESS);
    assert_eq!(block(&t), (NtStatus::SUCCESS, 0, 0));
}

#[test]
fn an_overlapped_call_without_an_executor_fails_rather_than_waits() {
    let mut t = T::new("sock-no-ring");
    let (a, _peer) = accepted(&mut t);
    let receive = record(of_kind(ns::transfer::RECEIVE), &[(DATA, 4)]);
    assert_eq!(start(&mut t, a, 0, &receive), wsa(10045));
    assert_eq!(block(&t), UNTOUCHED);
    assert!(t.b.requests().is_empty());
}

#[test]
fn malformed_overlapped_calls_are_refused_and_end_nothing() {
    use ns::transfer as kinds;
    let mut t = T::new("sock-overlapped-bad");
    let (a, _peer) = accepted(&mut t);
    let part = [(DATA, 4)];
    let good = record(of_kind(kinds::SEND), &part);
    for cut in [0, 4, ns::Transfer::SIZE - 1, ns::Transfer::SIZE, good.len() - 1] {
        assert_eq!(start(&mut t, a, 0, &good[..cut]), NtStatus::INVALID_PARAMETER, "{cut}");
    }
    let refused = |t: &mut T, h: Handle, event: u64, x: ns::Transfer, parts: &[(u64, u64)], want: NtStatus| {
        assert_eq!(start(t, h, event, &record(x, parts)), want, "{x:?}");
        assert_eq!(block(t), UNTOUCHED, "{x:?}");
        assert!(t.b.requests().is_empty(), "{x:?}");
    };
    refused(&mut t, a, 0, of_kind(99), &part, NtStatus::INVALID_PARAMETER);
    let odd = Addr { family: 9, ..Addr::default() };
    refused(&mut t, a, 0, ns::Transfer { address: odd, ..of_kind(kinds::SEND) }, &part, NtStatus::INVALID_PARAMETER);
    let v6 = Addr { family: family::V6, ..Addr::default() };
    refused(&mut t, a, 0, ns::Transfer { address: v6, ..of_kind(kinds::SEND) }, &part, wsa(10047));
    refused(&mut t, a, 0, of_kind(kinds::SEND), &[(0xDEAD_0000, 4)], NtStatus::ACCESS_VIOLATION);
    refused(&mut t, a, 0, of_kind(kinds::SEND), &[(u64::MAX - 1, 4)], NtStatus::ACCESS_VIOLATION);
    // The event and the socket.
    refused(&mut t, a, 0x7FF0, of_kind(kinds::SEND), &part, NtStatus::INVALID_HANDLE);
    refused(&mut t, a, a.0, of_kind(kinds::SEND), &part, NtStatus::OBJECT_TYPE_MISMATCH);
    refused(&mut t, Handle(0x7FF0), 0, of_kind(kinds::SEND), &part, NtStatus::INVALID_HANDLE);

    // A connected socket, an unbound one, a datagram one.
    let (c, u) =
        (create(&mut t, family::V4, kind::STREAM, proto::TCP), create(&mut t, family::V4, kind::DGRAM, proto::UDP));
    let to = Addr::v4([127, 0, 0, 1], 9);
    let connect = ns::Transfer { address: to, ..of_kind(kinds::CONNECT) };
    refused(&mut t, c, 0, connect, &[], wsa(10022));
    refused(&mut t, u, 0, connect, &[], wsa(10022));
    refused(&mut t, c, 0, of_kind(kinds::SEND), &part, wsa(10057));
    refused(&mut t, c, 0, of_kind(kinds::RECEIVE), &part, wsa(10057));
    refused(&mut t, u, 0, of_kind(kinds::RECEIVE), &part, wsa(10022));
    refused(&mut t, c, 0, of_kind(kinds::DISCONNECT), &[], wsa(10057));
    refused(&mut t, u, 0, of_kind(kinds::DISCONNECT), &[], wsa(10022));
    refused(&mut t, c, 0, of_kind(kinds::ACCEPT), &part, wsa(10022));
    refused(&mut t, a, 0, ns::Transfer { other: a.0, ..of_kind(kinds::FILE) }, &[], NtStatus::OBJECT_TYPE_MISMATCH);
    // A file open for writing only.
    let (access, sync) =
        (acc::FILE_WRITE_DATA | acc::SYNCHRONIZE, nt_types::file::options::FILE_SYNCHRONOUS_IO_NONALERT);
    let (s, w) = t.create(0, r"\??\C:\sent.txt", access, disp::FILE_CREATE, sync);
    assert_eq!(s, NtStatus::SUCCESS);
    refused(&mut t, a, 0, ns::Transfer { other: w.0, ..of_kind(kinds::FILE) }, &[], NtStatus::ACCESS_DENIED);
    let (l, _) = listener(&mut t);
    let accept = |other: u64, length: u32| ns::Transfer { other, length, own: 32, ..of_kind(kinds::ACCEPT) };
    refused(&mut t, l, 0, accept(0x7FF0, 0), &[(DATA, 64)], wsa(10038));
    refused(&mut t, l, 0, accept(a.0, 0), &[(DATA, 64)], wsa(10022));
    refused(&mut t, l, 0, accept(u.0, 0), &[(DATA, 64)], wsa(10022));
    refused(&mut t, l, 0, accept(c.0, 64), &[(DATA, 64)], wsa(10014));
    refused(&mut t, l, 0, connect, &[], wsa(10022));
    // A bound one.
    assert_eq!(call(&mut t, c, op::BIND, &Addr::v4([127, 0, 0, 1], 0).encode(), 0).0, NtStatus::SUCCESS);
    for none in [Addr::v4([0; 4], 9), Addr::v4([127, 0, 0, 1], 0)] {
        refused(&mut t, c, 0, ns::Transfer { address: none, ..connect }, &[], wsa(10049));
    }
    // The options of D1657.
    assert_eq!(get_int(&mut t, c, opt::CONNECT_TIME), (NtStatus::SUCCESS, u32::MAX));
    assert!(get_int(&mut t, a, opt::CONNECT_TIME).1 < 60);
}
