//! The overlapped calls of sockets (D1657) in the ring: loopback, both ends
//! minwine's own.

use nt_types::abi::{FileCompletionInformation, IoStatusBlock};
use nt_types::file::info_class::FILE_COMPLETION_INFORMATION;
use nt_types::socket::{self as ns, Addr, Part, Transfer, family, kind, op, proto, transfer};

use super::*;

const INPUT: u64 = BUFS + 64 * 9000;
const RECORD: u64 = INPUT + 0x4000;
const ANSWER: u64 = INPUT + 0x8000;
const RET: u64 = OUT + 0x800;
const PACKET: u64 = OUT + 0x840;

fn of(kind: u32) -> Transfer {
    Transfer { kind, ..Transfer::default() }
}

fn loopback(port: u16) -> Addr {
    Addr::v4([127, 0, 0, 1], port)
}

impl P {
    /// `MinwineSocket`: the status and the answer.
    fn sock(&self, h: Handle, operation: u32, input: &[u8], room: u32) -> (NtStatus, Vec<u8>) {
        self.mem.write(INPUT, input).unwrap();
        let a = [h.0, operation.into(), INPUT, input.len() as u64, ANSWER, room.into(), RET];
        let s = self.call(Sysno::MinwineSocket, &a);
        (s, self.mem.read_vec(ANSWER, room as usize).unwrap())
    }

    fn done(&self, h: Handle, operation: u32, input: &[u8]) {
        assert_eq!(self.sock(h, operation, input, 0).0, NtStatus::SUCCESS, "operation {operation}");
    }

    fn new_socket(&self, bound: bool) -> Handle {
        let c = ns::Create { family: family::V4, kind: kind::STREAM, protocol: proto::TCP, flags: 0 };
        let (s, out) = self.sock(Handle(0), op::CREATE, &c.encode(), 8);
        assert_eq!(s, NtStatus::SUCCESS);
        let h = Handle(u64::from_le_bytes(out.try_into().unwrap()));
        if bound {
            self.done(h, op::BIND, &loopback(0).encode());
        }
        h
    }

    /// The address of `h` itself, or its peer's.
    fn name(&self, h: Handle, which: u32) -> Addr {
        let (s, out) = self.sock(h, op::NAME, &which.to_le_bytes(), Addr::SIZE as u32);
        assert_eq!(s, NtStatus::SUCCESS);
        Addr::decode(&out).unwrap()
    }

    fn listening(&self) -> (Handle, u16) {
        let l = self.new_socket(true);
        self.done(l, op::LISTEN, &8u32.to_le_bytes());
        (l, self.name(l, 0).port)
    }

    /// Both ends of a connection.
    fn connection(&self) -> (Handle, Handle) {
        let (l, port) = self.listening();
        let c = self.new_socket(false);
        self.done(c, op::CONNECT, &loopback(port).encode());
        let (s, out) = self.sock(l, op::ACCEPT, &[], 8 + Addr::SIZE as u32);
        assert_eq!(s, NtStatus::SUCCESS);
        self.done(l, op::CLOSE, &[]);
        (c, Handle(u64::from_le_bytes(out[..8].try_into().unwrap())))
    }

    fn send(&self, h: Handle, data: &[u8]) {
        let mut input = ns::SendHeader { flags: 0, to: None }.encode().to_vec();
        input.extend_from_slice(data);
        self.done(h, op::SEND, &input);
    }

    /// The overlapped call `t` as request `i`, not 0, whose packet has the context
    /// `i`.
    fn start(&self, h: Handle, e: Handle, i: u64, t: Transfer, parts: &[(u64, u64)]) -> NtStatus {
        let mut input = vec![0; Transfer::SIZE + parts.len() * Part::SIZE];
        Transfer { parts: parts.len() as u32, ..t }.write_to(&mut input);
        for (&(at, len), to) in parts.iter().zip(input[Transfer::SIZE..].chunks_mut(Part::SIZE)) {
            Part { at, len }.write_to(to);
        }
        self.mem.write(RECORD, &input).unwrap();
        self.mem.write(iosb(i), &[0xEE; 16]).unwrap();
        let a = [h.0, e.0, 0, i, iosb(i), ns::TRANSFER.into(), RECORD, input.len() as u64, 0, 0];
        self.call(Sysno::NtDeviceIoControlFile, &a)
    }

