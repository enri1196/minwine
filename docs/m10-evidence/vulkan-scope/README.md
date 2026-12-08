# M10 scoping: the surface contract and vulkan-1.dll

Recorded 2026-12-08. The user asked for M10's first piece of work, the
surface contract (D726 item 2) and our `vulkan-1.dll` (plan M10), to be
scoped and started. The decisions taken are D754; this note holds the
facts they rest on.

## What exists today

- **Windows and presentation.** Every window is an SDL3 window owned by
  the original-main service thread (D230). GDI draws into a host
  `platform::video::Frame`, and the owner presents it through
  `SDL_GetWindowSurface`/`SDL_UpdateWindowSurface`, which on Wayland is
  SDL's internal GLES2 texture renderer (D237). minwine makes no EGL or
  Wayland calls of its own.
- **SDL's build** has `SDL_VULKAN=OFF` (`xtask/src/m9.rs`, D237). The
  Vulkan work does not need it on: SDL's Wayland driver publishes the
  window's `wl_display` and `wl_surface` as window properties
  (`SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER`,
  `SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER`) whatever the build's Vulkan
  setting, and the global `wl_display` as
  `SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER`. A host Vulkan
  driver's `vkCreateWaylandSurfaceKHR` takes those two pointers.
- **The guest reaches the host** through the gate (plan §4.2): a guest DLL
  builds a `RawCall` and calls the gate entry, an in-process call that
  switches to the thread's host stack (no kernel trap). Private calls are
  `Minwine*` syscalls; the highest number on `master` is 158
  (`MinwineHttp`). There is no "host-call table" yet: plan M10's phrase
  names this design, a private call per command.
- **Unsafe code.** Host crates other than `sys` forbid `unsafe` (plan §3,
  `cargo xtask check-lints`). The host side of Vulkan therefore splits:
  `sys` opens the host loader and makes the calls; a safe crate holds every
  rule.
- **No Vulkan code** exists: no `vulkan-1.dll`, no DXGI, no Direct3D. The
  only GL/Vulkan evidence is D546's native Zink check
  (`docs/m9-evidence/gl-zink-r*-windows/`).

## The registry

The commands and their parameters come from the Vulkan registry, `vk.xml`,
read by a generator (`cargo xtask vk-gen`), not from Wine's `winevulkan`
(plan M10: "written from the Vulkan spec").

- **Pin.** `vk.xml` of Vulkan-Headers 1.3.275, as Ubuntu 24.04 ships it in
  `libvulkan-dev` 1.3.275.0-1build1 (the `.deb`'s SHA-256
  `9577a2c5379372ca8231e700728390fa7d4991a0d8c6484ad83da849c728e76e`;
  `usr/share/vulkan/registry/vk.xml`'s SHA-256
  `3d9a86fcf699a25bf240d1becfeaa063860254cf4eb06523d250c3e2dc4c7017`).
  Licence: Apache-2.0 OR MIT (its header). It is the version of the host
  loader on the development container (`libvulkan1` 1.3.275.0-1build1).
  The generated files are committed; the registry is not.
- **Why this version.** It was the one reachable: the cloud session that
  wrote this could not download from `github.com` (the egress proxy
  answered 403 for the SDL archive, the same host as Vulkan-Headers'
  releases), while the distribution's package mirror was allowed. DXVK
  2.x and vkd3d-proton need only Vulkan 1.3 and extensions this registry
  has. Moving to a 1.4 registry is a later amendment, needed before a
  guest asks for a 1.4 command.
- **Shapes** (a throwaway count over the pinned `vk.xml`, all
  `api="vulkan"`):
  - 614 commands declared that are not aliases, 594 of them required by
    Vulkan or by an extension that supports it: 215 core (137 of 1.0, 28
    of 1.1, 13 of 1.2, 37 of 1.3) and 379 from extensions; 51 of those
    are platform-specific (win32 15, fuchsia 10, provisional 7, android
    3, QNX screen 3, wayland 2, xlib 2, xcb 2, directfb 2, xlib_xrandr 2,
    metal 2, vi 1, ggp 1, ios 1, macos 1). With their 83 aliases, the
    generated table has 677 commands.
  - At most 15 parameters (`vkCmdTraceRaysNV`; `vkCmdWaitEvents` has 11),
    so a 16-slot argument block holds every command.
  - No parameter is a structure by value; `float` parameters occur in five
    commands only (`vkCmdSetLineWidth` 1, `vkCmdSetDepthBias` 3,
    `vkCmdSetDepthBounds` 2, `vkCmdSetExtraPrimitiveOverestimationSizeEXT`
    1, `vkSetDeviceMemoryPriorityEXT` 1); `vkCmdSetBlendConstants`' is an
    array, so a pointer. No `double`.
  - Returns, over the 594: `void` 329, `VkResult` 269, `VkBool32` 6,
    `VkDeviceAddress` 3, `PFN_vkVoidFunction` 2, `uint32_t` 2, `uint64_t`
    2, `VkDeviceSize` 1: all integers, none a float.
  - Structures with function-pointer members: `VkAllocationCallbacks`,
    `VkDebugReportCallbackCreateInfoEXT`,
    `VkDebugUtilsMessengerCreateInfoEXT`,
    `VkDeviceDeviceMemoryReportCreateInfoEXT`, `VkFaultCallbackInfo`,
    `VkDirectDriverLoadingInfoLUNARG`. These are the only places the
    driver would call guest code.

