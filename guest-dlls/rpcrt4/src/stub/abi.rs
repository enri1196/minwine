//! The x64 layouts of the MIDL stubs' and the server's structures
//! (`rpcdcep.h`, `rpcndr.h`, `rpcasync.h`), as `crate::abi`'s. The i686
//! build has no stub interpreter (D1148) and leaves them out.

use core::mem::{offset_of, size_of};

use nt_types::abi::Guid;

use crate::abi::{IfSpec, RpcSyntaxIdentifier};
use crate::handle::BindingHandle;
use crate::ptr::{GuestFn, GuestPtr, GuestSlice};
use crate::stub::ptr::{Invoked, invoke};

guest_common::handle_types! {
    /// An `RPC_DISPATCH_FUNCTION`: the program's address of `NdrServerCall2` or
    /// `NdrServerCallAll`, or a stub of its own.
    DispatchRoutine;
    /// A manager routine: the program's implementation of one procedure.
    ManagerRoutine;
    /// An `RPC_IF_CALLBACK_FN`, or NULL: the program's say on who may call.
    SecurityCallback;
    /// `MIDL_STUB_DESC.pfnAllocate`: the program's `MIDL_user_allocate`.
    Allocate;
    /// `MIDL_STUB_DESC.pfnFree`: the program's `MIDL_user_free`.
    Free;
}

// The server's calls into the program go through the guard: `Err` with the
// code of an exception that the program's function raised.

impl DispatchRoutine {
    pub(crate) fn call(self, message: GuestPtr<RpcMessage>) -> Result<(), u32> {
        let mut args = [message.addr()];
        invoke(self.wide(), GuestPtr::of(&mut args).into()).map(drop)
    }
}

impl ManagerRoutine {
    /// Call it with the slots `args` as its arguments.
    pub(crate) fn call(self, args: GuestSlice<u64>) -> Result<Invoked, u32> {
        invoke(self.wide(), args)
    }
}

impl SecurityCallback {
    /// Its answer: `RPC_S_OK` lets the client of `call` in.
    pub(crate) fn call(self, spec: IfSpec, call: BindingHandle) -> Result<u32, u32> {
        let mut args = [spec.addr(), call.wide()];
        invoke(self.wide(), GuestPtr::of(&mut args).into()).map(|r| r.rax as u32)
    }
}

impl Allocate {
    pub(crate) fn call(self, size: u64) -> GuestPtr<u8> {
        GuestFn::<extern "system" fn(u64) -> GuestPtr<u8>>::new(self.wide()).call((size,))
    }
}

impl Free {
    pub(crate) fn call(self, block: GuestPtr<u8>) {
        GuestFn::<extern "system" fn(GuestPtr<u8>)>::new(self.wide()).call((block,));
    }
}

/// `RPC_DISPATCH_TABLE`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RpcDispatchTable {
    pub dispatch_table_count: u32,
    pub _pad0: u32,
    pub dispatch_table: GuestPtr<DispatchRoutine>,
    pub reserved: u64,
}

/// `MIDL_STUB_DESC`, up to `pFormatTypes` (the fields after it are not
/// read).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlStubDesc {
    pub rpc_interface_information: IfSpec,
    pub pfn_allocate: Allocate,
    pub pfn_free: Free,
    /// `IMPLICIT_HANDLE_INFO`: `pPrimitiveHandle` (or the auto/generic
    /// handle pointer).
    pub implicit_handle_info: GuestPtr<BindingHandle>,
    pub apfn_ndr_rundown_routines: u64,
    pub a_generic_binding_routine_pairs: u64,
    pub apfn_expr_eval: u64,
    pub a_xmit_quintuple: u64,
    pub p_format_types: GuestPtr<u8>,
}

/// `MIDL_SERVER_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlServerInfo {
    pub p_stub_desc: GuestPtr<MidlStubDesc>,
    /// `DispatchTable`: the manager routines.
    pub dispatch_table: GuestPtr<ManagerRoutine>,
    pub proc_string: GuestPtr<u8>,
    /// Where each procedure's format starts in `proc_string`.
    pub fmt_string_offset: GuestPtr<u16>,
    pub thunk_table: u64,
    pub p_transfer_syntax: GuestPtr<RpcSyntaxIdentifier>,
    pub n_count: u64,
    pub p_syntax_info: GuestPtr<MidlSyntaxInfo>,
}

