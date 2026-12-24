# Plan: OpenGL through Mesa's Zink, finished (M10)

- **Written:** 2026-12-23, at master `4f88f477` (D1083 is the newest decision,
  D1084 the next free number).
- **Status:** slices 1 (D1084), 2 (D1085), 3 (D1086), 4 (D1087), 5 (D1088),
  6 (D1089), 7 (D1091 to D1095) 8 and 9 (no decision) are done; slice 10 is a task of its own, not started. The user accepted every recommendation of section 10 on 2026-12-23.
  The other decisions are still to be recorded in `docs/decisions/` by their
  slices: every other "D-new" below is *proposed, not recorded*.
- **Already decided:** OpenGL comes from Mesa's Zink, a pinned and unmodified
  mesa-dist-win PE build in System32, over our `vulkan-1.dll`; minwine sets
  `GALLIUM_DRIVER=zink` when nobody else did (D546). We write no OpenGL or WGL
  of our own and do not patch Mesa.
- **Goal:** a Windows OpenGL program without OpenGL DLLs of its own runs under
  `minwine run`, from the installed package and as a Steam compatibility tool,
  on the host's Vulkan driver, with no setup by the user.

Labels: **[obs]** observed on this machine for this plan; **[src]** read in
source, a release or documentation; **[inf]** inferred, not checked.

"Prototype" below is a scratch copy of the tree in `target/zink-work/proto`,
with the small changes of section 3. Section 11 says how to repeat the runs.

## 1. Summary

- **It works.** With five missing exports and one Vulkan extension, both
  official DLLs run under minwine unmodified. `m10_gl_zink` passes every check
  on the RX 9070 XT, and OpenTTD 15.3 draws its map through Zink. [obs]
- **It fixes a failure of today.** OpenTTD with its own default settings picks
  OpenGL and is terminated at `opengl32.dll!wglMakeCurrent`. Our target script
  avoids that with `-v win32`. [obs]
- **Vsync is the biggest quality risk.** Mesa's Windows front end sleeps by an
  approximate rule, so at interval 1 frames take 30 ms and 0.1 ms by turns. The
  same swapchain created as FIFO gives an even 16.1 ms. [obs] Solved in slice 6
  (D1089) without touching Mesa, in another way than this plan proposed.
- **Plain `minwine run` cannot reach the goal today, for any graphics API.**
  Without `--system32` it puts six DLLs in the prefix; `gdi32`, `vulkan-1`,
  DXVK and the rest are missing. [obs] Slice 1 changes that.
- **Move the pin to 26.3.2.** 26.1.1 returns swapped red and blue from
  `glReadPixels` in one case, and is half as fast in a draw-heavy loop. [obs]
- **Not covered by slices 1 to 9:** OpenGL in a child window,
  GDI drawing in a window after OpenGL used it, `glu32.dll`.

## 2. Findings: the DLLs

### 2.1 Identity

| File | Bytes | SHA-256 |
|---|---|---|
| `mesa3d-26.1.1-release-msvc.7z` (D546) | 68,984,333 | `d5e90e9ae4d620313b61fbbf8e9a55761454e38b6501c39be6d93449c88780e1` |
| `mesa3d-26.3.2-release-msvc.7z` (2026-12-18, newest) | 66,302,820 | `c84f03ab5732298821e9d72c9d459f5301a1f1a98ce9a195f0e5fabfc8056d08` |
| 26.3.2 `x64/opengl32.dll` | 139,264 | `3dee2306041540295002b30bb483ef6f48e34560426ce4d0eb56775e7c81fb87` |
| 26.3.2 `x64/libgallium_wgl.dll` | 61,729,280 | `147042aa7180b59697a026632c6e69f0a041a74d041a68332d281f787435f4cf` |

The 26.3.2 archive's hash equals the digest GitHub publishes. Neither archive
holds a licence file. [obs]

### 2.2 Imports

- Static imports missing from our System32, the same five in both versions
  [obs]: `user32!SetWindowsHookExA`, `gdi32!DescribePixelFormat`,
  `gdi32!GetPixelFormat`, `gdi32!GetGlyphOutlineA`, `kernel32!HeapWalk`.
- Loaded by name at run time: `vulkan-1.dll` by Zink. The D3D12 driver, which
  we do not select, names `d3d12`, `D3D12Core`, `dxgi`, `dxcompiler`, `DXIL`.
  `Dbghelp` is for stack traces. [src: strings in the DLL]
- `opengl32.dll` exports 379 names: GL 1.1, `wgl*`, `Drv*`. Everything newer
  comes from `wglGetProcAddress`, as on Windows. [obs]
- **`glu32.dll` is in neither Mesa's archive nor our System32.** Windows ships
  it, and old OpenGL programs import it. [obs: absent; src: Windows]

### 2.3 Start-up

| | Median of 21, two runs |
|---|---|
| program that does not import `opengl32` | 3.3 ms |
| importing today's placeholder | 3.3 ms |
| importing Mesa 26.1.1 | 15.3 ms |
| importing Mesa 26.3.2 | 15.8 ms |

- **+12 ms at start for every program that imports `opengl32`,** used or not.
  [obs]
- First use: choosing and setting a pixel format 18 to 24 ms (the driver
  starts), a context 1 to 2 ms, the first swap 2 to 5 ms (36 ms on lavapipe).
  [obs]
