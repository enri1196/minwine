//! The server half (D964, D966, D967): endpoints, registered interfaces,
//! listening, and the connections' worker threads that dispatch calls to
//! the interfaces' stubs.
//!
//! Each endpoint has a listening thread from `RpcServerUseProtseqEp` on:
//! it accepts connections on the endpoint's pipe and gives each to a
//! worker thread, which reads its PDUs, answers binds, and runs each
//! call's dispatch function (`NdrServerCall2`, `NdrServerCallAll`) in a
//! guarded frame: an exception in the stub or the manager becomes a fault
//! with its code.

use alloc::vec::Vec;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use guest_common::sync::SpinLock;
use rpc::pdu::{self, Assembler, Auth, BindAck, CtxResult, Fed, ptype};
use rpc::status::*;
use rpc::{NDR20, NDR64, SyntaxId};

use crate::abi::RpcInterface;
use crate::binding::{self, Call, HANDLES, Obj, authn_service};
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::stub::{MidlServerInfo, MidlSyntaxInfo, RpcCallAttributesV3, RpcDispatchTable, RpcMessage};
use crate::{Units, heap, log, units};

/// `RPC_IF_AUTOLISTEN`, `RPC_IF_ALLOW_SECURE_ONLY`.
const RPC_IF_AUTOLISTEN: u32 = 0x1;
const RPC_IF_ALLOW_SECURE_ONLY: u32 = 0x8;
/// `RPCFLG_HAS_MULTI_SYNTAXES` in `RPC_SERVER_INTERFACE.Flags`.
const RPCFLG_HAS_MULTI_SYNTAXES: u32 = 0x0200_0000;
/// `RPC_C_AUTHN_LEVEL_CONNECT`.
const AUTHN_LEVEL_CONNECT: u8 = 2;

#[derive(Debug)]
struct Endpoint {
    endpoint: Units,
    pipe_name: Units,
    /// The first pipe instance, until the listening thread takes it.
    first: u64,
}

#[derive(Debug)]
struct Iface {
    spec: u64,
    id: SyntaxId,
    syntaxes: Vec<SyntaxId, ProcessHeap>,
    epv: u64,
    flags: u32,
    callback: u64,
}

#[derive(Debug)]
struct State {
    endpoints: Vec<Endpoint, ProcessHeap>,
    ifaces: Vec<Iface, ProcessHeap>,
    listening: bool,
    stop: u64,
    /// The calls in progress: (thread id, call handle).
    current: Vec<(u32, u64), ProcessHeap>,
}

static STATE: SpinLock<Option<State>> = SpinLock::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| {
        let s = s.get_or_insert_with(|| State {
            endpoints: Vec::new_in(heap()),
            ifaces: Vec::new_in(heap()),
            listening: false,
            stop: 0,
            current: Vec::new_in(heap()),
        });
        f(s)
    })
}

pub(crate) fn listening() -> bool {
    with(|s| s.listening)
}

/// The calling thread's call in progress, or 0.
pub(crate) fn current_call() -> u64 {
    let tid = k::GetCurrentThreadId();
    with(|s| s.current.iter().find(|(t, _)| *t == tid).map_or(0, |(_, h)| *h))
}

/// An interface's `RPC_SERVER_INTERFACE`.
fn spec_of(spec: u64) -> GuestPtr<RpcInterface> {
    GuestPtr::new(spec)
}

/// `RPC_SERVER_INTERFACE.InterfaceId`.
pub(crate) fn interface_id(spec: u64) -> SyntaxId {
    SyntaxId::from_bytes(&field!(spec_of(spec), RpcInterface.interface_id).read()).unwrap_or_default()
}

