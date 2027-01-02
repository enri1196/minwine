//! The process start structures (phnt `ntpebteb.h`, `ntrtl.h` and
//! `ntexapi.h`, x64): the TEB, the PEB, `RTL_USER_PROCESS_PARAMETERS` and
//! `KUSER_SHARED_DATA`, which the host builds before the first guest
//! instruction and ntdll, kernelbase and the other guest DLLs read (the
//! step 7 audit's part 2 §I unit 6).
//!
//! Only the fields minwine reads or writes have names; the rest are
//! reserved byte runs (`_r*`), each doc naming the phnt fields it covers.
//! Each size and named offset is a literal from phnt, as D31 checked it
//! (compiled with llvm-mingw, `offsetof` printed), and was asserted against
//! the `nt_types::layout` constants these structs replace (`teb`, `peb`,
//! `process_parameters`, `kuser_shared_data`) before those went. The
//! reserved runs and the `_pad*` holes are zero in everything the host
//! writes, so a whole-struct write stores the bytes the field-by-field
//! writes stored (D688 rule 10).

use super::{ClientId, UnicodeString};

crate::abi_struct! {
    #[layout(size = 0x1838, x86 = 0x1038, no_padding, plain)]
    /// `TEB` as 10.0.19045 lays it out (phnt `ntpebteb.h`; 0x1838 bytes).
    /// The host writes it (loader `process.rs` `teb`, for the main thread
    /// and each new one, and runtime `modules.rs`'s
    /// `ThreadLocalStoragePointer`); ntdll, kernelbase, guest-common,
    /// vcruntime-eh and msvcp140 read and write their fields, through
    /// `GuestPtr` projections or, for `gs:`-relative accesses,
    /// `offset_of!`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Teb {
        /// `NT_TIB.ExceptionList`: unused on x64.
        pub exception_list: crate::Ptr = 0x00 | 0x00,
        /// `NT_TIB.StackBase`: the top of the stack (exclusive).
        pub stack_base: crate::Ptr = 0x08 | 0x04,
        /// `NT_TIB.StackLimit`: the lowest committed address of the stack.
        pub stack_limit: crate::Ptr = 0x10 | 0x08,
        /// `NT_TIB.SubSystemTib`.
        pub _r0: [u8; crate::pick(8, 4)] = 0x18 | 0x0C,
        /// `NT_TIB.FiberData` (a union with `Version`): the running
        /// fiber, which `winnt.h`'s inline `GetCurrentFiber` reads as
        /// `gs:[0x20]` and `GetFiberData` dereferences (D795).
        pub fiber_data: crate::Ptr = 0x20 | 0x10,
        /// `NT_TIB.ArbitraryUserPointer`.
        pub _r0b: [u8; crate::pick(8, 4)] = 0x28 | 0x14,
        /// `NT_TIB.Self`: the TEB's own address (`gs:[0x30]`).
        pub nt_tib_self: crate::Ptr = 0x30 | 0x18,
        /// `EnvironmentPointer`.
        pub _r1: [u8; crate::pick(8, 4)] = 0x38 | 0x1C,
        pub client_id: ClientId = 0x40 | 0x20,
        /// `ActiveRpcHandle`.
        pub _r2: [u8; crate::pick(8, 4)] = 0x50 | 0x28,
        pub thread_local_storage_pointer: crate::Ptr = 0x58 | 0x2C,
        pub process_environment_block: crate::Ptr = 0x60 | 0x30,
        pub last_error_value: u32 = 0x68 | 0x34,
        /// `CountOfOwnedCriticalSections` to `WOW32Reserved`.
        pub _r3: [u8; crate::pick(0x9C, 0x8C)] = 0x6C | 0x38,
        /// `LCID CurrentLocale`: the thread's locale, which
        /// `GetThreadLocale` answers and `SetThreadLocale` sets (D862; phnt's
        /// name and offset, the field's use inferred).
        pub current_locale: u32 = 0x108 | 0xC4,
        /// `FpSoftwareStatusRegister` to `PlaceholderReserved`.
        pub _r3b: [u8; crate::pick(0x180, 0xB8)] = 0x10C | 0xC8,
        /// `ULONG ProxiedProcessId`, `RtlSetProxiedProcessId`'s.
        pub proxied_process_id: u32 = 0x28C | 0x180,
        /// `ActivationStack` and `WorkingOnBehalfTicket`.
        pub _r3c: [u8; crate::pick(0x30, 0x20)] = 0x290 | 0x184,
        /// `NTSTATUS ExceptionCode`: what `KiRaiseUserExceptionDispatcher`
        /// raises (M7).
        pub exception_code: u32 = 0x2C0 | 0x1A4,
        /// The hole before `ActivationContextStackPointer`.
        pub _pad0: [u8; crate::pick(4, 0)] = 0x2C4 | 0x1A8,
        /// `PACTIVATION_CONTEXT_STACK ActivationContextStackPointer` (D315).
        pub activation_context_stack_pointer: crate::Ptr = 0x2C8 | 0x1A8,
        /// `InstrumentationCallbackSp` to `RealClientId`, the GDI batch and
        /// the rest before `LastStatusValue`.
        pub _r4: [u8; crate::pick(0xF80, 0xA48)] = 0x2D0 | 0x1AC,
        /// `LastStatusValue`, which
        /// `RtlSetLastWin32ErrorAndNtStatusFromNtStatus` stores (checked
        /// under the oracle).
        pub last_status_value: u32 = 0x1250 | 0xBF4,
        /// The hole before `StaticUnicodeString`.
        pub _pad1: [u8; crate::pick(4, 0)] = 0x1254 | 0xBF8,
        /// `StaticUnicodeString`, `StaticUnicodeBuffer[261]`.
        pub _r5: [u8; crate::pick(0x220, 0x214)] = 0x1258 | 0xBF8,
        /// `DeallocationStack`: the start of the stack's reservation.
        pub deallocation_stack: crate::Ptr = 0x1478 | 0xE0C,
        /// `TlsSlots[TLS_MINIMUM_AVAILABLE]`.
        pub tls_slots: [crate::Ptr; 64] = 0x1480 | 0xE10,
        /// `TlsLinks`, `Vdm`, `ReservedForNtRpc` (D683).
        pub _r6: [u8; crate::pick(0x20, 0x10)] = 0x1680 | 0xF10,
        /// `DbgSsReserved[2]`: the debugging thread's (D1326). `[1]` is the
        /// handle of its debug object, `DbgUiGetThreadDebugObject`'s; `[0]`
        /// is kernelbase's list of the handles it gave with debug events.
        pub dbg_ss_reserved: [crate::Ptr; 2] = 0x16A0 | 0xF20,
        /// `ULONG HardErrorMode`: the thread's error mode, which
        /// `RtlGetThreadErrorMode` and `RtlSetThreadErrorMode` keep.
        pub hard_error_mode: u32 = 0x16B0 | 0xF28,
        /// `Instrumentation[11]` (`[9]`).
        pub _r7: [u8; crate::pick(0x5C, 0x24)] = 0x16B4 | 0xF2C,
        /// `GUID ActivityId`: the thread's ETW activity, which
        /// `EtwEventActivityIdControl` keeps.
        pub activity_id: [u8; 16] = 0x1710 | 0xF50,
        /// `PVOID SubProcessTag`, `RtlSetThreadSubProcessTag`'s.
        pub sub_process_tag: crate::Ptr = 0x1720 | 0xF60,
        /// `PerflibData` to `CurrentIdealProcessor`.
        pub _r7c: [u8; crate::pick(0x20, 0x14)] = 0x1728 | 0xF64,
        /// `ULONG GuaranteedStackBytes`, which each fiber keeps its own
        /// of (D795).
        pub guaranteed_stack_bytes: u32 = 0x1748 | 0xF78,
        /// `ReservedForPerf` to `ThreadPoolData`.
        pub _r7b: [u8; crate::pick(0x34, 0x18)] = 0x174C | 0xF7C,
        /// `PVOID *TlsExpansionSlots`: the slots behind the 64.
        pub tls_expansion_slots: crate::Ptr = 0x1780 | 0xF94,
        /// `ChpeV2CpuAreaInfo` to `CurrentTransactionHandle`.
        pub _r8: [u8; crate::pick(0x38, 0x18)] = 0x1788 | 0xF98,
        /// `ActiveFrame`: the `RtlPushFrame` list (M7).
        pub active_frame: crate::Ptr = 0x17C0 | 0xFB0,
        /// `FlsData`: kernelbase's per-thread fiber-local storage (M4).
        pub fls_data: crate::Ptr = 0x17C8 | 0xFB4,
        /// The thread's UI-language fields (M9 Task 41, D667 item 2; native
        /// run r1 of `m9_uilang_probe`, `teb`): `PreferredLanguages` (the
        /// thread preferred list, a block of the default process heap),
        /// `UserPrefLanguages` and `MergedPrefLanguages` (the user and
        /// merged lists, filled by the first merged query) and
        /// `MuiImpersonation` (a ULONG flag the merged query sets). Checked
        /// as D31 says: phnt's `ntpebteb.h` (master of 2026-12-02).
        pub preferred_languages: crate::Ptr = 0x17D0 | 0xFB8,
        pub user_pref_languages: crate::Ptr = 0x17D8 | 0xFBC,
        pub merged_pref_languages: crate::Ptr = 0x17E0 | 0xFC0,
        pub mui_impersonation: u32 = 0x17E8 | 0xFC4,
        /// `CrossTebFlags`.
        pub _r9: [u8; 2] = 0x17EC | 0xFC8,
        /// `USHORT SameTebFlags`: bit 2 is `HasFiberData`, which
        /// `IsThreadAFiber` answers from (D795; phnt's name, inferred).
        pub same_teb_flags: u16 = 0x17EE | 0xFCA,
        /// `TxnScopeEnterCallback` to `EffectiveContainerId`.
        pub _r9b: [u8; crate::pick(0x48, 0x6C)] = 0x17F0 | 0xFCC,
    }
}