- While Mesa's hook is installed on a thread, a same-thread `SendMessage` goes
  from 126 to 600 ns; creating and joining a thread from 36 to 56 µs. [obs]

## 3. Findings: Vulkan and bring-up

How far it gets, in order [obs]:

1. **Today:** `libgallium_wgl.dll`'s `DllMain` calls `SetWindowsHookExA`, which
   is missing. The process ends, exit code 2.
2. **With the five exports:** `wglCreateContext` faults with 0xC0000005. Zink
   calls `vkSetDebugUtilsObjectNameEXT` without looking whether the extension
   is there, in 26.1.1 and 26.3.2 alike [src: `zink_batch.c`]. D754 hides
   `VK_EXT_debug_utils`. On Windows and Linux the Khronos loader itself
   implements that extension, so it is always there. [src]
3. **With the extension visible:** every check of `m10_gl_zink` passes, exit 0,
   OpenGL 4.6 in the compatibility and core profiles.

**Requirements.** RADV and lavapipe (both Vulkan 1.4.363 here) have everything
Zink requires. Missing optional ones: on RADV blend_operation_advanced,
multisampled_render_to_single_sampled, pageable_device_local_memory and
rasterization_order_attachment_access; on lavapipe depth_clamp_zero_one,
pci_bus_info, pipeline_executable_properties and a few more. What D754 filters
besides debug_utils (the file-descriptor extensions) does no harm. NVIDIA was
not tested: this machine has none. [obs, src]

**Which GPU.** On Windows builds Zink passes no LUID and takes the *first*
Vulkan device. [src] On this machine the integrated GPU came first in a
headless session, and the RX 9070 XT, the display card, on the desktop. [obs]
Windows' loader is believed to order devices as DXGI orders adapters, the
display card first. [inf]

**Present mode.** Mesa always asks for `IMMEDIATE`: "not hooked up yet"
[src: `zink_kopper_set_present_mode_for_interval`]. On a compositor without the
tearing-control protocol the host driver does not offer that mode, so the
swapchain is created with an unsupported one. [src; not reproduced: the
sway used here has the protocol]

## 4. Findings: windows, contexts and behaviour

`gl_lab.exe` (section 11), RADV and lavapipe, 26.1.1 and mostly 26.3.2. [obs]

| Case | Result |
|---|---|
| hidden dummy window, ARB pixel format, core 4.6 context on the real window | works |
| second context on one window; one context on two windows; one of them destroyed | works |
| `wglShareLists` across threads; rendering in a thread while the window thread resizes | works, 300 of 300 swaps |
| resize, minimize, restore, borderless, emulated mode change (`ChangeDisplaySettingsW`) | works |
| window destroyed with its context current | no crash; `SwapBuffers` still says TRUE; the context can move to a new window |
| `ChangeDisplaySettingsA`/`ExA` | **not in our user32**: the program is terminated |
| `glReadPixels` after a mode change | **26.1.1 swaps red and blue; 26.3.2 is right**. The picture on screen is right in both |
| OpenGL in a child window | **nothing on screen**, `SwapBuffers` FALSE, readback works. D754 refuses child surfaces. Wine shows it, and Windows supports it |
| GDI drawing after or beside OpenGL in one window | **the screen keeps the last OpenGL picture** until the window is destroyed: Mesa keeps its surface for the window's life, and D1031's presenter waits while Vulkan holds the window |
| `SetPixelFormat` twice with the same format | Mesa FALSE, Wine TRUE. Windows: believed TRUE [inf] |
| clear with alpha 0 | shown opaque |

One run out of four, under load, read the old size 60 ms after
`SetWindowPos`. Three runs alone were right. Slice 7's resize case must
therefore wait for the size, not for a time.

### 4.1 Swap interval

180 frames, in milliseconds. The headless compositor's real period is 16.0 at
"60 Hz" and 6.0 at "144 Hz". [obs]

| Interval 1 | frame times | mean |
|---|---|---|
| Mesa as it is, 60 Hz | 30.1, 0.1, 30.1, 0.1 … | 15.1 |
| Mesa as it is, 144 Hz | 15.1, 0.1, 15.1, 0.1 … | 7.6 |
| Mesa as it is, refresh unknown | 59, 1, 59, 1 … | 30 |
| **swapchain made FIFO by the prototype, 60 Hz** | 16.1, 16.1, 15.1, 17.1 … | **16.08** |
| **the same, lavapipe** | 15.1 to 16.9 | **16.01** |
| the same, 144 Hz (corrected below) | 6.0, 6.0, 5.0, 7.0 … | 6.03 |
| calls evenly spaced by the program, IMMEDIATE | 15.7 to 17.7 | 16.67 |
| Wine | | 16.04 |

- **Corrected in slice 6:** the even 6.03 ms at 144 Hz was an effect of the
  order in which the prototype started. FIFO alone gives 15.1 and 0.04 by turns
  there, at 240 Hz, and with the refresh unknown (D1089, form A). [obs]
- Interval 1 is the default, so every program that says nothing gets this.
- The cause is a sleep of 1.75 refresh periods "empirical" in Mesa. [src:
  `stw_framebuffer.c`] It is harmless once frames are evenly spaced, which is
  what FIFO does, but only up to 60 Hz: above, the sleep is longer than a
  period.
