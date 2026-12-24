//! Binding handles, the pipe transport, client associations and the
//! management calls (D964, D966).
//!
//! An `RPC_BINDING_HANDLE` is the address of one of this DLL's [`Obj`]s,
//! checked against the table of live handles before use: a client binding
//! from `RpcBindingFromStringBinding`, or the server's handle for one call
//! (passed to the manager routine, valid while the call runs).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::{Ptr, SPtr};

use guest_common::field;
use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use rpc::pdu::{self, Assembler, Auth, Bind, Context, Fed, ptype};
use rpc::status::*;
use rpc::{SyntaxId, Uuid};

use crate::abi::{RpcInterface, RpcProtseqEndpoint, RpcSecurityQos};
use crate::imports::{self as k, ProcessHeap};
use crate::{Bytes, Units, bytes, heap, units};

/// A client binding.
#[derive(Debug)]
pub(crate) struct Client {
    pub protseq: Units,
    pub addr: Units,
    pub endpoint: Units,
    pub options: Units,
    pub object: Uuid,
    pub auth: Option<Auth>,
    /// Idle connections to the endpoint.
    pub idle: Vec<Conn, ProcessHeap>,
    /// Whether a failure to reach the server was logged (once per binding).
    pub logged: bool,
}

/// The server's handle for the call in progress.
#[cfg_attr(target_arch = "x86", allow(dead_code))] // the rest is for the stubs and the server (D1148)
#[derive(Debug)]
pub(crate) struct Call {
    pub pipe: u64,
    pub object: Option<Uuid>,
    pub iface: SyntaxId,
    pub opnum: u16,
    pub auth: Option<Auth>,
}

#[cfg_attr(target_arch = "x86", allow(dead_code))] // the rest is for the stubs and the server (D1148)
#[derive(Debug)]
pub(crate) enum Obj {
    Client(Client),
    Call(Call),
}

pub(crate) static HANDLES: Table<Box<Obj, ProcessHeap>, 1024> = Table::new();

/// A connection: its pipe, and the presentation contexts bound on it.
#[derive(Debug)]
pub(crate) struct Conn {
    pub pipe: u64,
    /// (interface, transfer syntax, context id).
    pub ctxs: Vec<(SyntaxId, SyntaxId, u16), ProcessHeap>,
    pub next_ctx: u16,
    pub max_frag: u16,
}

impl Conn {
    fn new(pipe: u64) -> Conn {
        Conn { pipe, ctxs: Vec::new_in(heap()), next_ctx: 0, max_frag: pdu::MAX_FRAG }
    }
}

static CALL_ID: AtomicU32 = AtomicU32::new(1);

pub(crate) fn call_id() -> u32 {
    CALL_ID.fetch_add(1, Ordering::Relaxed)
}

// ------------------------------------------------------------ the pipe transport

/// `GENERIC_READ | GENERIC_WRITE`, `OPEN_EXISTING`.
const GENERIC_RW: u32 = 0xC000_0000;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const ERROR_PIPE_BUSY: u32 = 231;

fn read_exact(pipe: u64, buf: &mut [u8]) -> bool {
    let mut at = 0;
    while at < buf.len() {
        let mut n = 0u32;
        let ok = k::ReadFile(pipe, buf[at..].as_mut_ptr() as u64, (buf.len() - at) as u32, ptr::addr_of(&mut n), 0);
        if ok == 0 || n == 0 {
            return false;
        }
        at += n as usize;
    }
    true
}

/// Send one PDU fragment.
pub(crate) fn send(pipe: u64, b: &[u8]) -> bool {
    let mut at = 0;
    while at < b.len() {
        let mut n = 0u32;
        let ok = k::WriteFile(pipe, b[at..].as_ptr() as u64, (b.len() - at) as u32, ptr::addr_of(&mut n), 0);
        if ok == 0 || n == 0 {
            return false;
        }
        at += n as usize;
    }
    true
}

/// Receive one PDU fragment: the common header, then the rest its
/// `frag_length` gives. `None` when the pipe ends or the length is bad.
pub(crate) fn recv(pipe: u64) -> Option<Bytes> {
    let mut b = bytes();
    b.resize(pdu::HEADER, 0);
    if !read_exact(pipe, &mut b) {
        return None;
    }
    let len = pdu::frag_len(&b)?;
    if len < pdu::HEADER {
        return None;
    }
    b.resize(len, 0);
    if !read_exact(pipe, &mut b[pdu::HEADER..]) {
        return None;
    }
    Some(b)
}

