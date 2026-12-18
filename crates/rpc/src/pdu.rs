//! Connection-oriented PDUs (C706 chapter 12; MS-RPCE 2.2.2): the wire
//! format of minwine's ncalrpc (D964). Little-endian, ASCII, IEEE data
//! representation only: both ends are minwine processes on one machine.
//!
//! Each fragment travels as one message of a message-mode named pipe, so
//! a fragment is always read whole; [`Assembler`] joins the fragments of a
//! call.

use alloc::vec::Vec;

use crate::status::*;
use crate::{Alloc, NDR20, NDR64, SyntaxId, Uuid};

/// `PTYPE` values (C706 12.6.3.1).
pub mod ptype {
    pub const REQUEST: u8 = 0;
    pub const RESPONSE: u8 = 2;
    pub const FAULT: u8 = 3;
    pub const BIND: u8 = 11;
    pub const BIND_ACK: u8 = 12;
    pub const BIND_NAK: u8 = 13;
    pub const ALTER_CONTEXT: u8 = 14;
    pub const ALTER_CONTEXT_RESP: u8 = 15;
    pub const SHUTDOWN: u8 = 17;
    pub const CO_CANCEL: u8 = 18;
    pub const ORPHANED: u8 = 19;
}

/// `pfc_flags` (C706 12.6.3.1).
pub mod pfc {
    pub const FIRST_FRAG: u8 = 0x01;
    pub const LAST_FRAG: u8 = 0x02;
    pub const PENDING_CANCEL: u8 = 0x04;
    pub const CONC_MPX: u8 = 0x10;
    pub const DID_NOT_EXECUTE: u8 = 0x20;
    pub const MAYBE: u8 = 0x40;
    pub const OBJECT_UUID: u8 = 0x80;
}

/// The common header's size.
pub const HEADER: usize = 16;
/// `packed_drep`: little-endian integers, ASCII characters, IEEE floats.
pub const DREP: [u8; 4] = [0x10, 0, 0, 0];
/// The fragment size each end offers (`max_xmit_frag`, `max_recv_frag`):
/// MS-RPCE's minimum for connection-oriented transports is 1432; Windows'
/// LRPC is not CO, so the size is minwine's choice (D964).
pub const MAX_FRAG: u16 = 4280;
/// The smallest fragment size an end may announce (MS-RPCE 3.3.1.5.3:
/// "MUST NOT be less than 1432").
pub const MIN_FRAG: u16 = 1432;

/// The results of a presentation context (C706 12.6.3.1 `p_cont_def_result_t`).
pub mod result {
    pub const ACCEPTANCE: u16 = 0;
    pub const USER_REJECTION: u16 = 1;
    pub const PROVIDER_REJECTION: u16 = 2;
}

/// Why a context was rejected (`p_provider_reason_t`).
pub mod reason {
    pub const NOT_SPECIFIED: u16 = 0;
    pub const ABSTRACT_SYNTAX_NOT_SUPPORTED: u16 = 1;
    pub const PROPOSED_TRANSFER_SYNTAXES_NOT_SUPPORTED: u16 = 2;
    pub const LOCAL_LIMIT_EXCEEDED: u16 = 3;
}

/// A malformed PDU: the receiver ends the connection (C706 12.4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

impl Malformed {
    /// The status a client reports for it.
    pub fn status(self) -> u32 {
        RPC_S_PROTOCOL_ERROR
    }
}

/// The common header (C706 12.6.3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub ptype: u8,
    pub flags: u8,
    pub frag_len: u16,
    pub auth_len: u16,
    pub call_id: u32,
}

impl Header {
    /// Read and check the header of a whole fragment `b`.
    pub fn parse(b: &[u8]) -> Result<Header, Malformed> {
        let mut c = Cur::new(b, 0);
        let (major, minor, ptype, flags) = (c.u8()?, c.u8()?, c.u8()?, c.u8()?);
        let drep = c.take(DREP.len())?;
        if major != 5 || minor != 0 || drep.first() != DREP.first() {
            return Err(Malformed);
        }
        let h = Header { ptype, flags, frag_len: c.u16()?, auth_len: c.u16()?, call_id: c.u32()? };
        if usize::from(h.frag_len) != b.len() {
            return Err(Malformed);
        }
        Ok(h)
    }

    /// The header's 16 bytes.
    fn bytes(&self) -> [u8; HEADER] {
        let mut out = [0u8; HEADER];
        let fields = [5, 0, self.ptype, self.flags]
            .into_iter()
            .chain(DREP)
            .chain(self.frag_len.to_le_bytes())
            .chain(self.auth_len.to_le_bytes())
            .chain(self.call_id.to_le_bytes());
        for (d, v) in out.iter_mut().zip(fields) {
            *d = v;
        }
        out
    }

