//! The run-time library structures ntdll fills in or reads for a program
//! (`winnt.h` and phnt's `ntrtl.h`, x64): the TLS bitmaps of the PEB, the
//! version information, the extended context's header and the interlocked
//! list header (the step 7 audit's §D unit 5), the critical section
//! (unit 6), the dynamic function table with its list links and tree
//! node (unit 8), and the inverted function table (part 2's §I unit 10).
//!
//! Each size and offset is a literal from the SDK or phnt, cross-checked
//! against the offsets minwine's code read and wrote before it used these
//! (named at each struct). An x64 hole is a named `_pad*` field, zero in
//! everything minwine writes (D688 rule 10).

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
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
        pub size_of_bitmap: u32 = 0 | 0x0,
        /// The hole before `Buffer`; zero.
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 0x4,
        /// `PULONG Buffer`.
        pub buffer: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 284, x86 = 0x11C, no_padding, plain)]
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
        pub os_version_info_size: u32 = 0 | 0x0,
        pub major_version: u32 = 4 | 0x4,
        pub minor_version: u32 = 8 | 0x8,
        pub build_number: u32 = 12 | 0xC,
        pub platform_id: u32 = 16 | 0x10,
        /// `WCHAR szCSDVersion[128]`.
        pub csd_version: [u16; 128] = 20 | 0x14,
        pub service_pack_major: u16 = 276 | 0x114,
        pub service_pack_minor: u16 = 278 | 0x116,
        pub suite_mask: u16 = 280 | 0x118,
        pub product_type: u8 = 282 | 0x11A,
        pub reserved: u8 = 283 | 0x11B,
    }
}

crate::abi_struct! {
    #[layout(size = 8, x86 = 0x8, no_padding, plain)]
    /// `CONTEXT_CHUNK` (`winnt.h`): a part of an extended context, at
    /// `Offset` bytes from its `CONTEXT_EX` (negative for the `CONTEXT`
    /// before it). Today: ntdll `xstate.rs`, `{LONG Offset, DWORD Length}`
    /// at `chunk` and `chunk + 4`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ContextChunk {
        pub offset: i32 = 0 | 0x0,
        pub length: u32 = 4 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 0x20, x86 = 0x20, no_padding, plain)]
    /// `CONTEXT_EX` (`winnt.h`) with `KernelCet`, as current SDKs and
    /// Windows size it: 0x20, the size `RtlGetExtendedContextLength` counts
    /// (older SDKs end at `XState`, 0x18; the step 7 audit's note). Today:
    /// ntdll `xstate.rs` (`ex::ALL` 0, `ex::LEGACY` 8, `ex::XSTATE` 16,
    /// `CONTEXT_EX_SIZE` 0x20). minwine writes `All`, `Legacy` and
    /// `XState`, never `KernelCet`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ContextEx {
        pub all: ContextChunk = 0 | 0x0,
        pub legacy: ContextChunk = 8 | 0x8,
        pub xstate: ContextChunk = 16 | 0x10,
        pub kernel_cet: ContextChunk = 24 | 0x18,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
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
    #[layout(size = 40, x86 = 0x18, no_padding, plain)]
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
        pub debug_info: crate::Ptr = 0 | 0,
        /// `LONG LockCount`.
        pub lock_count: i32 = 8 | 4,
        /// `LONG RecursionCount`.
        pub recursion_count: i32 = 12 | 8,
        /// `HANDLE OwningThread`.
        pub owning_thread: crate::SPtr = 16 | 0xC,
        /// `HANDLE LockSemaphore`.
        pub lock_semaphore: crate::SPtr = 24 | 0x10,
        /// `ULONG_PTR SpinCount`.
        pub spin_count: crate::Ptr = 32 | 0x14,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding, plain)]
    /// `LIST_ENTRY` (`winnt.h`, x64): a doubly linked list's links, each
    /// the address of the neighbour's `LIST_ENTRY`; a head links to itself
    /// when the list is empty. Today: ntdll `functable.rs` (`t::FLINK` 0,
    /// `t::BLINK` 8, on the list head and on each table).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ListEntry {
        /// `struct _LIST_ENTRY *Flink`: the next entry.
        pub flink: crate::Ptr = 0 | 0x0,
        /// `struct _LIST_ENTRY *Blink`: the previous entry.
        pub blink: crate::Ptr = 8 | 0x4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// `RTL_BALANCED_NODE` (phnt `ntrtl.h`, `winnt.h`; x64): a node of a
    /// red-black or AVL tree. Today: ntdll `functable.rs`
    /// (`t::TREE_NODE_MIN` 0x58 and `t::TREE_NODE_MAX` 0x70, 24 bytes
    /// each), where minwine keeps them zero.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RtlBalancedNode {
        /// `Children[2]` (`Left`, `Right`).
        pub children: [u64; 2] = 0,
        /// `ULONG_PTR ParentValue`: the parent's address, with `Red` or
        /// `Balance` in its low bits.
        pub parent_value: u64 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 0x88, no_padding, plain)]
    /// `DYNAMIC_FUNCTION_TABLE` (phnt `ntrtl.h`, under `_WIN64`; D683 item
    /// 7): a table `RtlAddFunctionTable`, `RtlInstallFunctionTableCallback`
    /// or `RtlAddGrowableFunctionTable` registers, on the list
    /// `RtlGetFunctionTableListHead` returns, which a program or debugger
    /// can walk. Today: ntdll `functable.rs` `mod t` (`FLINK` 0, `BLINK` 8,
    /// `FUNCTION_TABLE` 0x10, `MINIMUM_ADDRESS` 0x20, `MAXIMUM_ADDRESS`
    /// 0x28, `BASE_ADDRESS` 0x30, `CALLBACK` 0x38, `CONTEXT` 0x40,
    /// `OUT_OF_PROCESS_DLL` 0x48, `TYPE` 0x50, `ENTRY_COUNT` 0x54,
    /// `TREE_NODE_MIN` 0x58, `TREE_NODE_MAX` 0x70, `WINDOWS_SIZE` 0x88).
    /// minwine leaves `TimeStamp` and both tree nodes zero. Its fields are
    /// read and written one by one, by address, the links under the list's
    /// lock: no whole-struct access (D688 rules 1 and 10).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DynamicFunctionTable {
        pub list_entry: ListEntry = 0x00,
        /// `PRUNTIME_FUNCTION FunctionTable`; for a callback, the
        /// identifier.
        pub function_table: u64 = 0x10,
        /// `LARGE_INTEGER TimeStamp`.
        pub time_stamp: i64 = 0x18,
        pub minimum_address: u64 = 0x20,
        pub maximum_address: u64 = 0x28,
        pub base_address: u64 = 0x30,
        /// `PGET_RUNTIME_FUNCTION_CALLBACK Callback`.
        pub callback: u64 = 0x38,
        /// `PVOID Context`: the callback's.
        pub context: u64 = 0x40,
        /// `PWSTR OutOfProcessCallbackDll`.
        pub out_of_process_callback_dll: u64 = 0x48,
        /// `FUNCTION_TABLE_TYPE Type`: [`function_table_type`].
        pub type_: u32 = 0x50,
        pub entry_count: u32 = 0x54,
        pub tree_node_min: RtlBalancedNode = 0x58,
        pub tree_node_max: RtlBalancedNode = 0x70,
    }
}