/// An interface's transfer syntaxes and their dispatch tables
/// (`RPC_SERVER_INTERFACE`, `MIDL_SERVER_INFO.pSyntaxInfo`).
fn syntaxes(spec: u64) -> Vec<(SyntaxId, u64), ProcessHeap> {
    let spec = spec_of(spec).read();
    let mut v = Vec::new_in(heap());
    v.push((SyntaxId::from_bytes(&spec.transfer_syntax).unwrap_or_default(), spec.dispatch_table));
    let info = GuestPtr::<MidlServerInfo>::new(spec.interpreter_info);
    if spec.flags & RPCFLG_HAS_MULTI_SYNTAXES != 0 && !info.is_null() {
        let info = info.read();
        let infos = GuestSlice::<MidlSyntaxInfo>::new(GuestPtr::new(info.p_syntax_info), info.n_count.min(8) as usize);
        for e in infos.iter() {
            let t = SyntaxId::from_bytes(&e.transfer_syntax).unwrap_or_default();
            if !v.iter().any(|(s, _)| *s == t) {
                v.push((t, e.dispatch_table));
            }
        }
    }
    v
}

// ------------------------------------------------------------ endpoints

/// `PIPE_ACCESS_DUPLEX`, `FILE_FLAG_FIRST_PIPE_INSTANCE`,
/// `PIPE_UNLIMITED_INSTANCES`, `ERROR_ACCESS_DENIED`,
/// `ERROR_PIPE_CONNECTED`.
const PIPE_ACCESS_DUPLEX: u32 = 3;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x8_0000;
const PIPE_UNLIMITED_INSTANCES: u32 = 255;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_PIPE_CONNECTED: u32 = 535;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const PIPE_BUFFER: u32 = 0x1_0000;

fn new_instance(name: &[u16], first: bool) -> u64 {
    let flags = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
    let h =
        k::CreateNamedPipeW(name.as_ptr() as u64, flags, 0, PIPE_UNLIMITED_INSTANCES, PIPE_BUFFER, PIPE_BUFFER, 0, 0);
    if h == INVALID_HANDLE_VALUE { 0 } else { h }
}

fn use_protseq_ep(protseq: Option<Units>, ep: Option<Units>) -> u32 {
    let Some(protseq) = protseq else { return RPC_S_INVALID_RPC_PROTSEQ };
    if let Err(e) = rpc::strbind::check_protseq(&protseq) {
        return e;
    }
    let Some(ep) = ep else { return RPC_S_INVALID_ENDPOINT_FORMAT };
    let name = match rpc::strbind::pipe_name(&ep, &heap()) {
        Ok(n) => n,
        Err(e) => return e,
    };
    if with(|s| s.endpoints.iter().any(|e| rpc::strbind::same_endpoint(&e.endpoint, &ep))) {
        return RPC_S_DUPLICATE_ENDPOINT;
    }
    let first = new_instance(&name, true);
    if first == 0 {
        return if k::GetLastError() == ERROR_ACCESS_DENIED {
            RPC_S_DUPLICATE_ENDPOINT
        } else {
            RPC_S_CANT_CREATE_ENDPOINT
        };
    }
    let index = with(|s| {
        let mut endpoint = units();
        endpoint.extend_from_slice(&ep);
        s.endpoints.push(Endpoint { endpoint, pipe_name: name, first });
        s.endpoints.len() - 1
    });
    let t = k::CreateThread(
        0,
        0,
        ptr::fn_addr(listener as extern "system" fn(u64) -> u32 as *const ()),
        index as u64,
        0,
        0,
    );
    if t == 0 {
        return RPC_S_OUT_OF_RESOURCES;
    }
    k::CloseHandle(t);
    let mut narrow = [0u8; 96];
    for (d, &c) in narrow.iter_mut().zip(ep.iter()) {
        *d = c as u8;
    }
    log(&[b"endpoint ncalrpc:[", &narrow[..ep.len().min(96)], b"]"]);
    RPC_S_OK
}

/// `RPC_STATUS RpcServerUseProtseqEpA(RPC_CSTR Protseq, unsigned int MaxCalls,
/// RPC_CSTR Endpoint, void *SecurityDescriptor)`: `ncalrpc` only (D964);
/// an endpoint another server (in this process or another) has is
/// `RPC_S_DUPLICATE_ENDPOINT`. The security descriptor is not applied (D89).
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerUseProtseqEpA(protseq: u64, _max: u32, ep: u64, _sd: u64) -> u32 {
    use_protseq_ep(crate::ansi_in(protseq), crate::ansi_in(ep))
}