/// `MIDL_SYNTAX_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlSyntaxInfo {
    pub transfer_syntax: RpcSyntaxIdentifier,
    pub _pad0: u32,
    pub dispatch_table: GuestPtr<RpcDispatchTable>,
    pub proc_string: GuestPtr<u8>,
    /// NDR 2.0's, as `MIDL_SERVER_INFO`'s; NDR64 has a table of
    /// `GuestPtr<u8>`s to the procedures' formats here.
    pub fmt_string_offset: GuestPtr<u16>,
    pub type_string: GuestPtr<u8>,
    pub a_user_marshal_quadruple: u64,
    pub p_method_properties: u64,
    pub reserved2: u64,
}

/// `MIDL_STUBLESS_PROXY_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlStublessProxyInfo {
    pub p_stub_desc: GuestPtr<MidlStubDesc>,
    pub proc_format_string: GuestPtr<u8>,
    pub format_string_offset: GuestPtr<u16>,
    pub p_transfer_syntax: GuestPtr<RpcSyntaxIdentifier>,
    pub n_count: u64,
    pub p_syntax_info: GuestPtr<MidlSyntaxInfo>,
}

/// `RPC_MESSAGE`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RpcMessage {
    pub handle: BindingHandle,
    pub data_representation: u32,
    pub _pad0: u32,
    pub buffer: GuestPtr<u8>,
    pub buffer_length: u32,
    pub proc_num: u32,
    pub transfer_syntax: GuestPtr<RpcSyntaxIdentifier>,
    pub rpc_interface_information: IfSpec,
    pub reserved_for_runtime: GuestPtr<u8>,
    pub manager_epv: GuestPtr<ManagerRoutine>,
    pub import_context: GuestPtr<u8>,
    pub rpc_flags: u32,
    pub _pad1: u32,
}

/// `RPC_CALL_ATTRIBUTES_V3_W`/`_A` (the same layout; V1 ends after
/// `null_session`, V2 after `interface_uuid`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RpcCallAttributesV3 {
    pub version: u32,
    pub flags: u32,
    pub server_principal_name_buffer_length: u32,
    pub _pad0: u32,
    pub server_principal_name: GuestPtr<u8>,
    pub client_principal_name_buffer_length: u32,
    pub _pad1: u32,
    pub client_principal_name: GuestPtr<u8>,
    pub authentication_level: u32,
    pub authentication_service: u32,
    pub null_session: u32,
    pub kernel_mode_caller: u32,
    pub protocol_sequence: u32,
    pub is_client_local: u32,
    /// `ClientPID`: a process id, though the headers call it a `HANDLE`.
    pub client_pid: u64,
    pub call_status: u32,
    pub call_type: u32,
    pub call_local_address: GuestPtr<u8>,
    pub op_num: u16,
    pub _pad2: u16,
    pub interface_uuid: Guid,
    pub client_identifier_buffer_length: u32,
    pub client_identifier: GuestPtr<u8>,
}

macro_rules! layout {
    ($t:ty, size = $size:expr, { $($f:ident: $o:expr),* $(,)? }) => {
        const _: () = assert!(size_of::<$t>() == $size);
        $(const _: () = assert!(offset_of!($t, $f) == $o);)*
    };
}

// The offsets of the SDK headers' x64 layouts.
layout!(RpcDispatchTable, size = 24, { dispatch_table: 8 });
layout!(MidlStubDesc, size = 72, { pfn_allocate: 8, pfn_free: 16, implicit_handle_info: 24, p_format_types: 64 });
layout!(MidlServerInfo, size = 64, {
    dispatch_table: 8, proc_string: 16, fmt_string_offset: 24, n_count: 48, p_syntax_info: 56,
});
layout!(MidlSyntaxInfo, size = 80, { dispatch_table: 24, proc_string: 32, fmt_string_offset: 40, type_string: 48 });
layout!(MidlStublessProxyInfo, size = 48, { n_count: 32, p_syntax_info: 40 });
layout!(RpcMessage, size = 80, {
    data_representation: 8, buffer: 16, buffer_length: 24, proc_num: 28, transfer_syntax: 32,
    rpc_interface_information: 40, manager_epv: 56, rpc_flags: 72,
});
layout!(RpcCallAttributesV3, size = 120, {
    server_principal_name: 16, client_principal_name_buffer_length: 24, client_principal_name: 32,
    authentication_level: 40, authentication_service: 44, null_session: 48, kernel_mode_caller: 52,
    protocol_sequence: 56, is_client_local: 60, client_pid: 64, call_status: 72, call_type: 76,
    call_local_address: 80, op_num: 88, interface_uuid: 92, client_identifier_buffer_length: 108,
    client_identifier: 112,
});
