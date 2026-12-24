//! MIDL's interpreted stubs over the `rpc` crate's NDR engine (D965):
//! `NdrClientCall2` (NDR 2.0, `/Oicf`), `NdrClientCall3` (NDR64 or NDR 2.0,
//! whichever the server takes), `NdrServerCall2` and `NdrServerCallAll`.
//!
//! A failed client call raises its status as an exception
//! (`RpcRaiseException`), as Learn describes for stubs without
//! `[comm_status]`/`[fault_status]` parameters; a failed server call raises
//! too, and the server's guard (ptr.rs) turns that into a fault PDU.

mod abi;
pub(crate) mod ptr;

use rpc::ndr::{self, Fault, Mem, ParseError, Proc, call};
use rpc::status::*;
use rpc::{NDR20, NDR64, SyntaxId};

use crate::abi::{RpcInterface, SyntaxBytes};
use crate::imports::{HeapBlock, ProcessHeap};
use crate::{binding, heap, log, raise};
pub(crate) use abi::{MidlServerInfo, MidlSyntaxInfo, RpcCallAttributesV3, RpcDispatchTable, RpcMessage};
use abi::{MidlStubDesc, MidlStublessProxyInfo};
use guest_common::field;
use ptr::{GuestPtr, GuestSlice};

/// The guest process's memory, with a stub descriptor's
/// `pfnAllocate`/`pfnFree`.
struct GuestMem {
    alloc: u64,
    free: u64,
}

impl GuestMem {
    fn of(desc: u64) -> GuestMem {
        let d = GuestPtr::<MidlStubDesc>::new(desc);
        GuestMem { alloc: field!(d, MidlStubDesc.pfn_allocate).read(), free: field!(d, MidlStubDesc.pfn_free).read() }
    }
}

impl Mem for GuestMem {
    fn read(&mut self, addr: u64, out: &mut [u8]) -> Result<(), Fault> {
        if addr == 0 {
            return Err(Fault::NULL_REF);
        }
        ptr::copy(out.as_mut_ptr() as u64, addr, out.len() as u64);
        Ok(())
    }

    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        if addr == 0 {
            return Err(Fault::NULL_REF);
        }
        ptr::copy(addr, data.as_ptr() as u64, data.len() as u64);
        Ok(())
    }

    fn alloc(&mut self, size: u64) -> Result<u64, Fault> {
        if self.alloc == 0 {
            return Err(Fault::NO_MEMORY);
        }
        match ptr::call1(self.alloc, size) {
            0 => Err(Fault::NO_MEMORY),
            p => Ok(p),
        }
    }

    fn free(&mut self, addr: u64) {
        if addr != 0 && self.free != 0 {
            ptr::call1(self.free, addr);
        }
    }
}

/// Log a format the interpreter cannot parse (D965), and its fault.
fn parse_failed(e: ParseError, base: u64) -> u32 {
    let (mut a, mut b) = ([0u8; 16], [0u8; 16]);
    log(&[
        b"format code 0x",
        crate::hex(u64::from(e.code), &mut a),
        b" at format offset 0x",
        crate::hex(e.at.wrapping_sub(base), &mut b),
        b" is not implemented",
    ]);
    e.fault.0
}

/// The binding handle a procedure uses.
fn binding_of(proc: &Proc<ProcessHeap>, desc: u64, args: u64) -> u64 {
    match call::handle_slot(proc, args) {
        Some(slot) => GuestPtr::<u64>::new(slot).read(),
        None => {
            // MIDL_STUB_DESC.IMPLICIT_HANDLE_INFO.pPrimitiveHandle
            let p = GuestPtr::<u64>::new(
                field!(GuestPtr::<MidlStubDesc>::new(desc), MidlStubDesc.implicit_handle_info).read(),
            );
            if p.is_null() { 0 } else { p.read() }
        }
    }
}

/// One syntax a client can call in: its transfer syntax and the parsed
/// procedure.
struct Syntax {
    id: SyntaxId,
    proc: Proc<ProcessHeap>,
}

