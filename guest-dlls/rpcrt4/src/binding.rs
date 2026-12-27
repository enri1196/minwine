//! Binding handles, client associations and the management calls (D964, D966).
//!
//! A [`BindingHandle`] is the address of one of this DLL's [`Binding`]s,
//! checked against the table of live handles before use: a client binding
//! from `RpcBindingFromStringBinding`, or the server's handle for one call
//! (passed to the manager routine, valid while the call runs).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::handles::{HandleTable, Locked};
use nt_types::abi::Guid;
use rpc::pdu::{self, Assembler, Auth, Bind, Context, Fed, ptype};
use rpc::status::*;
use rpc::{SyntaxId, Uuid};

use crate::abi::{IfSpec, RpcInterface, RpcSecurityQos};
use crate::handle::{BindingHandle, Handle};
use crate::imports::ProcessHeap;
use crate::pipe::Pipe;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text::{Bytes, Char, RpcString, Units, copy, push, text_in};
use crate::{Shown, heap, status};

/// What an `RPC_BINDING_HANDLE` names. It is reached only through
/// [`BINDINGS`].
#[derive(Debug)]
pub(crate) enum Binding {
    Client(Client),
    #[cfg_attr(target_arch = "x86", allow(dead_code))] // only a server makes them (D1148)
    Call(Call),
}

/// A client binding.
#[derive(Debug)]
pub(crate) struct Client {
    /// No other binding ever has it, though another can get the same handle, an
    /// address, once this one is freed.
    serial: u64,
    protseq: Units,
    addr: Units,
    endpoint: Units,
    options: Units,
    object: Uuid,
    auth: Option<Auth>,
    /// Connections to the endpoint that no call uses, all of them with `auth`.
    idle: Vec<Conn, ProcessHeap>,
    /// Whether a failure to reach the server was logged (once per binding).
    logged: bool,
}

/// The server's handle for the call in progress.
#[cfg_attr(target_arch = "x86", allow(dead_code))] // only a server makes them (D1148)
#[derive(Clone, Copy, Debug)]
pub(crate) struct Call {
    /// No other call ever has it, though another can get the same handle.
    pub serial: u64,
    /// The client's connection, which the worker thread has open as long as
    /// this handle lives.
    pub pipe: Handle,
    pub object: Option<Uuid>,
    pub iface: SyntaxId,
    pub opnum: u16,
    pub auth: Option<Auth>,
}

/// Every binding and call gets the next one, and 64 bits do not run out.
pub(crate) fn next_serial() -> u64 {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    SERIAL.fetch_add(1, Ordering::Relaxed)
}

type Table = HandleTable<Box<Binding, ProcessHeap>, 1024, BindingHandle>;

/// The live handles. Nothing opens or closes a pipe, reads or writes the
/// program's memory, or waits while they are locked.
pub(crate) static BINDINGS: Bindings = Bindings(HandleTable::new());

pub(crate) struct Bindings(Table);

/// The handles, locked until this drops.
pub(crate) struct LiveBindings<'a>(Locked<'a, Box<Binding, ProcessHeap>, 1024, BindingHandle>);

impl Bindings {
    pub(crate) fn lock(&self) -> LiveBindings<'_> {
        LiveBindings(self.0.lock())
    }

    pub(crate) fn insert(&self, binding: Binding) -> Result<BindingHandle, u32> {
        let binding = guest_common::try_box!(binding, heap()).map_err(|_| RPC_S_OUT_OF_MEMORY)?;
        self.0.insert(binding).map_err(|_| RPC_S_OUT_OF_RESOURCES)
    }

    /// Whether `h` is a live handle, of either kind.
    #[cfg(not(target_arch = "x86"))]
    pub(crate) fn contains(&self, h: BindingHandle) -> bool {
        self.0.contains(h)
    }

    /// End the handle `h`: its binding, to drop once the table is unlocked.
    #[cfg(not(target_arch = "x86"))]
    pub(crate) fn remove(&self, h: BindingHandle) -> Option<Box<Binding, ProcessHeap>> {
        self.0.remove(h)
    }

    /// End the client's handle `h`: its binding, to drop once the table is
    /// unlocked.
    fn remove_client(&self, h: BindingHandle) -> Result<Box<Binding, ProcessHeap>, u32> {
        let mut bindings = self.lock();
        let serial = bindings.client(h)?.serial;
        let binding = bindings.0.take(|b| matches!(&**b, Binding::Client(c) if c.serial == serial));
        binding.ok_or(RPC_S_INVALID_BINDING)
    }
}