impl Teb {
    /// Bytes reserved for a TEB: two pages, [`TebBlock`].
    pub const ALLOC_SIZE: usize = 0x2000;
    /// `TLS_MINIMUM_AVAILABLE`: the slots in the TEB itself.
    pub const TLS_SLOT_COUNT: usize = 64;
    /// `TLS_EXPANSION_SLOTS`: the slots behind `TlsExpansionSlots`.
    pub const TLS_EXPANSION_SLOT_COUNT: usize = 1024;
    /// `SameTebFlags.HasFiberData` (phnt's bit 2; inferred, D795): set
    /// while the thread is a fiber, from `ConvertThreadToFiber` to
    /// `ConvertFiberToThread`.
    pub const HAS_FIBER_DATA: u16 = 1 << 2;
    /// A new thread's `CurrentLocale` (D862): the user's default LCID,
    /// English (United States), minwine's only locale (D107), which
    /// `GetUserDefaultLCID` answers and Windows' `GetThreadLocale` answered
    /// on a fresh thread (focus probe run r3, `thread-locale 0x409`).
    pub const DEFAULT_LOCALE: u32 = 0x409;
}

impl Default for Teb {
    /// All zero (`Default` is not derived for the long reserved runs).
    fn default() -> Self {
        Teb {
            exception_list: 0,
            stack_base: 0,
            stack_limit: 0,
            _r0: [0; crate::pick(8, 4)],
            fiber_data: 0,
            _r0b: [0; crate::pick(8, 4)],
            nt_tib_self: 0,
            _r1: [0; crate::pick(8, 4)],
            client_id: ClientId::default(),
            _r2: [0; crate::pick(8, 4)],
            thread_local_storage_pointer: 0,
            process_environment_block: 0,
            last_error_value: 0,
            _r3: [0; crate::pick(0x9C, 0x8C)],
            current_locale: 0,
            _r3b: [0; crate::pick(0x180, 0xB8)],
            proxied_process_id: 0,
            _r3c: [0; crate::pick(0x30, 0x20)],
            exception_code: 0,
            _pad0: [0; crate::pick(4, 0)],
            activation_context_stack_pointer: 0,
            _r4: [0; crate::pick(0xF80, 0xA48)],
            last_status_value: 0,
            _pad1: [0; crate::pick(4, 0)],
            _r5: [0; crate::pick(0x220, 0x214)],
            deallocation_stack: 0,
            tls_slots: [0; 64],
            _r6: [0; crate::pick(0x20, 0x10)],
            dbg_ss_reserved: [0; 2],
            hard_error_mode: 0,
            _r7: [0; crate::pick(0x5C, 0x24)],
            activity_id: [0; 16],
            sub_process_tag: 0,
            _r7c: [0; crate::pick(0x20, 0x14)],
            guaranteed_stack_bytes: 0,
            _r7b: [0; crate::pick(0x34, 0x18)],
            tls_expansion_slots: 0,
            _r8: [0; crate::pick(0x38, 0x18)],
            active_frame: 0,
            fls_data: 0,
            preferred_languages: 0,
            user_pref_languages: 0,
            merged_pref_languages: 0,
            mui_impersonation: 0,
            _r9: [0; 2],
            same_teb_flags: 0,
            _r9b: [0; crate::pick(0x48, 0x6C)],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 0x2000, x86 = 0x2000, no_padding)]
    /// The two pages minwine reserves for each thread's TEB
    /// ([`Teb::ALLOC_SIZE`]): Windows' TEB, then minwine's own slots past
    /// its end (0x1838), where no program looks. ntdll `heap.rs` reaches
    /// `heap_cache` through it and `crtctype.rs` `crt_errno`; the host writes the [`Teb`] and
    /// `raw_syscall_stack`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct TebBlock {
        pub teb: Teb = 0 | 0,
        pub _r0: [u8; crate::pick(0xC8, 0x8)] = 0x1838 | 0x1038,
        /// The thread's process-heap cache (D393): a block of the process
        /// heap, or NULL.
        pub heap_cache: u64 = 0x1900 | 0x1040,
        /// The Vulkan command a direct call of `vulkan-1.dll` runs in the
        /// host's driver (D827), plus 1; 0 outside one. The guest's thunk
        /// writes it; the host's park and fault handlers read it.
        pub vulkan_call: u64 = 0x1908 | 0x1048,
        /// Nonzero when a park was asked for during a direct call (D827):
        /// the host's park handler sets it, and the thunk, which reads it
        /// after clearing `vulkan_call`, enters the gate, which parks. Both
        /// are plain accesses of this thread's own: a locked one after the
        /// driver's call would wait for its write-combined command stores.
        pub vulkan_park: u64 = 0x1910 | 0x1050,
        /// The top of the thread's raw-syscall stack (D977): a
        /// [`TebBlock::RAW_SYSCALL_STACK_SIZE`] reservation of the guest's
        /// that ntdll's `minwine_raw_syscall` runs a raw `syscall`'s
        /// service on, so nothing below the caller's RSP is written, as
        /// Windows' kernel stack leaves it. The runtime writes it when it
        /// makes the thread; 0: none (the service runs on the caller's
        /// stack).
        pub raw_syscall_stack: u64 = 0x1918 | 0x1058,
        /// `minwine_raw_syscall`'s scratch word: the resume address, held
        /// for the few instructions before it is on the raw-syscall stack.
        pub raw_syscall_resume: u64 = 0x1920 | 0x1060,
        /// How many of minwine's own guest-side spin locks the thread holds
        /// (D1106): while it is not 0 the thread is neither stopped nor
        /// ended, or the lock's other users would spin for good. Written by
        /// the thread alone; its signal handler and gate exit read it. In a
        /// 32-bit process it is the TEB32's (D1154).
        pub no_stop: u32 = 0x1928 | 0x1068,
        /// 1 while the thread is in an address wait of ntdll's (D1106): it
        /// can be suspended, but another one ends it only as it leaves the
        /// wait, so that a wake-up it was given goes to the next waiter. The
        /// host sets it to 0 when it sends the thread somewhere else (D1218).
        pub no_kill: u32 = 0x192C | 0x106C,
        /// Nonzero when a stop or an end was put off for one of the two
        /// counts above: the thread clears it as the count returns to 0 and
        /// enters the gate, where it stops or ends.
        pub stop_pending: u64 = 0x1930 | 0x1070,
        /// In a 32-bit process (D1125, D1129), the host's FS base for this
        /// thread: the mode switch and the signal handlers restore it from
        /// here, reached from the TEB32 at `-0x2000`, when 32-bit code
        /// leaves. Unused elsewhere. At 0x1928 until D1154.
        pub wow64_host_fs: u64 = 0x1938 | 0x1078,
        /// The thread's [`WaitNode`] (D1218), or 0 before its first address
        /// wait. The host marks the node as the thread ends. In a 32-bit
        /// process it is the TEB32's.
        pub wait_node: u64 = 0x1940 | 0x1080,
        /// The thread's `errno` in ntdll's C runtime, an `int` that
        /// `ntdll!_errno` returns the address of (D1272).
        pub crt_errno: u32 = 0x1948 | 0x1088,
        pub _pad: u32 = 0x194C | 0x108C,
        /// 1 while a debug register of the thread is not 0 (D1656): ntdll
        /// asks the host for them, and gives it a context's, only then. The
        /// host writes it. In a 32-bit process it is the TEB32's.
        pub debug_registers: u64 = 0x1950 | 0x1090,
        pub _r1: [u8; crate::pick(0x6A8, 0xF68)] = 0x1958 | 0x1098,
    }
}