    fn receive(&self, h: Handle, e: Handle, i: u64) -> NtStatus {
        self.start(h, e, i, of(transfer::RECEIVE), &[(buf(i), 64)])
    }

    fn port(&self, sockets: &[(Handle, u64)]) -> Handle {
        let all = nt_types::sync::io_completion::ALL_ACCESS;
        assert_eq!(self.call(Sysno::NtCreateIoCompletion, &[OUT, all.into(), 0, 0]), NtStatus::SUCCESS);
        let port = Handle(self.mem.read_u64(OUT).unwrap());
        for &(s, key) in sockets {
            self.mem.write_pod(GuestPtr::new(PACKET), &FileCompletionInformation { port: port.0, key }).unwrap();
            let a = [s.0, iosb(N - 1), PACKET, 16, FILE_COMPLETION_INFORMATION.into()];
            assert_eq!(self.call(Sysno::NtSetInformationFile, &a), NtStatus::SUCCESS);
        }
        port
    }

    /// The next packet: its key, its request, its status and its bytes.
    fn packet(&self, port: Handle) -> (u64, u64, NtStatus, u64) {
        self.mem.write_u64(TIMEOUT, (-(LIMIT.as_nanos() as i64 / 100)) as u64).unwrap();
        let s = self.call(Sysno::NtRemoveIoCompletion, &[port.0, PACKET, PACKET + 8, PACKET + 16, TIMEOUT]);
        assert_eq!(s, NtStatus::SUCCESS, "a packet");
        let b = self.mem.read_pod(GuestPtr::<IoStatusBlock>::new(PACKET + 16)).unwrap();
        let at = |a: u64| self.mem.read_u64(a).unwrap();
        (at(PACKET), at(PACKET + 8), NtStatus(b.status as u32), b.information)
    }
}

fn started(s: NtStatus) {
    assert!(matches!(s, NtStatus::SUCCESS | NtStatus::PENDING), "{s:?}");
}