/// `RPC_STATUS RpcServerUseProtseqEpW(RPC_WSTR Protseq, unsigned int MaxCalls,
/// RPC_WSTR Endpoint, void *SecurityDescriptor)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerUseProtseqEpW(protseq: u64, _max: u32, ep: u64, _sd: u64) -> u32 {
    use_protseq_ep(crate::wide_in(protseq), crate::wide_in(ep))
}

/// An endpoint's listening thread: every connection gets a worker.
extern "system" fn listener(index: u64) -> u32 {
    let (name, mut inst) = with(|s| {
        let e = &mut s.endpoints[index as usize];
        let mut n = units();
        n.extend_from_slice(&e.pipe_name);
        (n, core::mem::take(&mut e.first))
    });
    loop {
        if inst == 0 {
            inst = new_instance(&name, false);
            if inst == 0 {
                log(&[b"cannot make another pipe instance; the endpoint stops accepting"]);
                return 1;
            }
        }
        if k::ConnectNamedPipe(inst, 0) == 0 && k::GetLastError() != ERROR_PIPE_CONNECTED {
            k::CloseHandle(inst);
            inst = 0;
            k::Sleep(10);
            continue;
        }
        let t = k::CreateThread(0, 0, ptr::fn_addr(worker as extern "system" fn(u64) -> u32 as *const ()), inst, 0, 0);
        if t == 0 {
            k::CloseHandle(inst);
        } else {
            k::CloseHandle(t);
        }
        inst = 0;
    }
}

// ------------------------------------------------------------ connections

/// A connection's bound contexts: (id, interface, transfer syntax).
type Contexts = Vec<(u16, SyntaxId, SyntaxId), ProcessHeap>;

extern "system" fn worker(pipe: u64) -> u32 {
    let mut ctxs: Contexts = Vec::new_in(heap());
    let mut auth: Option<Auth> = None;
    let mut allowed: Vec<SyntaxId, ProcessHeap> = Vec::new_in(heap());
    let mut asm: Option<Assembler<ProcessHeap>> = None;
    while let Some(f) = binding::recv(pipe) {
        let Ok(h) = pdu::Header::parse(&f) else { break };
        match h.ptype {
            ptype::BIND | ptype::ALTER_CONTEXT => {
                if !answer_bind(pipe, &f, &mut ctxs, &mut auth) {
                    break;
                }
            }
            ptype::REQUEST => {
                let a = asm.get_or_insert_with(|| Assembler::new(&heap()));
                match a.feed(&f) {
                    Ok(Fed::More) => continue,
                    Ok(Fed::Done) => {
                        let done = asm.take().unwrap_or_else(|| Assembler::new(&heap()));
                        request(pipe, &ctxs, auth, &mut allowed, done);
                    }
                    _ => break,
                }
            }
            ptype::CO_CANCEL | ptype::ORPHANED => {}
            _ => break,
        }
    }
    k::CloseHandle(pipe);
    0
}

fn answer_bind(pipe: u64, f: &[u8], ctxs: &mut Contexts, auth: &mut Option<Auth>) -> bool {
    let Ok((h, b)) = pdu::parse_bind(f, &heap()) else { return false };
    if h.ptype == ptype::BIND {
        if let Some(a) = b.auth
            && authn_service(u32::from(a.service)).is_err()
        {
            return binding::send(pipe, &pdu::encode_bind_nak(h.call_id, binding::NAK_AUTH_NOT_RECOGNIZED, &heap()));
        }
        *auth = b.auth;
    }
    let mut results = Vec::new_in(heap());
    for c in &b.contexts {
        let server = if c.abstract_syntax == rpc::MGMT {
            let mut v = Vec::new_in(heap());
            v.push(NDR20);
            Some(v)
        } else {
            with(|s| {
                s.ifaces.iter().find(|i| pdu::interface_matches(i.id, c.abstract_syntax)).map(|i| {
                    let mut v = Vec::new_in(heap());
                    v.extend_from_slice(&i.syntaxes);
                    v
                })
            })
        };
        let r = pdu::negotiate(&c.transfer, server.as_deref());
        if r.result == pdu::result::ACCEPTANCE {
            ctxs.retain(|(id, ..)| *id != c.id);
            ctxs.push((c.id, c.abstract_syntax, r.transfer));
        }
        results.push(r);
    }
    let mut sec_addr = Vec::new_in(heap());
    if h.ptype == ptype::BIND {
        sec_addr.extend_from_slice(b"\0");
    }
    let ack: BindAck<ProcessHeap> =
        BindAck { max_xmit: pdu::MAX_FRAG, max_recv: pdu::MAX_FRAG, assoc_group: 0x1234_5678, sec_addr, results };
    let kind = if h.ptype == ptype::BIND { ptype::BIND_ACK } else { ptype::ALTER_CONTEXT_RESP };
    let _: Option<&CtxResult> = ack.results.first();
    binding::send(pipe, &pdu::encode_bind_ack(kind, h.call_id, &ack, &heap()))
}