impl TebBlock {
    /// The raw-syscall stack's reservation (D977): one allocation granule,
    /// its lowest page left reserved as a guard and the rest committed.
    /// `raw_syscall_stack` is its end.
    pub const RAW_SYSCALL_STACK_SIZE: u64 = 0x1_0000;
    /// Where the 32-bit guest DLLs keep `no_stop`, with `no_kill` after it,
    /// and `stop_pending`: the host's stop code reads them in the TEB32's
    /// block (D1154).
    pub const NO_STOP_32: usize = 0x1068;
    pub const STOP_PENDING_32: usize = 0x1070;
    /// Where the 32-bit guest DLLs read `debug_registers` (D1656).
    pub const DEBUG_REGISTERS_32: usize = 0x1090;
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// A thread's node in ntdll's wait table (D1218), in memory ntdll never
    /// frees: whatever becomes of the thread, the table's links lead to
    /// nodes. A thread has one, from its first address wait to its end; then
    /// another thread's first wait takes it. `next`, `prev`, `address`,
    /// `linked` and `seq` change under the lock of the bucket the node is
    /// linked in, or, while it is in none, by its thread alone.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WaitNode {
        /// What the thread waits for.
        pub address: u64 = 0,
        /// The thread's id; 0 in a node no thread has had.
        pub tid: u64 = 8,
        /// The bucket's list, by address, 0 at its ends.
        pub next: u64 = 16,
        pub prev: u64 = 24,
        /// 1 while the node is in a bucket's list. Who wakes the thread takes
        /// it out.
        pub linked: u32 = 32,
        /// Written by the host alone, once: 1 when the thread has left guest
        /// code for good.
        pub ended: u32 = 36,
        /// Counts the thread's waits: a wait that finds another number after
        /// its sleep has lost the node to a later one.
        pub seq: u32 = 40,
        pub _r0: [u32; 5] = 44,
    }
}

