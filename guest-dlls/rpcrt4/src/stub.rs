//! MIDL's interpreted stubs over the `rpc` crate's NDR engine (D965):
//! `NdrClientCall2` (NDR 2.0, `/Oicf`), `NdrClientCall3` (NDR64 or NDR 2.0,
//! whichever the server takes), `NdrServerCall2` and `NdrServerCallAll`.
//!
//! A failed client call raises its status as an exception
//! (`RpcRaiseException`), as Learn describes for stubs without
//! `[comm_status]`/`[fault_status]` parameters; a failed server call raises
//! too, and the server's guard (ptr.rs) turns that into a fault PDU. Only the
//! four functions themselves raise: what the call made is dropped by then.

mod abi;
mod ptr;

use alloc::vec::Vec;

use guest_common::field;
use rpc::ndr::{self, Fault, Mem, ParseError, Proc, call};
use rpc::status::*;
use rpc::{NDR20, NDR64, SyntaxId};

use crate::abi::RpcInterface;
use crate::binding::{self, Association};
use crate::handle::BindingHandle;
use crate::imports::{HeapBlock, ProcessHeap};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::text::push;
use crate::{heap, log, raise};
use abi::{Allocate, Free, MidlStubDesc, MidlStublessProxyInfo};
pub(crate) use abi::{
    ManagerRoutine, MidlServerInfo, MidlSyntaxInfo, RpcCallAttributesV3, RpcDispatchTable, RpcMessage, SecurityCallback,
};

/// The guest process's memory, with a stub descriptor's
/// `pfnAllocate`/`pfnFree`.
struct GuestMem {
    alloc: Allocate,
    free: Free,
}

impl GuestMem {
    fn of(desc: GuestPtr<MidlStubDesc>) -> GuestMem {
        GuestMem {
            alloc: field!(desc, MidlStubDesc.pfn_allocate).read(),
            free: field!(desc, MidlStubDesc.pfn_free).read(),
        }
    }
}

impl Mem for GuestMem {
    fn read(&mut self, addr: u64, out: &mut [u8]) -> Result<(), Fault> {
        if addr == 0 {
            return Err(Fault::NULL_REF);
        }
        GuestSlice::new(GuestPtr::new(addr), out.len()).read_into(out);
        Ok(())
    }

    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        if addr == 0 {
            return Err(Fault::NULL_REF);
        }
        GuestSlice::new(GuestPtr::new(addr), data.len()).copy_from(data);
        Ok(())
    }

    fn alloc(&mut self, size: u64) -> Result<u64, Fault> {
        if self.alloc.is_null() {
            return Err(Fault::NO_MEMORY);
        }
        let block = self.alloc.call(size);
        if block.is_null() { Err(Fault::NO_MEMORY) } else { Ok(block.addr()) }
    }

    fn free(&mut self, addr: u64) {
        if addr != 0 && !self.free.is_null() {
            self.free.call(GuestPtr::new(addr));
        }
    }
}

/// Log a format the interpreter cannot parse (D965), and its fault.
fn parse_failed(e: ParseError, base: GuestPtr<u8>) -> u32 {
    let (mut a, mut b) = ([0u8; 16], [0u8; 16]);
    log(&[
        b"format code 0x",
        crate::hex(u64::from(e.code), &mut a),
        b" at format offset 0x",
        crate::hex(e.at.wrapping_sub(base.addr()), &mut b),
        b" is not implemented",
    ]);
    e.fault.0
}

/// A procedure in one transfer syntax: its parsed format.
struct Procedure {
    syntax: SyntaxId,
    proc: Proc<ProcessHeap>,
}

/// The procedure whose NDR 2.0 format is at `format`; `types` is the type
/// format string.
fn parse_20(mem: &mut GuestMem, format: GuestPtr<u8>, types: GuestPtr<u8>) -> Result<Procedure, u32> {
    match ndr::fmt20::parse_proc(mem, format.addr(), types.addr(), &heap()) {
        Ok(proc) => Ok(Procedure { syntax: NDR20, proc }),
        Err(e) => Err(parse_failed(e, types)),
    }
}

