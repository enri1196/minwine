//! The thread pool's structures a program hands ntdll (`winnt.h`, x64):
//! the callback environment and the stack information (the step 7 audit's
//! §D unit 10, D691).
//!
//! Each size and offset is a literal from the SDK, cross-checked against
//! the offsets minwine's code read and wrote before it used these (named at
//! each struct). An x64 hole is a named `_pad*` field, zero in everything
//! minwine writes (D688 rule 10).

crate::abi_struct! {
    #[layout(size = 72, x86 = 0x28, no_padding, plain)]
    /// `TP_CALLBACK_ENVIRON_V3` (`winnt.h`): what
    /// `InitializeThreadpoolEnvironment` fills in and the `SetThreadpool*`
    /// inline functions change. Today: ntdll `pool.rs`'s `env` module (the
    /// pool at 8, the cleanup group at 16, its cancel callback at 24, the
    /// finalization callback at 48) and `tqueue.rs`'s own environment (72
    /// bytes, version 3 at 0, the pool at 8). A V1 environment ends after
    /// `u` (64 bytes), so ntdll reads a program's one field by field, never
    /// whole (D691).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TpCallbackEnvironV3 {
        /// `TP_VERSION Version`: 3 (1 for a V1 environment).
        pub version: u32 = 0 | 0x0,
        /// The hole before `Pool`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `PTP_POOL Pool`: NULL for the default pool.
        pub pool: crate::Ptr = 8 | 0x4,
        /// `PTP_CLEANUP_GROUP CleanupGroup`.
        pub cleanup_group: crate::Ptr = 16 | 0x8,
        /// `PTP_CLEANUP_GROUP_CANCEL_CALLBACK CleanupGroupCancelCallback`.
        pub cleanup_group_cancel_callback: crate::Ptr = 24 | 0xC,
        /// `PVOID RaceDll`.
        pub race_dll: crate::Ptr = 32 | 0x10,
        /// `struct _ACTIVATION_CONTEXT *ActivationContext`.
        pub activation_context: crate::Ptr = 40 | 0x14,
        /// `PTP_SIMPLE_CALLBACK FinalizationCallback`.
        pub finalization_callback: crate::Ptr = 48 | 0x18,
        /// `u.Flags` (`LongFunction`, `Persistent`).
        pub flags: u32 = 56 | 0x1C,
        /// `TP_CALLBACK_PRIORITY CallbackPriority` (V3).
        pub callback_priority: u32 = 60 | 0x20,
        /// `DWORD Size` (V3): `sizeof(TP_CALLBACK_ENVIRON_V3)`.
        pub size: u32 = 64 | 0x24,
        /// The hole at the end; zero.
        pub _pad1: [u8; crate::pick(4, 0)] = 68 | 0x28,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `TP_POOL_STACK_INFORMATION` (`winnt.h`). Today: ntdll `pool.rs`'s
    /// `TpSetPoolStackInformation` and `TpQueryPoolStackInformation`, which
    /// read and wrote `info` and `info + 8`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TpPoolStackInformation {
        /// `SIZE_T StackReserve`.
        pub stack_reserve: crate::Ptr = 0 | 0x0,
        /// `SIZE_T StackCommit`.
        pub stack_commit: crate::Ptr = 8 | 0x4,
    }
}
