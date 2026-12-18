//! Host tests: UUID text, string bindings, PDUs, negotiation, and the NDR
//! interpreter over hand-made MIDL-shaped format strings in both
//! transfer syntaxes.

use std::alloc::Global;
use std::vec;
use std::vec::Vec;

use crate::ndr::call::*;
use crate::ndr::*;
use crate::pdu::*;
use crate::status::*;
use crate::strbind::*;
use crate::*;

const G: Global = Global;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn s(v: &[u16]) -> std::string::String {
    std::string::String::from_utf16(v).unwrap()
}

// ---- UUIDs -----------------------------------------------------------

#[test]
fn uuid_text_round_trip() {
    let u = NDR20.uuid;
    assert_eq!(&u.to_text(), b"8a885d04-1ceb-11c9-9fe8-08002b104860");
    assert_eq!(Uuid::parse(b"8A885D04-1CEB-11C9-9FE8-08002B104860"), Some(u));
    assert_eq!(Uuid::from_bytes(u.to_bytes()), u);
    assert_eq!(&Uuid::NIL.to_text(), b"00000000-0000-0000-0000-000000000000");
}

#[test]
fn uuid_text_rejects() {
    for bad in [
        &b"{8a885d04-1ceb-11c9-9fe8-08002b104860}"[..],
        b"8a885d04-1ceb-11c9-9fe8-08002b10486",
        b"8a885d04-1ceb-11c9-9fe8-08002b10486g",
        b"8a885d04x1ceb-11c9-9fe8-08002b104860",
        b"",
    ] {
        assert_eq!(Uuid::parse(bad), None, "{bad:?}");
    }
}

// ---- String bindings ---------------------------------------------------

#[test]
fn compose_learn_examples() {
    let c = compose(&[], &w("ncalrpc"), &[], &w("\\RPC Control\\port"), &[], &G);
    assert_eq!(s(&c), "ncalrpc:[\\RPC Control\\port]");
    let c = compose(
        &w("12345678-1234-abcd-ef00-0123456789ab"),
        &w("ncacn_ip_tcp"),
        &w("128.10.2.30"),
        &w("2001"),
        &w("Security=Identification Dynamic True"),
        &G,
    );
    assert_eq!(
        s(&c),
        "12345678-1234-abcd-ef00-0123456789ab@ncacn_ip_tcp:128.10.2.30[2001,Security=Identification Dynamic True]"
    );
    assert_eq!(s(&compose(&[], &w("ncalrpc"), &[], &[], &[], &G)), "ncalrpc:");
}

#[test]
fn parse_string_bindings() {
    let p = parse(&w("12345678-1234-abcd-ef00-0123456789ab@ncacn_np:\\\\server[\\pipe\\x,opt]"), &G).unwrap();
    assert_eq!(p.object.unwrap().to_text().as_slice(), b"12345678-1234-abcd-ef00-0123456789ab");
    assert_eq!(s(&p.protseq), "ncacn_np");
    assert_eq!(s(&p.network_addr), "\\\\server");
    assert_eq!(s(&p.endpoint), "\\pipe\\x");
    assert_eq!(s(&p.options), "opt");
    let p = parse(&w("ncalrpc:[endpoint=abc]"), &G).unwrap();
    assert_eq!(s(&p.endpoint), "abc");
    let p = parse(&w("ncalrpc:"), &G).unwrap();
    assert!(p.endpoint.is_empty() && p.object.is_none());
    assert_eq!(parse(&w("ncalrpc"), &G).unwrap_err(), RPC_S_INVALID_STRING_BINDING);
    assert_eq!(parse(&w(":x"), &G).unwrap_err(), RPC_S_INVALID_STRING_BINDING);
    assert_eq!(parse(&w("ncalrpc:[abc"), &G).unwrap_err(), RPC_S_INVALID_STRING_BINDING);
    assert_eq!(parse(&w("ncalrpc:[a]b]"), &G).unwrap_err(), RPC_S_INVALID_STRING_BINDING);
    assert_eq!(parse(&w("zz@ncalrpc:[a]"), &G).unwrap_err(), RPC_S_INVALID_STRING_UUID);
}

#[test]
fn protseqs_and_pipes() {
    assert_eq!(check_protseq(&w("ncalrpc")), Ok(()));
    assert_eq!(check_protseq(&w("NCALRPC")), Ok(()));
    assert_eq!(check_protseq(&w("ncacn_ip_tcp")), Err(RPC_S_PROTSEQ_NOT_SUPPORTED));
    assert_eq!(check_protseq(&w("bogus")), Err(RPC_S_INVALID_RPC_PROTSEQ));
    let n = pipe_name(&w("\\RPC Control\\PsPcSdk"), &G).unwrap();
    assert_eq!(s(&n), "\\\\.\\pipe\\minwine-lrpc\\PsPcSdk\0");
    assert_eq!(s(&pipe_name(&w("PsPcSdk"), &G).unwrap()), "\\\\.\\pipe\\minwine-lrpc\\PsPcSdk\0");
    assert!(same_endpoint(&w("\\rpc control\\abc"), &w("ABC")));
    assert!(!same_endpoint(&w("abc"), &w("abd")));
    assert_eq!(endpoint_port(&w("")), Err(RPC_S_INVALID_ENDPOINT_FORMAT));
    assert_eq!(endpoint_port(&w("\\RPC Control\\")), Err(RPC_S_INVALID_ENDPOINT_FORMAT));
    assert_eq!(endpoint_port(&vec![u16::from(b'a'); MAX_ENDPOINT + 1]), Err(RPC_S_INVALID_ENDPOINT_FORMAT));
}