- `MAILBOX` does not help (30.1, 0.1 again).
- FIFO also applies to interval 0, so the mode must follow the interval.
- Interval 2 stays uneven (59, 0.1) even with FIFO. It is rare; left out.
- `wglSwapIntervalEXT(-1)` returns FALSE with error 13. `WGL_SWAP_INTERVAL=0`
  does not turn the sleep off: it pins the interval to 1.
- With IMMEDIATE the driver also asks the compositor for tearing
  (`wp_tearing_control_v1`), although the program asked for vsync.

### 4.2 Environment and files

- **`GALLIUM_DRIVER` unset is worse than an error:** Mesa takes its D3D12 driver
  over our vkd3d-proton, reports success, and draws nothing (GL error 0x502,
  `SwapBuffers` FALSE). So the default must reach every way minwine starts a
  process. [obs]
- **No files are written.** The shader disk cache is not compiled into either
  Windows build, so nothing needs D814's redirection. The host driver's own
  cache works as for DXVK. [src]
- Read, not set by us: `LIBGL_ALWAYS_SOFTWARE`, `MESA_GL_VERSION_OVERRIDE`,
  `MESA_EXTENSION_OVERRIDE`, `MESA_LOG*`, `ZINK_DEBUG`, `ZINK_DESCRIPTORS`,
  `WGL_*`, `GALLIUM_HUD`, `drirc` files under `HOME`. [src]
- Under Steam only `DXVK_*` and `VKD3D_*` reach the game (D1081,
  `GRAPHICS_VARS` in `crates/cli/src/compat.rs:61`), so
  `GALLIUM_DRIVER=llvmpipe %command%` has no effect today. [src]

### 4.3 Without a usable Vulkan driver

| Setting | What the program sees [obs] |
|---|---|
| `zink`, no Vulkan driver | `ChoosePixelFormat` 0, `SetPixelFormat` FALSE, `wglCreateContext` NULL, last error left at 203; Mesa prints "vkCreateInstance failed" |
| `zink`, only a CPU driver (lavapipe) | the same; "failed to choose pdev" unless `LIBGL_ALWAYS_SOFTWARE=1` |
| `llvmpipe` | works: OpenGL 4.6 on the CPU, shown through GDI |

Windows without an OpenGL driver never fails there: it gives Microsoft's
software renderer, OpenGL 1.1. [src: Microsoft's documentation; inf: not
observed]

### 4.4 Side effects on programs that work today

- **OpenTTD** (selected target): changes from terminated to OpenGL by default.
  After a crash in its driver it falls back to GDI by itself on the next start,
  with a message. The target script's `-v win32` still only pays the 12 ms.
  [obs]
- **Hogwarts Legacy, Clair Obscur:** import six `wgl*` functions and use Direct3D.
  +12 ms, and those imports become real functions. **The Witcher 3:** the same
  through its `glew32.dll`. None was started for this plan. [obs: imports; inf:
  effect]
- **A game with its own `opengl32.dll`** beside the exe gets its own, as today,
  and gdi32's calls go to that one. [obs] `GALLIUM_DRIVER=zink` also reaches a
  Mesa a game ships itself. D546 accepts that; the user can override it.
- **Two conformance cases use the placeholder.** `t46_dlls` imports
  `glGetError` from `opengl32` as its example of an absent DLL (lines 105 to
  114) and fails once the DLL is real. `m11_clair_user32` tests gdi32's
  pixel-format calls against it. Slice 5 changes both.

### 4.5 Speed and size

- Immediate-mode loop, 2,000 triangles a frame, RX 9070 XT: 26.1.1 2,515
  frames/s, 26.3.2 5,111. [obs] The Wine number taken at the time ran on the
  other GPU, so no comparison with Wine is claimed.
- The package grows by about 16 MB, from 18.7 to 34.5 (`xz -9`). [obs]
- The pinned CMake (D225) unpacks the archive: `cmake -E tar xf` took 1.9 s and
  gave the same bytes as `bsdtar`. **No new host tool is needed.** [obs]

## 5. Design

### 5.1 Vsync follows the swap interval

**Superseded by D1089** (slice 6, 2026-12-23), which has the numbers. The design
below was measured first and is even at 60 Hz only; FIFO also freezes a window
that is not shown where the compositor has no `wp_fifo_v1`. What is built:
gdi32 reads the interval, at 1 the runtime waits for the compositor's frame
callback before the swap, and Mesa's own wait is off meanwhile. The rest of
this section is the plan as it was.

**Rule:** when the program's swap interval on a window is 1 or more, a Vulkan
swapchain on that window asked for as `IMMEDIATE` is created as `FIFO`. At
interval 0, or when no interval is known, the program's own mode stands.

It is general: `wglSwapIntervalEXT` is defined as waiting for vertical refresh,
for any WGL over Vulkan. A window whose program never calls gdi32's
`SwapBuffers` has no interval, so DXVK and vkd3d-proton are not touched.

1. `guest-dlls/gdi32/src/pixel_format.rs`, `SwapBuffers`: before the call, read
   `wglGetSwapIntervalEXT` (found once per module through
   `wglGetProcAddress`; absent: nothing to do). When it differs from the last
   value told for that window, tell the runtime. Mesa's value is one per
   process. [src]