/// Open a client connection to the endpoint's pipe (D964).
fn connect(endpoint: &[u16]) -> Result<u64, u32> {
    let name = rpc::strbind::pipe_name(endpoint, &heap())?;
    for _ in 0..20 {
        let h = k::CreateFileW(name.as_ptr() as u64, GENERIC_RW, 0, 0, OPEN_EXISTING, 0, 0);
        if h != INVALID_HANDLE_VALUE && h != 0 {
            return Ok(h);
        }
        if k::GetLastError() != ERROR_PIPE_BUSY {
            return Err(RPC_S_SERVER_UNAVAILABLE);
        }
        k::WaitNamedPipeW(name.as_ptr() as u64, 1000);
    }
    Err(RPC_S_SERVER_TOO_BUSY)
}

// ------------------------------------------------------------ client associations

/// A connection taken from a binding for one call, with the context the
/// interface is bound in.
#[cfg_attr(target_arch = "x86", allow(dead_code))] // the rest is for the stubs and the server (D1148)
#[derive(Debug)]
pub(crate) struct Assoc {
    pub binding: u64,
    pub conn: Conn,
    pub ctx: u16,
    pub syntax: SyntaxId,
    pub object: Option<Uuid>,
}

/// The ncalrpc endpoint an interface names statically
/// (`RPC_CLIENT_INTERFACE.RpcProtseqEndpoint`), for a binding without one.
fn static_endpoint(spec: u64) -> Option<Units> {
    if spec == 0 {
        return None;
    }
    let spec = GuestPtr::<RpcInterface>::new(spec);
    let n = field!(spec, RpcInterface.rpc_protseq_endpoint_count).read();
    let table =
        GuestPtr::<RpcProtseqEndpoint>::new(nt_types::wide(field!(spec, RpcInterface.rpc_protseq_endpoint).read()));
    let table = GuestSlice::new(table, n.min(64) as usize);
    for e in table.iter() {
        let protseq = crate::ansi_in(nt_types::wide(e.rpc_protocol_sequence))?;
        if rpc::strbind::check_protseq(&protseq).is_ok() {
            return crate::ansi_in(nt_types::wide(e.endpoint));
        }
    }
    None
}

/// `RPC_S_INVALID_BINDING` for a dead handle, `RPC_S_WRONG_KIND_OF_BINDING`
/// for a server's.
fn with_client<R>(h: u64, f: impl FnOnce(&mut Client) -> R) -> Result<R, u32> {
    HANDLES
        .with(h, |o| match &mut **o {
            Obj::Client(c) => Ok(f(c)),
            Obj::Call(_) => Err(RPC_S_WRONG_KIND_OF_BINDING),
        })
        .unwrap_or(Err(RPC_S_INVALID_BINDING))
}

/// Take a connection of `binding` with `iface` bound in one of the
/// `offered` transfer syntaxes, binding it when needed.
pub(crate) fn open(binding: u64, iface: SyntaxId, spec: u64, offered: &[SyntaxId]) -> Result<Assoc, u32> {
    let (endpoint, auth, object, conn) = with_client(binding, |c| {
        let mut ep = units();
        ep.extend_from_slice(&c.endpoint);
        let pick = c.idle.iter().position(|x| x.ctxs.iter().any(|(i, t, _)| *i == iface && offered.contains(t)));
        let conn = match pick {
            Some(i) => Some(c.idle.remove(i)),
            None => c.idle.pop(),
        };
        (ep, c.auth, c.object, conn)
    })?;
    let mut conn = match conn {
        Some(c) => c,
        None => {
            let ep = if endpoint.is_empty() { static_endpoint(spec).ok_or(RPC_S_NO_ENDPOINT_FOUND)? } else { endpoint };
            Conn::new(connect(&ep)?)
        }
    };
    let object = if object.is_nil() { None } else { Some(object) };
    if let Some(&(_, t, id)) = conn.ctxs.iter().find(|(i, t, _)| *i == iface && offered.contains(t)) {
        return Ok(Assoc { binding, conn, ctx: id, syntax: t, object });
    }
    match bind(&mut conn, iface, offered, auth) {
        Ok((ctx, syntax)) => Ok(Assoc { binding, conn, ctx, syntax, object }),
        Err(e) => {
            k::CloseHandle(conn.pipe);
            Err(e)
        }
    }
}