/// The NDR 2.0 format of procedure `procnum`: `ProcString` plus its
/// offset in the `FmtStringOffset` table.
fn proc_format(proc_string: GuestPtr<u8>, offsets: GuestPtr<u16>, procnum: u16) -> GuestPtr<u8> {
    proc_string.add(usize::from(offsets.add(usize::from(procnum)).read()))
}

impl MidlSyntaxInfo {
    /// The procedure `procnum`: NDR64's `FmtStringOffset` is a table of
    /// pointers to procedure formats, NDR 2.0's a table of offsets into
    /// `ProcString`.
    fn procedure(&self, mem: &mut GuestMem, procnum: u16) -> Result<Procedure, u32> {
        if self.fmt_string_offset.is_null() {
            return Err(RPC_S_INTERNAL_ERROR);
        }
        let mut procedure = if self.transfer_syntax.id() == NDR64 {
            let formats = self.fmt_string_offset.cast::<GuestPtr<u8>>();
            let format = formats.add(usize::from(procnum)).read();
            let proc = ndr::fmt64::parse_proc(mem, format.addr(), &heap()).map_err(|e| parse_failed(e, format))?;
            Procedure { syntax: NDR64, proc }
        } else {
            parse_20(mem, proc_format(self.proc_string, self.fmt_string_offset, procnum), self.type_string)?
        };
        procedure.proc.procnum = procnum;
        Ok(procedure)
    }
}

/// The entry of a `MIDL_SYNTAX_INFO` array of `n` for `syntax`, the last one
/// if there are several.
fn syntax_info(infos: GuestPtr<MidlSyntaxInfo>, n: u64, syntax: SyntaxId) -> Option<MidlSyntaxInfo> {
    GuestSlice::new(infos, n.min(4) as usize).iter().filter(|info| info.transfer_syntax.id() == syntax).last()
}

// ------------------------------------------------------------ client

/// The binding handle a procedure uses: its explicit one, or the implicit one
/// that the stub descriptor names.
fn binding_of(proc: &Proc<ProcessHeap>, desc: GuestPtr<MidlStubDesc>, args: GuestPtr<u64>) -> BindingHandle {
    let handle = match call::handle_slot(proc, args.addr()) {
        Some(slot) => GuestPtr::new(slot),
        None => field!(desc, MidlStubDesc.implicit_handle_info).read(),
    };
    if handle.is_null() { BindingHandle::NULL } else { handle.read() }
}

/// The client half of a call: marshal, send, receive, unmarshal. The
/// return value, or the status to raise. `procedures` is `procnum` in each
/// transfer syntax that the client can call in.
fn client(
    desc: GuestPtr<MidlStubDesc>,
    args: GuestPtr<u64>,
    procnum: u16,
    procedures: &[Procedure],
) -> Result<u64, u32> {
    let spec = field!(desc, MidlStubDesc.rpc_interface_information).read();
    let iface = crate::server::interface_id(spec);
    let mut offered = [NDR20; 2];
    for (offer, procedure) in offered.iter_mut().zip(procedures) {
        *offer = procedure.syntax;
    }
    let first = procedures.first().ok_or(RPC_S_INTERNAL_ERROR)?;
    let h = binding_of(&first.proc, desc, args);
    if h.is_null() {
        return Err(RPC_S_INVALID_BINDING);
    }
    let association = Association::open(h, iface, spec, &offered[..procedures.len()]).inspect_err(|&e| {
        if e == RPC_S_SERVER_UNAVAILABLE || e == RPC_S_SERVER_TOO_BUSY {
            binding::log_unreachable(h, e);
        }
    })?;
    let taken = procedures.iter().find(|p| p.syntax == association.syntax());
    let Procedure { proc, .. } = taken.ok_or(RPC_S_INTERNAL_ERROR)?;
    let mut mem = GuestMem::of(desc);
    let stub = match call::client_marshal(proc, &mut mem, args.addr()) {
        Ok(stub) => stub,
        Err(fault) => {
            association.give_back();
            return Err(fault.0);
        }
    };
    let reply = association.call(procnum, &stub).inspect_err(|&status| {
        let text = iface.uuid.to_text();
        let (mut x, mut y) = ([0u8; 16], [0u8; 16]);
        log(&[
            b"client call ",
            &text,
            b" op ",
            crate::hex(u64::from(procnum), &mut x),
            b" failed ",
            crate::hex(u64::from(status), &mut y),
        ]);
    })?;
    call::client_unmarshal(proc, &mut mem, args.addr(), &reply).map_err(|fault| fault.0)
}