    fn write<A: Alloc>(&self, out: &mut Vec<u8, A>) {
        out.extend_from_slice(&self.bytes());
    }
}

/// A byte cursor over a fragment.
struct Cur<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Cur<'a> {
    fn new(b: &'a [u8], at: usize) -> Cur<'a> {
        Cur { b, at }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], Malformed> {
        let s = self.b.get(self.at..self.at.checked_add(n).ok_or(Malformed)?).ok_or(Malformed)?;
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Malformed> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Malformed> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, Malformed> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn syntax(&mut self) -> Result<SyntaxId, Malformed> {
        SyntaxId::from_bytes(self.take(20)?).ok_or(Malformed)
    }
    fn align(&mut self, n: usize) {
        self.at = self.at.next_multiple_of(n);
    }
}

/// The authentication a client asked for, carried in the `sec_trailer`
/// of its bind (D966): `auth_type` is the authentication service,
/// `auth_level` the level, and the four-byte `auth_value` the
/// impersonation level of its quality of service. No credential travels:
/// minwine has no security boundary (D89).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Auth {
    pub service: u8,
    pub level: u8,
    pub impersonation: u32,
}

const AUTH_VALUE: usize = 4;
const SEC_TRAILER: usize = 8;

/// One presentation context of a bind or alter_context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context<A: Alloc> {
    pub id: u16,
    pub abstract_syntax: SyntaxId,
    pub transfer: Vec<SyntaxId, A>,
}

/// A bind or alter_context PDU's body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bind<A: Alloc> {
    pub max_xmit: u16,
    pub max_recv: u16,
    pub assoc_group: u32,
    pub contexts: Vec<Context<A>, A>,
    pub auth: Option<Auth>,
}

/// One presentation context result of a bind_ack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtxResult {
    pub result: u16,
    pub reason: u16,
    pub transfer: SyntaxId,
}

/// A bind_ack or alter_context_resp PDU's body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindAck<A: Alloc> {
    pub max_xmit: u16,
    pub max_recv: u16,
    pub assoc_group: u32,
    /// `sec_addr`: the secondary address (the port), NUL included.
    pub sec_addr: Vec<u8, A>,
    pub results: Vec<CtxResult, A>,
}

