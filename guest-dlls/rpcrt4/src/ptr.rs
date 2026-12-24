//! The `Pod` impls of abi.rs's structures. The assembly and the guarded
//! call are the stub interpreter's, in `stub/ptr.rs`.

use guest_common::ptr::Pod;

use crate::abi::*;

// Each type is `#[repr(C)]` with only integer and byte-array fields, every
// padding byte of its C layout spelled as a `_pad` field; `abi_struct!`
// asserts the sizes and offsets.

// SAFETY: as above, no padding, and every bit pattern of each field is a
// value.
unsafe impl Pod for RpcInterface {}
// SAFETY: as above.
unsafe impl Pod for RpcProtseqEndpoint {}
// SAFETY: as above.
unsafe impl Pod for RpcSecurityQos {}
