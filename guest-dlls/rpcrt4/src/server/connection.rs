//! The connections' worker threads: each reads its client's PDUs, answers
//! binds, and runs each call's dispatch function (`NdrServerCall2`,
//! `NdrServerCallAll`) in a guarded frame: an exception in the stub or the
//! manager becomes a fault with its code.

use alloc::vec::Vec;

use guest_common::field;
use rpc::pdu::{self, Assembler, Auth, BindAck, Fed, ptype};
use rpc::status::*;
use rpc::{NDR20, NDR64, SyntaxId};

use super::{HANDOVER, Interface, RPC_IF_AUTOLISTEN, Registration, Running, SERVER, syntaxes, wake};
use crate::abi::RpcSyntaxIdentifier;
use crate::binding::{self, BINDINGS, Binding, Call, authn_service};
use crate::handle::{BindingHandle, Handle};
use crate::imports::{self as k, HeapBlock, ProcessHeap};
use crate::pipe::Pipe;
use crate::ptr::{GuestPtr, GuestSlice, start_of};
use crate::stub::{RpcDispatchTable, RpcMessage};
use crate::text::{Bytes, copy, push};
use crate::{heap, log};

/// `RPC_IF_ALLOW_SECURE_ONLY`.
const RPC_IF_ALLOW_SECURE_ONLY: u32 = 0x8;
/// `RPC_C_AUTHN_LEVEL_CONNECT`.
const AUTHN_LEVEL_CONNECT: u8 = 2;

/// Serve the client on `pipe` from a thread of its own.
pub(super) fn serve(pipe: Pipe) {
    let pipe = pipe.into_raw();
    if !super::start_thread(guest_common::fn_addr!(worker), pipe.wide()) {
        drop(Pipe::from_raw(pipe));
    }
}

extern "system" fn worker(pipe: Handle) -> u32 {
    let pipe = Pipe::from_raw(pipe);
    let mut connection = Connection { pipe, contexts: Vec::new_in(heap()), auth: None, allowed: Vec::new_in(heap()) };
    while connection.next().is_some() {}
    let _handover = HANDOVER.read();
    drop(connection);
    0
}

/// A client's connection, closed when dropped.
struct Connection {
    pipe: Pipe,
    /// The contexts it bound.
    contexts: Vec<BoundContext, ProcessHeap>,
    auth: Option<Auth>,
    /// The registrations whose security callback let this client in.
    allowed: Vec<Registration, ProcessHeap>,
}

#[derive(Clone, Copy)]
struct BoundContext {
    id: u16,
    iface: SyntaxId,
    syntax: SyntaxId,
}

/// Why a call has no reply: the status, and whether the manager may have run.
struct Fault {
    status: u32,
    executed: bool,
}

impl Fault {
    /// Refused before anything ran.
    fn refused(status: u32) -> Fault {
        Fault { status, executed: false }
    }
}

impl From<u32> for Fault {
    fn from(status: u32) -> Fault {
        Fault::refused(status)
    }
}

impl Connection {
    /// Serve the client up to the end of its next call; `None` ends the
    /// connection.
    fn next(&mut self) -> Option<()> {
        let mut call = Assembler::new(&heap());
        loop {
            let fragment = self.pipe.recv()?;
            match pdu::Header::parse(&fragment).ok()?.ptype {
                ptype::BIND | ptype::ALTER_CONTEXT => {
                    if !self.answer_bind(&fragment).ok()? {
                        return None;
                    }
                }
                ptype::REQUEST => match call.feed(&fragment).ok()? {
                    Fed::More => {}
                    Fed::Done => {
                        self.request(call);
                        return Some(());
                    }
                    Fed::Fault { .. } => return None,
                },
                ptype::CO_CANCEL | ptype::ORPHANED => {}
                _ => return None,
            }
        }
    }

    /// Answer a bind or alter-context PDU; false when the client is gone, an
    /// error when the PDU is bad.
    fn answer_bind(&mut self, fragment: &[u8]) -> Result<bool, u32> {
        let (h, bind) = pdu::parse_bind(fragment, &heap()).map_err(|e| e.status())?;
        let first = h.ptype == ptype::BIND;
        if first {
            if let Some(auth) = bind.auth
                && authn_service(u32::from(auth.service)).is_err()
            {
                let nak = pdu::encode_bind_nak(h.call_id, binding::NAK_AUTH_NOT_RECOGNIZED, &heap());
                return Ok(self.pipe.send(&nak));
            }
            self.auth = bind.auth;
        }
        let mut results = Vec::new_in(heap());
        for context in &bind.contexts {
            let (id, iface) = (context.id, context.abstract_syntax);
            let r = if iface == rpc::MGMT {
                pdu::negotiate(&context.transfer, Some(&[NDR20]))
            } else {
                let syntaxes = SERVER.read().interface(iface).map(|i| i.syntaxes);
                let syntaxes = syntaxes.map(|known| copy_known(&known)).transpose()?;
                pdu::negotiate(&context.transfer, syntaxes.as_deref())
            };
            if r.result == pdu::result::ACCEPTANCE {
                self.contexts.retain(|c| c.id != id);
                push(&mut self.contexts, BoundContext { id, iface, syntax: r.transfer })?;
            }
            push(&mut results, r)?;
        }
        let sec_addr = copy(if first { b"\0" } else { &[][..] })?;
        let ack: BindAck<ProcessHeap> =
            BindAck { max_xmit: pdu::MAX_FRAG, max_recv: pdu::MAX_FRAG, assoc_group: 0x1234_5678, sec_addr, results };
        let kind = if first { ptype::BIND_ACK } else { ptype::ALTER_CONTEXT_RESP };
        Ok(self.pipe.send(&pdu::encode_bind_ack(kind, h.call_id, &ack, &heap())))
    }

