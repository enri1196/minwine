//! The layouts of the RPC structures both builds read, from the Windows SDK
//! headers' declarations (`rpcdcep.h`, `rpcdce.h`): read and written through
//! [`GuestPtr`] and `field!` (D688 rule 13).
//! Padding the C layout has is spelled as `_pad` fields, so that every
//! byte is a field (their `Pod` impls are in ptr.rs). The stub
//! interpreter's are in `stub/abi.rs`.

use nt_types::{abi_struct, pick};

use crate::ptr::GuestPtr;
#[cfg(not(target_arch = "x86"))]
use crate::stub::{ManagerRoutine, MidlServerInfo, RpcDispatchTable};
#[cfg(target_arch = "x86")]
use stubless::{ManagerRoutine, MidlServerInfo, RpcDispatchTable};

/// What the i686 build passes over without reading it: it has no stub
/// interpreter (D1148).
#[cfg(target_arch = "x86")]
mod stubless {
    #[derive(Clone, Copy, Debug)]
    pub struct ManagerRoutine;
    #[derive(Clone, Copy, Debug)]
    pub struct MidlServerInfo;
    #[derive(Clone, Copy, Debug)]
    pub struct RpcDispatchTable;
}

/// `RPC_SYNTAX_IDENTIFIER`: a GUID and a major and minor version, as the
/// 20 bytes `rpc::SyntaxId::from_bytes` reads.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub struct RpcSyntaxIdentifier(pub [u8; 20]);

impl RpcSyntaxIdentifier {
    #[cfg(not(target_arch = "x86"))]
    pub(crate) fn id(self) -> rpc::SyntaxId {
        rpc::SyntaxId::from_bytes(&self.0).unwrap_or_default()
    }
}

/// `RPC_IF_HANDLE`: an interface's specification, which MIDL makes a constant
/// of the program.
pub(crate) type IfSpec = GuestPtr<RpcInterface>;

abi_struct! {
    #[layout(size = 96, x86 = 68, no_padding)]
    /// `RPC_SERVER_INTERFACE` and `RPC_CLIENT_INTERFACE` (the same layout).
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RpcInterface {
        pub length: u32 = 0 | 0,
        pub interface_id: RpcSyntaxIdentifier = 4 | 4,
        pub transfer_syntax: RpcSyntaxIdentifier = 24 | 24,
        pub _pad0: [u8; pick(4, 0)] = 44 | 44,
        pub dispatch_table: GuestPtr<RpcDispatchTable> = 48 | 44,
        pub rpc_protseq_endpoint_count: u32 = 56 | 48,
        pub _pad1: [u8; pick(4, 0)] = 60 | 52,
        pub rpc_protseq_endpoint: GuestPtr<RpcProtseqEndpoint> = 64 | 52,
        pub default_manager_epv: GuestPtr<ManagerRoutine> = 72 | 56,
        /// A server's; a client's has its `MIDL_STUBLESS_PROXY_INFO` here,
        /// which nothing reads.
        pub interpreter_info: GuestPtr<MidlServerInfo> = 80 | 60,
        pub flags: u32 = 88 | 64,
        pub _pad2: [u8; pick(4, 0)] = 92 | 68,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 8, no_padding)]
    /// `RPC_PROTSEQ_ENDPOINT`: two ANSI strings.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RpcProtseqEndpoint {
        pub rpc_protocol_sequence: GuestPtr<u8> = 0 | 0,
        pub endpoint: GuestPtr<u8> = 8 | 4,
    }
}

abi_struct! {
    #[layout(size = 16, x86 = 16, no_padding)]
    /// `RPC_SECURITY_QOS` version 1.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RpcSecurityQos {
        pub version: u32 = 0 | 0,
        pub capabilities: u32 = 4 | 4,
        pub identity_tracking: u32 = 8 | 8,
        pub impersonation_type: u32 = 12 | 12,
    }
}