/// `bind_nak`'s reason "authentication type not recognized" (C706 12.6.3.1).
pub(crate) const NAK_AUTH_NOT_RECOGNIZED: u16 = 8;

fn bind(conn: &mut Conn, iface: SyntaxId, offered: &[SyntaxId], auth: Option<Auth>) -> Result<(u16, SyntaxId), u32> {
    let first = conn.next_ctx == 0;
    let mut contexts = Vec::new_in(heap());
    let mut ids = Vec::new_in(heap());
    for t in offered {
        let mut transfer = Vec::new_in(heap());
        transfer.push(*t);
        contexts.push(Context { id: conn.next_ctx, abstract_syntax: iface, transfer });
        ids.push(conn.next_ctx);
        conn.next_ctx += 1;
    }
    let b = Bind {
        max_xmit: pdu::MAX_FRAG,
        max_recv: pdu::MAX_FRAG,
        assoc_group: 0,
        contexts,
        auth: if first { auth } else { None },
    };
    let kind = if first { ptype::BIND } else { ptype::ALTER_CONTEXT };
    let id = call_id();
    if !send(conn.pipe, &pdu::encode_bind(kind, id, &b, &heap())) {
        return Err(RPC_S_SERVER_UNAVAILABLE);
    }
    let reply = recv(conn.pipe).ok_or(RPC_S_SERVER_UNAVAILABLE)?;
    if reply[2] == ptype::BIND_NAK {
        return Err(match pdu::parse_bind_nak(&reply) {
            Ok(NAK_AUTH_NOT_RECOGNIZED) => RPC_S_UNKNOWN_AUTHN_SERVICE,
            _ => RPC_S_CALL_FAILED_DNE,
        });
    }
    let (h, ack) = pdu::parse_bind_ack(&reply, &heap()).map_err(|e| e.status())?;
    if h.call_id != id || ack.results.len() != ids.len() {
        return Err(RPC_S_PROTOCOL_ERROR);
    }
    conn.max_frag = ack.max_recv.clamp(pdu::MIN_FRAG, pdu::MAX_FRAG);
    for (r, (&ctx, t)) in ack.results.iter().zip(ids.iter().zip(offered)) {
        if r.result == pdu::result::ACCEPTANCE {
            conn.ctxs.push((iface, *t, ctx));
        }
    }
    for (r, (&ctx, t)) in ack.results.iter().zip(ids.iter().zip(offered)) {
        if r.result == pdu::result::ACCEPTANCE {
            return Ok((ctx, *t));
        }
    }
    Err(pdu::rejection_status(&ack.results[0]))
}

/// A failed request: its status, and whether the connection can carry
/// another call (a fault leaves it good, D964).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Failed {
    pub status: u32,
    pub good: bool,
}

fn broken(status: u32) -> Failed {
    Failed { status, good: false }
}

/// One request and its response on an association: the response's stub
/// data, or how it failed.
pub(crate) fn transact(a: &mut Assoc, opnum: u16, stub: &[u8]) -> Result<Bytes, Failed> {
    let id = call_id();
    let head = pdu::CallHead { kind: ptype::REQUEST, call_id: id, context: a.ctx, opnum, object: a.object };
    for f in pdu::encode_call(&head, stub, a.conn.max_frag, &heap()) {
        if !send(a.conn.pipe, &f) {
            return Err(broken(RPC_S_CALL_FAILED_DNE));
        }
    }
    let mut asm = Assembler::new(&heap());
    loop {
        let f = recv(a.conn.pipe).ok_or(broken(RPC_S_CALL_FAILED))?;
        if pdu::Header::parse(&f).map_err(|e| broken(e.status()))?.call_id != id {
            return Err(broken(RPC_S_PROTOCOL_ERROR));
        }
        match asm.feed(&f).map_err(|e| broken(e.status()))? {
            Fed::More => {}
            Fed::Done => return Ok(core::mem::replace(&mut asm.stub, Vec::new_in(heap()))),
            Fed::Fault { status, .. } => return Err(Failed { status: rpc::status::from_fault(status), good: true }),
        }
    }
}