fn fault(pipe: u64, call_id: u32, ctx: u16, status: u32, did_not_execute: bool) {
    binding::send(pipe, &pdu::encode_fault(call_id, ctx, status, did_not_execute, &heap()));
}

fn respond(pipe: u64, call_id: u32, ctx: u16, stub: &[u8]) {
    let head = pdu::CallHead { kind: ptype::RESPONSE, call_id, context: ctx, opnum: 0, object: None };
    for f in pdu::encode_call(&head, stub, pdu::MAX_FRAG, &heap()) {
        if !binding::send(pipe, &f) {
            return;
        }
    }
}

/// `RPC_SYNTAX_IDENTIFIER`s for `RPC_MESSAGE.TransferSyntax`.
static NDR20_ID: [u8; 20] =
    [0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60, 2, 0, 0, 0];
static NDR64_ID: [u8; 20] =
    [0x33, 0x05, 0x71, 0x71, 0xba, 0xbe, 0x37, 0x49, 0x83, 0x19, 0xb5, 0xdb, 0xef, 0x9c, 0xcc, 0x36, 1, 0, 0, 0];

/// Calls logged so far: the first ones of a process go to the log (D964).
static LOGGED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

fn log_call(iface: SyntaxId, opnum: u16, status: u32) {
    if status == 0 && LOGGED.fetch_add(1, core::sync::atomic::Ordering::Relaxed) >= 64 {
        return;
    }
    let text = iface.uuid.to_text();
    let (mut a, mut b) = ([0u8; 16], [0u8; 16]);
    log(&[
        b"call ",
        &text,
        b" op ",
        crate::hex(u64::from(opnum), &mut a),
        b" status ",
        crate::hex(u64::from(status), &mut b),
    ]);
}

