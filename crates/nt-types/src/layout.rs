//! Guest memory layout: fixed addresses, structure sizes and field offsets
//! (x64). Offsets are taken from the `phnt` headers; re-verify before
//! relying on a new one (plan §7).

/// The guest address range, `[GUEST_START, GUEST_END)`. Every guest
/// mapping lies inside it and is made with `MAP_FIXED_NOREPLACE`; nothing
/// is reserved up front. The runtime checks at startup that no host
/// mapping intersects it (D26).
pub const GUEST_START: u64 = 0x1_0000;
/// 64 TiB. Linux places host mappings (the executable, shared libraries,
/// thread stacks) well above this on a 47-bit address space.
pub const GUEST_END: u64 = 0x4000_0000_0000;

/// Read-only `KUSER_SHARED_DATA` page.
pub const KUSER_SHARED_DATA: u64 = 0x7FFE_0000;

/// The gate page. Its first 8 bytes hold the address of the gate entry
/// (`sys::gate_entry`); ntdll stubs call through it (plan §4.2). Until the
/// gate exists (M3) the slot holds 0, so a call through it faults (D32).
/// 64 KiB aligned, just below `KUSER_SHARED_DATA`.
pub const GATE_PAGE: u64 = 0x7FFD_0000;

/// In a 64-bit process, the gate page's second `u64`: where ntdll's
/// `minwine_call_from_host` goes when the code it called for the host has
/// returned (D1642).
pub const HOST_RETURN_SLOT: u64 = GATE_PAGE + 8;

/// The stack a call into 64-bit guest code takes (D1642): sixteen argument
/// slots, the first four the shadow space, eight bytes that align it, and the
/// zero that is the return address of ntdll's `minwine_call_from_host`.
pub const HOST_CALL_FRAME: u64 = 0x90;

/// In a 32-bit process, whose transition page is at [`GATE_PAGE`]: the page's
/// second `u32`, the address of the entry for direct Vulkan calls (D1169).
pub const VULKAN_ENTRY32: u64 = GATE_PAGE + 4;
/// What that entry answers in ECX: the driver ran the command (without it the
/// call takes the gate).
pub const VULKAN32_DONE: u32 = 1;
/// Another thread wants the calling thread to stop: it enters the gate now.
pub const VULKAN32_STOP: u32 = 2;

/// Windows allocation granularity, used by the VA manager.
pub const ALLOCATION_GRANULARITY: u64 = 0x1_0000;
pub const PAGE_SIZE: u64 = 0x1000;

/// Emulated Windows version (plan §4.4): Windows 11 24H2, 10.0.26100
/// (D587; native run r1 of `m9_version_probe`, `peb-version`,
/// `rtl-get-version-w`, `kusd-nt-build-number`, D595).
pub const OS_MAJOR: u32 = 10;
pub const OS_MINOR: u32 = 0;
pub const OS_BUILD: u32 = 26100;
/// The update revision of that build (`UBR`, D604): ntdll's file version
/// is `OS_MAJOR.OS_MINOR.OS_BUILD.OS_REVISION` (D973).
pub const OS_REVISION: u32 = 8037;
