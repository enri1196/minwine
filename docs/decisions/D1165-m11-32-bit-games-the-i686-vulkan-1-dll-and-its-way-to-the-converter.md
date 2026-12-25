# D1165. M11 32-bit games: the i686 vulkan-1.dll and its way to the converter

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1168, D1169
- **Superseded by:** —

The 32-bit `vulkan-1.dll` (SysWOW64, base `0x7AC0_0000`) is the 64-bit one's
crate built for i686 with thunks of its own, `guest-dlls/vulkan-1/src/thunks86.rs`,
which `cargo xtask vk-gen` writes from the pinned registry. A thunk makes the same
`MinwineVulkan` call with the same block, one 64-bit slot for each Vulkan
parameter. In a 32-bit process the runtime gives the call to the converter of
D1155 (`vulkan::x86::call`) instead of the engine.

## The thunks

- They are `stdcall` and exported under their undecorated names, as the Vulkan
  loader for 32-bit Windows exports them.
- A pointer, a `size_t`, a Win32 handle, a function pointer and a dispatchable
  handle are one stack word. A non-dispatchable handle, a `uint64_t`, a
  `VkDeviceSize` and 64-bit flags are two, joined by the thunk. A `float` goes as
  its bits.
- `vkGetInstanceProcAddr` and `vkGetDeviceProcAddr` answer the DLL's own thunks.
- llvm-mingw has no import library for this DLL, so `check-guest-binaries` has no
  decorations to compare. The argument bytes of the 788 generated thunks that the
  pinned headers declare for Windows equal those `i686-w64-mingw32-clang` gives the
  same declarations; the other 48 are of platforms and extensions the headers
  leave out without their own macros.

Calls go through the gate. The direct calls of D827 are not in the 32-bit DLL:
they jump to 64-bit code from 64-bit code. The wrapper around `vkCreateDevice`
(D948, D1021) is not in it either: its pipeline cache folder and `amdxc64.dll`
are for 64-bit programs.

## The call in the runtime

`crates/runtime/src/vulkan/x86.rs` joins the converter, the table of handle
values (D1166) and the low mapped memory (D1167) in front of the engine, which
sees 64-bit calls only. A command or structure without a conversion does not run:
the call answers `STATUS_NOT_IMPLEMENTED`, for which the thunk returns its
command's failure value (D761), and the log names it once.