#[cfg(target_arch = "x86")]
const _: () = {
    assert!(core::mem::offset_of!(TebBlock, no_stop) == TebBlock::NO_STOP_32);
    assert!(core::mem::offset_of!(TebBlock, no_kill) == TebBlock::NO_STOP_32 + 4);
    assert!(core::mem::offset_of!(TebBlock, stop_pending) == TebBlock::STOP_PENDING_32);
    assert!(core::mem::offset_of!(TebBlock, debug_registers) == TebBlock::DEBUG_REGISTERS_32);
};

crate::abi_struct! {
    #[layout(size = 0x7C8, x86 = 0x488, no_padding, plain)]
    /// `PEB` as 10.0.19045 lays it out (phnt `ntpebteb.h`; 0x7C8 bytes).
    /// The host writes it (loader `process.rs` `peb`; runtime
    /// `process.rs` `place_activation_contexts` and `dispatch.rs`
    /// `set_peb` store one field each); ntdll writes `ProcessHeap`,
    /// `FastPebLock` and the TLS bitmaps at its start; ntdll, kernelbase,
    /// guest-common and comctl32 read it, and runtime `ctrl.rs` reads
    /// `ProcessParameters`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Peb {
        /// `InheritedAddressSpace`, `ReadImageFileExecOptions`.
        pub _r0: [u8; 2] = 0x00 | 0x00,
        pub being_debugged: u8 = 0x02 | 0x02,
        /// `BitField`, the hole after it and `Mutant`.
        pub _r1: [u8; crate::pick(0xD, 5)] = 0x03 | 0x03,
        pub image_base_address: crate::Ptr = 0x10 | 0x08,
        /// `PPEB_LDR_DATA Ldr`.
        pub ldr: crate::Ptr = 0x18 | 0x0C,
        pub process_parameters: crate::Ptr = 0x20 | 0x10,
        /// `SubSystemData`.
        pub _r2: [u8; crate::pick(8, 4)] = 0x28 | 0x14,
        pub process_heap: crate::Ptr = 0x30 | 0x18,
        /// `PRTL_CRITICAL_SECTION FastPebLock`.
        pub fast_peb_lock: crate::Ptr = 0x38 | 0x1C,
        /// `AtlThunkSListPtr` to `SystemReserved`/`AtlThunkSListPtr32`.
        pub _r3: [u8; crate::pick(0x38, 0x20)] = 0x40 | 0x20,
        /// `PRTL_BITMAP TlsBitmap` and its `ULONG TlsBitmapBits[2]`
        /// (checked under the oracle, M4).
        pub tls_bitmap: crate::Ptr = 0x78 | 0x40,
        pub tls_bitmap_bits: [u32; 2] = 0x80 | 0x44,
        /// `ReadOnlySharedMemoryBase` to `UnicodeCaseTableData`.
        pub _r4: [u8; crate::pick(0x30, 0x18)] = 0x88 | 0x4C,
        pub number_of_processors: u32 = 0xB8 | 0x64,
        pub nt_global_flag: u32 = 0xBC | 0x68,
        /// `CriticalSectionTimeout` to `GdiDCAttributeList`.
        pub _r5: [u8; crate::pick(0x50, 0x34)] = 0xC0 | 0x6C,
        pub loader_lock: crate::Ptr = 0x110 | 0xA0,
        pub os_major_version: u32 = 0x118 | 0xA4,
        pub os_minor_version: u32 = 0x11C | 0xA8,
        pub os_build_number: u16 = 0x120 | 0xAC,
        pub os_csd_version: u16 = 0x122 | 0xAE,
        /// `VER_PLATFORM_WIN32_NT` ([`Peb::PLATFORM_WIN32_NT`]).
        pub os_platform_id: u32 = 0x124 | 0xB0,
        /// `IMAGE_OPTIONAL_HEADER.Subsystem`.
        pub image_subsystem: u32 = 0x128 | 0xB4,
        pub image_subsystem_major_version: u32 = 0x12C | 0xB8,
        pub image_subsystem_minor_version: u32 = 0x130 | 0xBC,
        /// The hole after it, `ActiveProcessAffinityMask`,
        /// `GdiHandleBuffer[60]` and `PostProcessInitRoutine`.
        pub _r6: [u8; crate::pick(0x104, 0x90)] = 0x134 | 0xC0,
        /// `PRTL_BITMAP TlsExpansionBitmap` and `ULONG
        /// TlsExpansionBitmapBits[32]`.
        pub tls_expansion_bitmap: crate::Ptr = 0x238 | 0x150,
        pub tls_expansion_bitmap_bits: [u32; 32] = 0x240 | 0x154,
        pub session_id: u32 = 0x2C0 | 0x1D4,
        /// The hole after it, `AppCompatFlags` to `CSDVersion`.
        pub _r7: [u8; crate::pick(0x34, 0x20)] = 0x2C4 | 0x1D8,
        /// The process default compiled context (minwine's `mwAC` blob,
        /// D313/D314), absent without a manifest.
        pub activation_context_data: crate::Ptr = 0x2F8 | 0x1F8,
        /// `ProcessAssemblyStorageMap`.
        pub _r8: [u8; crate::pick(8, 4)] = 0x300 | 0x1FC,
        /// The system default compiled context (D314).
        pub system_default_activation_context_data: crate::Ptr = 0x308 | 0x200,
        /// `SystemAssemblyStorageMap` to the end.
        pub _r9: [u8; crate::pick(0x4B8, 0x284)] = 0x310 | 0x204,
    }
}