/// The client half of a call: marshal, send, receive, unmarshal. The
/// return value, or the status to raise.
fn client(desc: u64, args: u64, procnum: u16, syntaxes: &mut [Option<Syntax>; 2]) -> Result<u64, u32> {
    let spec = field!(GuestPtr::<MidlStubDesc>::new(desc), MidlStubDesc.rpc_interface_information).read();
    let iface = crate::server::interface_id(spec);
    let offered: [SyntaxId; 2];
    let n = {
        let mut o = [NDR20; 2];
        let mut n = 0;
        for s in syntaxes.iter().flatten() {
            o[n] = s.id;
            n += 1;
        }
        offered = o;
        n
    };
    if n == 0 {
        return Err(RPC_S_INTERNAL_ERROR);
    }
    let first = syntaxes.iter().flatten().next().ok_or(RPC_S_INTERNAL_ERROR)?;
    let h = binding_of(&first.proc, desc, args);
    if h == 0 {
        return Err(RPC_S_INVALID_BINDING);
    }
    let mut a = binding::open(h, iface, spec, &offered[..n]).inspect_err(|&e| {
        if e == RPC_S_SERVER_UNAVAILABLE || e == RPC_S_SERVER_TOO_BUSY {
            binding::unreachable_once(h, e);
        }
    })?;
    let Some(s) = syntaxes.iter().flatten().find(|s| s.id == a.syntax) else {
        binding::close(a, false);
        return Err(RPC_S_INTERNAL_ERROR);
    };
    let mut mem = GuestMem::of(desc);
    let stub = match call::client_marshal(&s.proc, &mut mem, args) {
        Ok(v) => v,
        Err(f) => {
            binding::close(a, true);
            return Err(f.0);
        }
    };
    let reply = binding::transact(&mut a, procnum, &stub);
    binding::close(a, reply.as_ref().map_or_else(|f| f.good, |_| true));
    let reply = reply.map_err(|f| {
        let text = iface.uuid.to_text();
        let (mut x, mut y) = ([0u8; 16], [0u8; 16]);
        log(&[
            b"client call ",
            &text,
            b" op ",
            crate::hex(u64::from(procnum), &mut x),
            b" failed ",
            crate::hex(u64::from(f.status), &mut y),
        ]);
        f.status
    })?;
    call::client_unmarshal(&s.proc, &mut mem, args, &reply).map_err(|f| f.0)
}

/// `CLIENT_CALL_RETURN NdrClientCall2(PMIDL_STUB_DESC pStubDescriptor,
/// PFORMAT_STRING pFormat, ...)`: the entry stub in ptr.rs passes the
/// address of the procedure's arguments.
#[cfg_attr(not(windows), allow(dead_code))] // named by the assembly, which is Windows-only
pub(crate) extern "system" fn client_call2(desc: u64, format: u64, args: u64) -> u64 {
    let types = field!(GuestPtr::<MidlStubDesc>::new(desc), MidlStubDesc.p_format_types).read();
    let proc = match ndr::fmt20::parse_proc(&mut GuestMem::of(desc), format, types, &heap()) {
        Ok(p) => p,
        Err(e) => raise(parse_failed(e, types)),
    };
    let procnum = proc.procnum;
    let mut s = [Some(Syntax { id: NDR20, proc }), None];
    match client(desc, args, procnum, &mut s) {
        Ok(r) => r,
        Err(status) => raise(status),
    }
}

/// The procedure `procnum` of a `MIDL_SYNTAX_INFO` (`si`): NDR64's
/// `FmtStringOffset` is a table of pointers to procedure formats, NDR
/// 2.0's a table of offsets into `ProcString`.
fn parse_in(
    mem: &mut GuestMem,
    si: GuestPtr<MidlSyntaxInfo>,
    id: SyntaxId,
    procnum: u16,
) -> Result<Proc<ProcessHeap>, u32> {
    let si = si.read();
    if si.fmt_string_offset == 0 {
        return Err(RPC_S_INTERNAL_ERROR);
    }
    let r = if id == NDR64 {
        let at = GuestPtr::<u64>::new(si.fmt_string_offset).add(usize::from(procnum)).read();
        ndr::fmt64::parse_proc(mem, at, &heap()).map_err(|e| parse_failed(e, at))
    } else {
        let at = proc_format(si.proc_string, si.fmt_string_offset, procnum);
        ndr::fmt20::parse_proc(mem, at, si.type_string, &heap()).map_err(|e| parse_failed(e, si.type_string))
    };
    r.map(|mut p| {
        p.procnum = procnum;
        p
    })
}

