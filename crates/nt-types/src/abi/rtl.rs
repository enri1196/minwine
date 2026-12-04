//! The run-time library structures ntdll fills in or reads for a program
//! (`winnt.h` and phnt's `ntrtl.h`, x64): the TLS bitmaps of the PEB, the
//! version information, the extended context's header and the interlocked
//! list header (the step 7 audit's §D unit 5), and the critical section
//! (unit 6).
//!
//! Each size and offset is a literal from the SDK or phnt, cross-checked
//! against the offsets minwine's code read and wrote before it used these
//! (named at each struct). An x64 hole is a named `_pad*` field, zero in
//! everything minwine writes (D688 rule 10).

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `RTL_BITMAP` (phnt `ntrtl.h`): the bitmap's size in bits and the
    /// address of its `ULONG`s. Today: ntdll `process.rs` `init`, which
    /// wrote the PEB's two (`PEB.TlsBitmap`, `PEB.TlsExpansionBitmap`) at
    /// 0 and 8 of a zeroed block, the second at 16. It replaces
    /// `layout::rtl_bitmap` (0 and 8, size 16), which had no user; this
    /// struct was asserted against it before it went.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RtlBitmap {
        /// `ULONG SizeOfBitMap`.
        pub size_of_bitmap: u32 = 0,
        /// The hole before `Buffer`; zero.
        pub _pad0: u32 = 4,
        /// `PULONG Buffer`.
        pub buffer: u64 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 284, no_padding)]
    /// `OSVERSIONINFOEXW` (`winnt.h`), which is also phnt's
    /// `RTL_OSVERSIONINFOEXW`; `OSVERSIONINFOW` (276 bytes) is the same up
    /// to `szCSDVersion`, so its size is
    /// `offset_of!(OsVersionInfoExW, service_pack_major)`. Today: ntdll
    /// `process.rs` `fill_version` and `read_version` (4 to 16, the string
    /// at 20 for 256 bytes, 276 to 283) and kernelbase `version.rs`
    /// (`GetVersionExW`, `VerifyVersionInfoW`: the same offsets, still by
    /// hand).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct OsVersionInfoExW {
        /// `dwOSVersionInfoSize`: 276 or 284, the caller's.
        pub os_version_info_size: u32 = 0,
        pub major_version: u32 = 4,
        pub minor_version: u32 = 8,
        pub build_number: u32 = 12,
        pub platform_id: u32 = 16,
        /// `WCHAR szCSDVersion[128]`.
        pub csd_version: [u16; 128] = 20,
        pub service_pack_major: u16 = 276,
        pub service_pack_minor: u16 = 278,
        pub suite_mask: u16 = 280,
        pub product_type: u8 = 282,
        pub reserved: u8 = 283,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// `CONTEXT_CHUNK` (`winnt.h`): a part of an extended context, at
    /// `Offset` bytes from its `CONTEXT_EX` (negative for the `CONTEXT`
    /// before it). Today: ntdll `xstate.rs`, `{LONG Offset, DWORD Length}`
    /// at `chunk` and `chunk + 4`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ContextChunk {
        pub offset: i32 = 0,
        pub length: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 0x20, no_padding)]
    /// `CONTEXT_EX` (`winnt.h`) with `KernelCet`, as current SDKs and
    /// Windows size it: 0x20, the size `RtlGetExtendedContextLength` counts
    /// (older SDKs end at `XState`, 0x18; the step 7 audit's note). Today:
    /// ntdll `xstate.rs` (`ex::ALL` 0, `ex::LEGACY` 8, `ex::XSTATE` 16,
    /// `CONTEXT_EX_SIZE` 0x20). minwine writes `All`, `Legacy` and
    /// `XState`, never `KernelCet`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ContextEx {
        pub all: ContextChunk = 0,
        pub legacy: ContextChunk = 8,
        pub xstate: ContextChunk = 16,
        pub kernel_cet: ContextChunk = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// `SLIST_HEADER` (`winnt.h`, x64): 16-byte aligned, changed only by
    /// `cmpxchg16b` of the whole header. As `HeaderX64`: `Alignment` holds
    /// `Depth` (bits 0 to 15) and `Sequence` (16 to 63), `Region` the
    /// header type bits (0 to 3) and the first entry's address. Today:
    /// ntdll `slist.rs` (the words at `head` and `head + 8`). Its fields
    /// are only ever read and written atomically, by address.
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SlistHeader {
        pub alignment: u64 = 0,
        pub region: u64 = 8,
    }
}

// `DECLSPEC_ALIGN(16)`: `cmpxchg16b` needs it.
const _: () = assert!(core::mem::align_of::<SlistHeader>() == 16);

crate::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// `RTL_CRITICAL_SECTION` (`winnt.h`/phnt `ntrtl.h`, x64): a lock in
    /// the program's memory, shared by its threads. Today: ntdll
    /// `critsec.rs` (`layout::critical_section`: 0, 8, 12, 16, 24, 32,
    /// size 40; this struct was asserted against it before it went) and
    /// the CRTs' static sections, 40 bytes each. minwine's own uses of the
    /// words: `DebugInfo` is -1 (no debug information; minwine never
    /// builds an `RTL_CRITICAL_SECTION_DEBUG`), `LockCount` the classic NT
    /// count (-1 free), `OwningThread` the owner's thread id and
    /// `LockSemaphore` minwine's token and sleeper counts (D108). Its words
    /// are only ever read and written one by one, by address, several of
    /// them atomically: no whole-struct access (D688 rules 1 and 10).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RtlCriticalSection {
        /// `PRTL_CRITICAL_SECTION_DEBUG DebugInfo`.
        pub debug_info: u64 = 0,
        /// `LONG LockCount`.
        pub lock_count: i32 = 8,
        /// `LONG RecursionCount`.
        pub recursion_count: i32 = 12,
        /// `HANDLE OwningThread`.
        pub owning_thread: u64 = 16,
        /// `HANDLE LockSemaphore`.
        pub lock_semaphore: u64 = 24,
        /// `ULONG_PTR SpinCount`.
        pub spin_count: u64 = 32,
    }
}