impl Peb {
    /// Bytes reserved for the PEB: one page (on 10.0.26100 the last nonzero
    /// byte of its page is at 0x7BD, run r1 of `m9_version_probe`,
    /// `peb-page-last-nonzero`).
    pub const ALLOC_SIZE: usize = 0x1000;
    /// `VER_PLATFORM_WIN32_NT`.
    pub const PLATFORM_WIN32_NT: u32 = 2;
}

impl Default for Peb {
    /// All zero (`Default` is not derived for the long reserved runs).
    fn default() -> Self {
        Peb {
            _r0: [0; 2],
            being_debugged: 0,
            _r1: [0; crate::pick(0xD, 5)],
            image_base_address: 0,
            ldr: 0,
            process_parameters: 0,
            _r2: [0; crate::pick(8, 4)],
            process_heap: 0,
            fast_peb_lock: 0,
            _r3: [0; crate::pick(0x38, 0x20)],
            tls_bitmap: 0,
            tls_bitmap_bits: [0; 2],
            _r4: [0; crate::pick(0x30, 0x18)],
            number_of_processors: 0,
            nt_global_flag: 0,
            _r5: [0; crate::pick(0x50, 0x34)],
            loader_lock: 0,
            os_major_version: 0,
            os_minor_version: 0,
            os_build_number: 0,
            os_csd_version: 0,
            os_platform_id: 0,
            image_subsystem: 0,
            image_subsystem_major_version: 0,
            image_subsystem_minor_version: 0,
            _r6: [0; crate::pick(0x104, 0x90)],
            tls_expansion_bitmap: 0,
            tls_expansion_bitmap_bits: [0; 32],
            session_id: 0,
            _r7: [0; crate::pick(0x34, 0x20)],
            activation_context_data: 0,
            _r8: [0; crate::pick(8, 4)],
            system_default_activation_context_data: 0,
            _r9: [0; crate::pick(0x4B8, 0x284)],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 0x18, x86 = 0xC, no_padding, plain)]
    /// `CURDIR` (phnt `ntrtl.h`): the current directory's DOS path and its
    /// handle.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Curdir {
        pub dos_path: UnicodeString = 0 | 0,
        pub handle: crate::SPtr = 0x10 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 0x440, x86 = 0x2C4, no_padding, plain)]
    /// `RTL_USER_PROCESS_PARAMETERS` without the strings that follow it,
    /// as 10.0.19045 lays it out, up to `DefaultThreadpoolThreadMaximum`
    /// (phnt `ntrtl.h`). The loader writes it with its string buffers after
    /// it (`process.rs` `process_parameters`, normalized: the buffers hold
    /// absolute addresses); ntdll (`env.rs`, `path.rs`) and kernelbase
    /// (`base.rs`, `env.rs`, `process.rs`, `console.rs`, `fileops.rs`)
    /// read and write it, and runtime `ctrl.rs` reads `ConsoleFlags`. The
    /// `STARTUPINFO` fields a creator passes on are ten ULONGs after
    /// `Environment`, then a hole before `WindowTitle` (D683).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct RtlUserProcessParameters {
        pub maximum_length: u32 = 0x00 | 0x00,
        pub length: u32 = 0x04 | 0x04,
        /// [`RtlUserProcessParameters::FLAG_NORMALIZED`] and others.
        pub flags: u32 = 0x08 | 0x08,
        pub debug_flags: u32 = 0x0C | 0x0C,
        /// NULL without a console, else minwine's connection marker (D651
        /// item 1).
        pub console_handle: crate::SPtr = 0x10 | 0x10,
        /// Bit 0 ([`RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C`]) is
        /// `SetConsoleCtrlHandler(NULL, TRUE)`'s (D654 item 2).
        pub console_flags: u32 = 0x18 | 0x14,
        /// The hole before `StandardInput`.
        pub _pad0: [u8; crate::pick(4, 0)] = 0x1C | 0x18,
        pub standard_input: crate::SPtr = 0x20 | 0x18,
        pub standard_output: crate::SPtr = 0x28 | 0x1C,
        pub standard_error: crate::SPtr = 0x30 | 0x20,
        pub current_directory: Curdir = 0x38 | 0x24,
        pub dll_path: UnicodeString = 0x50 | 0x30,
        pub image_path_name: UnicodeString = 0x60 | 0x38,
        pub command_line: UnicodeString = 0x70 | 0x40,
        pub environment: crate::Ptr = 0x80 | 0x48,
        pub starting_x: u32 = 0x88 | 0x4C,
        pub starting_y: u32 = 0x8C | 0x50,
        pub count_x: u32 = 0x90 | 0x54,
        pub count_y: u32 = 0x94 | 0x58,
        pub count_chars_x: u32 = 0x98 | 0x5C,
        pub count_chars_y: u32 = 0x9C | 0x60,
        pub fill_attribute: u32 = 0xA0 | 0x64,
        /// `STARTUPINFO.dwFlags`.
        pub window_flags: u32 = 0xA4 | 0x68,
        /// `STARTUPINFO.wShowWindow`, held in a ULONG.
        pub show_window_flags: u32 = 0xA8 | 0x6C,
        /// The hole before `WindowTitle`.
        pub _pad1: [u8; crate::pick(4, 0)] = 0xAC | 0x70,
        pub window_title: UnicodeString = 0xB0 | 0x70,
        pub desktop_info: UnicodeString = 0xC0 | 0x78,
        pub shell_info: UnicodeString = 0xD0 | 0x80,
        /// The C runtime's `STARTUPINFO.lpReserved2` bytes (D674 item 7).
        pub runtime_data: UnicodeString = 0xE0 | 0x88,
        /// `RTL_DRIVE_LETTER_CURDIR CurrentDirectories[32]`.
        pub _r0: [u8; crate::pick(0x300, 0x200)] = 0xF0 | 0x90,
        pub environment_size: crate::Ptr = 0x3F0 | 0x290,
        pub environment_version: crate::Ptr = 0x3F8 | 0x294,
        /// `PackageDependencyData` to `DefaultThreadpoolThreadMaximum`.
        pub _r1: [u8; crate::pick(0x40, 0x2C)] = 0x400 | 0x298,
    }
}