#[test]
fn a_connection_is_accepted_connected_and_ended_in_the_ring() {
    if !ring_available() {
        return;
    }
    let p = P::new("sock-accept");
    let (l, port) = p.listening();
    let (a, c) = (p.new_socket(false), p.new_socket(true));
    let q = p.port(&[(l, 1), (c, 2)]);
    let accept = Transfer { other: a.0, length: 64, own: 32, ..of(transfer::ACCEPT) };
    assert_eq!(p.start(l, Handle::NULL, 1, accept, &[(buf(0), 128)]), NtStatus::PENDING);
    // The socket is promised.
    let again = p.start(l, Handle::NULL, 3, accept, &[(buf(4), 128)]);
    assert_eq!(again, ns::wsa_status(10022));
    p.mem.write(buf(8), b"hello").unwrap();
    let connect = Transfer { address: loopback(port), ..of(transfer::CONNECT) };
    started(p.start(c, Handle::NULL, 2, connect, &[(buf(8), 5)]));
    let (mut x, mut y) = (p.packet(q), p.packet(q));
    if x.0 == 2 {
        (x, y) = (y, x);
    }
    assert_eq!((x, y), ((1, 1, NtStatus::SUCCESS, 5), (2, 2, NtStatus::SUCCESS, 5)));
    assert_eq!(p.mem.read_vec(buf(0), 5).unwrap(), b"hello");
    // Both addresses, as `sockaddr`s.
    let name = |at: u64| {
        let b = p.mem.read_vec(at, 8).unwrap();
        (b[0], u16::from_be_bytes([b[2], b[3]]), b[4..].to_vec())
    };
    assert_eq!(name(buf(1)), (2, port, vec![127, 0, 0, 1]));
    assert_eq!(name(buf(1) + 32), (2, p.name(c, 0).port, vec![127, 0, 0, 1]));
    assert_eq!(p.name(a, 1).port, p.name(c, 0).port);

    // The end, after which the socket connects again.
    let end = Transfer { flags: transfer::REUSE, ..of(transfer::DISCONNECT) };
    started(p.start(c, Handle::NULL, 5, end, &[]));
    assert_eq!(p.start(c, Handle::NULL, 8, Transfer { flags: 0, ..end }, &[]), ns::wsa_status(10057));
    // It waits for the peer's end, and for its data to be received.
    p.send(a, b"last");
    p.done(a, op::CLOSE, &[]);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(p.iosb(5).0, NtStatus(0xEEEE_EEEE));
    assert_eq!(p.receive(c, Handle::NULL, 9), NtStatus::SUCCESS);
    assert_eq!(p.packet(q), (2, 9, NtStatus::SUCCESS, 4));
    assert_eq!(p.packet(q), (2, 5, NtStatus::SUCCESS, 0));
    started(p.start(c, Handle::NULL, 6, connect, &[]));
    assert_eq!(p.packet(q), (2, 6, NtStatus::SUCCESS, 0));
    // Freed after both sides have ended it.
    let (c, s) = p.connection();
    let q = p.port(&[(c, 4)]);
    started(p.start(c, Handle::NULL, 10, Transfer { flags: 0, ..end }, &[]));
    assert_eq!(p.packet(q), (4, 10, NtStatus::SUCCESS, 0));
    p.done(s, op::CLOSE, &[]);
    started(p.start(c, Handle::NULL, 11, end, &[]));
    assert_eq!(p.packet(q), (4, 11, NtStatus::SUCCESS, 0));
    started(p.start(c, Handle::NULL, 12, connect, &[]));
    assert_eq!(p.packet(q), (4, 12, NtStatus::SUCCESS, 0));
    // Nobody listens any more.
    p.done(l, op::CLOSE, &[]);
    let c = p.new_socket(true);
    let e = p.event();
    match p.start(c, e, 7, connect, &[]) {
        NtStatus::PENDING => {
            assert_eq!(p.wait(e), NtStatus::SUCCESS);
            assert_eq!(p.iosb(7).0, NtStatus(0xC000_0236));
        }
        s => assert_eq!(s, ns::wsa_status(10061)),
    }
    p.until("retirement", || p.idle());
}

#[test]
fn receives_end_in_their_order_and_a_cancel_leaves_the_others() {
    if !ring_available() {
        return;
    }
    let p = P::new("sock-order");
    let (c, s) = p.connection();
    let q = p.port(&[(s, 9)]);
    for i in 1..5 {
        assert_eq!(p.start(s, Handle::NULL, i, of(transfer::RECEIVE), &[(buf(i), 1)]), NtStatus::PENDING);
    }
    // The one in the ring, and one that waits for its turn.
    for i in [1, 3] {
        assert_eq!(p.cancel(s, iosb(i)), NtStatus::SUCCESS);
        assert_eq!(p.packet(q), (9, i, NtStatus::CANCELLED, 0));
        assert_eq!(p.cancel(s, iosb(i)), NtStatus::NOT_FOUND);
    }
    p.send(c, b"ab");
    assert_eq!(p.packet(q), (9, 2, NtStatus::SUCCESS, 1));
    assert_eq!(p.packet(q), (9, 4, NtStatus::SUCCESS, 1));
    assert_eq!((p.mem.read_vec(buf(2), 1).unwrap(), p.mem.read_vec(buf(4), 1).unwrap()), (vec![b'a'], vec![b'b']));
    // closesocket ends what waits before it returns.
    assert_eq!(p.receive(s, Handle::NULL, 5), NtStatus::PENDING);
    p.done(s, op::CLOSE, &[]);
    assert_eq!(p.iosb(5), (NtStatus(0xC000_0241), 0));
    assert_eq!(p.packet(q).1, 5);
    p.until("retirement", || p.idle());
}