// ---- PDUs ----------------------------------------------------------------

fn iface() -> SyntaxId {
    SyntaxId { uuid: Uuid::parse(b"2b05aa1e-d367-4502-8b1c-95c81609e2c2").unwrap(), major: 1, minor: 0 }
}

#[test]
fn bind_round_trip_with_auth() {
    let contexts = vec![
        Context { id: 0, abstract_syntax: iface(), transfer: vec![NDR64] },
        Context { id: 1, abstract_syntax: iface(), transfer: vec![NDR20] },
    ];
    let bind = Bind {
        max_xmit: MAX_FRAG,
        max_recv: MAX_FRAG,
        assoc_group: 7,
        contexts,
        auth: Some(Auth { service: 10, level: 6, impersonation: 3 }),
    };
    let b = encode_bind(ptype::BIND, 9, &bind, &G);
    assert_eq!(&b[..4], &[5, 0, ptype::BIND, 3]);
    assert_eq!(usize::from(u16::from_le_bytes([b[8], b[9]])), b.len());
    assert_eq!(u16::from_le_bytes([b[10], b[11]]), 4);
    let (h, back) = parse_bind(&b, &G).unwrap();
    assert_eq!(h.call_id, 9);
    assert_eq!(std::format!("{back:?}"), std::format!("{bind:?}"));
    // No auth: no trailer.
    let plain = Bind { auth: None, ..bind };
    let b = encode_bind(ptype::ALTER_CONTEXT, 2, &plain, &G);
    assert_eq!(std::format!("{:?}", parse_bind(&b, &G).unwrap().1), std::format!("{plain:?}"));
}

#[test]
fn bind_ack_and_nak() {
    let mut sec = Vec::new();
    sec.extend_from_slice(b"port\0");
    let ack = BindAck {
        max_xmit: MAX_FRAG,
        max_recv: MAX_FRAG,
        assoc_group: 0x1234,
        sec_addr: sec,
        results: vec![
            CtxResult { result: result::ACCEPTANCE, reason: 0, transfer: NDR64 },
            CtxResult {
                result: result::PROVIDER_REJECTION,
                reason: reason::PROPOSED_TRANSFER_SYNTAXES_NOT_SUPPORTED,
                transfer: SyntaxId::default(),
            },
        ],
    };
    let b = encode_bind_ack(ptype::BIND_ACK, 1, &ack, &G);
    assert_eq!(std::format!("{:?}", parse_bind_ack(&b, &G).unwrap().1), std::format!("{ack:?}"));
    let nak = encode_bind_nak(1, reason::LOCAL_LIMIT_EXCEEDED, &G);
    assert_eq!(parse_bind_nak(&nak), Ok(reason::LOCAL_LIMIT_EXCEEDED));
    assert_eq!(parse_bind_ack(&nak, &G).unwrap_err(), Malformed);
}

#[test]
fn negotiation_prefers_ndr64() {
    assert_eq!(choose_syntax(&[NDR20, NDR64], &[NDR20, NDR64]), Some(NDR64));
    assert_eq!(choose_syntax(&[NDR20, NDR64], &[NDR20]), Some(NDR20));
    assert_eq!(choose_syntax(&[NDR64], &[NDR20]), None);
    let r = negotiate(&[NDR20], Some(&[NDR20, NDR64]));
    assert_eq!((r.result, r.transfer), (result::ACCEPTANCE, NDR20));
    let r = negotiate(&[NDR64], Some(&[NDR20]));
    assert_eq!(r.result, result::PROVIDER_REJECTION);
    assert_eq!(rejection_status(&r), RPC_S_UNSUPPORTED_TRANS_SYN);
    let r = negotiate(&[NDR20], None);
    assert_eq!(rejection_status(&r), RPC_S_UNKNOWN_IF);
    let mut newer = iface();
    newer.minor = 2;
    assert!(interface_matches(newer, iface()));
    assert!(!interface_matches(iface(), newer));
}