/// The NDR 2.0 format of procedure `procnum`: `ProcString` plus its
/// offset in the `FmtStringOffset` table of `u16`s.
fn proc_format(proc_string: u64, offsets: u64, procnum: u16) -> u64 {
    proc_string + u64::from(GuestPtr::<u16>::new(offsets).add(usize::from(procnum)).read())
}

/// The transfer syntaxes of a `MIDL_SYNTAX_INFO` array, NDR64 first.
fn syntax_infos(si: u64, n: u64) -> [Option<(SyntaxId, GuestPtr<MidlSyntaxInfo>)>; 2] {
    let mut out = [None, None];
    let infos = GuestSlice::<MidlSyntaxInfo>::new(GuestPtr::new(si), n.min(4) as usize);
    for i in 0..infos.len() {
        let e = infos.ptr().add(i);
        match SyntaxId::from_bytes(&field!(e, MidlSyntaxInfo.transfer_syntax).read()) {
            Some(id) if id == NDR64 => out[0] = Some((id, e)),
            Some(id) if id == NDR20 => out[1] = Some((id, e)),
            _ => {}
        }
    }
    out
}

/// `CLIENT_CALL_RETURN NdrClientCall3(MIDL_STUBLESS_PROXY_INFO *pProxyInfo,
/// unsigned long nProcNum, void *pReturnValue, ...)`: the call in NDR64
/// or NDR 2.0, as the server takes (D965).
#[cfg_attr(not(windows), allow(dead_code))] // named by the assembly, which is Windows-only
pub(crate) extern "system" fn client_call3(info: u64, procnum: u64, ret: u64, args: u64) -> u64 {
    let procnum = procnum as u32 as u16;
    let info = GuestPtr::<MidlStublessProxyInfo>::new(info).read();
    let (desc, si, n) = (info.p_stub_desc, info.p_syntax_info, info.n_count);
    let mut mem = GuestMem::of(desc);
    let mut s = [None, None];
    for (slot, found) in s.iter_mut().zip(syntax_infos(si, n)) {
        if let Some((id, e)) = found {
            match parse_in(&mut mem, e, id, procnum) {
                Ok(proc) => *slot = Some(Syntax { id, proc }),
                Err(status) => raise(status),
            }
        }
    }
    match client(desc, args, procnum, &mut s) {
        Ok(r) => {
            if ret != 0 {
                GuestPtr::<u64>::new(ret).write(r);
            }
            r
        }
        Err(status) => raise(status),
    }
}

// ------------------------------------------------------------ server

/// The server half: unmarshal into a new argument area, call the manager
/// routine, marshal the reply into `RPC_MESSAGE.Buffer`.
fn server(msg: u64, proc: &Proc<ProcessHeap>, desc: u64, manager: u64) {
    let mut mem = GuestMem::of(desc);
    let m = GuestPtr::<RpcMessage>::new(msg);
    let message = m.read();
    let stub = ptr::bytes(message.buffer, message.buffer_length as usize);
    let size = u64::from(proc.stack_size).max(8).next_multiple_of(8);
    // The manager's argument area. `raise` does not return: each path to
    // it drops the block first.
    let Some(area) = HeapBlock::new_zeroed(size) else { raise(RPC_S_OUT_OF_MEMORY) };
    let stack = area.addr();
    if let Err(f) = call::server_unmarshal(proc, &mut mem, stack, stub) {
        drop(area);
        raise(f.0);
    }
    if let Some(slot) = call::handle_slot(proc, stack) {
        GuestPtr::<u64>::new(slot).write(message.handle);
    }
    let r = ptr::invoke(manager, stack, size / 8);
    let ret = match r {
        Ok(v) => {
            let float = proc.params.iter().any(|p| {
                p.attrs & ndr::attr::RETURN != 0
                    && matches!(proc.types.get(p.ty), ndr::Ty::Base(ndr::Base::F32 | ndr::Base::F64))
            });
            if float { v.xmm0 } else { v.rax }
        }
        Err(code) => {
            call::server_free(proc, &mut mem, stack);
            drop(area);
            raise(code);
        }
    };
    let reply = call::server_marshal(proc, &mut mem, stack, ret);
    call::server_free(proc, &mut mem, stack);
    drop(area);
    let reply = match reply {
        Ok(v) => v,
        Err(f) => raise(f.0),
    };
    // The reply buffer, freed by the runtime (server.rs) after it sends it.
    let Some(out) = HeapBlock::from_bytes(if reply.is_empty() { &[0] } else { &reply }) else {
        raise(RPC_S_OUT_OF_MEMORY)
    };
    field!(m, RpcMessage.buffer).write(out.into_raw());
    field!(m, RpcMessage.buffer_length).write(reply.len() as u32);
}