fn request(
    pipe: u64,
    ctxs: &Contexts,
    auth: Option<Auth>,
    allowed: &mut Vec<SyntaxId, ProcessHeap>,
    call: Assembler<ProcessHeap>,
) {
    let id = call.call_id;
    let Some(&(_, iface, syntax)) = ctxs.iter().find(|(c, ..)| *c == call.context) else {
        return fault(pipe, id, call.context, NCA_S_UNK_IF, true);
    };
    if iface == rpc::MGMT {
        if call.opnum != rpc::MGMT_IS_SERVER_LISTENING {
            return fault(pipe, id, call.context, NCA_S_OP_RNG_ERROR, true);
        }
        let on = listening();
        // The stub data: the status, then the boolean.
        let status: u32 = if on { 0 } else { RPC_S_NOT_LISTENING };
        let mut stub = [0u8; 8];
        for (d, v) in stub.iter_mut().zip(status.to_le_bytes().into_iter().chain(u32::from(on).to_le_bytes())) {
            *d = v;
        }
        return respond(pipe, id, call.context, &stub);
    }
    let found = with(|s| {
        let on = s.listening;
        s.ifaces.iter().find(|i| pdu::interface_matches(i.id, iface)).map(|i| (i.spec, i.epv, i.flags, i.callback, on))
    });
    let Some((spec, epv, flags, callback, on)) = found else {
        return fault(pipe, id, call.context, NCA_S_UNK_IF, true);
    };
    if !on && flags & RPC_IF_AUTOLISTEN == 0 {
        return fault(pipe, id, call.context, RPC_S_NOT_LISTENING, true);
    }
    if flags & RPC_IF_ALLOW_SECURE_ONLY != 0 && auth.is_none_or(|a| a.level < AUTHN_LEVEL_CONNECT) {
        return fault(pipe, id, call.context, RPC_S_ACCESS_DENIED, true);
    }
    let Some(&(_, table)) = syntaxes(spec).iter().find(|(s, _)| *s == syntax) else {
        return fault(pipe, id, call.context, NCA_S_UNK_IF, true);
    };
    let table = GuestPtr::<RpcDispatchTable>::new(table);
    let (count, routines) = if table.is_null() {
        (0, 0)
    } else {
        let t = table.read();
        (t.dispatch_table_count, t.dispatch_table)
    };
    if u32::from(call.opnum) >= count {
        log_call(iface, call.opnum, RPC_S_PROCNUM_OUT_OF_RANGE);
        return fault(pipe, id, call.context, NCA_S_OP_RNG_ERROR, true);
    }
    let routine = GuestSlice::<u64>::new(GuestPtr::new(routines), count as usize).get(usize::from(call.opnum));
    let c = Call { pipe, object: call.object, iface, opnum: call.opnum, auth };
    let Ok(h) = HANDLES.insert(alloc::boxed::Box::new_in(Obj::Call(c), heap())) else {
        return fault(pipe, id, call.context, RPC_S_OUT_OF_RESOURCES, true);
    };
    let tid = k::GetCurrentThreadId();
    with(|s| s.current.push((tid, h)));
    let r = dispatch(spec, epv, syntax, callback, allowed, h, routine, call.opnum, &call.stub);
    with(|s| s.current.retain(|(t, _)| *t != tid));
    HANDLES.remove(h);
    log_call(iface, call.opnum, r.as_ref().map_or_else(|(s, _)| *s, |_| 0));
    match r {
        Ok(reply) => respond(pipe, id, call.context, &reply),
        Err((status, executed)) => fault(pipe, id, call.context, status, !executed),
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch(
    spec: u64,
    epv: u64,
    syntax: SyntaxId,
    callback: u64,
    allowed: &mut Vec<SyntaxId, ProcessHeap>,
    h: u64,
    routine: u64,
    opnum: u16,
    stub: &[u8],
) -> Result<crate::Bytes, (u32, bool)> {
    let id = rpc::SyntaxId { uuid: interface_id(spec).uuid, ..syntax };
    // The interface's security callback, once per connection (Learn:
    // RpcServerRegisterIf2); not RPC_S_OK refuses the call.
    if callback != 0 && !allowed.contains(&id) {
        let args = [spec, h];
        match crate::stub::ptr::invoke(callback, args.as_ptr() as u64, 2) {
            Ok(r) if r.rax as u32 == 0 => allowed.push(id),
            Ok(_) => return Err((RPC_S_ACCESS_DENIED, false)),
            Err(code) => return Err((code, false)),
        }
    }
    // The message lives on the process heap, as the program's stubs may
    // keep its address for the call; the input buffer too, which the
    // stub may replace with its reply.
    let Some(msg) = HeapBlock::new_zeroed(size_of::<RpcMessage>() as u64) else {
        return Err((RPC_S_OUT_OF_MEMORY, false));
    };
    let Some(buf) = HeapBlock::from_bytes(if stub.is_empty() { &[0] } else { stub }) else {
        return Err((RPC_S_OUT_OF_MEMORY, false));
    };
    let m = GuestPtr::<RpcMessage>::new(msg.addr());
    m.write(RpcMessage {
        handle: h,
        // NDR's little-endian ASCII IEEE data representation.
        data_representation: 0x10,
        buffer: buf.addr(),
        buffer_length: stub.len() as u32,
        proc_num: u32::from(opnum),
        transfer_syntax: if syntax == NDR64 { NDR64_ID.as_ptr() as u64 } else { NDR20_ID.as_ptr() as u64 },
        rpc_interface_information: spec,
        manager_epv: epv,
        ..RpcMessage::default()
    });
    let args = [msg.addr()];
    let r = crate::stub::ptr::invoke(routine, args.as_ptr() as u64, 1);
    let out = field!(m, RpcMessage.buffer).read();
    let len = field!(m, RpcMessage.buffer_length).read();
    let result = match r {
        Ok(_) => {
            let mut v = crate::bytes();
            if out != 0 {
                v.resize(len as usize, 0);
                ptr::read_bytes_into(GuestPtr::new(out), &mut v);
            }
            Ok(v)
        }
        Err(code) => Err((code, true)),
    };
    if out != buf.addr() {
        // The reply the stub allocated (stub.rs), freed as it drops.
        drop(HeapBlock::from_raw(out));
    }
    result
}

// ------------------------------------------------------------ interfaces

fn register(spec: u64, mgr_type: u64, epv: u64, flags: u32, callback: u64) -> u32 {
    if spec == 0 {
        return RPC_S_INVALID_ARG;
    }
    if mgr_type != 0 && !crate::uuid_at(mgr_type).is_nil() {
        // Type managers by object type (RpcObjectSetType) are not
        // implemented: fail visibly (D966).
        return RPC_S_CANNOT_SUPPORT;
    }
    let id = interface_id(spec);
    let mut list = Vec::new_in(heap());
    for (s, _) in syntaxes(spec).iter() {
        if *s == NDR20 || *s == NDR64 {
            list.push(*s);
        }
    }
    let r = with(|s| {
        if s.ifaces.iter().any(|i| i.id == id) {
            return RPC_S_ALREADY_REGISTERED;
        }
        s.ifaces.push(Iface { spec, id, syntaxes: list, epv, flags, callback });
        RPC_S_OK
    });
    if r == RPC_S_OK {
        let text = id.uuid.to_text();
        let mut a = [0u8; 16];
        log(&[b"interface ", &text, b" flags ", crate::hex(u64::from(flags), &mut a)]);
    }
    r
}

/// `RPC_STATUS RpcServerRegisterIf(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid, RPC_MGR_EPV *MgrEpv)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterIf(spec: u64, mgr_type: u64, epv: u64) -> u32 {
    register(spec, mgr_type, epv, 0, 0)
}

/// `RPC_STATUS RpcServerRegisterIfEx(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid,
/// RPC_MGR_EPV *MgrEpv, unsigned int Flags, unsigned int MaxCalls, RPC_IF_CALLBACK_FN *IfCallback)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterIfEx(
    spec: u64,
    mgr_type: u64,
    epv: u64,
    flags: u32,
    _max: u32,
    callback: u64,
) -> u32 {
    register(spec, mgr_type, epv, flags, callback)
}