    /// Run a call and send its reply, or the fault it ended in.
    fn request(&mut self, call: Assembler<ProcessHeap>) {
        let (id, context) = (call.call_id, call.context);
        let bound = self.contexts.iter().copied().find(|c| c.id == context);
        match bound {
            None => self.answer(id, context, Err(Fault::refused(NCA_S_UNK_IF))),
            Some(bound) if bound.iface == rpc::MGMT => self.answer(id, context, manage(call.opnum)),
            Some(bound) => {
                let handle = Call {
                    serial: binding::next_serial(),
                    pipe: self.pipe.handle(),
                    object: call.object,
                    iface: bound.iface,
                    opnum: call.opnum,
                    auth: self.auth,
                };
                // The call is in progress until its answer is sent: a server
                // that it stops ends no sooner.
                match CallHandle::new(handle).and_then(|handle| Admitted::new(bound.iface, handle)) {
                    Ok(admitted) => {
                        let result = self.dispatch(&admitted, bound, call.opnum, &call.stub);
                        log_call(bound.iface, call.opnum, result.as_ref().map_or_else(|f| f.status, |_| 0));
                        self.answer(id, context, result);
                    }
                    Err(e) => self.answer(id, context, Err(Fault::refused(e))),
                }
            }
        }
    }

    fn answer(&self, call_id: u32, context: u16, result: Result<Bytes, Fault>) {
        match result {
            Ok(stub) => {
                let head = pdu::CallHead { kind: ptype::RESPONSE, call_id, context, opnum: 0, object: None };
                for fragment in pdu::encode_call(&head, &stub, pdu::MAX_FRAG, &heap()) {
                    if !self.pipe.send(&fragment) {
                        return;
                    }
                }
            }
            Err(Fault { status, executed }) => {
                self.pipe.send(&pdu::encode_fault(call_id, context, status, !executed, &heap()));
            }
        }
    }

    /// Call the interface's stub for procedure `opnum`: the reply's stub data.
    fn dispatch(&mut self, admitted: &Admitted, bound: BoundContext, opnum: u16, stub: &[u8]) -> Result<Bytes, Fault> {
        let Interface { registration, spec, epv, flags, callback, .. } = admitted.interface;
        let call = admitted.handle.0;
        if flags & RPC_IF_ALLOW_SECURE_ONLY != 0 && self.auth.is_none_or(|a| a.level < AUTHN_LEVEL_CONNECT) {
            return Err(Fault::refused(RPC_S_ACCESS_DENIED));
        }
        let (_, table) = syntaxes(spec).find(|(s, _)| *s == bound.syntax).ok_or(NCA_S_UNK_IF)?;
        let count = if table.is_null() { 0 } else { field!(table, RpcDispatchTable.dispatch_table_count).read() };
        if u32::from(opnum) >= count {
            return Err(Fault::refused(NCA_S_OP_RNG_ERROR));
        }
        let routine = field!(table, RpcDispatchTable.dispatch_table).read().add(usize::from(opnum)).read();
        // The interface's security callback, once per connection (Learn:
        // RpcServerRegisterIf2); not RPC_S_OK refuses the call.
        if !callback.is_null() && !self.allowed.contains(&registration) {
            if callback.call(spec, call)? != RPC_S_OK {
                return Err(Fault::refused(RPC_S_ACCESS_DENIED));
            }
            push(&mut self.allowed, registration)?;
        }
        // The message lives on the process heap, as the program's stubs may
        // keep its address for the call; the input buffer too, which the
        // stub may replace with its reply.
        let block = HeapBlock::new_zeroed(size_of::<RpcMessage>() as u64).ok_or(RPC_S_OUT_OF_MEMORY)?;
        let input = HeapBlock::from_bytes(if stub.is_empty() { &[0] } else { stub }).ok_or(RPC_S_OUT_OF_MEMORY)?;
        let message = GuestPtr::<RpcMessage>::new(block.addr());
        message.write(RpcMessage {
            handle: call,
            // NDR's little-endian ASCII IEEE data representation.
            data_representation: 0x10,
            _pad0: 0,
            buffer: GuestPtr::new(input.addr()),
            buffer_length: stub.len() as u32,
            proc_num: u32::from(opnum),
            transfer_syntax: identifier(bound.syntax),
            rpc_interface_information: spec,
            reserved_for_runtime: GuestPtr::null(),
            manager_epv: epv,
            import_context: GuestPtr::null(),
            rpc_flags: 0,
            _pad1: 0,
        });
        let returned = routine.call(message);
        let output = field!(message, RpcMessage.buffer).read();
        // The reply the stub allocated (stub.rs), freed as it drops.
        let _output = if output.addr() == input.addr() { None } else { HeapBlock::from_raw(output.addr()) };
        returned.map_err(|status| Fault { status, executed: true })?;
        let len = if output.is_null() { 0 } else { field!(message, RpcMessage.buffer_length).read() };
        copy_out(GuestSlice::new(output, len as usize)).map_err(|status| Fault { status, executed: true })
    }
}

