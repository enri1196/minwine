# D754. M10: the surface contract and vulkan-1.dll, a generated gate call per command over the host Vulkan loader (amends D726)

- **Status:** active
- **Recorded:** 2026-12-08
- **Milestone:** M10
- **Amended by:** D761, D763, D825, D827, D830, D938, D948, D949, D1031, D1086, D1089, D1090, D1096, D1168, D1205
- **Superseded by:** —

**Decision.** M10 starts with the surface contract D726 item 2 moved
there, and with our `vulkan-1.dll` as its first consumer:

- `vulkan-1.dll` is a guest DLL. Each Vulkan command is a generated thunk
  that makes one private syscall, `MinwineVulkan` (159). The host side
  calls the host's Vulkan loader, `libvulkan.so.1`, with the same
  arguments.
- A Win32 surface becomes a Wayland surface on the SDL window's own
  `wl_surface`. The window's GDI presentation stops while the surface
  exists.

The user asked for this work on 2026-12-08 ("scope the surface contract
and vulkan-1.dll, then start"). The facts behind it are in
`docs/m10-evidence/vulkan-scope/README.md`.

## 1. The surface contract

The contract is between the window system (nt-layer's windows, the SDL
owner thread of D230) and the Vulkan host side. The guest never sees it.

- **Token.** A surface token names one window and one generation of its
  native surface: the window's slot (16 bits) and a generation (32 bits),
  in one opaque `u64`. A window's generation changes when its native
  window is destroyed. A token whose generation is not the window's
  current one is **stale**.
- **Acquire.** `vkCreateWin32SurfaceKHR` acquires a token for its `hwnd`.
  - It asks the SDL owner thread, which:
    - checks that the window is a top-level window of the calling
      process;
    - destroys SDL's window framebuffer (`SDL_DestroyWindowSurface`,
      D237's GLES texture renderer);
    - marks the window as owned by WSI;
    - returns the window's `wl_display` and `wl_surface`
      (`SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER`,
      `SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER`), its pixel size, its
      scale and the token.
  - The host then calls `vkCreateWaylandSurfaceKHR` with the two pointers.
  - A child window is refused with `VK_ERROR_INITIALIZATION_FAILED`. Its
    pixels live in its top-level window's frame, so it has no
    `wl_surface` of its own (inferred; a subsurface would be a later
    entry).
  - More than one surface on a window share the acquisition, which is
    counted.
- **Exclusive presentation.** While a window is owned by WSI, GDI still
  draws into its frame, but the owner thread never presents that frame.
  GDI and WSI never write one surface at once.
- **Release.** `vkDestroySurfaceKHR` releases the token. On the last
  release, the owner thread gives the window back to GDI and presents its
  frame, as for an expose.
- **Destroy.** `DestroyWindow` on a window owned by WSI:
  - destroys the `HWND` for the guest at once;
  - hides the SDL window and defers its native destruction until the last
    release, so that the driver's `wl_surface` stays valid;
  - makes the token stale.

  Every surface call on a stale token returns `VK_ERROR_SURFACE_LOST_KHR`
  before any driver call. These are the capability, format and
  present-mode queries, swapchain creation, `vkAcquireNextImageKHR` and
  `vkQueuePresentKHR`.
- **Size and scale.** The owner thread keeps a snapshot for each window
  owned by WSI, updated on every SDL size, pixel-size, display-scale and
  minimize event:
  - the pixel width and height (`SDL_GetWindowSizeInPixels`);
  - the scale;
  - whether it is minimized;
  - a size generation.

  The pixel size is the `HWND`'s client size in pixels as GDI sees it. In
  a window that is not high-density (D340) it equals the logical size.
- **Threading.**
  - SDL is called only on the owner thread (D230).
  - Vulkan and the driver's WSI run on any guest thread.
  - Vulkan threads read the snapshot under a lock that is never held
    across a driver call or a round trip to the owner.
  - The driver's WSI dispatches its own Wayland event queue on the thread
    that presents. That is the driver's code, not a protocol consumer of
    minwine's, so D726 item 3 is not engaged.
- **Win32 surface semantics.** These follow the Vulkan specification,
  "Win32 Platform", which is doc:
  - `currentExtent`, `minImageExtent` and `maxImageExtent` are all the
    snapshot's pixel size, and (0, 0) when the window is minimized. Wayland
    would answer `0xFFFFFFFF`.
  - A swapchain whose `imageExtent` is not that size gets
    `VK_ERROR_OUT_OF_DATE_KHR` (inferred: what Windows' drivers do for
    this invalid use).
  - `vkAcquireNextImageKHR` and `vkQueuePresentKHR` return
    `VK_ERROR_OUT_OF_DATE_KHR` once the size generation differs from the
    one the swapchain was created at (inferred, as above: the Wayland
    driver would quietly resize the window).
  - `vkGetPhysicalDeviceWin32PresentationSupportKHR` is the host's
    Wayland presentation support, on SDL's global `wl_display`
    (`SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER`). The owner
    thread fetches that display once, when the first instance is
    created.
- **The protocol inventory.** The inventory of presentation-time,
  commit-timing, FIFO, tearing-control, linux-dmabuf, linux-drm-syncobj and
  colour management is a table in the scoping note. It is filled by the
  compositor runs, as D726 item 2 asks, and not from this entry.

## 2. vulkan-1.dll

- **The DLL.**
  - `guest-dlls/vulkan-1`, at base `0x3FF8_2B00_0000`, importing ntdll
    alone.
  - It exports by name the core commands of Vulkan 1.0 to 1.3 and the
    WSI commands of `VK_KHR_surface`, `VK_KHR_swapchain`,
    `VK_KHR_display`, `VK_KHR_display_swapchain` and
    `VK_KHR_win32_surface`. That is the set the Khronos loader exports on
    Windows (inferred from its documentation; no reference list exists
    here).
  - Every other command is reached through `vkGetInstanceProcAddr` or
    `vkGetDeviceProcAddr`.
- **Generated.**
  - `cargo xtask vk-gen` reads the pinned registry (`vk.xml` 1.3.275,
    hash in the scoping note; Apache-2.0 OR MIT). It writes:
    - the command table `nt_types::vulkan`, shared by guest and host:
      name, index, the number of integer and of `float` arguments,
      return kind, dispatch kind, and the version or extension that
      brings the command in;
    - the guest thunks;
    - `exports.def`.
  - The generated files are committed; the registry is not.
  - A command's index never changes. A new registry appends.
- **The call.** `MinwineVulkan(command, block, result)` is a `Local` call
  with argc 3.
  - `block` is 16 `u64` slots in the thunk's frame, copied once. Integers
    are zero-extended from their C type by the typed thunk. A `float`'s
    bits are in a slot's low 32 bits.
  - `result` is one `u64` written back.
  - The NTSTATUS reports only failures of the envelope or of memory.
- **The host call.** `sys::vulkan` calls the host function pointer
  through a generic System V caller chosen by the command's shape: at most
  15 integer and 3 `float` arguments, integers first. No command passes a
  structure by value or returns a float (counts in the scoping note).
  There is no per-command host code.
- **The host loader.** `sys` opens `libvulkan.so.1` with `dlopen` at the
  first call. Without it:
  - `vkCreateInstance` returns `VK_ERROR_INCOMPATIBLE_DRIVER`;
  - the enumerations report nothing.

  Nothing links it, so a run that never uses Vulkan does not need it.
- **Handles and memory.**
  - The host's handles pass through unchanged, dispatchable ones too.
  - Guest pointers pass to the driver unchanged. Vulkan's types are
    fixed-width, so Windows' and Linux' x86-64 layouts agree, and the
    guest is in the host's address space (D89).
- **Dispatch.**
  - Instance commands go through a table per instance, resolved with the
    host's `vkGetInstanceProcAddr`.
  - Device commands go through a table per device, resolved with
    `vkGetDeviceProcAddr`.
  - A physical device, queue or command buffer maps to its instance or
    device. The mapping is recorded when the handle is returned and
    dropped when it is freed (a command pool's command buffers with their
    pool, a device's queues with their device).
  - The guest DLL answers `vkGetInstanceProcAddr` and
    `vkGetDeviceProcAddr` from the generated name table. It answers NULL
    where the host's answer is NULL or the command's extension is hidden.
- **Filtering.** These are minwine's rules (inferred: what a loader layer
  may do).
  - The instance and device extensions advertised are:
    - the host's;
    - limited to those in the generated table;
    - without platform surfaces and other platform-specific extensions;
    - without the external memory, semaphore and fence extensions for
      Win32 handles and for file descriptors;
    - without `VK_EXT_full_screen_exclusive`;
    - without the extensions whose structures carry function pointers
      (`VK_EXT_debug_report`, `VK_EXT_debug_utils`,
      `VK_EXT_device_memory_report`).
  - `VK_KHR_win32_surface` is advertised when the host has
    `VK_KHR_surface` and `VK_KHR_wayland_surface`.
  - `vkCreateInstance` copies its create info into host memory:
    - `VK_KHR_win32_surface` becomes `VK_KHR_wayland_surface`;
    - `pAllocator` is passed as NULL;
    - every structure with function pointers is taken out of the `pNext`
      chains.
  - Version numbers are reported at most as the registry's, 1.3.275.
- **Not built** (later slices or entries):
  - callbacks into the guest (allocation callbacks, debug messengers);
  - Win32 external handles, which DXVK uses for shared resources;
  - layers in the guest;
  - child-window surfaces;
  - exclusive fullscreen (D342: M10 owns it);
  - 32-bit guests.

## 3. Slices

1. This entry, the generator, the command table, the safe `vulkan` host
   crate (the contract's state, the Win32 surface rules, the extension
   filter, the dispatch registry), and `sys::vulkan` (the loader and the
   generic caller).
2. Syscall 159, its decode and dispatch, the guest DLL, and a headless
   case on lavapipe.
3. The surface on the owner thread, swapchains and presentation, a
   windowed case, and the protocol inventory runs.
4. DXVK, pinned by its own entry.

## Why

- **One command, one gate call.** This is the shape plan M10 describes
  ("forwards to the host Vulkan loader through the runtime's host-call
  table").
  - The gate is an in-process call, so it is the cheapest crossing
    minwine has.
  - Batching would need the guest to keep a copy of the command buffer
    state, which is a later optimisation, made only if slice 2
    measures a need.
- **The registry.** Generating from it keeps coverage equal to the
  registry, and a command's shape cannot be mistyped by hand.
- **The surface.** SDL's own window properties give the two Wayland
  pointers a host driver needs. Rebuilding SDL with `SDL_VULKAN=ON` or
  writing Wayland code of minwine's own would give nothing more.
- **Handles.** Passing them through avoids a lookup on every command.
  Nothing in a Windows program dereferences a dispatchable handle.
- **Size rule.** Windows programs (DXVK among them) rely on the Win32
  extent rule to find their window's size. Wayland's "the application
  picks" would let a swapchain resize the window.

## Amends D726

D726 item 2 said the contract would be written at M10's start with M10's
Vulkan code as its first consumer. This entry is that contract. The
inventory table lives in the scoping note until the compositor runs fill
it.

## Rules out

- Implementing Vulkan, or translating Vulkan to anything but the host's
  Vulkan.
- Wrapping dispatchable handles.
- `SDL_VULKAN=ON` for this purpose.
- A second producer on a window's `wl_surface`.
- Reading Wine's `winevulkan`.
- Hand-written per-command thunks.
