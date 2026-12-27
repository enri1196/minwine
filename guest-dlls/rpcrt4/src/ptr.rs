//! The `Pod` impls of `BindingHandle` and abi.rs's structures. The assembly
//! and the guarded call are the stub interpreter's, in `stub/ptr.rs`.

pub(crate) use guest_common::ptr::*;

use crate::abi::*;
use crate::handle::BindingHandle;

// SAFETY: a `#[repr(transparent)]` pointer-sized integer: no padding, and any
// bits are a value.
unsafe impl Pod for BindingHandle {}
// SAFETY: a `#[repr(transparent)]` byte array.
unsafe impl Pod for RpcSyntaxIdentifier {}

// Each type below is `#[repr(C)]` with only integer, `GuestPtr` and byte-array
// fields, every padding byte of its C layout spelled as a `_pad` field;
// `abi_struct!` asserts the sizes and offsets.

// SAFETY: as above, no padding, and every bit pattern of each field is a
// value.
unsafe impl Pod for RpcInterface {}
// SAFETY: as above.
unsafe impl Pod for RpcProtseqEndpoint {}
// SAFETY: as above.
unsafe impl Pod for RpcSecurityQos {}