/// Give the association's connection back to its binding, or close it when
/// it is broken or the binding is gone.
pub(crate) fn close(a: Assoc, good: bool) {
    let pipe = a.conn.pipe;
    let mut conn = Some(a.conn);
    if good {
        let _ = with_client(a.binding, |c| {
            if let Some(x) = conn.take() {
                c.idle.push(x);
            }
        });
    }
    if conn.is_some() {
        k::CloseHandle(pipe);
    }
}

// ------------------------------------------------------------ binding handles

fn from_string(text: Option<Units>, out: u64) -> u32 {
    if out == 0 {
        return RPC_S_INVALID_ARG;
    }
    ptr::store_ptr(out, 0);
    let Some(t) = text else { return RPC_S_INVALID_STRING_BINDING };
    let p = match rpc::strbind::parse(&t, &heap()) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if let Err(e) = rpc::strbind::check_protseq(&p.protseq) {
        return e;
    }
    if !p.endpoint.is_empty()
        && let Err(e) = rpc::strbind::endpoint_port(&p.endpoint)
    {
        return e;
    }
    let mut c = Client {
        protseq: units(),
        addr: units(),
        endpoint: units(),
        options: units(),
        object: p.object.unwrap_or(Uuid::NIL),
        auth: None,
        idle: Vec::new_in(heap()),
        logged: false,
    };
    c.protseq.extend_from_slice(&p.protseq);
    c.addr.extend_from_slice(&p.network_addr);
    c.endpoint.extend_from_slice(&p.endpoint);
    c.options.extend_from_slice(&p.options);
    match HANDLES.insert(Box::new_in(Obj::Client(c), heap())) {
        Ok(h) => {
            ptr::store_ptr(out, h);
            RPC_S_OK
        }
        Err(_) => RPC_S_OUT_OF_RESOURCES,
    }
}

/// `RPC_STATUS RpcBindingFromStringBindingA(RPC_CSTR StringBinding, RPC_BINDING_HANDLE *Binding)`:
/// Learn's parse; only `ncalrpc` is carried (D964), other protocol
/// sequences are `RPC_S_PROTSEQ_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingFromStringBindingA(text: Ptr, out: Ptr) -> u32 {
    let text = nt_types::wide(text);
    let out = nt_types::wide(out);
    from_string(crate::ansi_in(text), out)
}

/// `RPC_STATUS RpcBindingFromStringBindingW(RPC_WSTR StringBinding, RPC_BINDING_HANDLE *Binding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingFromStringBindingW(text: Ptr, out: Ptr) -> u32 {
    let text = nt_types::wide(text);
    let out = nt_types::wide(out);
    from_string(crate::wide_in(text), out)
}

/// `RPC_STATUS RpcBindingFree(RPC_BINDING_HANDLE *Binding)`: closes its
/// connections; the handle becomes NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingFree(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    if p == 0 {
        return RPC_S_INVALID_BINDING;
    }
    let h = ptr::load_ptr(p);
    let kind = HANDLES.with(h, |o| matches!(**o, Obj::Client(_)));
    match kind {
        None => return RPC_S_INVALID_BINDING,
        Some(false) => return RPC_S_WRONG_KIND_OF_BINDING,
        Some(true) => {}
    }
    if let Some(o) = HANDLES.remove(h)
        && let Obj::Client(c) = *o
    {
        for conn in &c.idle {
            k::CloseHandle(conn.pipe);
        }
    }
    ptr::store_ptr(p, 0);
    RPC_S_OK
}

fn to_string(h: u64, out: u64, ansi: bool) -> u32 {
    if out == 0 {
        return RPC_S_INVALID_ARG;
    }
    let s = with_client(h, |c| {
        let mut obj = units();
        if !c.object.is_nil() {
            obj.extend(c.object.to_text().iter().map(|&b| u16::from(b)));
        }
        rpc::strbind::compose(&obj, &c.protseq, &c.addr, &c.endpoint, &c.options, &heap())
    });
    match s {
        Ok(s) => {
            let p = crate::string_out(&s, ansi);
            ptr::store_ptr(out, p);
            if p == 0 { RPC_S_OUT_OF_MEMORY } else { RPC_S_OK }
        }
        Err(e) => e,
    }
}