/// A request, response or fault fragment's body, borrowing its stub data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body<'a> {
    Request { alloc_hint: u32, context: u16, opnum: u16, object: Option<Uuid>, stub: &'a [u8] },
    Response { alloc_hint: u32, context: u16, stub: &'a [u8] },
    Fault { context: u16, status: u32, did_not_execute: bool },
}

/// The stub data of a fragment ends before its authentication trailer.
fn body_end(h: &Header, len: usize) -> Result<usize, Malformed> {
    if h.auth_len == 0 {
        return Ok(len);
    }
    let end = len.checked_sub(usize::from(h.auth_len) + SEC_TRAILER).ok_or(Malformed)?;
    Ok(end)
}

/// Parse a request, response or fault fragment.
pub fn parse_body(b: &[u8]) -> Result<(Header, Body<'_>), Malformed> {
    let h = Header::parse(b)?;
    let end = body_end(&h, b.len())?;
    let b = &b[..end];
    let mut c = Cur::new(b, HEADER);
    let body = match h.ptype {
        ptype::REQUEST => {
            let alloc_hint = c.u32()?;
            let context = c.u16()?;
            let opnum = c.u16()?;
            let object = if h.flags & pfc::OBJECT_UUID != 0 {
                Some(Uuid::from_bytes(c.take(16)?.try_into().map_err(|_| Malformed)?))
            } else {
                None
            };
            Body::Request { alloc_hint, context, opnum, object, stub: &b[c.at..] }
        }
        ptype::RESPONSE => {
            let alloc_hint = c.u32()?;
            let context = c.u16()?;
            c.take(2)?;
            Body::Response { alloc_hint, context, stub: &b[c.at..] }
        }
        ptype::FAULT => {
            c.u32()?;
            let context = c.u16()?;
            c.take(2)?;
            let status = c.u32()?;
            Body::Fault { context, status, did_not_execute: h.flags & pfc::DID_NOT_EXECUTE != 0 }
        }
        _ => return Err(Malformed),
    };
    Ok((h, body))
}

/// The `frag_length` of the common header that starts `head` (the first
/// [`HEADER`] bytes of a fragment being received); `None` when `head` is
/// shorter.
pub fn frag_len(head: &[u8]) -> Option<usize> {
    let mut c = Cur::new(head, 0);
    c.take(4).and(c.take(DREP.len())).ok()?;
    c.u16().ok().map(usize::from)
}

fn finish<A: Alloc>(mut out: Vec<u8, A>, auth_len: u16) -> Vec<u8, A> {
    let mut c = Cur::new(&out, 0);
    let fields = (c.take(2).and(c.u8()), c.u8(), c.take(DREP.len()).and(c.take(4)).and(c.u32()));
    if let (Ok(ptype), Ok(flags), Ok(call_id)) = fields {
        let h = Header { ptype, flags, frag_len: out.len() as u16, auth_len, call_id };
        out[..HEADER].copy_from_slice(&h.bytes());
    }
    out
}

fn start<A: Alloc>(ptype: u8, flags: u8, call_id: u32, a: &A) -> Vec<u8, A> {
    let mut out = Vec::new_in(a.clone());
    Header { ptype, flags, frag_len: 0, auth_len: 0, call_id }.write(&mut out);
    out
}

/// Encode a bind (`ptype::BIND`) or alter_context (`ptype::ALTER_CONTEXT`).
pub fn encode_bind<A: Alloc>(kind: u8, call_id: u32, bind: &Bind<A>, a: &A) -> Vec<u8, A> {
    let mut out = start(kind, pfc::FIRST_FRAG | pfc::LAST_FRAG, call_id, a);
    out.extend_from_slice(&bind.max_xmit.to_le_bytes());
    out.extend_from_slice(&bind.max_recv.to_le_bytes());
    out.extend_from_slice(&bind.assoc_group.to_le_bytes());
    out.extend_from_slice(&[bind.contexts.len() as u8, 0, 0, 0]);
    for ctx in &bind.contexts {
        out.extend_from_slice(&ctx.id.to_le_bytes());
        out.extend_from_slice(&[ctx.transfer.len() as u8, 0]);
        out.extend_from_slice(&ctx.abstract_syntax.to_bytes());
        for t in &ctx.transfer {
            out.extend_from_slice(&t.to_bytes());
        }
    }
    let mut auth_len = 0;
    if let Some(auth) = bind.auth {
        let pad = out.len().next_multiple_of(4) - out.len();
        out.extend(core::iter::repeat_n(0, pad));
        out.extend_from_slice(&[auth.service, auth.level, pad as u8, 0]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&auth.impersonation.to_le_bytes());
        auth_len = AUTH_VALUE as u16;
    }
    finish(out, auth_len)
}

/// Parse a bind or alter_context.
pub fn parse_bind<A: Alloc>(b: &[u8], a: &A) -> Result<(Header, Bind<A>), Malformed> {
    let h = Header::parse(b)?;
    if h.ptype != ptype::BIND && h.ptype != ptype::ALTER_CONTEXT {
        return Err(Malformed);
    }
    let end = body_end(&h, b.len())?;
    let mut c = Cur::new(&b[..end], HEADER);
    let max_xmit = c.u16()?;
    let max_recv = c.u16()?;
    let assoc_group = c.u32()?;
    let n = c.u8()?;
    c.take(3)?;
    let mut contexts = Vec::new_in(a.clone());
    for _ in 0..n {
        let id = c.u16()?;
        let nt = c.u8()?;
        c.u8()?;
        let abstract_syntax = c.syntax()?;
        let mut transfer = Vec::new_in(a.clone());
        for _ in 0..nt {
            transfer.push(c.syntax()?);
        }
        contexts.push(Context { id, abstract_syntax, transfer });
    }
    let auth = if h.auth_len == 0 {
        None
    } else {
        let mut t = Cur::new(b, end);
        let service = t.u8()?;
        let level = t.u8()?;
        t.take(6)?;
        let value = t.take(usize::from(h.auth_len))?;
        let impersonation = value.get(..4).map_or(0, |v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
        Some(Auth { service, level, impersonation })
    };
    Ok((h, Bind { max_xmit, max_recv, assoc_group, contexts, auth }))
}

/// Encode a bind_ack (`ptype::BIND_ACK`) or alter_context_resp.
pub fn encode_bind_ack<A: Alloc>(kind: u8, call_id: u32, ack: &BindAck<A>, a: &A) -> Vec<u8, A> {
    let mut out = start(kind, pfc::FIRST_FRAG | pfc::LAST_FRAG, call_id, a);
    out.extend_from_slice(&ack.max_xmit.to_le_bytes());
    out.extend_from_slice(&ack.max_recv.to_le_bytes());
    out.extend_from_slice(&ack.assoc_group.to_le_bytes());
    out.extend_from_slice(&(ack.sec_addr.len() as u16).to_le_bytes());
    out.extend_from_slice(&ack.sec_addr);
    let pad = out.len().next_multiple_of(4) - out.len();
    out.extend(core::iter::repeat_n(0, pad));
    out.extend_from_slice(&[ack.results.len() as u8, 0, 0, 0]);
    for r in &ack.results {
        out.extend_from_slice(&r.result.to_le_bytes());
        out.extend_from_slice(&r.reason.to_le_bytes());
        out.extend_from_slice(&r.transfer.to_bytes());
    }
    finish(out, 0)
}

/// Parse a bind_ack or alter_context_resp.
pub fn parse_bind_ack<A: Alloc>(b: &[u8], a: &A) -> Result<(Header, BindAck<A>), Malformed> {
    let h = Header::parse(b)?;
    if h.ptype != ptype::BIND_ACK && h.ptype != ptype::ALTER_CONTEXT_RESP {
        return Err(Malformed);
    }
    let mut c = Cur::new(b, HEADER);
    let max_xmit = c.u16()?;
    let max_recv = c.u16()?;
    let assoc_group = c.u32()?;
    let n = usize::from(c.u16()?);
    let mut sec_addr = Vec::new_in(a.clone());
    sec_addr.extend_from_slice(c.take(n)?);
    c.align(4);
    let count = c.u8()?;
    c.take(3)?;
    let mut results = Vec::new_in(a.clone());
    for _ in 0..count {
        let result = c.u16()?;
        let reason = c.u16()?;
        let transfer = c.syntax()?;
        results.push(CtxResult { result, reason, transfer });
    }
    Ok((h, BindAck { max_xmit, max_recv, assoc_group, sec_addr, results }))
}

/// Encode a bind_nak with its reason (C706 12.6.4.5).
pub fn encode_bind_nak<A: Alloc>(call_id: u32, reason: u16, a: &A) -> Vec<u8, A> {
    let mut out = start(ptype::BIND_NAK, pfc::FIRST_FRAG | pfc::LAST_FRAG, call_id, a);
    out.extend_from_slice(&reason.to_le_bytes());
    // One supported protocol version: 5.0.
    out.extend_from_slice(&[1, 5, 0]);
    finish(out, 0)
}

/// The reason of a bind_nak.
pub fn parse_bind_nak(b: &[u8]) -> Result<u16, Malformed> {
    let h = Header::parse(b)?;
    if h.ptype != ptype::BIND_NAK {
        return Err(Malformed);
    }
    Cur::new(b, HEADER).u16()
}

/// Encode a fault (C706 12.6.4.7).
pub fn encode_fault<A: Alloc>(call_id: u32, context: u16, status: u32, did_not_execute: bool, a: &A) -> Vec<u8, A> {
    let flags = pfc::FIRST_FRAG | pfc::LAST_FRAG | if did_not_execute { pfc::DID_NOT_EXECUTE } else { 0 };
    let mut out = start(ptype::FAULT, flags, call_id, a);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&context.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&status.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    finish(out, 0)
}

/// Split a request's or response's stub data into fragments no longer
/// than `max_frag`, each fragment's stub data but the last a multiple of
/// eight bytes so the NDR alignment holds across them (C706 12.6.2).
/// `object` is only for requests.
/// The fixed fields of a request's or response's fragments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallHead {
    pub kind: u8,
    pub call_id: u32,
    pub context: u16,
    pub opnum: u16,
    pub object: Option<Uuid>,
}

pub fn encode_call<A: Alloc>(head: &CallHead, stub: &[u8], max_frag: u16, a: &A) -> Vec<Vec<u8, A>, A> {
    let CallHead { kind, call_id, context, opnum, object } = *head;
    let fixed = HEADER + 8 + if object.is_some() { 16 } else { 0 };
    let room = (usize::from(max_frag.max(MIN_FRAG)) - fixed) & !7;
    let mut frags = Vec::new_in(a.clone());
    let mut at = 0;
    loop {
        let n = (stub.len() - at).min(room);
        let mut flags = 0;
        if at == 0 {
            flags |= pfc::FIRST_FRAG;
        }
        if at + n == stub.len() {
            flags |= pfc::LAST_FRAG;
        }
        if object.is_some() {
            flags |= pfc::OBJECT_UUID;
        }
        let mut out = start(kind, flags, call_id, a);
        out.extend_from_slice(&((stub.len() - at) as u32).to_le_bytes());
        out.extend_from_slice(&context.to_le_bytes());
        if kind == ptype::REQUEST {
            out.extend_from_slice(&opnum.to_le_bytes());
            if let Some(o) = object {
                out.extend_from_slice(&o.to_bytes());
            }
        } else {
            out.extend_from_slice(&[0, 0]);
        }
        out.extend_from_slice(&stub[at..at + n]);
        frags.push(finish(out, 0));
        at += n;
        if at == stub.len() {
            return frags;
        }
    }
}

/// A call's stub data, joined from its fragments.
#[derive(Debug)]
pub struct Assembler<A: Alloc> {
    pub call_id: u32,
    pub ptype: u8,
    pub context: u16,
    pub opnum: u16,
    pub object: Option<Uuid>,
    pub stub: Vec<u8, A>,
    started: bool,
}

/// What [`Assembler::feed`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fed {
    /// More fragments follow.
    More,
    /// The last fragment arrived: the stub data is whole.
    Done,
    /// A fault for the call.
    Fault { status: u32, did_not_execute: bool },
}