#[test]
fn requests_fragment_and_reassemble() {
    let stub: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
    let obj = Uuid::parse(b"00000000-0000-0000-0000-000000000001").unwrap();
    let frags = encode_call(
        &CallHead { kind: ptype::REQUEST, call_id: 5, context: 1, opnum: 17, object: Some(obj) },
        &stub,
        MIN_FRAG,
        &G,
    );
    assert!(frags.len() > 1);
    let mut asm = Assembler::new(&G);
    for (i, f) in frags.iter().enumerate() {
        assert!(f.len() <= usize::from(MIN_FRAG));
        let (h, body) = parse_body(f).unwrap();
        if let Body::Request { stub, .. } = body
            && i + 1 < frags.len()
        {
            assert_eq!(stub.len() % 8, 0);
        }
        assert_eq!(h.flags & pfc::OBJECT_UUID, pfc::OBJECT_UUID);
        let fed = asm.feed(f).unwrap();
        assert_eq!(fed, if i + 1 == frags.len() { Fed::Done } else { Fed::More });
    }
    assert_eq!((asm.call_id, asm.context, asm.opnum, asm.object), (5, 1, 17, Some(obj)));
    assert_eq!(asm.stub, stub);
    // An empty response is one fragment.
    let r = encode_call(
        &CallHead { kind: ptype::RESPONSE, call_id: 5, context: 1, opnum: 0, object: None },
        &[],
        MAX_FRAG,
        &G,
    );
    assert_eq!(r.len(), 1);
    assert_eq!(Assembler::new(&G).feed(&r[0]), Ok(Fed::Done));
}

#[test]
fn bad_pdus() {
    let frags = encode_call(
        &CallHead { kind: ptype::REQUEST, call_id: 5, context: 0, opnum: 1, object: None },
        &[1, 2, 3, 4],
        MAX_FRAG,
        &G,
    );
    let f = &frags[0];
    assert_eq!(Header::parse(&f[..10]), Err(Malformed));
    let mut v = f.clone();
    v[0] = 4;
    assert_eq!(Header::parse(&v), Err(Malformed));
    let mut v = f.clone();
    v[8] += 1;
    assert_eq!(Header::parse(&v), Err(Malformed));
    let mut v = f.clone();
    v[4] = 0;
    assert_eq!(Header::parse(&v), Err(Malformed));
    // A fragment that is not first, at the start of a call.
    let mut v = f.clone();
    v[3] &= !pfc::FIRST_FRAG;
    assert_eq!(Assembler::new(&G).feed(&v), Err(Malformed));
    // A first fragment again in the middle of a call.
    let many = encode_call(
        &CallHead { kind: ptype::REQUEST, call_id: 6, context: 0, opnum: 1, object: None },
        &[0; 4000],
        MIN_FRAG,
        &G,
    );
    let mut asm = Assembler::new(&G);
    asm.feed(&many[0]).unwrap();
    assert_eq!(asm.feed(&many[0]), Err(Malformed));
    // Another call id.
    let mut asm = Assembler::new(&G);
    asm.feed(&many[0]).unwrap();
    let mut v = many[1].clone();
    v[12] = 7;
    assert_eq!(asm.feed(&v), Err(Malformed));
    // A body cut short.
    let mut v = f[..HEADER + 4].to_vec();
    let len = v.len() as u16;
    v[8..10].copy_from_slice(&len.to_le_bytes());
    assert_eq!(parse_body(&v).unwrap_err(), Malformed);
}

#[test]
fn faults() {
    let f = encode_fault(3, 0, NCA_S_UNK_IF, true, &G);
    let mut asm = Assembler::new(&G);
    assert_eq!(asm.feed(&f), Ok(Fed::Fault { status: NCA_S_UNK_IF, did_not_execute: true }));
    assert_eq!(from_fault(NCA_S_UNK_IF), RPC_S_UNKNOWN_IF);
    assert_eq!(from_fault(NCA_S_OP_RNG_ERROR), RPC_S_PROCNUM_OUT_OF_RANGE);
    assert_eq!(from_fault(5), 5);
}

// ---- NDR -------------------------------------------------------------------

/// A process: one flat memory, a bump allocator that tracks what is live
/// and fills new blocks with 0xCD so unzeroed use shows.
struct TestMem {
    base: u64,
    b: Vec<u8>,
    top: u64,
    live: Vec<(u64, u64)>,
}

impl TestMem {
    fn new() -> TestMem {
        TestMem { base: 0x10000, b: vec![0; 1 << 20], top: 0x10000, live: Vec::new() }
    }
    /// Place static data (a format string), not tracked.
    fn place(&mut self, bytes: &[u8]) -> u64 {
        let a = self.top.next_multiple_of(16);
        self.top = a + bytes.len() as u64;
        let o = (a - self.base) as usize;
        self.b[o..o + bytes.len()].copy_from_slice(bytes);
        a
    }
    fn get(&mut self, a: u64, n: usize) -> Vec<u8> {
        let mut v = vec![0; n];
        self.read(a, &mut v).unwrap();
        v
    }
    fn set64(&mut self, a: u64, v: u64) {
        self.put_u64(a, v).unwrap();
    }
}