impl LiveBindings<'_> {
    pub(crate) fn any(&mut self, h: BindingHandle) -> Result<&mut Binding, u32> {
        self.0.get(h).map(|b| &mut **b).ok_or(RPC_S_INVALID_BINDING)
    }

    /// The client's binding `h`; a call's handle is
    /// `RPC_S_WRONG_KIND_OF_BINDING`.
    fn client(&mut self, h: BindingHandle) -> Result<&mut Client, u32> {
        match self.any(h)? {
            Binding::Client(client) => Ok(client),
            Binding::Call(_) => Err(RPC_S_WRONG_KIND_OF_BINDING),
        }
    }

    /// The server's handle `h` for a call.
    #[cfg(not(target_arch = "x86"))]
    pub(crate) fn call(&mut self, h: BindingHandle) -> Result<Call, u32> {
        match self.any(h)? {
            Binding::Call(call) => Ok(*call),
            Binding::Client(_) => Err(RPC_S_WRONG_KIND_OF_BINDING),
        }
    }
}

// ------------------------------------------------------------ client associations

/// A connection to a server, closed when dropped.
#[derive(Debug)]
struct Conn {
    pipe: Pipe,
    /// The authentication its first bind carried, which it keeps.
    auth: Option<Auth>,
    /// The presentation contexts bound on it.
    contexts: Vec<BoundContext, ProcessHeap>,
    next_context: u16,
    max_frag: u16,
}

#[derive(Clone, Copy, Debug)]
struct BoundContext {
    id: u16,
    iface: SyntaxId,
    syntax: SyntaxId,
}

/// `bind_nak`'s reason "authentication type not recognized" (C706 12.6.3.1).
pub(crate) const NAK_AUTH_NOT_RECOGNIZED: u16 = 8;

fn next_call_id() -> u32 {
    static CALL_ID: AtomicU32 = AtomicU32::new(1);
    CALL_ID.fetch_add(1, Ordering::Relaxed)
}

impl Conn {
    fn new(pipe: Pipe, auth: Option<Auth>) -> Conn {
        Conn { pipe, auth, contexts: Vec::new_in(heap()), next_context: 0, max_frag: pdu::MAX_FRAG }
    }

    /// The context `iface` is bound in with one of the `offered` transfer
    /// syntaxes, if it is.
    fn bound(&self, iface: SyntaxId, offered: &[SyntaxId]) -> Option<BoundContext> {
        self.contexts.iter().copied().find(|c| c.iface == iface && offered.contains(&c.syntax))
    }

    /// Bind `iface`, one context for each of the `offered` transfer syntaxes.
    fn bind(&mut self, iface: SyntaxId, offered: &[SyntaxId]) -> Result<BoundContext, u32> {
        let first = self.next_context == 0;
        let first_id = self.next_context;
        let mut contexts = Vec::new_in(heap());
        for &syntax in offered {
            let context = Context { id: self.next_context, abstract_syntax: iface, transfer: copy(&[syntax])? };
            push(&mut contexts, context)?;
            self.next_context += 1;
        }
        let auth = if first { self.auth } else { None };
        let bind = Bind { max_xmit: pdu::MAX_FRAG, max_recv: pdu::MAX_FRAG, assoc_group: 0, contexts, auth };
        let kind = if first { ptype::BIND } else { ptype::ALTER_CONTEXT };
        let id = next_call_id();
        if !self.pipe.send(&pdu::encode_bind(kind, id, &bind, &heap())) {
            return Err(RPC_S_SERVER_UNAVAILABLE);
        }
        let reply = self.pipe.recv().ok_or(RPC_S_SERVER_UNAVAILABLE)?;
        if reply[2] == ptype::BIND_NAK {
            return Err(match pdu::parse_bind_nak(&reply) {
                Ok(NAK_AUTH_NOT_RECOGNIZED) => RPC_S_UNKNOWN_AUTHN_SERVICE,
                _ => RPC_S_CALL_FAILED_DNE,
            });
        }
        let (h, ack) = pdu::parse_bind_ack(&reply, &heap()).map_err(|e| e.status())?;
        if h.call_id != id || ack.results.len() != offered.len() {
            return Err(RPC_S_PROTOCOL_ERROR);
        }
        self.max_frag = ack.max_recv.clamp(pdu::MIN_FRAG, pdu::MAX_FRAG);
        for ((id, &syntax), result) in (first_id..).zip(offered).zip(&ack.results) {
            if result.result == pdu::result::ACCEPTANCE {
                push(&mut self.contexts, BoundContext { id, iface, syntax })?;
            }
        }
        self.bound(iface, offered).ok_or_else(|| pdu::rejection_status(&ack.results[0]))
    }
}