/// The manager routine of procedure `procnum`: the manager EPV's entry,
/// else the server info's dispatch table.
fn manager_of(msg: &RpcMessage, info: &MidlServerInfo, procnum: u16) -> u64 {
    let table = if msg.manager_epv != 0 { msg.manager_epv } else { info.dispatch_table };
    if table == 0 { 0 } else { GuestPtr::<u64>::new(table).add(usize::from(procnum)).read() }
}

/// A server call's message, its interface's `MIDL_SERVER_INFO` and the
/// procedure number.
fn server_call(msg: u64) -> (RpcMessage, MidlServerInfo, u16) {
    let m = GuestPtr::<RpcMessage>::new(msg).read();
    let spec = GuestPtr::<RpcInterface>::new(m.rpc_interface_information);
    let info = field!(spec, RpcInterface.interpreter_info).read();
    (m, GuestPtr::<MidlServerInfo>::new(info).read(), m.proc_num as u16)
}

/// `void NdrServerCall2(PRPC_MESSAGE pRpcMsg)`: an NDR 2.0 `/Oicf` call.
#[unsafe(no_mangle)]
pub extern "system" fn NdrServerCall2(msg: u64) {
    let (m, si, procnum) = server_call(msg);
    let desc = si.p_stub_desc;
    let types = field!(GuestPtr::<MidlStubDesc>::new(desc), MidlStubDesc.p_format_types).read();
    let at = proc_format(si.proc_string, si.fmt_string_offset, procnum);
    let proc = match ndr::fmt20::parse_proc(&mut GuestMem::of(desc), at, types, &heap()) {
        Ok(p) => p,
        Err(e) => raise(parse_failed(e, types)),
    };
    let manager = manager_of(&m, &si, procnum);
    if manager == 0 {
        raise(RPC_S_PROCNUM_OUT_OF_RANGE);
    }
    server(msg, &proc, desc, manager);
}

/// `void NdrServerCallAll(PRPC_MESSAGE pRpcMsg)`: a call in the transfer
/// syntax the connection negotiated (`RPC_MESSAGE.TransferSyntax`).
#[unsafe(no_mangle)]
pub extern "system" fn NdrServerCallAll(msg: u64) {
    let (m, info, procnum) = server_call(msg);
    let desc = info.p_stub_desc;
    let want = SyntaxId::from_bytes(&GuestPtr::<SyntaxBytes>::new(m.transfer_syntax).read()).unwrap_or(NDR20);
    let Some((id, e)) =
        syntax_infos(info.p_syntax_info, info.n_count).into_iter().flatten().find(|(id, _)| *id == want)
    else {
        raise(RPC_S_UNSUPPORTED_TRANS_SYN)
    };
    let proc = match parse_in(&mut GuestMem::of(desc), e, id, procnum) {
        Ok(p) => p,
        Err(status) => raise(status),
    };
    let manager = manager_of(&m, &info, procnum);
    if manager == 0 {
        raise(RPC_S_PROCNUM_OUT_OF_RANGE);
    }
    server(msg, &proc, desc, manager);
}