impl Mem for TestMem {
    fn read(&mut self, addr: u64, out: &mut [u8]) -> Result<(), Fault> {
        let o = addr.checked_sub(self.base).ok_or(Fault(STATUS_ACCESS_VIOLATION))? as usize;
        let s = self.b.get(o..o + out.len()).ok_or(Fault(STATUS_ACCESS_VIOLATION))?;
        out.copy_from_slice(s);
        Ok(())
    }
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        let o = addr.checked_sub(self.base).ok_or(Fault(STATUS_ACCESS_VIOLATION))? as usize;
        let s = self.b.get_mut(o..o + data.len()).ok_or(Fault(STATUS_ACCESS_VIOLATION))?;
        s.copy_from_slice(data);
        Ok(())
    }
    fn alloc(&mut self, size: u64) -> Result<u64, Fault> {
        let a = self.top.next_multiple_of(16);
        self.top = a + size;
        let o = (a - self.base) as usize;
        self.b[o..o + size as usize].fill(0xCD);
        self.live.push((a, size));
        Ok(a)
    }
    fn free(&mut self, addr: u64) {
        let i = self.live.iter().position(|(a, _)| *a == addr).expect("free of a block not live");
        self.live.remove(i);
    }
}

/// One call through both halves: client marshal, server unmarshal, the
/// manager, server marshal and free, client unmarshal. Checks that the
/// server frees everything it allocated.
fn round_trip(
    mem: &mut TestMem,
    client: &Proc<Global>,
    server: &Proc<Global>,
    cstack: u64,
    manager: impl FnOnce(&mut TestMem, u64) -> u64,
) -> Result<u64, Fault> {
    let stub = client_marshal(client, mem, cstack)?;
    let sstack = mem.alloc_zeroed(u64::from(server.stack_size))?;
    let before = mem.live.len();
    server_unmarshal(server, mem, sstack, &stub)?;
    let ret = manager(mem, sstack);
    let reply = server_marshal(server, mem, sstack, ret)?;
    server_free(server, mem, sstack);
    assert_eq!(mem.live.len(), before, "server left blocks live: {:x?}", &mem.live[before..]);
    mem.free(sstack);
    client_unmarshal(client, mem, cstack, &reply)
}

/// An `/Oicf` procedure header as MIDL 8.01 writes it for x64: explicit
/// primitive handle at offset 0, `Oi_HAS_RPCFLAGS`, extensions with
/// `HasNewCorrDesc`.
fn oicf(procnum: u16, stack: u16, nparams: u8, params: &[u8]) -> Vec<u8> {
    let mut v = vec![0x00, 0x48, 0, 0, 0, 0];
    v.extend_from_slice(&procnum.to_le_bytes());
    v.extend_from_slice(&stack.to_le_bytes());
    v.extend_from_slice(&[0x32, 0x00, 0x00, 0x00]);
    v.extend_from_slice(&[0, 0, 0, 0, 0x46, nparams]);
    v.extend_from_slice(&[0x0a, 0x01, 0, 0, 0, 0, 0, 0, 0, 0]);
    v.extend_from_slice(params);
    v
}

fn p20(attrs: u16, offset: u16, ty: u16) -> [u8; 6] {
    let a = attrs.to_le_bytes();
    let o = offset.to_le_bytes();
    let t = ty.to_le_bytes();
    [a[0], a[1], o[0], o[1], t[0], t[1]]
}

/// An NDR64 procedure: explicit primitive handle at offset 0.
fn ndr64_proc(mem: &mut TestMem, stack: u32, params: &[(u64, u16, u32)]) -> u64 {
    let mut v = Vec::new();
    v.extend_from_slice(&0x0108_0040u32.to_le_bytes());
    v.extend_from_slice(&stack.to_le_bytes());
    v.extend_from_slice(&[0; 8]);
    v.extend_from_slice(&0u16.to_le_bytes());
    v.extend_from_slice(&0u16.to_le_bytes());
    v.extend_from_slice(&(params.len() as u16).to_le_bytes());
    v.extend_from_slice(&8u16.to_le_bytes());
    v.extend_from_slice(&[0x72, 0, 0, 0, 0, 0, 0, 0]);
    for (t, a, o) in params {
        v.extend_from_slice(&t.to_le_bytes());
        v.extend_from_slice(&a.to_le_bytes());
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(&o.to_le_bytes());
    }
    mem.place(&v)
}

fn ptr16(code: u8, flags: u8, pointee: u64) -> Vec<u8> {
    let mut v = vec![code, flags, 0, 0, 0, 0, 0, 0];
    v.extend_from_slice(&pointee.to_le_bytes());
    v
}