/// `FUNCTION_TABLE_TYPE` (phnt `ntrtl.h`): [`DynamicFunctionTable`]'s
/// `Type`. Today: ntdll `functable.rs` (`t::SORTED` 0, `t::UNSORTED` 1,
/// `t::CALLBACK_TYPE` 2).
pub mod function_table_type {
    /// `RF_SORTED`: searched by binary search.
    pub const SORTED: u32 = 0;
    /// `RF_UNSORTED`: searched linearly.
    pub const UNSORTED: u32 = 1;
    /// `RF_CALLBACK`: the callback finds the entry.
    pub const CALLBACK: u32 = 2;
}

crate::abi_struct! {
    #[layout(size = 0x18, no_padding, plain)]
    /// `INVERTED_FUNCTION_TABLE_ENTRY` (x64; D77, D699): one image in
    /// [`InvertedFunctionTable`]. Before: `layout::inverted_function_table::entry`
    /// (`FUNCTION_TABLE` 0, `IMAGE_BASE` 8, `SIZE_OF_IMAGE` 0x10,
    /// `SIZE_OF_TABLE` 0x14, size 0x18), which runtime `modules.rs` wrote
    /// entries at and rtl `unwind.rs` read them at (its `ImageEntry`,
    /// these fields read one by one).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct InvertedFunctionTableEntry {
        /// `PIMAGE_RUNTIME_FUNCTION_ENTRY FunctionTable`: the image's
        /// `.pdata`, or 0 if it has none.
        pub function_table: u64 = 0x00,
        pub image_base: u64 = 0x08,
        pub size_of_image: u32 = 0x10,
        /// `SizeOfTable`, in bytes.
        pub size_of_table: u32 = 0x14,
    }
}

impl InvertedFunctionTableEntry {
    /// Does the image cover `pc`?
    pub fn contains(&self, pc: u64) -> bool {
        pc >= self.image_base && pc - self.image_base < self.size_of_image as u64
    }
}

