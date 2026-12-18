//! rpcrt4.dll's local RPC runtime (M11, D963 to D967), `no_std` with
//! `alloc` and generic over the allocator: the guest rpcrt4.dll passes its
//! process heap (D682), the host tests `std`'s.
//!
//! - [`uuid`]: UUIDs as text (`UuidToString`, `UuidFromString`).
//! - [`strbind`]: string bindings (`RpcStringBindingCompose`,
//!   `RpcBindingFromStringBinding`), and the ncalrpc endpoint's pipe name
//!   (D964).
//! - [`pdu`]: the connection-oriented PDUs of C706 chapter 12 and
//!   MS-RPCE 2.2.2 that carry ncalrpc between minwine processes (D964):
//!   bind, bind_ack, bind_nak, alter_context, request, response, fault,
//!   their fragments, and the transfer syntax negotiation.
//! - [`ndr`]: the NDR stub interpreter (D965): MIDL's `/Oicf` NDR20 and
//!   its NDR64 format strings, parsed into one type graph, and the client
//!   and server halves of a call over it.
//!
//! The guest supplies memory, allocation and the transport; nothing here
//! touches a guest address directly.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod ndr;
pub mod pdu;
pub mod strbind;
pub mod uuid;

#[cfg(test)]
mod tests;

use core::alloc::Allocator;

pub use uuid::Uuid;

/// An allocator the runtime clones into each of its collections.
pub trait Alloc: Allocator + Clone {}
impl<T: Allocator + Clone> Alloc for T {}

/// RPC status codes (winerror.h; the names Learn uses).
pub mod status {
    pub const RPC_S_OK: u32 = 0;
    pub const RPC_S_ACCESS_DENIED: u32 = 5;
    pub const RPC_S_INVALID_HANDLE: u32 = 6;
    pub const RPC_S_OUT_OF_MEMORY: u32 = 14;
    pub const RPC_S_INVALID_ARG: u32 = 87;
    pub const ERROR_MORE_DATA: u32 = 234;
    pub const RPC_S_INVALID_STRING_BINDING: u32 = 1700;
    pub const RPC_S_WRONG_KIND_OF_BINDING: u32 = 1701;
    pub const RPC_S_INVALID_BINDING: u32 = 1702;
    pub const RPC_S_PROTSEQ_NOT_SUPPORTED: u32 = 1703;
    pub const RPC_S_INVALID_RPC_PROTSEQ: u32 = 1704;
    pub const RPC_S_INVALID_STRING_UUID: u32 = 1705;
    pub const RPC_S_INVALID_ENDPOINT_FORMAT: u32 = 1706;
    pub const RPC_S_INVALID_NET_ADDR: u32 = 1707;
    pub const RPC_S_NO_ENDPOINT_FOUND: u32 = 1708;
    pub const RPC_S_ALREADY_REGISTERED: u32 = 1711;
    pub const RPC_S_TYPE_ALREADY_REGISTERED: u32 = 1712;
    pub const RPC_S_ALREADY_LISTENING: u32 = 1713;
    pub const RPC_S_NO_PROTSEQS_REGISTERED: u32 = 1714;
    pub const RPC_S_NOT_LISTENING: u32 = 1715;
    pub const RPC_S_UNKNOWN_MGR_TYPE: u32 = 1716;
    pub const RPC_S_UNKNOWN_IF: u32 = 1717;
    pub const RPC_S_CANT_CREATE_ENDPOINT: u32 = 1720;
    pub const RPC_S_OUT_OF_RESOURCES: u32 = 1721;
    pub const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;
    pub const RPC_S_SERVER_TOO_BUSY: u32 = 1723;
    pub const RPC_S_NO_CALL_ACTIVE: u32 = 1725;
    pub const RPC_S_CALL_FAILED: u32 = 1726;
    pub const RPC_S_CALL_FAILED_DNE: u32 = 1727;
    pub const RPC_S_PROTOCOL_ERROR: u32 = 1728;
    pub const RPC_S_UNSUPPORTED_TRANS_SYN: u32 = 1730;
    pub const RPC_S_UNSUPPORTED_TYPE: u32 = 1732;
    pub const RPC_S_INVALID_TAG: u32 = 1733;
    pub const RPC_S_INVALID_BOUND: u32 = 1734;
    pub const RPC_S_DUPLICATE_ENDPOINT: u32 = 1740;
    pub const RPC_S_MAX_CALLS_TOO_SMALL: u32 = 1742;
    pub const RPC_S_PROCNUM_OUT_OF_RANGE: u32 = 1745;
    pub const RPC_S_BINDING_HAS_NO_AUTH: u32 = 1746;
    pub const RPC_S_UNKNOWN_AUTHN_SERVICE: u32 = 1747;
    pub const RPC_S_UNKNOWN_AUTHN_LEVEL: u32 = 1748;
    pub const RPC_S_UNKNOWN_AUTHZ_SERVICE: u32 = 1750;
    pub const RPC_S_CANNOT_SUPPORT: u32 = 1764;
    pub const RPC_S_INTERNAL_ERROR: u32 = 1766;
    pub const RPC_X_NULL_REF_POINTER: u32 = 1780;
    pub const RPC_X_BAD_STUB_DATA: u32 = 1783;
    pub const RPC_S_UUID_LOCAL_ONLY: u32 = 1824;
    pub const RPC_S_INVALID_OBJECT: u32 = 1900;
    /// `STATUS_ACCESS_VIOLATION`: a bad pointer the stub read or wrote.
    pub const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;