/// `RPC_STATUS RpcBindingToStringBindingA(RPC_BINDING_HANDLE Binding, RPC_CSTR *StringBinding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingToStringBindingA(h: SPtr, out: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    to_string(h, out, true)
}

/// `RPC_STATUS RpcBindingToStringBindingW(RPC_BINDING_HANDLE Binding, RPC_WSTR *StringBinding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingToStringBindingW(h: SPtr, out: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let out = nt_types::wide(out);
    to_string(h, out, false)
}

/// `RPC_STATUS RpcBindingSetObject(RPC_BINDING_HANDLE Binding, UUID *ObjectUuid)`:
/// a NULL UUID is the nil UUID.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetObject(h: SPtr, uuid: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let uuid = nt_types::wide(uuid);
    let u = if uuid == 0 { Uuid::NIL } else { crate::uuid_at(uuid) };
    with_client(h, |c| c.object = u).map_or_else(|e| e, |_| RPC_S_OK)
}

/// `RPC_STATUS RpcBindingInqObject(RPC_BINDING_HANDLE Binding, UUID *ObjectUuid)`:
/// a client binding's object, or the object of the server's call.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingInqObject(h: SPtr, uuid: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let uuid = nt_types::wide(uuid);
    if uuid == 0 {
        return RPC_S_INVALID_ARG;
    }
    let h = if h == 0 { crate::server::current_call() } else { h };
    match HANDLES.with(h, |o| match &**o {
        Obj::Client(c) => c.object,
        Obj::Call(c) => c.object.unwrap_or(Uuid::NIL),
    }) {
        Some(u) => {
            crate::put_uuid(uuid, u);
            RPC_S_OK
        }
        None if h == 0 => RPC_S_NO_CALL_ACTIVE,
        None => RPC_S_INVALID_BINDING,
    }
}

/// The authentication services a local binding accepts (D966):
/// `RPC_C_AUTHN_NONE`, `_GSS_NEGOTIATE`, `_WINNT`, `_GSS_KERBEROS` and
/// `_DEFAULT`.
pub(crate) fn authn_service(svc: u32) -> Result<u8, u32> {
    match svc {
        0 | 9 | 10 | 16 => Ok(svc as u8),
        u32::MAX => Ok(10),
        _ => Err(RPC_S_UNKNOWN_AUTHN_SERVICE),
    }
}

fn set_auth(h: u64, level: u32, svc: u32, authz: u32, qos: u64) -> u32 {
    let svc = match authn_service(svc) {
        Ok(s) => s,
        Err(e) => return e,
    };
    if level > 6 {
        return RPC_S_UNKNOWN_AUTHN_LEVEL;
    }
    if !matches!(authz, 0..=2 | u32::MAX) {
        return RPC_S_UNKNOWN_AUTHZ_SERVICE;
    }
    // RPC_C_AUTHN_LEVEL_DEFAULT is packet privacy on ncalrpc; the QOS's
    // impersonation level, else RPC_C_IMP_LEVEL_IDENTIFY (inferred).
    let level = if level == 0 { 6 } else { level as u8 };
    let qos = GuestPtr::<RpcSecurityQos>::new(qos);
    let impersonation = if qos.is_null() { 2 } else { field!(qos, RpcSecurityQos.impersonation_type).read() };
    let auth = if svc == 0 { None } else { Some(Auth { service: svc, level, impersonation }) };
    with_client(h, |c| {
        c.auth = auth;
        // New connections carry the new authentication.
        while let Some(conn) = c.idle.pop() {
            k::CloseHandle(conn.pipe);
        }
    })
    .map_or_else(|e| e, |_| RPC_S_OK)
}

/// `RPC_STATUS RpcBindingSetAuthInfoExA(RPC_BINDING_HANDLE Binding, RPC_CSTR ServerPrincName,
/// unsigned long AuthnLevel, unsigned long AuthnSvc, RPC_AUTH_IDENTITY_HANDLE AuthIdentity,
/// unsigned long AuthzSvc, RPC_SECURITY_QOS *SecurityQOS)`: recorded and
/// sent in the bind; no credential is checked (D89, D966).
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoExA(
    h: SPtr,
    _princ: Ptr,
    level: u32,
    svc: u32,
    _id: Ptr,
    authz: u32,
    qos: Ptr,
) -> u32 {
    let h = nt_types::wide_s(h);
    let qos = nt_types::wide(qos);
    set_auth(h, level, svc, authz, qos)
}