2. A window property in `crates/runtime/src/wsi.rs` (`State`), reached through
   one new appended call or operation. Use the way gdi32 already reaches the
   runtime; record it in `docs/abi.md`. Destroyed with the window.
3. `crates/vulkan/src/engine.rs`: `WindowSystem::snapshot` carries the interval.
   `create_swapchains` (line 1186) puts the effective mode **in a host copy of
   the create info, never in guest memory**. Zink compares its own copy with
   the mode it wants: the first prototype wrote it back and made Zink rebuild
   the swapchain on every frame (2,408 buffers for 600 frames). [obs]
   `create_swapchains` forwards the guest's block today, so the copy is new
   code; its `pNext` chain must stay intact.
4. `Swapchain` remembers its effective mode. If the interval changes so that
   the mode would differ, the next acquire or present answers
   `VK_ERROR_OUT_OF_DATE_KHR`, as after a resize (D754). Zink then makes a new
   one. [src: `kopper_acquire`]

**Not yet shown:** step 4, and step 1's first change after the first frame. The
prototype forced the mode for the whole run. Slice 6 starts by checking both.

Limits: a program that calls `opengl32!wglSwapBuffers` directly keeps Mesa's
behaviour. Interval 2 and up stay uneven.

Alternatives, if this is not wanted:

| Option | For | Against |
|---|---|---|
| gdi32 spaces the calls with a timer | smaller: one function; measured even | not tied to the real refresh, so now and then a frame repeats; tearing stays possible |
| leave it | no work | every vsynced OpenGL game stutters |
| fix it in Mesa upstream | the right place; removes our rule | not in our hands, later. Worth reporting in any case (the user reports upstream) |

### 5.2 `vulkan-1.dll`: three general rules

Done in slice 3 as D1086, which has the facts as read and measured.

- **`VK_EXT_debug_utils` is always offered,** as by the Khronos loader. Files:
  `HIDDEN`, `instance_extensions`, `route` in `crates/vulkan/src/extensions.rs`;
  `intercepts()`, `create_instance`, `copy_chain` in `engine.rs`.
  - Names, tags and labels go to the host when it has the extension, else they
    succeed without effect.
  - `vkCreateDebugUtilsMessengerEXT` returns a handle of our own that never
    fires. A host driver calling a guest function pointer is what D754 hid the
    extension for, and that stays ruled out.
  - `VkDebugUtilsMessengerCreateInfoEXT` stays out of the instance's chain.
  - `VK_EXT_debug_report` and `VK_EXT_debug_marker` stay hidden.
  - **Effect on others:** DXVK and vkd3d-proton use it only when asked
    (`DXVK_DEBUG`, `VKD3D_CONFIG`) [src]. The label commands are device commands, so with D827 they are direct calls.
- **`IMMEDIATE` is always offered on a Win32 surface.** When the host lacks it,
  the swapchain uses `MAILBOX`, else `FIFO`. Same place as 5.1 step 3, plus the
  present-mode query and every other structure that names a mode (D1086).
  Windows drivers all offer it. [inf]
- **The display card comes first** in `vkEnumeratePhysicalDevices` and the
  device groups; the others keep the host's order. The card is known from D825
  (`adapter_luid`, `fill_luid`). `VK_INCOMPLETE` with a short array must return
  the reordered list's start. DXVK sorts devices itself, and vkd3d-proton gets
  its adapter by LUID. [src] DXVK sorts by type only, so the order still counts
  between two cards of one type.

### 5.3 Missing exports

| Export | Where | Note |
|---|---|---|
| `SetWindowsHookExA` | `guest-dlls/user32/src/hooks.rs:257` | as W, with the A flag kept so the hook procedure gets ANSI text where the message has text |
| `DescribePixelFormat`, `GetPixelFormat` | `guest-dlls/gdi32/src/pixel_format.rs` | through `wgl()` as D546 lists; used by nothing else today (impact: only `ChoosePixelFormat`, `SetPixelFormat`, `SwapBuffers` call `wgl`) |
| `GetGlyphOutlineA` | `guest-dlls/gdi32/src/font.rs:121` | code page conversion of the character, then W |
| `HeapWalk` | `guest-dlls/kernelbase/src/memory.rs`, forwarder in kernel32 | a real walk over ntdll's heap. no run here needed it: a stub was enough [obs] |
| `ChangeDisplaySettingsA`, `ExA` | `guest-dlls/user32/src/geometry.rs:323` | old full-screen OpenGL games use the A form [inf] |

### 5.4 The default for `GALLIUM_DRIVER`

- `loader_environment` (`crates/cli/src/main.rs:592`) gains
  `GALLIUM_DRIVER=zink`. `configure` appends `--env` after it, and the later
  value wins. A program that sets it itself wins too, because Mesa reads it at
  the first pixel-format query. Children inherit the environment block.
- `steam-compat` starts `minwine run`, so it gets the same default.
  `GRAPHICS_VARS` gains `GALLIUM_`, `MESA_`, `LIBGL_`, `ZINK_` and `WGL_` so a
  launch option works.