    /// The NCA status codes a fault PDU carries for the runtime's own
    /// errors (C706 Appendix E), and the Win32 codes the client reports
    /// for them (D964).
    pub const NCA_S_OP_RNG_ERROR: u32 = 0x1C01_0002;
    pub const NCA_S_UNK_IF: u32 = 0x1C01_0003;
    pub const NCA_S_PROTO_ERROR: u32 = 0x1C01_000B;
    pub const NCA_S_UNSUPPORTED_TYPE: u32 = 0x1C00_0017;

    /// The Win32 code a client reports for the status of a fault PDU.
    pub fn from_fault(nca: u32) -> u32 {
        match nca {
            NCA_S_OP_RNG_ERROR => RPC_S_PROCNUM_OUT_OF_RANGE,
            NCA_S_UNK_IF => RPC_S_UNKNOWN_IF,
            NCA_S_PROTO_ERROR => RPC_S_PROTOCOL_ERROR,
            NCA_S_UNSUPPORTED_TYPE => RPC_S_UNSUPPORTED_TYPE,
            other => other,
        }
    }
}

/// An interface or transfer syntax: a UUID and a version (`RPC_SYNTAX_IDENTIFIER`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SyntaxId {
    pub uuid: Uuid,
    pub major: u16,
    pub minor: u16,
}

impl SyntaxId {
    /// The 20 bytes of `RPC_SYNTAX_IDENTIFIER` (and of `p_syntax_id_t`,
    /// whose version is one 32-bit word: major in the low half).
    pub fn to_bytes(self) -> [u8; 20] {
        let mut b = [0u8; 20];
        let fields = self.uuid.to_bytes().into_iter().chain(self.major.to_le_bytes()).chain(self.minor.to_le_bytes());
        for (d, v) in b.iter_mut().zip(fields) {
            *d = v;
        }
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<SyntaxId> {
        let (uuid, rest) = b.split_first_chunk::<16>()?;
        let (major, rest) = rest.split_first_chunk::<2>()?;
        let minor = rest.first_chunk::<2>()?;
        Some(SyntaxId {
            uuid: Uuid::from_bytes(*uuid),
            major: u16::from_le_bytes(*major),
            minor: u16::from_le_bytes(*minor),
        })
    }
}

/// NDR 2.0, `8a885d04-1ceb-11c9-9fe8-08002b104860` version 2.0.
pub const NDR20: SyntaxId = SyntaxId {
    uuid: Uuid { d1: 0x8a88_5d04, d2: 0x1ceb, d3: 0x11c9, d4: [0x9f, 0xe8, 0x08, 0x00, 0x2b, 0x10, 0x48, 0x60] },
    major: 2,
    minor: 0,
};

/// NDR64, `71710533-beba-4937-8319-b5dbef9ccc36` version 1.0 (MS-RPCE 2.2.5).
pub const NDR64: SyntaxId = SyntaxId {
    uuid: Uuid { d1: 0x7171_0533, d2: 0xbeba, d3: 0x4937, d4: [0x83, 0x19, 0xb5, 0xdb, 0xef, 0x9c, 0xcc, 0x36] },
    major: 1,
    minor: 0,
};

/// The DCE management interface, `afa8bd80-7d8a-11c9-bef4-08002b102989`
/// version 1.0 (C706 Appendix Q): `RpcMgmtIsServerListening` is its
/// operation 2.
pub const MGMT: SyntaxId = SyntaxId {
    uuid: Uuid { d1: 0xafa8_bd80, d2: 0x7d8a, d3: 0x11c9, d4: [0xbe, 0xf4, 0x08, 0x00, 0x2b, 0x10, 0x29, 0x89] },
    major: 1,
    minor: 0,
};
/// `rpc__mgmt_is_server_listening`'s operation number.
pub const MGMT_IS_SERVER_LISTENING: u16 = 2;