/// `long Add(handle_t h, [in] long a, [in] hyper b, [out] hyper *sum)`.
#[test]
fn base_types_both_syntaxes() {
    for ndr64 in [false, true] {
        let mut mem = TestMem::new();
        let proc = if ndr64 {
            let i32_ = mem.place(&[0x05]);
            let i64_ = mem.place(&[0x07]);
            let at =
                ndr64_proc(&mut mem, 40, &[(i32_, 0xc8, 8), (i64_, 0xc8, 16), (i64_, 0x150, 24), (i32_, 0xf0, 32)]);
            fmt64::parse_proc(&mut mem, at, &G).unwrap()
        } else {
            let mut params = Vec::new();
            params.extend_from_slice(&p20(0x48, 8, 0x08));
            params.extend_from_slice(&p20(0x48, 16, 0x0b));
            params.extend_from_slice(&p20(0x150, 24, 0x0b));
            params.extend_from_slice(&p20(0x70, 32, 0x08));
            let at = mem.place(&oicf(3, 40, 4, &params));
            let types = mem.place(&[0, 0]);
            fmt20::parse_proc(&mut mem, at, types, &G).unwrap()
        };
        assert_eq!(proc.handle, Handle::Explicit(0));
        let stack = mem.alloc_zeroed(40).unwrap();
        let sum = mem.alloc_zeroed(8).unwrap();
        mem.set64(stack + 8, 0xffff_ffff_0000_0005); // upper half undefined
        mem.set64(stack + 16, 0x1_0000_0000);
        mem.set64(stack + 24, sum);
        let stub = client_marshal(&proc, &mut mem, stack).unwrap();
        assert_eq!(stub, [5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        let r = round_trip(&mut mem, &proc, &proc, stack, |m, s| {
            let a = m.u32(s + 8).unwrap() as i32 as i64;
            let b = m.u64(s + 16).unwrap() as i64;
            let p = m.u64(s + 24).unwrap();
            m.set64(p, (a + b) as u64);
            (-2i64) as u64
        })
        .unwrap();
        assert_eq!(r as i64, -2);
        assert_eq!(mem.u64(sum).unwrap(), 0x1_0000_0005);
    }
}

/// `long Sum(h, [in, string] char *s, [in] long n, [in, size_is(n)] short *arr, [out] long *total)`.
#[test]
fn strings_and_conformant_arrays() {
    for ndr64 in [false, true] {
        let mut mem = TestMem::new();
        let proc = if ndr64 {
            let i32_ = mem.place(&[0x05]);
            let i16_ = mem.place(&[0x04]);
            let string = mem.place(&[0x63, 0, 1, 0]);
            let mut corr = vec![0, 0, 0, 0, 0x03, 0x05, 0, 0];
            corr.extend_from_slice(&16u32.to_le_bytes());
            let corr = mem.place(&corr);
            let mut arr = vec![0x41, 0x01, 0, 0, 2, 0, 0, 0];
            arr.extend_from_slice(&corr.to_le_bytes());
            arr.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
            arr.extend_from_slice(&i16_.to_le_bytes());
            let arr = mem.place(&arr);
            let at = ndr64_proc(
                &mut mem,
                48,
                &[(string, 0x10b, 8), (i32_, 0xc8, 16), (arr, 0x10b, 24), (i32_, 0x150, 32), (i32_, 0xf0, 40)],
            );
            fmt64::parse_proc(&mut mem, at, &G).unwrap()
        } else {
            // types: 0: C_CSTRING; 2: CARRAY of short sized by the long at 16.
            let types =
                mem.place(&[0x22, 0x5c, 0x1b, 0x01, 0x02, 0x00, 0x28, 0x00, 0x10, 0x00, 0x00, 0x00, 0x06, 0x5b, 0, 0]);
            let mut params = Vec::new();
            params.extend_from_slice(&p20(0x10b, 8, 0));
            params.extend_from_slice(&p20(0x48, 16, 0x08));
            params.extend_from_slice(&p20(0x10b, 24, 2));
            params.extend_from_slice(&p20(0x150, 32, 0x08));
            params.extend_from_slice(&p20(0x70, 40, 0x08));
            let at = mem.place(&oicf(1, 48, 5, &params));
            fmt20::parse_proc(&mut mem, at, types, &G).unwrap()
        };
        let stack = mem.alloc_zeroed(48).unwrap();
        let text = mem.place(b"hello\0");
        let arr = mem.place(&[1, 0, 2, 0, 3, 0]);
        let total = mem.alloc_zeroed(4).unwrap();
        mem.set64(stack + 8, text);
        mem.set64(stack + 16, 3);
        mem.set64(stack + 24, arr);
        mem.set64(stack + 32, total);
        if !ndr64 {
            let stub = client_marshal(&proc, &mut mem, stack).unwrap();
            assert_eq!(&stub[..18], &[6, 0, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, b'h', b'e', b'l', b'l', b'o', 0]);
            assert_eq!(&stub[18..], &[0, 0, 3, 0, 0, 0, 3, 0, 0, 0, 1, 0, 2, 0, 3, 0]);
        }
        let r = round_trip(&mut mem, &proc, &proc, stack, |m, s| {
            let text = m.u64(s + 8).unwrap();
            let n = m.u32(s + 16).unwrap() as u64;
            let arr = m.u64(s + 24).unwrap();
            let mut t = engine::strlen(m, text, false).unwrap();
            for i in 0..n {
                t += u64::from(m.u16(arr + 2 * i).unwrap());
            }
            let out = m.u64(s + 32).unwrap();
            m.write(out, &(t as u32).to_le_bytes()).unwrap();
            0
        })
        .unwrap();
        assert_eq!(r, 0);
        assert_eq!(mem.u32(total).unwrap(), 5 + 6);
        // A NULL [ref] array: the client raises before sending.
        mem.set64(stack + 24, 0);
        assert_eq!(client_marshal(&proc, &mut mem, stack).unwrap_err(), Fault::NULL_REF);
        // A size larger than the server's data: bad stub data.
        mem.set64(stack + 24, arr);
        let mut stub = client_marshal(&proc, &mut mem, stack).unwrap();
        stub.truncate(stub.len() - 2);
        let sstack = mem.alloc_zeroed(48).unwrap();
        let live = mem.live.len();
        assert_eq!(server_unmarshal(&proc, &mut mem, sstack, &stub).unwrap_err(), Fault::BAD_STUB);
        assert_eq!(mem.live.len(), live, "a failed unmarshal frees what it allocated");
    }
}

/// `struct S { long id; [unique, string] char *name; short tag; }` and
/// `long Swap(h, [in] S *in, [out] S **out)`: an embedded pointer, a
/// pointer to a pointer, and memory the manager allocates.
#[test]
fn structures_and_pointers() {
    for ndr64 in [false, true] {
        let mut mem = TestMem::new();
        let proc = if ndr64 {
            let string = mem.place(&[0x63, 0, 1, 0]);
            let up_string = mem.place(&ptr16(0x21, 0x08, string));
            let mut s = vec![0x35, 0x07, 0x03, 0, 24, 0, 0, 0];
            s.extend_from_slice(&[0; 16]);
            s.extend_from_slice(&up_string.to_le_bytes());
            for m in
                [[0x05u8, 0, 0, 0], [0x90, 0, 4, 0], [0x14, 0, 0, 0], [0x04, 0, 0, 0], [0x90, 0, 6, 0], [0x93, 0, 0, 0]]
            {
                s.extend_from_slice(&m);
                s.extend_from_slice(&[0; 4]);
            }
            let st = mem.place(&s);
            let up = mem.place(&ptr16(0x21, 0, st));
            let rp = mem.place(&ptr16(0x20, 0x14, up));
            let i32_ = mem.place(&[0x05]);
            let at = ndr64_proc(&mut mem, 32, &[(st, 0x10b, 8), (rp, 0x2013, 16), (i32_, 0xf0, 24)]);
            fmt64::parse_proc(&mut mem, at, &G).unwrap()
        } else {
            // 0: S (bogus: long, pad4, pointer, short, pad6), its pointer
            // layout at 14; 18: RP -> 22: UP -> S.
            let types = mem.place(&[
                0x1a, 0x07, 0x18, 0x00, 0x00, 0x00, 0x08, 0x00, // header, pointer layout at 6+8
                0x08, 0x40, 0x36, 0x06, 0x42, 0x5b, // members
                0x12, 0x08, 0x22, 0x5c, // pointer layout: unique string
                0x11, 0x14, 0x02, 0x00, // 18: RP -> 22
                0x12, 0x00, 0xe8, 0xff, // 22: UP -> 0 (24 - 24)
            ]);
            let mut params = Vec::new();
            params.extend_from_slice(&p20(0x10b, 8, 0));
            params.extend_from_slice(&p20(0x2013, 16, 18));
            params.extend_from_slice(&p20(0x70, 24, 0x08));
            let at = mem.place(&oicf(2, 32, 3, &params));
            fmt20::parse_proc(&mut mem, at, types, &G).unwrap()
        };
        let stack = mem.alloc_zeroed(32).unwrap();
        let name = mem.place(b"in\0");
        let s_in = mem.alloc_zeroed(24).unwrap();
        mem.write(s_in, &7u32.to_le_bytes()).unwrap();
        mem.set64(s_in + 8, name);
        mem.write(s_in + 16, &(-3i16).to_le_bytes()).unwrap();
        let out = mem.alloc(8).unwrap(); // the caller's S *, uninitialized
        mem.set64(stack + 8, s_in);
        mem.set64(stack + 16, out);
        let r = round_trip(&mut mem, &proc, &proc, stack, |m, s| {
            let sin = m.u64(s + 8).unwrap();
            let id = m.u32(sin).unwrap();
            let name = m.u64(sin + 8).unwrap();
            let tag = m.u16(sin + 16).unwrap();
            assert_eq!(m.get(name, 3), b"in\0");
            let ns = m.alloc_zeroed(24).unwrap();
            let nn = m.alloc(4).unwrap();
            m.write(nn, b"out\0").unwrap();
            m.write(ns, &(id + 1).to_le_bytes()).unwrap();
            m.set64(ns + 8, nn);
            m.write(ns + 16, &tag.wrapping_sub(1).to_le_bytes()).unwrap();
            let pp = m.u64(s + 16).unwrap();
            m.set64(pp, ns);
            1
        })
        .unwrap();
        assert_eq!(r, 1);
        let ns = mem.u64(out).unwrap();
        assert_eq!(mem.u32(ns).unwrap(), 8);
        assert_eq!(mem.u16(ns + 16).unwrap() as i16, -4);
        let nn = mem.u64(ns + 8).unwrap();
        assert_eq!(mem.get(nn, 4), b"out\0");
        // The client's new memory came from its allocator: ns and nn.
        assert!(mem.live.iter().any(|(a, _)| *a == ns) && mem.live.iter().any(|(a, _)| *a == nn));
        // A NULL embedded unique pointer travels as NULL.
        mem.set64(s_in + 8, 0);
        round_trip(&mut mem, &proc, &proc, stack, |m, s| {
            let sin = m.u64(s + 8).unwrap();
            assert_eq!(m.u64(sin + 8).unwrap(), 0);
            0
        })
        .unwrap();
        assert_eq!(mem.u64(out).unwrap(), 0);
    }
}

/// `struct U { long kind; union switch(kind) { case 0: long l; case 1: char c[8]; } }`,
/// `long Fill(h, [in] U *u, [in] long max, [out, size_is(max), length_is(*len)] byte *buf, [out] long *len)`.
#[test]
fn unions_and_varying_arrays() {
    for ndr64 in [false, true] {
        let mut mem = TestMem::new();
        let proc = if ndr64 {
            let i32_ = mem.place(&[0x05]);
            let u8_ = mem.place(&[0x01]);
            let chars = mem.place(&[0x40, 0, 0, 0, 8, 0, 0, 0]);
            let mut u = vec![0x50, 0x03, 0, 0x05, 4, 0, 0, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 2, 0, 0, 0];
            for (case, t) in [(0i64, i32_), (1, chars)] {
                u.extend_from_slice(&case.to_le_bytes());
                u.extend_from_slice(&t.to_le_bytes());
                u.extend_from_slice(&[0; 8]);
            }
            u.extend_from_slice(&u32::MAX.to_le_bytes());
            let u = mem.place(&u);
            let mut c = vec![0, 0, 0, 0, 0x03, 0x05, 0, 0];
            c.extend_from_slice(&16u32.to_le_bytes());
            let conf = mem.place(&c);
            let mut v = vec![0, 0, 0, 0, 0x04, 0x05, 0x05, 0, 0x03, 0x07, 0, 0];
            v.extend_from_slice(&32u32.to_le_bytes());
            let var = mem.place(&v);
            let mut a = vec![0x43, 0, 0, 0, 1, 0, 0, 0];
            a.extend_from_slice(&conf.to_le_bytes());
            a.extend_from_slice(&var.to_le_bytes());
            let a = mem.place(&a);
            let _ = u8_;
            let at = ndr64_proc(
                &mut mem,
                48,
                &[(u, 0x10b, 8), (i32_, 0xc8, 16), (a, 0x113, 24), (i32_, 0x150, 32), (i32_, 0xf0, 40)],
            );
            fmt64::parse_proc(&mut mem, at, &G).unwrap()
        } else {
            // 0: union; 22: its char[8] arm; 28: CVARRAY.
            let types = mem.place(&[
                0x2a, 0x48, 0x08, 0x00, 0x02, 0x30, // union: long switch, body at 4, 8 bytes, 2 arms
                0x00, 0x00, 0x00, 0x00, 0x08, 0x80, // case 0: long
                0x01, 0x00, 0x00, 0x00, 0x06, 0x00, // case 1: +6 -> 22
                0xff, 0xff, // no default
                0x00, 0x00, // pad
                0x1d, 0x00, 0x08, 0x00, 0x02, 0x5b, // 22: SMFARRAY char[8]
                0x1c, 0x00, 0x01, 0x00, // 28: CVARRAY of bytes
                0x28, 0x00, 0x10, 0x00, 0x00, 0x00, // size: long at 16
                0x28, 0x54, 0x20, 0x00, 0x00, 0x00, // length: *(long *) at 32
                0x01, 0x5b,
            ]);
            let mut params = Vec::new();
            params.extend_from_slice(&p20(0x10b, 8, 0));
            params.extend_from_slice(&p20(0x48, 16, 0x08));
            params.extend_from_slice(&p20(0x113, 24, 28));
            params.extend_from_slice(&p20(0x150, 32, 0x08));
            params.extend_from_slice(&p20(0x70, 40, 0x08));
            let at = mem.place(&oicf(4, 48, 5, &params));
            fmt20::parse_proc(&mut mem, at, types, &G).unwrap()
        };
        let stack = mem.alloc_zeroed(48).unwrap();
        let u = mem.alloc_zeroed(12).unwrap();
        mem.write(u, &1u32.to_le_bytes()).unwrap();
        mem.write(u + 4, b"abcdefgh").unwrap();
        let buf = mem.alloc(16).unwrap();
        let len = mem.alloc(4).unwrap();
        mem.set64(stack + 8, u);
        mem.set64(stack + 16, 16);
        mem.set64(stack + 24, buf);
        mem.set64(stack + 32, len);
        round_trip(&mut mem, &proc, &proc, stack, |m, s| {
            let u = m.u64(s + 8).unwrap();
            assert_eq!(m.u32(u).unwrap(), 1);
            let text = m.get(u + 4, 8);
            let b = m.u64(s + 24).unwrap();
            m.write(b, &text[..5]).unwrap();
            let l = m.u64(s + 32).unwrap();
            m.write(l, &5u32.to_le_bytes()).unwrap();
            0
        })
        .unwrap();
        assert_eq!(mem.u32(len).unwrap(), 5);
        assert_eq!(mem.get(buf, 5), b"abcde");
        // Case 0 carries a long; a case without an arm and no default
        // is RPC_S_INVALID_TAG.
        mem.write(u, &0u32.to_le_bytes()).unwrap();
        mem.write(u + 4, &0x1234_5678u32.to_le_bytes()).unwrap();
        round_trip(&mut mem, &proc, &proc, stack, |m, s| {
            let u = m.u64(s + 8).unwrap();
            assert_eq!(m.u32(u + 4).unwrap(), 0x1234_5678);
            let l = m.u64(s + 32).unwrap();
            m.write(l, &0u32.to_le_bytes()).unwrap();
            0
        })
        .unwrap();
        mem.write(u, &9u32.to_le_bytes()).unwrap();
        assert_eq!(client_marshal(&proc, &mut mem, stack).unwrap_err(), Fault(RPC_S_INVALID_TAG));
        // A length over the size is RPC_S_INVALID_BOUND at the server.
        mem.write(u, &1u32.to_le_bytes()).unwrap();
        let r = round_trip(&mut mem, &proc, &proc, stack, |m, s| {
            let l = m.u64(s + 32).unwrap();
            m.write(l, &17u32.to_le_bytes()).unwrap();
            0
        });
        assert_eq!(r.unwrap_err(), Fault::BOUND);
    }
}

#[test]
fn unsupported_codes_fail_visibly() {
    let mut mem = TestMem::new();
    // FC_IP (an interface pointer) as a parameter type.
    let types = mem.place(&[0x2f, 0x5a, 0, 0]);
    let at = mem.place(&oicf(0, 16, 1, &p20(0x0b, 8, 0)));
    let e = fmt20::parse_proc(&mut mem, at, types, &G).unwrap_err();
    assert_eq!((e.fault, e.code, e.at), (Fault::UNSUPPORTED, 0x2f, types));
    // A NDR64 OP_PLUS in a size expression.
    let mut c = vec![0, 0, 0, 0, 0x04, 0x0e, 0x05, 0];
    c.extend_from_slice(&[0x03, 0x05, 0, 0, 16, 0, 0, 0]);
    let corr = mem.place(&c);
    let i16_ = mem.place(&[0x04]);
    let mut arr = vec![0x41, 0x01, 0, 0, 2, 0, 0, 0];
    arr.extend_from_slice(&corr.to_le_bytes());
    arr.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
    arr.extend_from_slice(&i16_.to_le_bytes());
    let arr = mem.place(&arr);
    let at = ndr64_proc(&mut mem, 16, &[(arr, 0x10b, 8)]);
    let e = fmt64::parse_proc(&mut mem, at, &G).unwrap_err();
    assert_eq!((e.fault, e.code), (Fault::UNSUPPORTED, 0x0e));
}

#[test]
fn enum16_range() {
    let mut mem = TestMem::new();
    let at = mem.place(&oicf(0, 16, 1, &p20(0x48, 8, 0x0d)));
    let types = mem.place(&[0, 0]);
    let proc = fmt20::parse_proc(&mut mem, at, types, &G).unwrap();
    let stack = mem.alloc_zeroed(16).unwrap();
    mem.set64(stack + 8, 0x7fff);
    assert_eq!(client_marshal(&proc, &mut mem, stack).unwrap(), [0xff, 0x7f]);
    mem.set64(stack + 8, 0x8000);
    assert_eq!(client_marshal(&proc, &mut mem, stack).unwrap_err(), Fault(ndr::RPC_X_ENUM_VALUE_OUT_OF_RANGE));
}