/// A connection taken from a binding for one call, with the context the
/// interface is bound in. Dropping it closes the connection.
#[derive(Debug)]
pub(crate) struct Association {
    /// The binding the connection goes back to, and its serial number.
    binding: (BindingHandle, u64),
    conn: Conn,
    context: BoundContext,
    object: Option<Uuid>,
}

/// A failed request: its status, and whether the connection can carry
/// another call (a fault leaves it good, D964).
#[derive(Clone, Copy, Debug)]
struct Failed {
    status: u32,
    good: bool,
}

impl Failed {
    fn broken(status: u32) -> Failed {
        Failed { status, good: false }
    }
}

impl Association {
    /// Take a connection of the client binding `h` with `iface` bound in one
    /// of the `offered` transfer syntaxes, binding it when needed. `spec`, if
    /// not NULL, names the endpoint of a binding that has none.
    pub(crate) fn open(
        h: BindingHandle,
        iface: SyntaxId,
        spec: IfSpec,
        offered: &[SyntaxId],
    ) -> Result<Association, u32> {
        let (binding, auth, object, idle, endpoint) = {
            let mut bindings = BINDINGS.lock();
            let client = bindings.client(h)?;
            // One that has the interface bound, or else any.
            let bound = client.idle.iter().position(|conn| conn.bound(iface, offered).is_some());
            let idle = match bound {
                Some(i) => Some(client.idle.swap_remove(i)),
                None => client.idle.pop(),
            };
            let endpoint = if idle.is_none() { copy(&client.endpoint)? } else { Units::new_in(heap()) };
            ((h, client.serial), client.auth, client.object, idle, endpoint)
        };
        let mut conn = match idle {
            Some(conn) => conn,
            None if endpoint.is_empty() => {
                Conn::new(Pipe::connect(&static_endpoint(spec)?.ok_or(RPC_S_NO_ENDPOINT_FOUND)?)?, auth)
            }
            None => Conn::new(Pipe::connect(&endpoint)?, auth),
        };
        let context = match conn.bound(iface, offered) {
            Some(context) => context,
            None => conn.bind(iface, offered)?,
        };
        Ok(Association { binding, conn, context, object: Some(object).filter(|o| !o.is_nil()) })
    }

    /// The transfer syntax that the server took.
    #[cfg(not(target_arch = "x86"))]
    pub(crate) fn syntax(&self) -> SyntaxId {
        self.context.syntax
    }

    /// One request and its response's stub data. The connection then goes back
    /// to its binding, unless it is broken.
    pub(crate) fn call(self, opnum: u16, stub: &[u8]) -> Result<Bytes, u32> {
        let reply = self.transact(opnum, stub);
        if reply.as_ref().map_or_else(|failed| failed.good, |_| true) {
            self.give_back();
        }
        reply.map_err(|failed| failed.status)
    }

    fn transact(&self, opnum: u16, stub: &[u8]) -> Result<Bytes, Failed> {
        let id = next_call_id();
        let head =
            pdu::CallHead { kind: ptype::REQUEST, call_id: id, context: self.context.id, opnum, object: self.object };
        for fragment in pdu::encode_call(&head, stub, self.conn.max_frag, &heap()) {
            if !self.conn.pipe.send(&fragment) {
                return Err(Failed::broken(RPC_S_CALL_FAILED_DNE));
            }
        }
        let mut reply = Assembler::new(&heap());
        loop {
            let fragment = self.conn.pipe.recv().ok_or(Failed::broken(RPC_S_CALL_FAILED))?;
            if pdu::Header::parse(&fragment).map_err(|e| Failed::broken(e.status()))?.call_id != id {
                return Err(Failed::broken(RPC_S_PROTOCOL_ERROR));
            }
            match reply.feed(&fragment).map_err(|e| Failed::broken(e.status()))? {
                Fed::More => {}
                Fed::Done => return Ok(core::mem::replace(&mut reply.stub, Vec::new_in(heap()))),
                Fed::Fault { status, .. } => {
                    return Err(Failed { status: rpc::status::from_fault(status), good: true });
                }
            }
        }
    }