impl RtlUserProcessParameters {
    /// `ConsoleFlags` bit 0: `CTRL_C_EVENT` ignored (D654 item 2).
    pub const CONSOLE_IGNORE_CTRL_C: u32 = 0x1;
    /// `RTL_USER_PROC_PARAMS_NORMALIZED`: the string buffers hold absolute
    /// addresses, not offsets from the structure.
    pub const FLAG_NORMALIZED: u32 = 0x01;
    /// Characters in the current-directory buffer (`MAX_PATH`), so it can
    /// be changed in place.
    pub const CURRENT_DIRECTORY_CHARS: usize = 260;
}

impl Default for RtlUserProcessParameters {
    /// All zero (`Default` is not derived for the long reserved runs).
    fn default() -> Self {
        RtlUserProcessParameters {
            maximum_length: 0,
            length: 0,
            flags: 0,
            debug_flags: 0,
            console_handle: 0,
            console_flags: 0,
            _pad0: [0; crate::pick(4, 0)],
            standard_input: 0,
            standard_output: 0,
            standard_error: 0,
            current_directory: Curdir::default(),
            dll_path: UnicodeString::default(),
            image_path_name: UnicodeString::default(),
            command_line: UnicodeString::default(),
            environment: 0,
            starting_x: 0,
            starting_y: 0,
            count_x: 0,
            count_y: 0,
            count_chars_x: 0,
            count_chars_y: 0,
            fill_attribute: 0,
            window_flags: 0,
            show_window_flags: 0,
            _pad1: [0; crate::pick(4, 0)],
            window_title: UnicodeString::default(),
            desktop_info: UnicodeString::default(),
            shell_info: UnicodeString::default(),
            runtime_data: UnicodeString::default(),
            _r0: [0; crate::pick(0x300, 0x200)],
            environment_size: 0,
            environment_version: 0,
            _r1: [0; crate::pick(0x40, 0x2C)],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 0xC, no_padding, plain)]
    /// `KSYSTEM_TIME` (phnt `ntexapi.h`): a 64-bit time another agent
    /// updates while it is read. The writer stores `High2Time`, `LowPart`,
    /// `High1Time` in that order, as separate stores; a reader reads
    /// `High1Time`, `LowPart`, `High2Time` and retries until the two highs
    /// agree. The highs are `LONG`s, read as the `ULONG` upper half here,
    /// as minwine always has.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct KSystemTime {
        pub low_part: u32 = 0 | 0x0,
        pub high1_time: u32 = 4 | 0x4,
        pub high2_time: u32 = 8 | 0x8,
    }
}

crate::abi_struct! {
    #[layout(size = 0x720, no_padding, plain)]
    /// `KUSER_SHARED_DATA` (phnt `ntexapi.h`'s static asserts), the 0x720
    /// bytes 10.0.19041 defines, at the start of the read-only page at
    /// `layout::KUSER_SHARED_DATA`. The loader writes its static fields
    /// (`process.rs` `kuser_shared_data`); the runtime keeps the time
    /// fields, the processor features and the counter frequency live
    /// (`clock.rs`, D53); ntdll, kernelbase, guest-common and bcrypt read
    /// it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KuserSharedData {
        pub tick_count_low_deprecated: u32 = 0x000,
        pub tick_count_multiplier: u32 = 0x004,
        pub interrupt_time: KSystemTime = 0x008,
        pub system_time: KSystemTime = 0x014,
        pub time_zone_bias: KSystemTime = 0x020,
        /// `IMAGE_FILE_MACHINE_*` of the native image range.
        pub image_number_low: u16 = 0x02C,
        pub image_number_high: u16 = 0x02E,
        /// `WCHAR NtSystemRoot[260]`.
        pub nt_system_root: [u16; 260] = 0x030,
        /// `MaxStackTraceDepth`, `CryptoExponent`.
        pub _r0: [u8; 8] = 0x238,
        pub time_zone_id: u32 = 0x240,
        pub large_page_minimum: u32 = 0x244,
        /// `AitSamplingValue` to `TimeZoneBiasStamp`.
        pub _r1: [u8; 0x18] = 0x248,
        pub nt_build_number: u32 = 0x260,
        /// `NT_PRODUCT_TYPE`.
        pub nt_product_type: u32 = 0x264,
        pub product_type_is_valid: u8 = 0x268,
        /// `Reserved0[1]`.
        pub _r2: u8 = 0x269,
        pub native_processor_architecture: u16 = 0x26A,
        pub nt_major_version: u32 = 0x26C,
        pub nt_minor_version: u32 = 0x270,
        /// `BOOLEAN ProcessorFeatures[64]`, indexed by `PF_*`.
        pub processor_features: [u8; KuserSharedData::PROCESSOR_FEATURES_COUNT] = 0x274,
        /// `Reserved1` to `EnclaveFeatureMask`.
        pub _r3: [u8; 0x1C] = 0x2B4,
        /// `ULONG SuiteMask`.
        pub suite_mask: u32 = 0x2D0,
        pub kd_debugger_enabled: u8 = 0x2D4,
        /// `UCHAR MitigationPolicies`: `NXSupportPolicy:2`,
        /// `SEHValidationPolicy:2`, `CurDirDevicesSkippedForDlls:2`.
        pub mitigation_policies: u8 = 0x2D5,
        /// `CyclesPerYield` to `LastSystemRITEventTickCount`.
        pub _r4: [u8; 0x12] = 0x2D6,
        pub number_of_physical_pages: u32 = 0x2E8,
        /// `SafeBootMode`, `VirtualizationFlags` (0x2ED), `Reserved12[2]`.
        pub _r5: [u8; 4] = 0x2EC,
        /// `ULONG SharedDataFlags`.
        pub shared_data_flags: u32 = 0x2F0,
        /// `DataFlagsPad[1]`.
        pub _r6: [u8; 4] = 0x2F4,
        /// `ULONGLONG TestRetInstruction`.
        pub test_ret_instruction: u64 = 0x2F8,
        /// `LONGLONG QpcFrequency`.
        pub qpc_frequency: u64 = 0x300,
        /// `SystemCall` to `ReservedTickCountOverlay`.
        pub _r7: [u8; 0x18] = 0x308,
        /// `KSYSTEM_TIME TickCount`, in a union with `ULONG64
        /// TickCountQuad`.
        pub tick_count: KSystemTime = 0x320,
        /// `TickCountPad[1]`.
        pub _r8: [u8; 4] = 0x32C,
        pub cookie: u32 = 0x330,
        /// `CookiePad[1]` to `ActiveProcessorCount`.
        pub _r9: [u8; 0x8C] = 0x334,
        pub active_processor_count: u32 = 0x3C0,
        /// `UCHAR ActiveGroupCount`.
        pub active_group_count: u8 = 0x3C4,
        /// `Reserved9`.
        pub _r10: [u8; 3] = 0x3C5,
        /// When `TimeZoneBias` began and when it ends: UTC's never does.
        pub time_zone_bias_effective_start: u64 = 0x3C8,
        pub time_zone_bias_effective_end: u64 = 0x3D0,
        /// `XState` to the end.
        pub _r11: [u8; 0x348] = 0x3D8,
    }
}