#[test]
fn a_cancelled_send_resets_its_connection() {
    if !ring_available() {
        return;
    }
    let p = P::new("sock-send");
    let (c, s) = p.connection();
    let q = p.port(&[(c, 3)]);
    assert_eq!(p.receive(c, Handle::NULL, 100), NtStatus::PENDING);
    // More than the host takes without a reader.
    let parts = [(BUFS, 400 << 10); 4];
    let mut i = 1;
    while p.start(c, Handle::NULL, i, of(transfer::SEND), &parts) == NtStatus::SUCCESS {
        assert_eq!(p.packet(q), (3, i, NtStatus::SUCCESS, 1600 << 10));
        i += 1;
        assert!(i < 90, "a send waits");
    }
    assert_eq!(p.start(c, Handle::NULL, i + 1, of(transfer::SEND), &parts), NtStatus::PENDING, "behind it");
    assert_eq!(p.cancel(c, iosb(i + 1)), NtStatus::SUCCESS);
    let mut ends = [p.packet(q), p.packet(q), p.packet(q)];
    ends.sort_by_key(|e| e.1);
    assert_eq!(ends.map(|e| e.1), [i, i + 1, 100]);
    assert_eq!(ends[1].2, NtStatus::CANCELLED);
    assert_eq!((ends[0].2, ends[2].2), (NtStatus(0xC000_0241), NtStatus(0xC000_0241)));
    assert_eq!(p.start(c, Handle::NULL, 0, of(transfer::SEND), &[(BUFS, 1)]), ns::wsa_status(10053));
    let (r, _) = p.sock(s, op::RECV, &ns::RecvHeader { flags: 0, len: 0, addr_out: 0 }.encode(), 0);
    assert!(matches!(r, NtStatus::SUCCESS) || r == ns::wsa_status(10054));
    p.until("retirement", || p.idle());
}

#[test]
fn a_file_goes_out_between_its_head_and_its_tail() {
    if !ring_available() {
        return;
    }
    let p = P::new("sock-file");
    let (c, s) = p.connection();
    let data: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
    let f = p.file("sent.bin", &data);
    p.mem.write(buf(0), b"headtail").unwrap();
    let e = p.event();
    let t = Transfer { head: 1, other: f.0, offset: 5, flags: transfer::THEN_DISCONNECT, ..of(transfer::FILE) };
    started(p.start(c, e, 0, t, &[(buf(0), 4), (buf(0) + 4, 4)]));
    let mut got = Vec::new();
    loop {
        let (r, out) = p.sock(s, op::RECV, &ns::RecvHeader { flags: 0, len: 16384, addr_out: 0 }.encode(), 16384);
        assert_eq!(r, NtStatus::SUCCESS);
        match p.mem.read_u32(RET).unwrap() {
            0 => break,
            n => got.extend_from_slice(&out[..n as usize]),
        }
    }
    assert!(got.starts_with(b"head") && got.ends_with(b"tail") && got[4..got.len() - 4] == data[5..]);
    assert_eq!(p.wait(e), NtStatus::SUCCESS);
    assert_eq!(p.iosb(0), (NtStatus::SUCCESS, got.len() as u64));
    // Past its end.
    let t = Transfer { offset: 3_000_001, ..t };
    assert_eq!(p.start(c, Handle::NULL, 1, t, &[]), ns::wsa_status(10058), "its sending side has ended");
    assert_eq!(p.start(s, Handle::NULL, 1, t, &[]), ns::wsa_status(10022));
    p.until("retirement", || p.idle());
}

#[test]
fn without_a_ring_a_call_that_would_wait_is_refused() {
    let p = P::with("sock-none", Some("disabled by the test"));
    let (c, s) = p.connection();
    assert_eq!(p.receive(s, Handle::NULL, 0), ns::wsa_status(10045));
    p.send(c, b"now");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(p.receive(s, Handle::NULL, 1), NtStatus::SUCCESS);
    assert_eq!(p.iosb(1), (NtStatus::SUCCESS, 3));
}
