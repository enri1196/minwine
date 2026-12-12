//! `MinwineExtension` (syscall 172, D837): the generic call a guest DLL
//! makes to a host extension the embedder registered.
//!
//! The runtime maps an extension id to whatever the embedder (the CLI)
//! registered under it and knows nothing of what its operations do. An id
//! nothing is registered under is `STATUS_NOT_IMPLEMENTED`. Extension ids
//! are listed in `docs/abi.md` ("Host extensions").

/// The largest argument block a call carries, in bytes; it is copied in
/// once, before the extension runs.
pub const MAX_BLOCK: usize = 256;