    /// Give the connection back to its binding. It closes instead if the
    /// binding was freed since, though another one has the same handle by now,
    /// or got another authentication.
    pub(crate) fn give_back(self) {
        let (h, serial) = self.binding;
        // Declared before the lock, so what is left in it closes after it.
        let mut conn = Some(self.conn);
        let mut bindings = BINDINGS.lock();
        if let Ok(client) = bindings.client(h)
            && client.serial == serial
            && conn.as_ref().is_some_and(|conn| conn.auth == client.auth)
            && client.idle.try_reserve(1).is_ok()
        {
            client.idle.extend(conn.take());
        }
    }
}

/// The ncalrpc endpoint an interface names statically
/// (`RPC_CLIENT_INTERFACE.RpcProtseqEndpoint`), for a binding without one.
fn static_endpoint(spec: IfSpec) -> Result<Option<Units>, u32> {
    if spec.is_null() {
        return Ok(None);
    }
    let n = field!(spec, RpcInterface.rpc_protseq_endpoint_count).read();
    let table = GuestSlice::new(field!(spec, RpcInterface.rpc_protseq_endpoint).read(), n.min(64) as usize);
    for entry in table.iter() {
        let Some(protseq) = text_in(entry.rpc_protocol_sequence)? else { return Ok(None) };
        if rpc::strbind::check_protseq(&protseq).is_ok() {
            return text_in(entry.endpoint);
        }
    }
    Ok(None)
}

// ------------------------------------------------------------ binding handles

fn from_string<C: Char>(text: GuestPtr<C>, out: GuestPtr<BindingHandle>) -> Result<(), u32> {
    if out.is_null() {
        return Err(RPC_S_INVALID_ARG);
    }
    let text = text_in(text);
    out.write(BindingHandle::NULL);
    let parts = rpc::strbind::parse(&text?.ok_or(RPC_S_INVALID_STRING_BINDING)?, &heap())?;
    rpc::strbind::check_protseq(&parts.protseq)?;
    if !parts.endpoint.is_empty() {
        rpc::strbind::endpoint_port(&parts.endpoint)?;
    }
    let client = Client {
        serial: next_serial(),
        object: parts.object.unwrap_or(Uuid::NIL),
        protseq: parts.protseq,
        addr: parts.network_addr,
        endpoint: parts.endpoint,
        options: parts.options,
        auth: None,
        idle: Vec::new_in(heap()),
        logged: false,
    };
    out.write(BINDINGS.insert(Binding::Client(client))?);
    Ok(())
}

/// `RPC_STATUS RpcBindingFromStringBindingA(RPC_CSTR StringBinding, RPC_BINDING_HANDLE *Binding)`:
/// Learn's parse; only `ncalrpc` is carried (D964), other protocol
/// sequences are `RPC_S_PROTSEQ_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingFromStringBindingA(text: GuestPtr<u8>, out: GuestPtr<BindingHandle>) -> u32 {
    status(from_string(text, out))
}

/// `RPC_STATUS RpcBindingFromStringBindingW(RPC_WSTR StringBinding, RPC_BINDING_HANDLE *Binding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingFromStringBindingW(text: GuestPtr<u16>, out: GuestPtr<BindingHandle>) -> u32 {
    status(from_string(text, out))
}

/// `RPC_STATUS RpcBindingFree(RPC_BINDING_HANDLE *Binding)`: closes its
/// connections; the handle becomes NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingFree(binding: GuestPtr<BindingHandle>) -> u32 {
    if binding.is_null() {
        return RPC_S_INVALID_BINDING;
    }
    match BINDINGS.remove_client(binding.read()) {
        Ok(freed) => {
            drop(freed);
            binding.write(BindingHandle::NULL);
            RPC_S_OK
        }
        Err(e) => e,
    }
}