impl KuserSharedData {
    /// `TickCountMultiplier`: 15.625 ms in 2^-24 ms units, so that
    /// `GetTickCount` is `TickCountQuad * TickCountMultiplier >> 24`.
    pub const TICK_COUNT_MULTIPLIER: u32 = 0x0FA0_0000;
    /// The clock tick, in 100 ns units (`KeQueryTimeIncrement`).
    pub const TIME_INCREMENT: u64 = 156_250;
    /// `QpcFrequency`, what `QueryPerformanceFrequency` answers: 10 MHz,
    /// as Windows 10 reports and 10.0.26100 still does (r1
    /// `kusd-qpc-frequency 0x989680`).
    pub const QPC_FREQUENCY: u64 = 10_000_000;
    /// `NtProductType`: `NtProductWinNt` (a workstation).
    pub const PRODUCT_WIN_NT: u32 = 1;
    /// `SuiteMask`: the client's 0x110, VER_SUITE_TERMINAL |
    /// VER_SUITE_SINGLEUSERTS (client run `kusd-suite-mask 0x110`, which
    /// `RtlGetSuiteMask` also answers; D604). `RtlGetVersion`'s
    /// `wSuiteMask` is 0x100 on the same machine (`rtl-get-version-exw ...
    /// suite=0x100`).
    pub const SUITE_MASK: u32 = 0x110;
    /// `MitigationPolicies`: the client's 0x0A, NX opt-in and SEH
    /// validation policy 2 (client run `kusd-mitigation-policies 0xa`;
    /// Server 2025's is 3, NX opt-out). Both policies govern 32-bit
    /// processes; a 64-bit process always has DEP (D604).
    pub const MITIGATION_POLICIES: u8 = 0x0A;
    /// `SharedDataFlags`: bit 8 `DbgMultiSessionSku`, the edition's (client
    /// run `kusd-shared-data-flags 0x10c`/`0x10d`). Bit 0
    /// `DbgErrorPortPresent` (the error port is up: the state of a service,
    /// which changed between the client's runs) and the UAC bits 1 to 3
    /// (elevation, file and registry virtualization, installer detection),
    /// which minwine does not implement, stay clear (D604).
    pub const SHARED_DATA_FLAGS: u32 = 0x100;
    /// `TestRetInstruction`: a `ret` (0xC3), r1 `kusd-test-ret-instruction
    /// 0xc3` (D595).
    pub const TEST_RET_INSTRUCTION: u64 = 0xC3;
    /// The entries of `ProcessorFeatures`.
    pub const PROCESSOR_FEATURES_COUNT: usize = 64;
}

impl Default for KuserSharedData {
    /// All zero (`Default` is not derived for the long arrays).
    fn default() -> Self {
        KuserSharedData {
            tick_count_low_deprecated: 0,
            tick_count_multiplier: 0,
            interrupt_time: KSystemTime::default(),
            system_time: KSystemTime::default(),
            time_zone_bias: KSystemTime::default(),
            image_number_low: 0,
            image_number_high: 0,
            nt_system_root: [0; 260],
            _r0: [0; 8],
            time_zone_id: 0,
            large_page_minimum: 0,
            _r1: [0; 0x18],
            nt_build_number: 0,
            nt_product_type: 0,
            product_type_is_valid: 0,
            _r2: 0,
            native_processor_architecture: 0,
            nt_major_version: 0,
            nt_minor_version: 0,
            processor_features: [0; 64],
            _r3: [0; 0x1C],
            suite_mask: 0,
            kd_debugger_enabled: 0,
            mitigation_policies: 0,
            _r4: [0; 0x12],
            number_of_physical_pages: 0,
            _r5: [0; 4],
            shared_data_flags: 0,
            _r6: [0; 4],
            test_ret_instruction: 0,
            qpc_frequency: 0,
            _r7: [0; 0x18],
            tick_count: KSystemTime::default(),
            _r8: [0; 4],
            cookie: 0,
            _r9: [0; 0x8C],
            active_processor_count: 0,
            active_group_count: 0,
            _r10: [0; 3],
            time_zone_bias_effective_start: 0,
            time_zone_bias_effective_end: 0,
            _r11: [0; 0x348],
        }
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// minwine's performance counter mapping (D109, D697), at 0xF00 of the
    /// `KUSER_SHARED_DATA` page, past the end of Windows' structure (0x720
    /// bytes in 10.0.19041; 10.0.26100 has a nonzero byte at 0x720, r1
    /// `kusd-page-last-nonzero`). Laid out and read like Hyper-V's
    /// reference TSC page: `sequence` 0 means no mapping (use
    /// `NtQueryPerformanceCounter`); otherwise the counter is
    /// [`MinwineQpc::counter`]`(rdtsc, scale, offset)`, read again if
    /// `sequence` changed meanwhile. The runtime (`clock.rs`
    /// `publish_tsc_map`) stores `scale`, `offset`, then `sequence`, one
    /// field at a time; ntdll `time.rs` and guest-common `fastsync.rs` read
    /// it field by field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct MinwineQpc {
        pub sequence: u32 = 0,
        pub _reserved: u32 = 4,
        pub scale: u64 = 8,
        pub offset: i64 = 16,
    }
}