- **Fallback (question 4):** the default is `llvmpipe` instead of
  `zink` when the host clearly has no hardware Vulkan: no `/dev/dri/renderD*`
  node, or no Vulkan driver manifest besides lavapipe's (`VK_DRIVER_FILES`
  respected). It is a look at files, in `crates/platform`, called from
  `loader_environment`, with one log line when it applies. No Vulkan instance
  is made, so programs without OpenGL pay next to nothing. A host it misjudges
  gets the failure of section 4.3, as with option (a). Tests on lavapipe must
  set `GALLIUM_DRIVER=zink` and `LIBGL_ALWAYS_SOFTWARE=1` themselves.

### 5.5 System32 for plain `minwine run`

When neither `--system32` nor an environment override is given and
`default_system32()` holds a guest set, that folder becomes the overlay, as
`steam-compat` already does (D812).

- **Changes:** `configure` in `crates/cli/src/main.rs:385` only. `prefix.install`
  stays for a binary without a guest folder beside it. The runtime, the VFS and
  child processes already support it.
- **Effect on others:** a prefix's own copies of the six DLLs stop being used
  while the overlay has them (D859: the overlay wins for its names), so an old
  prefix always runs the current build. The "differ from the build and are
  kept" notice goes. Writes to System32 still land in the prefix (D928).
- **What it replaces:** D97's rule that an ordinary run uses the prefix's DLLs.
  Copying all DLLs into every prefix was the other option: about 100 MB each
  with Mesa, and stale after an update.

### 5.6 Delivery

- **Pin:** `[mesa]` in `xtask/deps.toml`, with `dll_dir`, `dlls`, `licenses` and
  `archive`, as `[dxvk]`; `Mesa` in `xtask/src/deps.rs` and in `archives()`,
  `check()` and `m9::fetched`.
- **Unpack:** `m9::fetch` (`xtask/src/m9.rs:304`, 11 callers) gets a `.7z` branch
  that runs the pinned CMake's `-E tar`, fetching CMake first. It extracts only
  the pinned names: the archive unpacks to several hundred MB otherwise.
- **Stage:** `xtask/src/mesa.rs`, command `mesa-stage`, after `nvapi.rs`. It
  checks both DLL hashes and the licence hashes before copying anything.
- **The placeholder gives way:** `opengl32.dll` leaves `docs/absent-dlls.txt`,
  else every `guest-dlls` run overwrites Mesa's file. Without `mesa-stage` a
  program importing it then no longer loads, as with DXVK's DLLs.
  `compattool::staged()` gains the new component, so an install without it is
  refused with the command to run.
- **Licences** in `docs/third-party/mesa/`: Mesa's `docs/license.rst` and
  `licenses/MIT` (and the others its files name), LLVM's licence with its
  exception, mesa-dist-win's MIT text, `SOURCE.txt`. The slice must list what
  the 26.3.2 DLL links besides Mesa and LLVM (zlib is in it [obs: strings]).
- **Package and tool:** `package.rs` `run`, `third_party`, `build_record`,
  `check`; `compattool.rs` `staged` and its messages. `package-check` runs only
  `hello.exe` today; add `m10_vulkan_headless` with plain `minwine run`.
- **CI:** `.github/workflows/ci.yml` stages Mesa beside DXVK (line 112). Its
  runner already has `mesa-vulkan-drivers` and `libvulkan1`. The native
  workflow's `MESA_URL` and `MESA_SHA256` move with the pin.

## 6. Slices

Each slice is committed on master when its checks pass; `cargo xtask ci
--release --without-math-reference` runs once, after the last. Every slice
follows CLAUDE.md's codegraph rule, with `codegraph_impact` before each edit.

### Slice 1. Plain `minwine run` uses the whole DLL set

- **Work:** section 5.5.
- **Tests:** a CLI test for the three cases (no folder, default folder,
  `--system32`); by hand `m10_vulkan_headless`, a D3D11 case and `hello.exe`
  without `--system32`, on a fresh prefix and on one made by the current build;
  a program that starts a child.
- **Done when:** all of those pass without `--system32`, from the checkout and
  from an unpacked package.
- **Decision:** D-new, amends D97.

### Slice 2. The missing exports

- **Files:** section 5.3, each DLL's `exports.def`, `api/status.txt`.
- **Tests:** `gl_exports.c`, new: the hook with ANSI text, `GetGlyphOutlineA`
  against W, a heap walk that finds a known block, `ChangeDisplaySettingsA`
  against W. Golden from `cargo xtask oracle` where Wine agrees with Windows'
  documentation. Unit tests for the heap walk's logic in `crates/rtl`.
- **Done when:** `api-status --corpus` over Mesa's two DLLs lists nothing
  missing.

### Slice 3. `vulkan-1.dll`'s three rules

- **Work:** section 5.2. Do not include 5.1.
- **Tests:** unit tests in `crates/vulkan/src/engine/tests.rs` for each rule:
  extension present without the host having it; messenger created, destroyed and
  never called; short arrays; no `IMMEDIATE` on the host; two cards. Extend
  `m10_vulkan_headless` with naming an object and a messenger.
- **No regression:** all `m10_d3d*`, `m10_vkd3d*`, `m10_vulkan*`, `m11_vulkan*`
  and `m11_nvapi_d3d` cases; one DXVK and one vkd3d-proton game with the user's
  yes.