/// The most stub data a call may carry in all (the `MaxRpcSize` default is
/// unlimited; this bounds a broken peer's allocation, D964).
pub const MAX_STUB: usize = 64 << 20;

impl<A: Alloc> Assembler<A> {
    pub fn new(a: &A) -> Assembler<A> {
        Assembler {
            call_id: 0,
            ptype: 0,
            context: 0,
            opnum: 0,
            object: None,
            stub: Vec::new_in(a.clone()),
            started: false,
        }
    }

    /// Add one request, response or fault fragment. A fragment of another
    /// call, a first fragment in the middle of a call, or a later one
    /// before the first, is a protocol error.
    pub fn feed(&mut self, frag: &[u8]) -> Result<Fed, Malformed> {
        let (h, body) = parse_body(frag)?;
        let first = h.flags & pfc::FIRST_FRAG != 0;
        if first == self.started {
            return Err(Malformed);
        }
        if self.started && (h.call_id != self.call_id || h.ptype != self.ptype) {
            return Err(Malformed);
        }
        let stub = match body {
            Body::Fault { status, did_not_execute, .. } => return Ok(Fed::Fault { status, did_not_execute }),
            Body::Request { context, opnum, object, stub, .. } => {
                if first {
                    (self.context, self.opnum, self.object) = (context, opnum, object);
                }
                stub
            }
            Body::Response { context, stub, .. } => {
                if first {
                    self.context = context;
                }
                stub
            }
        };
        if first {
            (self.call_id, self.ptype, self.started) = (h.call_id, h.ptype, true);
        }
        if self.stub.len() + stub.len() > MAX_STUB {
            return Err(Malformed);
        }
        self.stub.extend_from_slice(stub);
        Ok(if h.flags & pfc::LAST_FRAG != 0 { Fed::Done } else { Fed::More })
    }
}

