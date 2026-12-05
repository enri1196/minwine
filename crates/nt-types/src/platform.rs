//! Versioned private platform/callback wire formats (D230–D232, D707).
//! These are byte records, never borrowed host structs or native pointers.

pub const VERSION: u32 = 1;
pub const MAX_PAYLOAD: usize = 4096;
pub const MAX_COMPLETION: usize = size_of::<PlatformCompletion>() + MAX_PAYLOAD;
pub const IDENTITY: u32 = 1;
pub const INITIALIZE_VIDEO: u32 = 2;
pub const MAX_CALLBACK_ARGS: usize = 16;

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// `MinwinePlatformRequest`'s header (D707), followed by `length`
    /// payload bytes. Written by the C programs `m9_callback_abi.c` and
    /// `m9_platform_video.c` (`Request`); read once by nt-abi `platform.rs`
    /// `decode`. Before: `HEADER_SIZE` (32) and `word`/`quad` at 0, 4, 8,
    /// 12, 16 and 24.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PlatformRequest {
        /// [`VERSION`].
        pub version: u32 = 0,
        /// [`IDENTITY`] or [`INITIALIZE_VIDEO`].
        pub operation: u32 = 4,
        /// The payload's bytes.
        pub length: u32 = 8,
        /// 1 to 30000.
        pub timeout_ms: u32 = 12,
        /// The service generation; 0 discovers it (identity only).
        pub generation: u64 = 16,
        /// The caller's correlation id.
        pub request_id: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// The completion's header (D707), followed by `length` payload bytes.
    /// Written with its payload by runtime `platform.rs`
    /// `platform_request`, every byte; read by the C programs (`Answer`).
    /// Before: `COMPLETION_SIZE` (64) and stores at 0, 8, 16, 24, 32, 40,
    /// 44, 48 and 56 into a zeroed buffer.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PlatformCompletion {
        /// [`VERSION`].
        pub version: u32 = 0,
        /// Always 0: an error is the call's NTSTATUS, with no completion.
        pub status: u32 = 4,
        /// The payload's bytes.
        pub length: u32 = 8,
        /// Zero.
        pub _reserved0: u32 = 12,
        pub generation: u64 = 16,
        /// The command's monotonic sequence.
        pub sequence: u64 = 24,
        /// The request's correlation id.
        pub request_id: u64 = 32,
        /// The SDL owner's Linux thread.
        pub owner_tid: u32 = 40,
        /// The calling Windows thread.
        pub guest_tid: u32 = 44,
        /// How often the owner pumped SDL.
        pub pumps: u64 = 48,
        /// The calling Linux thread.
        pub worker_tid: u32 = 56,
        /// Zero.
        pub _reserved1: u32 = 60,
    }
}

crate::abi_struct! {
    #[layout(size = 144, no_padding, plain)]
    /// `MinwineCallback`'s frame (D230, D707): its header and `count`
    /// argument slots; a call passes `16 + 8 * count` bytes, the slots past
    /// `count` are not sent. Written by `m9_callback_abi.c` (`Frame`); read
    /// once by nt-abi `platform.rs` `decode_callback`. Before:
    /// `CALLBACK_HEADER` (16) and `word` at 0, 4, 8 and 12.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CallbackFrame {
        /// [`VERSION`].
        pub version: u32 = 0,
        /// 0 to [`MAX_CALLBACK_ARGS`].
        pub count: u32 = 4,
        /// The floating-point slots, one bit each, none past `count`.
        pub float_mask: u32 = 8,
        /// Must be 0.
        pub reserved: u32 = 12,
        pub args: [u64; MAX_CALLBACK_ARGS] = 16,
    }
}