So a command's System V call needs only its count of integer arguments
(at most 15) and of `float` arguments (at most 3), in that order on
x86-64: integers and floats are assigned to separate registers, and none
of the float-taking commands has more than six integers. One generic
caller per (integers, floats) shape covers every command, with no
per-command host code.

**Layouts.** Vulkan's types are fixed-width (`uint32_t`, `uint64_t`,
`size_t`, pointers); none is `long`. Windows (LLP64) and Linux (LP64)
x86-64 therefore lay every structure out the same, and minwine runs the
guest in the host's address space (D89). Guest pointers pass to the host
driver unchanged.

## The questions and the answers taken (D754)

| Question | Taken | Alternatives left out |
|---|---|---|
| How a command reaches the host | One private syscall, `MinwineVulkan` (159), per command: index, a 16-slot block, a result slot | a call table outside the gate (no thread state, no guarded copies); batching command buffers (later, if measured) |
| Who writes the thunks | `cargo xtask vk-gen` from the pinned `vk.xml`; generated guest thunks, a shared command table in `nt-types` | hand-written thunks; `ash` (its types, not a forwarding table, and a new dependency) |
| Handles | the host's, passed through | wrapping dispatchable handles (`winevulkan`'s way): nothing in the guest needs it |
| The window's surface | SDL's `wl_display`/`wl_surface` from window properties, `vkCreateWaylandSurfaceKHR` on the host | `SDL_VULKAN=ON` and `SDL_Vulkan_CreateSurface` (an SDL rebuild for the same two pointers); a subsurface of minwine's own (raw protocol code, D726 item 3) |
| GDI and WSI on one window | exclusive: a Vulkan surface takes the window from GDI's presentation until it is destroyed | both drawing to one `wl_surface` |
| Win32 surface semantics | the spec's: `currentExtent` = min = max = the window's pixel size, (0, 0) when minimized; out of date when the size moves | Wayland's (`0xFFFFFFFF`, the application picks) |
| Callbacks into the guest | none at first: `pAllocator` ignored, debug-callback extensions hidden | a callback bridge from driver threads (D230's bridge is per Windows thread; a later slice) |
| The host loader | `libvulkan.so.1`, opened by `sys` at the first call; none: no instance | linking it (every run would need it) |
| Exports | core 1.0 to 1.3 and the WSI KHR commands, by name (the Khronos loader's set, inferred) | ordinals |

## The compositor inventory (to fill)

D726 item 2 moves this inventory to M10's start. It is filled during
the compositor runs (Task 48's matrix: COSMIC, a wlroots compositor, KWin,
Mutter), not from this container, which has no compositor. For each
protocol: does the compositor advertise it, does the driver's WSI or SDL
use it, what does minwine map onto it, and what effect was observed.

| Protocol | Who would use it | minwine's use | Advertised / used / effect |
|---|---|---|---|
| `wp_presentation` (presentation-time) | Mesa's WSI (present timing, `VK_GOOGLE_display_timing`) | none of its own | to observe |
| `wp_commit_timing_v1` | Mesa's WSI (`VK_EXT_present_timing`, newer Mesa) | none | to observe |
| `wp_fifo_v1` | Mesa's WSI (FIFO without frame-callback stalls) | none | to observe |
| `wp_tearing_control_v1` | Mesa's WSI (`VK_PRESENT_MODE_IMMEDIATE_KHR`) | none | to observe |
| `zwp_linux_dmabuf_v1` | Mesa's WSI (swapchain buffers) | none | to observe |
| `wp_linux_drm_syncobj_v1` | Mesa's WSI (explicit sync) | none | to observe |
| `wp_color_management_v1` | Mesa's WSI (HDR colour spaces) | none until a target asks for HDR | to observe |
| `wp_viewporter`, `wp_fractional_scale_v1` | SDL (high-density windows, D340) | a high-density window's swapchain is in pixels; the viewport SDL set maps it to logical size (inferred) | to observe |

## Slices

1. **Done** (evidence below): D754; the generator and the generated command table; the
   safe `vulkan` host crate (the surface contract's state, the Win32
   surface rules, the extension filter, the dispatch registry); `sys`'s
   loader and generic caller.
2. **Done** but for the case's run (evidence below): syscall 159, its decode and dispatch, the guest `vulkan-1.dll`, and a
   headless case (instance, device, buffer, a compute dispatch) on
   lavapipe.
3. **Done** but for the runs (evidence below): the surface: the owner
   thread's acquire and release, GDI's exclusivity, swapchains and
   presentation, a windowed case. Still to do: the windowed case's run
   and the inventory runs (the table above), both on a compositor.
4. DXVK, pinned and fetched (its own decision), and what it imports from
   us.

## Slice 1 evidence (2026-12-08)

- `cargo xtask vk-gen` over the pinned registry writes 677 commands and
  356 extensions; its unit tests and `nt-types`' table tests pass.
- The safe `vulkan` crate's 19 unit tests pass: the contract's state, the
  Win32 extents, the extension filter and routes, the dispatch registry,
  the argument split and the version clamp.
- `sys::vulkan` passes clippy here against a stub SDL3 (this container
  cannot fetch the pinned SDL3, so `sys` cannot link). Its module was
  also built alone in a scratch crate, against the container's
  `libvulkan.so.1` (1.3.275) with lavapipe as the only driver
  (`VK_ICD_FILENAMES=/opt/lavapipe/lvp_icd.json`). The run went through
  the generated table, the dispatch registry, the argument split and the
  generic caller:
  - the host's 18 instance extensions filtered to 12, and
    `VK_KHR_win32_surface` added;
  - `vkCreateInstance` with that list rewritten
    (`VK_KHR_wayland_surface`) returned `VK_SUCCESS`;
  - one physical device enumerated, "llvmpipe (LLVM 20.1.2, 256 bits)",
    API 1.4.335 reported and clamped to 1.3.275;
  - `vkDestroyInstance`.

  The module's own test of the float shapes passed there too.

## Slice 2 evidence (2026-12-08)

- **What is in.**
  - Syscall 159 `MinwineVulkan`: its row, its decode (`LocalRequest::Vulkan`)
    and the runtime's handler (`crates/runtime/src/vulkan.rs`).
  - The `vulkan` crate's `engine`: one call, over a `Host` (the loader),
    the guest's `Memory` and its own `Scratch`. It applies D754's rules
    (`docs/abi.md`, "M10 vulkan-1.dll's command table").
  - The generator's thunks and `exports.def`, with each parameter's width
    and each structure's size from the registry. The 789 sizes of the
    structures in `vulkan_core.h` (of 882) matched gcc's `sizeof` over the
    registry's own headers.
  - `guest-dlls/vulkan-1`; 239 ledger rows; the case
    `m10_vulkan_headless`.
- **Checks run here.**
  - `vk-gen --check`, `cargo test -p nt-types -p vulkan -p xtask`, and
    `nt-abi`'s decode test.
  - clippy `-D warnings` on the host crates (`sys` and `runtime` with
    the slice 1 stand-in for the SDL3 archive) and on the guest DLLs.
  - `guest-dlls`, `check-guest-binaries`, `check-guest-unsafe`,
    `api-status --check` and `--strict`.
- **The case's program, natively.**
  - The program was compiled for Linux with a five-line `windows.h`
    stand-in (in the session's scratch space, not committed). That
    stand-in loads a Linux build of the generated thunks over the real
    engine and `sys::vulkan`. This replaces only the gate, the decode and
    the Win64 calling convention.
  - Against the container's loader (1.3.275) with lavapipe:
    `ok: 0 failure(s)`. Among the results:
    - 12 instance extensions offered, no layers;
    - the device "llvmpipe (LLVM 20.1.2, 256 bits)" at 1.3.275 (its own
      1.4.335 clamped);
    - 145 device extensions offered;
    - the compute dispatch wrote `3 * i + 7` to all 64 elements;
    - the debug messenger in `pNext` was never called.
  - The same program against the host loader directly passes every
    Vulkan check and fails only minwine's own rules, as expected:
    - the filter offers the platform extensions;
    - the version is not clamped;
    - the callback is called;
    - the unknown handle crashes the loader.

    So the hand-assembled SPIR-V and the program's use of Vulkan are
    right on their own.
- **Not run: the case under minwine.** The cli links the pinned SDL3,
  whose archive this session's network refused (slice 1). The first run
  belongs to a host with SDL3 built and a Vulkan driver:

  ```
  cargo xtask guest-dlls && cargo xtask guest-progs
  cargo xtask conformance m10_vulkan_headless
  ```

  On Ubuntu without a GPU, `mesa-vulkan-drivers` provides lavapipe.
- **The cost of a call**, without the gate: the generated thunk and the
  engine add about 110 ns per command. For example,
  `vkGetPhysicalDeviceFormatProperties` on lavapipe took 115 to 125 ns
  directly and 225 to 229 ns through them (2,000,000 calls, release
  build, the same Linux stand-in). The gate's own cost is to be measured
  with the case.

## Slice 3 evidence (2026-12-08)

- **What is in.**
  - The SDL owner thread (`sys::sdl::Owner`): `wsi_acquire` refuses a
    popup, destroys the window's framebuffer
    (`SDL_DestroyWindowSurface`), reads the window's `wl_display` and
    `wl_surface` properties and its size, scale and minimized flag, and
    marks the window as WSI's; `present` skips a window WSI holds;
    `wsi_release` gives it back or destroys it; `wayland_display` reads
    SDL's global display. Four `video::Command`s carry them
    (`WsiAcquire`, `WsiSize`, `WsiRelease`, `WaylandDisplay`).
  - The runtime's side (`crates/runtime/src/wsi.rs`): the contract's
    state per process, the acquire checks (a live top-level window of
    this process, with a native window of its own), the release (GDI's
    frame marked whole and presented again), `DestroyWindow` hiding a
    held window instead of destroying it, and the size snapshots moved by
    the owner's events before they reach the queues.
  - The engine's Win32 surface rules (`docs/abi.md`, "M10 vulkan-1.dll's
    command table", "Win32 surfaces"); `VK_KHR_win32_surface` offered.
  - The case `m10_vulkan_window`; the headless case now enables the
    extension on its second instance.
- **Checks run here.**
  - `cargo test -p vulkan` (the engine against a fake driver and window
    system: acquire, extents, the swapchain extent rule, present, resize
    to out of date, minimize, destroy to surface lost, release), the
    runtime's `wsi` tests and platform's encoding test (the runtime's and
    platform's linked against a stand-in SDL3 whose functions abort,
    since the pinned archive cannot be fetched here).
  - clippy `-D warnings`, `check-lints`, `api-status --check` and
    `--strict`, the guest programs.
  - The headless program, natively over the real engine with lavapipe
    (as in slice 2): `ok: 0 failure(s)`, with `VK_KHR_win32_surface`
    offered, an instance enabling it, the command reached through it,
    and `vkCreateWin32SurfaceKHR` on a NULL window
    `VK_ERROR_INITIALIZATION_FAILED`.
- **Not run: anything windowed.** This container has no compositor and
  cannot link the cli. The windowed case and the inventory need a
  Wayland session with SDL3 built and a Vulkan driver (lavapipe presents
  through `wl_shm`):

  ```
  cargo xtask guest-dlls && cargo xtask guest-progs
  cargo xtask conformance m10_vulkan_headless
  cargo xtask conformance m10_vulkan_window      # nested-wayland or physical-desktop
  ```

  For the inventory, the same run under `WAYLAND_DEBUG=client` (the
  driver's own connection is SDL's) lists the protocols Mesa's WSI binds;
  the table above is filled from it.

## Risks

- **SDL's GL window.** D237's GLES texture renderer makes SDL recreate
  the window with `SDL_WINDOW_OPENGL`, so a `wl_egl_window` was attached
  to the `wl_surface` before WSI takes it. The framebuffer's destruction
  drops the renderer, but SDL may keep the EGL window. Believed harmless
  (the EGL window only sizes buffers EGL makes, and none is made again);
  to check in the windowed run.

- **SDL's own commits.** After its framebuffer is destroyed, SDL's Wayland
  driver still acknowledges configures and may commit the `wl_surface`
  without a buffer; that keeps the driver's last buffer. This is the
  setup every SDL program using Vulkan on Wayland has, but minwine's
  windows were created without `SDL_WINDOW_VULKAN`. To check in the
  windowed run.
- **The size rule.** Returning `VK_ERROR_OUT_OF_DATE_KHR` when the window's
  pixel size moved is what Windows' drivers are seen to do and what the
  spec's equality rule implies; DXVK and vkd3d-proton recreate their
  swapchain on it. Inferred until a native run.
- **One gate call per command.** A frame of a D3D11 game can be tens of
  thousands of commands. The gate is an in-process call, but it copies
  and checks its arguments; slice 2 measured the engine's share (about
  110 ns, above), and the gate's is measured with the case before
  anything is batched.