/// The transfer syntax a server takes from those a context offers: NDR64
/// when offered and the server has it, else NDR 2.0 (D965: the x64
/// runtime's preference), else none.
pub fn choose_syntax(offered: &[SyntaxId], server: &[SyntaxId]) -> Option<SyntaxId> {
    [NDR64, NDR20].into_iter().find(|s| offered.contains(s) && server.contains(s))
}

/// The result for one offered context: `interface` gives the server's
/// transfer syntaxes for an abstract syntax it has registered (an
/// interface matches by UUID and major version, its minor version at least
/// the client's, C706 12.6.3.1, [`interface_matches`]), or `None`.
pub fn negotiate(offered: &[SyntaxId], interface: Option<&[SyntaxId]>) -> CtxResult {
    let reject = |reason| CtxResult { result: result::PROVIDER_REJECTION, reason, transfer: SyntaxId::default() };
    let Some(server) = interface else { return reject(reason::ABSTRACT_SYNTAX_NOT_SUPPORTED) };
    match choose_syntax(offered, server) {
        Some(t) => CtxResult { result: result::ACCEPTANCE, reason: 0, transfer: t },
        None => reject(reason::PROPOSED_TRANSFER_SYNTAXES_NOT_SUPPORTED),
    }
}

/// Does a registered interface `server` match an offered abstract syntax
/// `client`?
pub fn interface_matches(server: SyntaxId, client: SyntaxId) -> bool {
    server.uuid == client.uuid && server.major == client.major && server.minor >= client.minor
}

/// The status a client reports for a rejected context.
pub fn rejection_status(r: &CtxResult) -> u32 {
    match r.reason {
        reason::PROPOSED_TRANSFER_SYNTAXES_NOT_SUPPORTED => RPC_S_UNSUPPORTED_TRANS_SYN,
        _ => RPC_S_UNKNOWN_IF,
    }
}