crate::abi_struct! {
    #[layout(size = 0x3010, no_padding)]
    /// `KiUserInvertedFunctionTable`, ntdll's data export (D77, D699): the
    /// layout of Windows 10's user-mode `INVERTED_FUNCTION_TABLE`, a
    /// header, then [`MAX_ENTRIES`](Self::MAX_ENTRIES) entries sorted by
    /// image base, of which `CurrentSize` are in use. Before:
    /// `layout::inverted_function_table` (`CURRENT_SIZE` 0, `MAXIMUM_SIZE`
    /// 4, `EPOCH` 8, `OVERFLOW` 0xC, `ENTRIES` 0x10, 512 entries, size
    /// 0x3010). The runtime writes it, under the loader lock, as separate
    /// stores in a fixed order around `Epoch` (odd while it writes), and
    /// readers on other threads retry on a change: it is never read or
    /// written whole (D688 rule 10).
    ///
    /// `Overflow` is minwine's `u32` 0 (`docs/abi.md`). phnt, as recalled
    /// and not checked against a header here, declares it `BOOLEAN` with a
    /// 3-byte hole after it: the same four zero bytes either way, and
    /// nothing reads them.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct InvertedFunctionTable {
        pub current_size: u32 = 0x00,
        /// [`MAX_ENTRIES`](Self::MAX_ENTRIES).
        pub maximum_size: u32 = 0x04,
        /// `ULONG volatile Epoch`: odd while the runtime writes the table.
        pub epoch: u32 = 0x08,
        pub overflow: u32 = 0x0C,
        pub table_entry: [InvertedFunctionTableEntry; 512] = 0x10,
    }
}

impl InvertedFunctionTable {
    /// The entries the table holds (covers the 256-module limit, D46).
    pub const MAX_ENTRIES: usize = 512;
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 0x1C, no_padding, plain)]
    /// `RTL_HEAP_WALK_ENTRY` (phnt `ntrtl.h`), what `RtlWalkHeap` fills in:
    /// the `Segment` arm of its union, whose fields an entry with
    /// `RTL_HEAP_SEGMENT` has (zero in the others here). The layout and the
    /// flags are phnt's as recalled, not checked against a header or a
    /// native run here; `HeapWalk`'s own structure is
    /// [`ProcessHeapEntry`](crate::abi::ProcessHeapEntry), which is the SDK's.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RtlHeapWalkEntry {
        /// `PVOID DataAddress`.
        pub data_address: crate::Ptr = 0 | 0,
        /// `SIZE_T DataSize`.
        pub data_size: crate::Ptr = 8 | 4,
        pub overhead_bytes: u8 = 16 | 8,
        pub segment_index: u8 = 17 | 9,
        /// The constants below; 0 is a free block.
        pub flags: u16 = 18 | 0xA,
        /// The hole before the union; zero. x86 has none.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 0xC,
        /// `Segment.CommittedSize`.
        pub committed_size: u32 = 24 | 0xC,
        /// `Segment.UnCommittedSize`.
        pub uncommitted_size: u32 = 28 | 0x10,
        /// `Segment.FirstEntry`.
        pub first_entry: crate::Ptr = 32 | 0x14,
        /// `Segment.LastEntry`.
        pub last_entry: crate::Ptr = 40 | 0x18,
    }
}

impl RtlHeapWalkEntry {
    /// `RTL_HEAP_BUSY`.
    pub const BUSY: u16 = 0x1;
    /// `RTL_HEAP_SEGMENT`.
    pub const SEGMENT: u16 = 0x2;
    /// `RTL_HEAP_UNCOMMITTED_RANGE`.
    pub const UNCOMMITTED_RANGE: u16 = 0x100;
}

crate::abi_struct! {
    #[layout(size = 128, x86 = 64, no_padding, plain)]
    /// `RTL_HEAP_USAGE` (phnt `ntrtl.h`), what `RtlUsageHeap` fills in.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RtlHeapUsage {
        /// The size of the structure.
        pub length: u32 = 0 | 0,
        pub _pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        /// `SIZE_T`s.
        pub bytes_allocated: crate::Ptr = 8 | 4,
        pub bytes_committed: crate::Ptr = 16 | 8,
        pub bytes_reserved: crate::Ptr = 24 | 0xC,
        pub bytes_reserved_maximum: crate::Ptr = 32 | 0x10,
        /// The lists of `RTL_HEAP_USAGE_ENTRY`.
        pub entries: crate::Ptr = 40 | 0x14,
        pub added_entries: crate::Ptr = 48 | 0x18,
        pub removed_entries: crate::Ptr = 56 | 0x1C,
        pub reserved: [crate::Ptr; 8] = 64 | 0x20,
    }
}