/// `CLIENT_CALL_RETURN NdrClientCall2(PMIDL_STUB_DESC pStubDescriptor,
/// PFORMAT_STRING pFormat, ...)`: the entry stub in ptr.rs passes the
/// address of the procedure's arguments.
#[cfg_attr(not(windows), allow(dead_code))] // named by the assembly, which is Windows-only
extern "system" fn client_call2(desc: GuestPtr<MidlStubDesc>, format: GuestPtr<u8>, args: GuestPtr<u64>) -> u64 {
    client_2(desc, format, args).unwrap_or_else(|status| raise(status))
}

fn client_2(desc: GuestPtr<MidlStubDesc>, format: GuestPtr<u8>, args: GuestPtr<u64>) -> Result<u64, u32> {
    let types = field!(desc, MidlStubDesc.p_format_types).read();
    let procedure = parse_20(&mut GuestMem::of(desc), format, types)?;
    let procnum = procedure.proc.procnum;
    client(desc, args, procnum, &[procedure])
}

/// `CLIENT_CALL_RETURN NdrClientCall3(MIDL_STUBLESS_PROXY_INFO *pProxyInfo,
/// unsigned long nProcNum, void *pReturnValue, ...)`: the call in NDR64
/// or NDR 2.0, as the server takes (D965).
#[cfg_attr(not(windows), allow(dead_code))] // named by the assembly, which is Windows-only
extern "system" fn client_call3(
    info: GuestPtr<MidlStublessProxyInfo>,
    procnum: u32,
    ret: GuestPtr<u64>,
    args: GuestPtr<u64>,
) -> u64 {
    client_3(info, procnum as u16, ret, args).unwrap_or_else(|status| raise(status))
}

fn client_3(
    info: GuestPtr<MidlStublessProxyInfo>,
    procnum: u16,
    ret: GuestPtr<u64>,
    args: GuestPtr<u64>,
) -> Result<u64, u32> {
    let info = info.read();
    let mut mem = GuestMem::of(info.p_stub_desc);
    let mut procedures = Vec::new_in(heap());
    for syntax in [NDR64, NDR20] {
        if let Some(syntax) = syntax_info(info.p_syntax_info, info.n_count, syntax) {
            push(&mut procedures, syntax.procedure(&mut mem, procnum)?)?;
        }
    }
    let r = client(info.p_stub_desc, args, procnum, &procedures)?;
    if !ret.is_null() {
        ret.write(r);
    }
    Ok(r)
}

// ------------------------------------------------------------ server