/// The transfer syntaxes that an interface has.
fn copy_known(syntaxes: &[Option<SyntaxId>]) -> Result<Vec<SyntaxId, ProcessHeap>, u32> {
    let mut known = Vec::new_in(heap());
    for &syntax in syntaxes.iter().flatten() {
        push(&mut known, syntax)?;
    }
    Ok(known)
}

fn copy_out(reply: GuestSlice<u8>) -> Result<Bytes, u32> {
    let mut v = Bytes::new_in(heap());
    v.try_reserve_exact(reply.len()).map_err(|_| RPC_S_OUT_OF_MEMORY)?;
    v.resize(reply.len(), 0);
    reply.read_into(&mut v);
    Ok(v)
}

/// `RPC_MESSAGE.TransferSyntax`.
fn identifier(syntax: SyntaxId) -> GuestPtr<RpcSyntaxIdentifier> {
    static NDR20_ID: [RpcSyntaxIdentifier; 1] = [RpcSyntaxIdentifier([
        0x04, 0x5d, 0x88, 0x8a, 0xeb, 0x1c, 0xc9, 0x11, 0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60, 2, 0, 0, 0,
    ])];
    static NDR64_ID: [RpcSyntaxIdentifier; 1] = [RpcSyntaxIdentifier([
        0x33, 0x05, 0x71, 0x71, 0xba, 0xbe, 0x37, 0x49, 0x83, 0x19, 0xb5, 0xdb, 0xef, 0x9c, 0xcc, 0x36, 1, 0, 0, 0,
    ])];
    start_of(if syntax == NDR64 { &NDR64_ID } else { &NDR20_ID })
}

/// A call of the management interface.
fn manage(opnum: u16) -> Result<Bytes, Fault> {
    if opnum != rpc::MGMT_IS_SERVER_LISTENING {
        return Err(Fault::refused(NCA_S_OP_RNG_ERROR));
    }
    // The stub data: the status, then the boolean.
    let reply = if super::listening() { [0, 1] } else { [RPC_S_NOT_LISTENING, 0] };
    let mut stub = [0u8; 8];
    for (d, s) in stub.iter_mut().zip(reply.iter().flat_map(|v| v.to_le_bytes())) {
        *d = s;
    }
    Ok(copy(&stub)?)
}

/// The `RPC_BINDING_HANDLE` of a call, which ends when this drops.
struct CallHandle(BindingHandle);

impl CallHandle {
    fn new(call: Call) -> Result<CallHandle, u32> {
        BINDINGS.insert(Binding::Call(call)).map(CallHandle)
    }
}

impl Drop for CallHandle {
    fn drop(&mut self) {
        BINDINGS.remove(self.0);
    }
}

/// A call that the server took: it is in progress until this drops.
struct Admitted {
    interface: Interface,
    handle: CallHandle,
}

impl Admitted {
    /// Take the call `handle` of the interface `iface`, if that is registered
    /// and the server listens, or it is an auto-listen one. A stop, or an end
    /// of the registration, that comes later waits for the call.
    fn new(iface: SyntaxId, handle: CallHandle) -> Result<Admitted, u32> {
        let thread = k::GetCurrentThreadId();
        let mut server = SERVER.write();
        let interface = *server.interface(iface).ok_or(NCA_S_UNK_IF)?;
        let period = if interface.flags & RPC_IF_AUTOLISTEN != 0 {
            None
        } else if server.listening {
            Some(server.period)
        } else {
            return Err(RPC_S_NOT_LISTENING);
        };
        let registration = interface.registration;
        server.running.push(Running { thread, call: handle.0, registration, period })?;
        Ok(Admitted { interface, handle })
    }
}

impl Drop for Admitted {
    fn drop(&mut self) {
        SERVER.write().running.take(|r| r.call == self.handle.0);
        wake();
    }
}

fn log_call(iface: SyntaxId, opnum: u16, status: u32) {
    use core::sync::atomic::{AtomicU32, Ordering};
    /// Calls logged so far: the first ones of a process go to the log (D964).
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if status == 0 && LOGGED.fetch_add(1, Ordering::Relaxed) >= 64 {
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