/// `RPC_STATUS RpcServerRegisterIf2(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid,
/// RPC_MGR_EPV *MgrEpv, unsigned int Flags, unsigned int MaxCalls, unsigned int MaxRpcSize,
/// RPC_IF_CALLBACK_FN *IfCallbackFn)`: the interface's calls go to its
/// stubs from now on (once listening, or at once with
/// `RPC_IF_AUTOLISTEN`). `RPC_IF_ALLOW_SECURE_ONLY` refuses
/// unauthenticated calls; the callback runs once per connection (D966).
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterIf2(
    spec: u64,
    mgr_type: u64,
    epv: u64,
    flags: u32,
    _max: u32,
    _size: u32,
    callback: u64,
) -> u32 {
    register(spec, mgr_type, epv, flags, callback)
}

/// `RPC_STATUS RpcServerUnregisterIf(RPC_IF_HANDLE IfSpec, UUID *MgrTypeUuid,
/// unsigned int WaitForCallsToComplete)`: NULL unregisters every interface.
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerUnregisterIf(spec: u64, _mgr_type: u64, _wait: u32) -> u32 {
    with(|s| {
        if spec == 0 {
            s.ifaces.clear();
            return RPC_S_OK;
        }
        let id = interface_id(spec);
        let before = s.ifaces.len();
        s.ifaces.retain(|i| i.id != id);
        if s.ifaces.len() == before { RPC_S_UNKNOWN_IF } else { RPC_S_OK }
    })
}