fn to_string<C: Char>(h: BindingHandle, out: GuestPtr<GuestPtr<C>>) -> Result<(), u32> {
    if out.is_null() {
        return Err(RPC_S_INVALID_ARG);
    }
    let (object, [protseq, addr, endpoint, options]) = {
        let mut bindings = BINDINGS.lock();
        let client = bindings.client(h)?;
        let texts = [copy(&client.protseq)?, copy(&client.addr)?, copy(&client.endpoint)?, copy(&client.options)?];
        (client.object, texts)
    };
    let object_text = object.to_text().map(u16::from);
    let object = if object.is_nil() { &[][..] } else { &object_text };
    let text = rpc::strbind::compose(object, &protseq, &addr, &endpoint, &options, &heap());
    crate::give(RpcString::new(&text), out)
}

/// `RPC_STATUS RpcBindingToStringBindingA(RPC_BINDING_HANDLE Binding, RPC_CSTR *StringBinding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingToStringBindingA(h: BindingHandle, out: GuestPtr<GuestPtr<u8>>) -> u32 {
    status(to_string(h, out))
}

/// `RPC_STATUS RpcBindingToStringBindingW(RPC_BINDING_HANDLE Binding, RPC_WSTR *StringBinding)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingToStringBindingW(h: BindingHandle, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    status(to_string(h, out))
}

/// `RPC_STATUS RpcBindingSetObject(RPC_BINDING_HANDLE Binding, UUID *ObjectUuid)`:
/// a NULL UUID is the nil UUID.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetObject(h: BindingHandle, uuid: GuestPtr<Guid>) -> u32 {
    let object = if uuid.is_null() { Uuid::NIL } else { crate::uuid_in(uuid) };
    status(BINDINGS.lock().client(h).map(|client| client.object = object))
}

/// `RPC_STATUS RpcBindingInqObject(RPC_BINDING_HANDLE Binding, UUID *ObjectUuid)`:
/// a client binding's object, or the object of the server's call.
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingInqObject(h: BindingHandle, uuid: GuestPtr<Guid>) -> u32 {
    if uuid.is_null() {
        return RPC_S_INVALID_ARG;
    }
    let object = this_call_or(h).and_then(|h| {
        BINDINGS.lock().any(h).map(|binding| match binding {
            Binding::Client(client) => client.object,
            Binding::Call(call) => call.object.unwrap_or(Uuid::NIL),
        })
    });
    status(object.map(|object| crate::uuid_out(uuid, object)))
}

/// `h`, or the calling thread's call in progress for NULL.
pub(crate) fn this_call_or(h: BindingHandle) -> Result<BindingHandle, u32> {
    let h = if h.is_null() { crate::server::current_call() } else { h };
    if h.is_null() { Err(RPC_S_NO_CALL_ACTIVE) } else { Ok(h) }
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

fn set_auth(h: BindingHandle, level: u32, svc: u32, authz: u32, qos: GuestPtr<RpcSecurityQos>) -> Result<(), u32> {
    let service = authn_service(svc)?;
    if level > 6 {
        return Err(RPC_S_UNKNOWN_AUTHN_LEVEL);
    }
    if !matches!(authz, 0..=2 | u32::MAX) {
        return Err(RPC_S_UNKNOWN_AUTHZ_SERVICE);
    }
    // RPC_C_AUTHN_LEVEL_DEFAULT is packet privacy on ncalrpc; the QOS's
    // impersonation level, else RPC_C_IMP_LEVEL_IDENTIFY (inferred).
    let level = if level == 0 { 6 } else { level as u8 };
    let impersonation = if qos.is_null() { 2 } else { field!(qos, RpcSecurityQos.impersonation_type).read() };
    let auth = if service == 0 { None } else { Some(Auth { service, level, impersonation }) };
    // New connections carry the new authentication. The idle ones close, once
    // the table is unlocked; one in use does when its call gives it back.
    let old = {
        let mut bindings = BINDINGS.lock();
        let client = bindings.client(h)?;
        client.auth = auth;
        core::mem::replace(&mut client.idle, Vec::new_in(heap()))
    };
    drop(old);
    Ok(())
}

/// `RPC_STATUS RpcBindingSetAuthInfoExA(RPC_BINDING_HANDLE Binding, RPC_CSTR ServerPrincName,
/// unsigned long AuthnLevel, unsigned long AuthnSvc, RPC_AUTH_IDENTITY_HANDLE AuthIdentity,
/// unsigned long AuthzSvc, RPC_SECURITY_QOS *SecurityQOS)`: recorded and
/// sent in the bind; no credential is checked (D89, D966).
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoExA(
    h: BindingHandle,
    _server: GuestPtr<u8>,
    level: u32,
    svc: u32,
    _identity: GuestPtr<u8>,
    authz: u32,
    qos: GuestPtr<RpcSecurityQos>,
) -> u32 {
    status(set_auth(h, level, svc, authz, qos))
}

/// `RPC_STATUS RpcBindingSetAuthInfoExW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoExW(
    h: BindingHandle,
    _server: GuestPtr<u16>,
    level: u32,
    svc: u32,
    _identity: GuestPtr<u8>,
    authz: u32,
    qos: GuestPtr<RpcSecurityQos>,
) -> u32 {
    status(set_auth(h, level, svc, authz, qos))
}

