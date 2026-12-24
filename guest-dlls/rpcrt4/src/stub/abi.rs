//! The x64 layouts of the MIDL stubs' and the server's structures
//! (`rpcdcep.h`, `rpcndr.h`, `rpcasync.h`), as `crate::abi`'s. The i686
//! build has no stub interpreter (D1148) and leaves them out.

use core::mem::{offset_of, size_of};

use crate::abi::SyntaxBytes;

/// `RPC_DISPATCH_TABLE`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RpcDispatchTable {
    pub dispatch_table_count: u32,
    pub _pad0: u32,
    pub dispatch_table: u64,
    pub reserved: u64,
}

/// `MIDL_STUB_DESC`, up to `pFormatTypes` (the fields after it are not
/// read).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlStubDesc {
    pub rpc_interface_information: u64,
    pub pfn_allocate: u64,
    pub pfn_free: u64,
    /// `IMPLICIT_HANDLE_INFO`: `pPrimitiveHandle` (or the auto/generic
    /// handle pointer).
    pub implicit_handle_info: u64,
    pub apfn_ndr_rundown_routines: u64,
    pub a_generic_binding_routine_pairs: u64,
    pub apfn_expr_eval: u64,
    pub a_xmit_quintuple: u64,
    pub p_format_types: u64,
}

/// `MIDL_SERVER_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlServerInfo {
    pub p_stub_desc: u64,
    pub dispatch_table: u64,
    pub proc_string: u64,
    pub fmt_string_offset: u64,
    pub thunk_table: u64,
    pub p_transfer_syntax: u64,
    pub n_count: u64,
    pub p_syntax_info: u64,
}

/// `MIDL_SYNTAX_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlSyntaxInfo {
    pub transfer_syntax: SyntaxBytes,
    pub _pad0: u32,
    pub dispatch_table: u64,
    pub proc_string: u64,
    pub fmt_string_offset: u64,
    pub type_string: u64,
    pub a_user_marshal_quadruple: u64,
    pub p_method_properties: u64,
    pub reserved2: u64,
}

/// `MIDL_STUBLESS_PROXY_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MidlStublessProxyInfo {
    pub p_stub_desc: u64,
    pub proc_format_string: u64,
    pub format_string_offset: u64,
    pub p_transfer_syntax: u64,
    pub n_count: u64,
    pub p_syntax_info: u64,
}

/// `RPC_MESSAGE`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RpcMessage {
    pub handle: u64,
    pub data_representation: u32,
    pub _pad0: u32,
    pub buffer: u64,
    pub buffer_length: u32,
    pub proc_num: u32,
    pub transfer_syntax: u64,
    pub rpc_interface_information: u64,
    pub reserved_for_runtime: u64,
    pub manager_epv: u64,
    pub import_context: u64,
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
    pub server_principal_name: u64,
    pub client_principal_name_buffer_length: u32,
    pub _pad1: u32,
    pub client_principal_name: u64,
    pub authentication_level: u32,
    pub authentication_service: u32,
    pub null_session: u32,
    pub kernel_mode_caller: u32,
    pub protocol_sequence: u32,
    pub is_client_local: u32,
    pub client_pid: u64,
    pub call_status: u32,
    pub call_type: u32,
    pub call_local_address: u64,
    pub op_num: u16,
    pub _pad2: u16,
    pub interface_uuid: [u8; 16],
    pub client_identifier_buffer_length: u32,
    pub client_identifier: u64,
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