- **Done when:** `m10_gl_zink` passes with both DLLs beside the exe, on RADV
  and lavapipe.
- **Decision:** D1086, amends D754 and D830.
- **Result:** done. The two games, The Witcher 3 and God of War (2018), ran with
  correct pictures on 2026-12-23. The one function slice 6 extends is
  `vulkan::win32::effective_present_mode`.

### Slice 4. Pin, staging, default driver

- **Work:** sections 5.4 and 5.6 except package and CI. `opengl32.dll` leaves
  `docs/absent-dlls.txt`. `t46_dlls` takes another absent DLL as its static
  import (`wldap32`, with `normaliz` as the loaded one); `m11_clair_user32`
  keeps passing with real pixel formats.
- **Bookkeeping:** the `absent-opengl32` rule and the ledger
  (`docs/m9-scope-rules.tsv:129`, `docs/m9-ledger.awk`),
  `docs/m9-release-exceptions.md:116`, `api/scope.txt:80` and `:886`,
  `api/status.txt`, `docs/dependencies.md`.
- **Tests:** the `.7z` branch in `fetch`'s test; the default, `--env` and a Steam
  launch option in the CLI's tests; `m10_gl_zink` changed so it no longer needs
  the DLLs beside it or sets the driver itself under minwine, and still runs
  natively.
- **Done when:** `m10_gl_zink` passes on a fresh prefix from System32, with
  nothing set, and `GALLIUM_DRIVER=llvmpipe` still wins from `--env`, from a
  Steam launch and from the program.
- **Decision:** D1087, amends D546 (pin, driver default, fallback) and D735.
  It says what the slice did otherwise than this plan.

### Slice 5. Package, compatibility tool, CI

- **Work:** the rest of section 5.6.
- **Tests:** `package-check` with a Vulkan and an OpenGL program;
  `compat-tool install` refuses a tree without Mesa; the licence list.
- **Done when:** an unpacked package runs `m10_gl_zink` with plain
  `minwine run`; CI runs it on lavapipe (`LIBGL_ALWAYS_SOFTWARE=1`) under a
  headless compositor with `GALLIUM_DRIVER=zink` set, or, if CI has none, the
  case is listed as local only.
- **Decision:** D1088, amends D812 and D823.
- **Done** 2026-12-23. The package grew by 16.7 MB, from 19.0 to 35.7. CI's part
  is written; its OpenGL step ran on the development host, not on GitHub.

### Slice 6. Vsync

- **Work:** section 5.1. First extend the prototype to check a change of
  interval during a run; stop and ask if Zink does not rebuild cleanly.
- **Tests:** engine unit tests (mode, change, chain kept, guest memory
  untouched); a case `m10_gl_swap_interval` that measures 120 frames at interval
  1 and 0. It prints yes or no: at interval 1 no frame shorter than half the
  period and the mean within 10%; at 0 faster than the refresh.
- **No regression:** the D3D window cases, and DXVK frame times before and
  after.
- **Done when:** 60 and 144 Hz are even on RADV and lavapipe.
- **Decision:** D1089, amends D754 and D1086.
- **Done** 2026-12-23, by D1089's design instead of section 5.1's. Even at 60,
  144 and 240 Hz and with the refresh unknown, on RADV and lavapipe. A
  window hidden or shown while its frame is presented no longer loses the display
  connection (D1089, last section). Direct3D's `Present(1)` no longer freezes
  while its window is hidden: a slice of its own, D1090.

### Slice 7. Windows, contexts, failure

- **Work:** conformance cases from section 4, by turning `gl_lab.c`'s modes into
  self-checking programs, profiles `nested-wayland physical-desktop`:
  `m10_gl_contexts` (dummy window, second context, sharing, threads, destroy),
  `m10_gl_window` (resize, full screen, mode change, readback colours),
  `m10_gl_no_driver` (`VK_DRIVER_FILES` pointing nowhere).
- **Native run (up to three, agreed 2026-12-23):** the same programs on Windows with Mesa beside
  the exe, and once without it for the no-driver answer and `SetPixelFormat`
  twice. If Windows returns TRUE for the second call, gdi32 answers that itself:
  a general rule.
- **Done when:** the cases pass on RADV and lavapipe, and native output is filed
  under `docs/m10-evidence/`.
- **Done 2026-12-23,** with native run 51442191743 (`docs/m10-evidence/opengl/`): the
  second SetPixelFormat and bad DCs (D1092), the pace of windows that are not drawn
  (D1091), hooks and HeapWalk (D1093). The three cases pass on Windows too.
- **Second native run, 51456555842:** a global hook with the exe as its module is
  refused (D1094), and Windows keeps a pixel format only while `opengl32.dll` is loaded
  (D1095). The programs are corrected.
- **Third and last native run, 51538894530:** the corrected `m10_exports_probe`,
  `m10_gl_exports` and `m10_gl_pixel_formats`. D1094 and D1095 hold; a global hook's
  module must be loaded (D1097).

### Slice 8. Speed

- **Work:** a workload `gl-draws` (many small draws and state changes) and one
  with frames of real size, in `tests/bench/manifest.txt`.