/// `RPC_STATUS RpcServerRegisterAuthInfoA(RPC_CSTR ServerPrincName, unsigned long AuthnSvc,
/// RPC_AUTH_KEY_RETRIEVAL_FN GetKeyFn, void *Arg)`: a local authentication
/// service is accepted (D966); no key is retrieved.
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterAuthInfoA(_princ: u64, svc: u32, _get_key: u64, _arg: u64) -> u32 {
    authn_service(svc).map_or_else(|e| e, |_| RPC_S_OK)
}

/// `RPC_STATUS RpcServerRegisterAuthInfoW(...)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerRegisterAuthInfoW(_princ: u64, svc: u32, _get_key: u64, _arg: u64) -> u32 {
    authn_service(svc).map_or_else(|e| e, |_| RPC_S_OK)
}

// ------------------------------------------------------------ listening

const INFINITE: u32 = u32::MAX;

/// `RPC_STATUS RpcServerListen(unsigned int MinimumCallThreads, unsigned int MaxCalls,
/// unsigned int DontWait)`: without `DontWait`, returns when
/// `RpcMgmtStopServerListening` stops it.
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerListen(min: u32, max: u32, dont_wait: u32) -> u32 {
    if max < min {
        return RPC_S_MAX_CALLS_TOO_SMALL;
    }
    let r = with(|s| {
        if s.endpoints.is_empty() {
            return Err(RPC_S_NO_PROTSEQS_REGISTERED);
        }
        if s.listening {
            return Err(RPC_S_ALREADY_LISTENING);
        }
        if s.stop == 0 {
            s.stop = k::CreateEventW(0, 1, 0, 0);
        }
        k::ResetEvent(s.stop);
        s.listening = true;
        Ok(s.stop)
    });
    let stop = match r {
        Ok(e) => e,
        Err(e) => return e,
    };
    log(&[b"listening"]);
    if dont_wait == 0 {
        k::WaitForSingleObject(stop, INFINITE);
    }
    RPC_S_OK
}

/// `RPC_STATUS RpcMgmtWaitServerListen(void)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcMgmtWaitServerListen() -> u32 {
    let Some(stop) = with(|s| s.listening.then_some(s.stop)) else { return RPC_S_NOT_LISTENING };
    k::WaitForSingleObject(stop, INFINITE);
    RPC_S_OK
}

/// `RPC_STATUS RpcMgmtStopServerListening(RPC_BINDING_HANDLE Binding)`:
/// NULL stops this process's server; stopping a remote server through a
/// binding is not implemented (`RPC_S_CANNOT_SUPPORT`, D966).
#[unsafe(no_mangle)]
pub extern "system" fn RpcMgmtStopServerListening(h: u64) -> u32 {
    if h != 0 {
        return if HANDLES.contains(h) { RPC_S_CANNOT_SUPPORT } else { RPC_S_INVALID_BINDING };
    }
    with(|s| {
        if !s.listening {
            return RPC_S_NOT_LISTENING;
        }
        s.listening = false;
        k::SetEvent(s.stop);
        RPC_S_OK
    })
}

// ------------------------------------------------------------ call attributes

/// `RPC_QUERY_*` flags.
const QUERY_SERVER_PRINCIPAL_NAME: u32 = 0x2;
const QUERY_CLIENT_PRINCIPAL_NAME: u32 = 0x4;
const QUERY_CALL_LOCAL_ADDRESS: u32 = 0x8;
const QUERY_CLIENT_PID: u32 = 0x10;
const QUERY_NO_AUTH_REQUIRED: u32 = 0x40;
const QUERY_CLIENT_ID: u32 = 0x80;
/// `FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE`.
const FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE: u32 = 0x0011_0030;

fn client_pid(pipe: u64) -> u64 {
    let mut iosb = [0u64; 2];
    let mut pid = 0u32;
    let name = b"ClientProcessId\0";
    let s = k::NtFsControlFile(
        pipe,
        0,
        0,
        0,
        ptr::addr_of(&mut iosb),
        FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE,
        name.as_ptr() as u64,
        name.len() as u32,
        ptr::addr_of(&mut pid),
        4,
    );
    if s == 0 { u64::from(pid) } else { 0 }
}

