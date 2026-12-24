//! The layouts of the RPC structures both builds read, from the Windows SDK
//! headers' declarations (`rpcdcep.h`, `rpcdce.h`): read and written through
//! [`GuestPtr`](guest_common::ptr::GuestPtr) and `field!` (D688 rule 13).
//! Padding the C layout has is spelled as `_pad` fields, so that every
//! byte is a field (their `Pod` impls are in ptr.rs). The stub
//! interpreter's are in `stub/abi.rs`.

use nt_types::{Ptr, abi_struct, pick};

/// `RPC_SYNTAX_IDENTIFIER`: a GUID and a major and minor version, as the
/// 20 bytes `rpc::SyntaxId::from_bytes` reads.
pub type SyntaxBytes = [u8; 20];

abi_struct! {
    #[layout(size = 96, x86 = 68, no_padding)]
    /// `RPC_SERVER_INTERFACE` and `RPC_CLIENT_INTERFACE` (the same layout).
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct RpcInterface {
        pub length: u32 = 0 | 0,
        pub interface_id: SyntaxBytes = 4 | 4,
        pub transfer_syntax: SyntaxBytes = 24 | 24,
        pub _pad0: [u8; pick(4, 0)] = 44 | 44,
        pub dispatch_table: Ptr = 48 | 44,
        pub rpc_protseq_endpoint_count: u32 = 56 | 48,
        pub _pad1: [u8; pick(4, 0)] = 60 | 52,
        pub rpc_protseq_endpoint: Ptr = 64 | 52,
        pub default_manager_epv: Ptr = 72 | 56,
        pub interpreter_info: Ptr = 80 | 60,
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
        pub rpc_protocol_sequence: Ptr = 0 | 0,
        pub endpoint: Ptr = 8 | 4,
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