- **Compare:** `cargo xtask bench --engines minwine,wine,proton`, same GPU for
  all. Wine has two ways: its own OpenGL on the host's radeonsi, and Zink. Say
  which was used. Zink may well be slower than radeonsi; that is the price of
  D546 and is to be reported, not hidden.
- **Done when:** the numbers are in `docs/m10-evidence/`. No target is set
  before the first run.
- **Done 2026-12-24:** `docs/m10-evidence/opengl/speed.md`. `gl-draws` takes 1.68
  times as long as Wine on radeonsi; `gl-frame` takes the same time. With the same
  Zink, Wine and minwine are equal.
- **Left:** Proton. The pinned GE-Proton was not on the machine (`cargo xtask
  bench-engines` downloads it).

### Slice 9. Real programs and documents

- **OpenTTD** with its default driver and with `-v win32-opengl`: a second
  target script beside the `-v win32` one. It already ran in the prototype.
- **Unvanquished** (D545) as a last look only: its other needs are another task.
- **Documents:** `docs/status.md` (lines 856, 1867, 1877, 1962),
  `docs/plan.md` M10, `docs/abi.md`, the row in `api/STATUS.md`.
- **Done when:** OpenTTD's OpenGL run meets the target's end state.
- **Done 2026-12-24:** `tests/targets/openttd/opengl.txt`, on RADV: with the default
  driver and with `-v win32-opengl` the game loads the save, plays a month, saves and
  ends with 0. The log is that of the GDI script, byte for byte, and the map is right in
  the captures. The host's Vulkan loader shows a device in both runs; the GDI driver
  makes none.
- **Not done:** Unvanquished was not started.
- **Found:** `m10_gl_contexts` crashes in Mesa now and then (2 of 58 runs, each on a
  compositor just started). The window's size changes between Zink's look at it and its
  `vkCreateSwapchainKHR`, which minwine answers with `VK_ERROR_OUT_OF_DATE_KHR` (D754,
  inferred there); Zink then uses the swapchain it has just dropped. Fixed the same day
  (D1096): 7 of 359 runs before, 0 of 358 after.
- **Found in Mesa:** `GALLIUM_HUD` does not work on Windows. `os_get_option` returns one
  buffer per thread, so reading `GALLIUM_HUD_PERIOD` overwrites it (source: 26.1.1).

### Slice 10, a task of its own after slice 9. A surface for child windows