/// `RPC_STATUS RpcBindingSetAuthInfoExW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoExW(
    h: SPtr,
    _princ: Ptr,
    level: u32,
    svc: u32,
    _id: Ptr,
    authz: u32,
    qos: Ptr,
) -> u32 {
    let h = nt_types::wide_s(h);
    let qos = nt_types::wide(qos);
    set_auth(h, level, svc, authz, qos)
}

/// `RPC_STATUS RpcBindingSetAuthInfoA(RPC_BINDING_HANDLE Binding, RPC_CSTR ServerPrincName,
/// unsigned long AuthnLevel, unsigned long AuthnSvc, RPC_AUTH_IDENTITY_HANDLE AuthIdentity,
/// unsigned long AuthzSvc)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoA(h: SPtr, _princ: Ptr, level: u32, svc: u32, _id: Ptr, authz: u32) -> u32 {
    let h = nt_types::wide_s(h);
    set_auth(h, level, svc, authz, 0)
}

/// `RPC_STATUS RpcBindingSetAuthInfoW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoW(h: SPtr, _princ: Ptr, level: u32, svc: u32, _id: Ptr, authz: u32) -> u32 {
    let h = nt_types::wide_s(h);
    set_auth(h, level, svc, authz, 0)
}

/// `RPC_STATUS RpcMgmtIsServerListening(RPC_BINDING_HANDLE Binding)`:
/// NULL asks this process's server; a binding asks its server through the
/// management interface's `rpc__mgmt_is_server_listening` (C706 Appendix
/// Q). A server that cannot be reached is not listening (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RpcMgmtIsServerListening(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if h == 0 {
        return if crate::server::listening() { RPC_S_OK } else { RPC_S_NOT_LISTENING };
    }
    let mut a = match open(h, rpc::MGMT, 0, &[rpc::NDR20]) {
        Ok(a) => a,
        Err(e @ (RPC_S_SERVER_UNAVAILABLE | RPC_S_SERVER_TOO_BUSY)) => {
            unreachable_once(h, e);
            return RPC_S_NOT_LISTENING;
        }
        Err(e) => return e,
    };
    let r = transact(&mut a, rpc::MGMT_IS_SERVER_LISTENING, &[]);
    close(a, r.as_ref().map_or_else(|f| f.good, |_| true));
    let r = r.map_err(|f| f.status);
    match r {
        Ok(b) if b.len() >= 8 => {
            // The stub data: the status, then the boolean.
            let (status, rest) = b.split_first_chunk::<4>().unwrap_or((&[0; 4], &[]));
            let listening = rest.first_chunk::<4>().copied().unwrap_or_default();
            let (status, listening) = (u32::from_le_bytes(*status), u32::from_le_bytes(listening));
            if listening != 0 {
                RPC_S_OK
            } else if status != 0 {
                status
            } else {
                RPC_S_NOT_LISTENING
            }
        }
        Ok(_) => RPC_S_PROTOCOL_ERROR,
        Err(RPC_S_CALL_FAILED | RPC_S_CALL_FAILED_DNE) => RPC_S_NOT_LISTENING,
        Err(e) => e,
    }
}

/// Log, once per binding, that its server could not be reached (D964).
pub(crate) fn unreachable_once(h: u64, status: u32) {
    let ep = with_client(h, |c| {
        if c.logged {
            return None;
        }
        c.logged = true;
        let mut narrow = [0u8; 96];
        for (d, &u) in narrow.iter_mut().zip(c.endpoint.iter()) {
            *d = u as u8;
        }
        Some((narrow, c.endpoint.len().min(96)))
    });
    if let Ok(Some((narrow, n))) = ep {
        let mut a = [0u8; 16];
        crate::log(&[
            b"no server at ncalrpc:[",
            &narrow[..n],
            b"] (status ",
            crate::hex(u64::from(status), &mut a),
            b")",
        ]);
    }
}