impl MinwineQpc {
    /// The performance counter at TSC value `tsc`: `(tsc * scale >> 64) +
    /// offset`, the one formula of the runtime and the guest (D109).
    pub const fn counter(tsc: u64, scale: u64, offset: i64) -> u64 {
        (((tsc as u128 * scale as u128) >> 64) as u64).wrapping_add(offset as u64)
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// minwine's user APC record (D249, D705): one queued APC as
    /// `MinwineNextUserApc(Apc)` hands it to ntdll, the routine and the
    /// three arguments `NtQueueApcThread` took (`ApcRoutine`,
    /// `ApcArgument1` to `ApcArgument3`). The runtime (`apc.rs`
    /// `next_user_apc`) writes all 32 bytes, zero first as its probe, then
    /// the record; ntdll `stubs.rs` `run_user_apcs` reads it from its own
    /// stack after the call. Checked against the `[u64; 4]` both sides used
    /// before, read positionally.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct UserApcRecord {
        pub routine: u64 = 0,
        pub context: u64 = 8,
        pub argument1: u64 = 16,
        pub argument2: u64 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 0x1000, no_padding)]
    /// The read-only page at `layout::KUSER_SHARED_DATA`: Windows'
    /// [`KuserSharedData`], then minwine's [`MinwineQpc`] at 0xF00 and
    /// minwine's diagnostic flags at 0xF18 ([`KuserSharedDataPage::EXIT_STACK`],
    /// D853). The host writes it through its own mapping, field by field at
    /// these offsets (`offset_of!`); the guest reads it through projections.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct KuserSharedDataPage {
        pub data: KuserSharedData = 0,
        pub _r0: [u8; 0x7E0] = 0x720,
        pub minwine_qpc: MinwineQpc = 0xF00,
        pub minwine_flags: u32 = 0xF18,
        pub _r1: [u8; 0xE4] = 0xF1C,
    }
}

impl KuserSharedDataPage {
    /// `minwine_flags` bit: the host variable `MINWINE_EXIT_STACK=1` is set,
    /// so ntdll logs the call stack of a process that ends itself with a
    /// non-zero status (D853). The runtime sets the flags once, before the
    /// guest runs.
    pub const EXIT_STACK: u32 = 1;
    /// `minwine_flags` bit: the process is being debugged (D1326). The runtime
    /// sets and clears it as a debugger comes and goes; ntdll's exception
    /// dispatcher reports to the debugger only while it is set, so a program
    /// without one pays a load of this word per exception.
    pub const DEBUGGED: u32 = 2;
}

crate::abi_struct! {
    #[layout(size = 64, x86 = 48, no_padding, plain)]
    /// `JOBOBJECT_BASIC_LIMIT_INFORMATION` (`winnt.h`, D798): nt-layer
    /// `jobs.rs` stores and checks it.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct JobObjectBasicLimitInformation {
        pub per_process_user_time_limit: i64 = 0 | 0,
        pub per_job_user_time_limit: i64 = 8 | 8,
        pub limit_flags: u32 = 16 | 16,
        /// The hole before `MinimumWorkingSetSize`.
        pub _pad0: [u8; crate::pick(4, 0)] = 20 | 20,
        pub minimum_working_set_size: crate::Ptr = 24 | 20,
        pub maximum_working_set_size: crate::Ptr = 32 | 24,
        pub active_process_limit: u32 = 40 | 28,
        /// The hole before `Affinity`.
        pub _pad1: [u8; crate::pick(4, 0)] = 44 | 32,
        pub affinity: crate::Ptr = 48 | 32,
        pub priority_class: u32 = 56 | 36,
        pub scheduling_class: u32 = 60 | 40,
        /// The tail padding.
        pub _pad2: [u8; crate::pick(0, 4)] = 64 | 44,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 48, no_padding, plain)]
    /// `IO_COUNTERS` (`winnt.h`, D798).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct IoCounters {
        pub read_operation_count: u64 = 0 | 0,
        pub write_operation_count: u64 = 8 | 8,
        pub other_operation_count: u64 = 16 | 16,
        pub read_transfer_count: u64 = 24 | 24,
        pub write_transfer_count: u64 = 32 | 32,
        pub other_transfer_count: u64 = 40 | 40,
    }
}

crate::abi_struct! {
    #[layout(size = 144, x86 = 112, no_padding, plain)]
    /// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` (`winnt.h`, D798): nt-layer
    /// `jobs.rs` keeps a job's limits as one.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct JobObjectExtendedLimitInformation {
        pub basic: JobObjectBasicLimitInformation = 0 | 0,
        pub io_info: IoCounters = 64 | 48,
        pub process_memory_limit: crate::Ptr = 112 | 96,
        pub job_memory_limit: crate::Ptr = 120 | 100,
        pub peak_process_memory_used: crate::Ptr = 128 | 104,
        pub peak_job_memory_used: crate::Ptr = 136 | 108,
    }
}