- **Work:** Vulkan presents to a `wl_subsurface` placed at the window's client
  area instead of the top-level's own surface. That gives child windows, and
  GDI and OpenGL in one window (section 4's two gaps).
- **Why separate:** it changes what DXVK and vkd3d-proton present to. Direct
  scanout, HDR and D949/D1031's handover all need checking again. It would be
  tried for child windows first, leaving top-levels as they are.
- **Decision:** D-new, amends D754 and D1031.

**Order:** 1, 2 and 3 are independent. 4 needs 2 and 3; 5 needs 1 and 4; 6 and 7
need 4; 8 comes after 6; 9 is last.

## 7. Risks

| Risk | Likelihood | What we do |
|---|---|---|
| **Vsync.** Done in slice 6 (D1089). A driver that commits outside `vkQueuePresentKHR` could still lose the display connection when a window is hidden | low; NVIDIA's was not looked at | D1089, last section |
| Slice 3 changes what DXVK and vkd3d-proton see | low | rules follow the Khronos loader; all D3D cases and one game of each |
| Slice 1 changes which DLLs existing prefixes run | medium | tests on an old prefix; the overlay is what Steam launches use already |
| NVIDIA and Intel are untested | medium | ask testers for `m10_gl_zink`'s output; say in `docs/status.md` what was tested |
| mesa-dist-win stops or changes its build | low | pinned by hash; the MinGW build is D546's alternative |
| Editors, launchers and tools draw OpenGL in child windows | certain for those programs | documented in slice 9; slice 10 later |

## 8. Left out

- OpenGL in child windows and GDI after OpenGL in one window: slice 10, a task of
  its own.
- `glu32.dll`, until a program needs it (question 6).
- `wglUseFontOutlines`, layer planes, swap intervals of 2 and up, adaptive
  vsync: Mesa does not implement them on Windows, or not well. [src, obs]
- OpenGL ES (`libEGL.dll`, `libGLESv2.dll`), OpenCL and the video encoders in
  the archive.
- 32-bit DLLs (plan §1).
- Unvanquished working fully (D545).
- A shader cache of Mesa's own: not in the Windows build.

## 9. Decisions to record (all proposed, none recorded)

| Slice | Decision | Amends |
|---|---|---|
| 1 | the DLL set beside minwine is the overlay of an ordinary run | D97 |
| 2 | a hook procedure sees text in the character set of the function that installed it | D442 |
| 3 | recorded as D1086: debug_utils always offered, `IMMEDIATE` always offered, display card first | D754, D830 |
| 4 | recorded as D1087: Mesa 26.3.2, staged by `mesa-stage`, unpacked by the pinned CMake; the driver default and the fallback; `opengl32` no longer absent | D546, D735 |
| 5 | recorded as D1088: Mesa in the package and the compatibility tool; what `package-check` runs and skips | D812, D823 |
| 6 | recorded as D1089: SwapBuffers at interval 1 waits for the compositor's frame callback | D754, D1086 |
| 7 | recorded as D1091: windows that are not drawn go at the pace of their display | D1089, D1090 |
| 7 | recorded as D1092: gdi32 answers for bad DCs and a second pixel format | D905, D1087 |
| 7 | recorded as D1093: what hooks and HeapWalk show, after a native run | D442, D1085 |
| 7 | recorded as D1094: a global hook needs the module of a DLL | D442, D1093 |
| 7 | recorded as D1095: a window keeps its pixel format without opengl32.dll loaded | D1092 |
| 10 | child windows present through a subsurface | D754, D1031 |

## 10. Questions, answered

The user accepted all the recommendations on 2026-12-23. A slice's decision
entry says so, with that date. In short:

| | Answer |
|---|---|
| 1 | plain `minwine run` uses the DLL folder beside it as System32 |
| 2 | the pin moves to Mesa 26.3.2 |
| 3 | the package grows by about 16 MB |
| 4 | without hardware Vulkan, `llvmpipe`, with a log line |
| 5 | the present mode follows the swap interval; the gdi32 timer only if that fails. Both replaced by D1089 |
| 6 | `glu32.dll` later, when a program needs it |
| 7 | OpenGL in child windows as its own task after slice 9 |
| 8 | up to three native runs of `m9-inherit-windows.yml` for slice 7, with the push they need |

Still open: whether the user reports the missing vsync on Windows to Mesa.
Nothing in the slices waits for it. The options as they were put:

1. **May plain `minwine run` use the DLL folder beside it as System32?**
   (a) Yes, whenever `--system32` is not given. (b) Copy all DLLs into each
   prefix. (c) Leave it; OpenGL then works only with `--system32` and from
   Steam. *Recommended: (a).* The goal cannot be met with (c).
2. **Move the pin from Mesa 26.1.1 to 26.3.2?** (a) Yes. (b) Stay.
   *Recommended: (a):* right colours in `glReadPixels`, twice the speed in the
   draw loop, same imports. The native check of D546 ran on 26.1.1, so slice 7's
   native run repeats it.
3. **Is about 16 MB more in the package acceptable?** (a) Yes. (b) Leave Mesa
   out and download it separately. *Recommended: (a).* With (b) the user has a
   setup step.
4. **What should a program get when the host has no hardware Vulkan driver?**
   (a) The failure, with a clear line in minwine's log. (b) Mesa's CPU renderer
   `llvmpipe`, with a log line. *Recommended: (b),* because Windows also gives a
   software renderer there, and it was seen working. It needs a cheap check at
   launch.
5. **Vsync:** (a) the present mode follows the swap interval (section 5.1).
   (b) A timer in gdi32. (c) Leave Mesa's behaviour. *Recommended: (a),* with
   (b) if its open step fails. Separately: do you want to report the missing
   vsync on Windows to Mesa?
6. **`glu32.dll`:** (a) Later, when a program needs it. (b) Now, from the
   freely licensed SGI/Mesa GLU source: a new dependency and a build step.
   *Recommended: (a).*
7. **OpenGL in child windows (slice 10):** (a) After slice 9, as its own task.
   (b) As part of this work. (c) Not planned. *Recommended: (a).* No selected
   target needs it; editors and tools do.
8. **Native Windows runs for slice 7:** up to three runs of
   `m9-inherit-windows.yml`, after a push? *Recommended: yes.* They settle
   `SetPixelFormat` called twice, the no-driver answer and the new pin.

## 11. Repeating the experiments

Everything is in `target/zink-work/` (4.5 GB, git-ignored; it can be deleted
once the plan is carried out, and `cargo clean` deletes it too).

- `proto/`: the tree at `4f88f477` with the five exports, debug_utils unhidden,
  and `ZK_MODE=<VkPresentModeKHR>` forcing the present mode. Its `HeapWalk`,
  `GetGlyphOutlineA` and `SetWindowsHookExA` are shortcuts: write the real ones,
  do not copy these.
- `sys32p`, `sys32z`, `sys32n`: System32 with the placeholder, Mesa 26.1.1 and
  26.3.2. `z.sh`, `lab.sh`, `labn.sh` run a program on them, silent, on a private
  headless sway (`sway.conf`, `XDG_RUNTIME_DIR=/run/user/1000/minwine-zink`;
  it was stopped, so make the folder and start sway again first).
- `lab/gl_lab.c`: one mode per case of section 4. `startup.sh`: section 2.3.
- `logs/`, `shots/`: every run's output and screenshots.
- `mesa-src/` (26.1.1) and `src2632/` (part of 26.3.2): the source read.
- `ottd/`: OpenTTD 15.3 with OpenGFX 8.0, hashes as in
  `tests/targets/manifest.txt`.

Native evidence that already exists: `docs/m9-evidence/gl-zink-r3-windows`
(26.1.1 on lavapipe, every check passed).

Codegraph tools used for this plan: `codegraph_explore` (gdi32's pixel formats,
hooks and message sending, xtask's staging and guest build, the Vulkan
extensions, engine and surfaces, the CLI, prefix and overlay, display settings,
the two cases that use the placeholder), `codegraph_node` (`main.rs`,
`extensions.rs`, `GetGlyphOutlineW`), `codegraph_impact` (`wgl`). One file was
read outside the rule: `tests/guest-progs/m10_gl_zink.c`, with `cat`.