/// The server half: unmarshal into a new argument area, call the manager
/// routine, marshal the reply into `RPC_MESSAGE.Buffer`.
fn server(
    message: GuestPtr<RpcMessage>,
    proc: &Proc<ProcessHeap>,
    desc: GuestPtr<MidlStubDesc>,
    manager: ManagerRoutine,
) -> Result<(), u32> {
    let mut mem = GuestMem::of(desc);
    let RpcMessage { handle, buffer, buffer_length, .. } = message.read();
    let stub = crate::ptr::bytes(buffer.addr(), buffer_length as usize);
    let slots = u64::from(proc.stack_size).div_ceil(8).max(1);
    // The manager's argument area.
    let area = HeapBlock::new_zeroed(slots * 8).ok_or(RPC_S_OUT_OF_MEMORY)?;
    let args = GuestSlice::<u64>::new(GuestPtr::new(area.addr()), slots as usize);
    call::server_unmarshal(proc, &mut mem, area.addr(), stub).map_err(|fault| fault.0)?;
    if let Some(slot) = call::handle_slot(proc, area.addr()) {
        GuestPtr::new(slot).write(handle);
    }
    let returned = manager.call(args);
    let reply = returned.and_then(|returned| {
        let float = proc.params.iter().any(|p| {
            p.attrs & ndr::attr::RETURN != 0
                && matches!(proc.types.get(p.ty), ndr::Ty::Base(ndr::Base::F32 | ndr::Base::F64))
        });
        let value = if float { returned.xmm0 } else { returned.rax };
        call::server_marshal(proc, &mut mem, area.addr(), value).map_err(|fault| fault.0)
    });
    call::server_free(proc, &mut mem, area.addr());
    let reply = reply?;
    // The reply buffer, freed by the runtime (server.rs) after it sends it.
    let out = HeapBlock::from_bytes(if reply.is_empty() { &[0] } else { &reply }).ok_or(RPC_S_OUT_OF_MEMORY)?;
    field!(message, RpcMessage.buffer).write(GuestPtr::new(out.into_raw()));
    field!(message, RpcMessage.buffer_length).write(reply.len() as u32);
    Ok(())
}

impl RpcMessage {
    /// The interface's `MIDL_SERVER_INFO`.
    fn server_info(&self) -> MidlServerInfo {
        field!(self.rpc_interface_information, RpcInterface.interpreter_info).read().read()
    }

    /// The manager routine of the procedure called: the manager EPV's entry,
    /// else the server info's dispatch table's.
    fn manager(&self, info: &MidlServerInfo) -> Result<ManagerRoutine, u32> {
        let table = if self.manager_epv.is_null() { info.dispatch_table } else { self.manager_epv };
        let routine =
            if table.is_null() { ManagerRoutine::NULL } else { table.add(usize::from(self.proc_num as u16)).read() };
        if routine.is_null() { Err(RPC_S_PROCNUM_OUT_OF_RANGE) } else { Ok(routine) }
    }
}

/// `void NdrServerCall2(PRPC_MESSAGE pRpcMsg)`: an NDR 2.0 `/Oicf` call.
#[unsafe(no_mangle)]
pub extern "system" fn NdrServerCall2(message: GuestPtr<RpcMessage>) {
    if let Err(status) = server_2(message) {
        raise(status);
    }
}

fn server_2(message: GuestPtr<RpcMessage>) -> Result<(), u32> {
    let m = message.read();
    let info = m.server_info();
    let desc = info.p_stub_desc;
    let types = field!(desc, MidlStubDesc.p_format_types).read();
    let format = proc_format(info.proc_string, info.fmt_string_offset, m.proc_num as u16);
    let procedure = parse_20(&mut GuestMem::of(desc), format, types)?;
    server(message, &procedure.proc, desc, m.manager(&info)?)
}

/// `void NdrServerCallAll(PRPC_MESSAGE pRpcMsg)`: a call in the transfer
/// syntax the connection negotiated (`RPC_MESSAGE.TransferSyntax`).
#[unsafe(no_mangle)]
pub extern "system" fn NdrServerCallAll(message: GuestPtr<RpcMessage>) {
    if let Err(status) = server_all(message) {
        raise(status);
    }
}

fn server_all(message: GuestPtr<RpcMessage>) -> Result<(), u32> {
    let m = message.read();
    let info = m.server_info();
    let desc = info.p_stub_desc;
    let syntax = m.transfer_syntax.read().id();
    let syntax = syntax_info(info.p_syntax_info, info.n_count, syntax).ok_or(RPC_S_UNSUPPORTED_TRANS_SYN)?;
    let procedure = syntax.procedure(&mut GuestMem::of(desc), m.proc_num as u16)?;
    server(message, &procedure.proc, desc, m.manager(&info)?)
}
