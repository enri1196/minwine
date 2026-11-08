//! Versioned private platform/callback wire formats (D230–D232).
//! These are byte records, never borrowed host structs or native pointers.

pub const VERSION: u32 = 1;
pub const HEADER_SIZE: usize = 32;
pub const MAX_PAYLOAD: usize = 4096;
pub const COMPLETION_SIZE: usize = 64;
pub const MAX_COMPLETION: usize = COMPLETION_SIZE + MAX_PAYLOAD;
pub const IDENTITY: u32 = 1;
pub const INITIALIZE_VIDEO: u32 = 2;
pub const CALLBACK_HEADER: usize = 16;
pub const MAX_CALLBACK_ARGS: usize = 16;