/// `RPC_STATUS RpcBindingSetAuthInfoA(RPC_BINDING_HANDLE Binding, RPC_CSTR ServerPrincName,
/// unsigned long AuthnLevel, unsigned long AuthnSvc, RPC_AUTH_IDENTITY_HANDLE AuthIdentity,
/// unsigned long AuthzSvc)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoA(
    h: BindingHandle,
    _server: GuestPtr<u8>,
    level: u32,
    svc: u32,
    _identity: GuestPtr<u8>,
    authz: u32,
) -> u32 {
    status(set_auth(h, level, svc, authz, GuestPtr::null()))
}

/// `RPC_STATUS RpcBindingSetAuthInfoW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcBindingSetAuthInfoW(
    h: BindingHandle,
    _server: GuestPtr<u16>,
    level: u32,
    svc: u32,
    _identity: GuestPtr<u8>,
    authz: u32,
) -> u32 {
    status(set_auth(h, level, svc, authz, GuestPtr::null()))
}

/// `RPC_STATUS RpcMgmtIsServerListening(RPC_BINDING_HANDLE Binding)`:
/// NULL asks this process's server; a binding asks its server through the
/// management interface's `rpc__mgmt_is_server_listening` (C706 Appendix
/// Q). A server that cannot be reached is not listening (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RpcMgmtIsServerListening(h: BindingHandle) -> u32 {
    if h.is_null() {
        return if crate::server::listening() { RPC_S_OK } else { RPC_S_NOT_LISTENING };
    }
    let association = match Association::open(h, rpc::MGMT, GuestPtr::null(), &[rpc::NDR20]) {
        Ok(a) => a,
        Err(e @ (RPC_S_SERVER_UNAVAILABLE | RPC_S_SERVER_TOO_BUSY)) => {
            log_unreachable(h, e);
            return RPC_S_NOT_LISTENING;
        }
        Err(e) => return e,
    };
    match association.call(rpc::MGMT_IS_SERVER_LISTENING, &[]) {
        Ok(reply) => {
            // The stub data: the status, then the boolean.
            let Some((status, rest)) = reply.split_first_chunk() else { return RPC_S_PROTOCOL_ERROR };
            let Some(listening) = rest.first_chunk() else { return RPC_S_PROTOCOL_ERROR };
            let (status, listening) = (u32::from_le_bytes(*status), u32::from_le_bytes(*listening));
            if listening != 0 {
                RPC_S_OK
            } else if status != 0 {
                status
            } else {
                RPC_S_NOT_LISTENING
            }
        }
        Err(RPC_S_CALL_FAILED | RPC_S_CALL_FAILED_DNE) => RPC_S_NOT_LISTENING,
        Err(e) => e,
    }
}

/// Log, once per binding, that its server could not be reached (D964).
pub(crate) fn log_unreachable(h: BindingHandle, status: u32) {
    let endpoint = {
        let mut bindings = BINDINGS.lock();
        let Ok(client) = bindings.client(h) else { return };
        if core::mem::replace(&mut client.logged, true) {
            return;
        }
        Shown::new(&client.endpoint)
    };
    let mut a = [0u8; 16];
    crate::log(&[
        b"no server at ncalrpc:[",
        endpoint.bytes(),
        b"] (status ",
        crate::hex(u64::from(status), &mut a),
        b")",
    ]);
}