/// `RPC_STATUS RpcServerInqCallAttributesW(RPC_BINDING_HANDLE ClientBinding, void *RpcCallAttributes)`:
/// `RPC_CALL_ATTRIBUTES_V1` to `_V3` (Learn). The principal names, the
/// local address and the client identifier are not implemented
/// (`RPC_S_CANNOT_SUPPORT`, D966); an unauthenticated call is
/// `RPC_S_BINDING_HAS_NO_AUTH` unless `RPC_QUERY_NO_AUTH_REQUIRED`.
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerInqCallAttributesW(h: u64, attrs: u64) -> u32 {
    inq_call_attributes(h, attrs)
}

/// `RPC_STATUS RpcServerInqCallAttributesA(RPC_BINDING_HANDLE ClientBinding, void *RpcCallAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn RpcServerInqCallAttributesA(h: u64, attrs: u64) -> u32 {
    inq_call_attributes(h, attrs)
}

fn inq_call_attributes(h: u64, attrs: u64) -> u32 {
    if attrs == 0 {
        return RPC_S_INVALID_ARG;
    }
    let h = if h == 0 { current_call() } else { h };
    let call = HANDLES.with(h, |o| match &**o {
        Obj::Call(c) => Some((c.pipe, c.auth, c.opnum, c.iface)),
        Obj::Client(_) => None,
    });
    let (pipe, auth, opnum, iface) = match call {
        Some(Some(c)) => c,
        Some(None) => return RPC_S_WRONG_KIND_OF_BINDING,
        None if h == 0 => return RPC_S_NO_CALL_ACTIVE,
        None => return RPC_S_INVALID_BINDING,
    };
    let a = GuestPtr::<RpcCallAttributesV3>::new(attrs);
    let version = field!(a, RpcCallAttributesV3.version).read();
    if !(1..=3).contains(&version) {
        return RPC_S_INVALID_ARG;
    }
    let flags = field!(a, RpcCallAttributesV3.flags).read();
    if flags & (QUERY_CLIENT_PRINCIPAL_NAME | QUERY_SERVER_PRINCIPAL_NAME | QUERY_CALL_LOCAL_ADDRESS | QUERY_CLIENT_ID)
        != 0
    {
        return RPC_S_CANNOT_SUPPORT;
    }
    if auth.is_none() && flags & QUERY_NO_AUTH_REQUIRED == 0 {
        return RPC_S_BINDING_HAS_NO_AUTH;
    }
    let (level, svc) = auth.map_or((1, 0), |a| (u32::from(a.level), u32::from(a.service)));
    // Only the fields of the caller's version are written: a V1 or V2
    // structure is shorter.
    field!(a, RpcCallAttributesV3.server_principal_name_buffer_length).write(0);
    field!(a, RpcCallAttributesV3.server_principal_name).write(0);
    field!(a, RpcCallAttributesV3.client_principal_name_buffer_length).write(0);
    field!(a, RpcCallAttributesV3.client_principal_name).write(0);
    field!(a, RpcCallAttributesV3.authentication_level).write(level);
    field!(a, RpcCallAttributesV3.authentication_service).write(svc);
    field!(a, RpcCallAttributesV3.null_session).write(0);
    if version >= 2 {
        field!(a, RpcCallAttributesV3.kernel_mode_caller).write(0);
        // rpcpsLrpc (inferred).
        field!(a, RpcCallAttributesV3.protocol_sequence).write(3);
        // rcclLocal.
        field!(a, RpcCallAttributesV3.is_client_local).write(1);
        let pid = if flags & QUERY_CLIENT_PID != 0 { client_pid(pipe) } else { 0 };
        field!(a, RpcCallAttributesV3.client_pid).write(pid);
        // rcsInProgress, rctNormal (both inferred).
        field!(a, RpcCallAttributesV3.call_status).write(1);
        field!(a, RpcCallAttributesV3.call_type).write(1);
        field!(a, RpcCallAttributesV3.call_local_address).write(0);
        field!(a, RpcCallAttributesV3.op_num).write(opnum);
        field!(a, RpcCallAttributesV3.interface_uuid).write(iface.uuid.to_bytes());
    }
    if version >= 3 {
        field!(a, RpcCallAttributesV3.client_identifier_buffer_length).write(0);
        field!(a, RpcCallAttributesV3.client_identifier).write(0);
    }
    RPC_S_OK
}
