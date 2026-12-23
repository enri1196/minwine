# D546. OpenGL through Mesa's Zink on our Vulkan: a pinned PE build

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M10
- **Amended by:** D1087
- **Superseded by:** —

**Decision.** minwine does not implement OpenGL. Following the user's
direction of 2026-11-28, OpenGL comes from Mesa, loaded unmodified as PE
DLLs, the way DXVK and vkd3d-proton provide Direct3D. Its Zink driver turns
GL into Vulkan calls on our `vulkan-1.dll`.

- **The build.** mesa-dist-win 26.1.1, the MSVC build
  `mesa3d-26.1.1-release-msvc.7z`, from
  https://github.com/pal1000/mesa-dist-win/releases/download/26.1.1/. The
  archive's SHA-256 is
  `d5e90e9ae4d620313b61fbbf8e9a55761454e38b6501c39be6d93449c88780e1`. Two
  files are used, both x86-64:
  - `x64/opengl32.dll`,
    `d2645f47b4dee4f47dcdfc1b2021a70f471655d95a019cfd1fb48415810867ed`.
    Mesa's WGL front end, `wgl*`, and the GL entry points.
  - `x64/libgallium_wgl.dll`,
    `27f16f9e98119ad529ed915d4f65c3a2e8d84b4f8cbdce2f13cda0637b73e05c`. The
    Gallium drivers, among them Zink and llvmpipe.

  Mesa publishes no Windows binaries of its own, and mesa-dist-win is the
  maintained build of them. The MSVC build is taken because it links its C
  runtime statically: it imports only `kernel32`, `user32`, `gdi32`,
  `advapi32`, `shell32`, `ole32`, `version` and `ntdll`. The MinGW build
  (`mesa3d-26.1.1-release-mingw.7z`,
  `6102002da1a10bd5ac01befa7f00fdfe42f478f7a692199c8154cce8ca875747`) also
  needs the UCRT API sets. It stays the alternative if the MSVC one meets a
  problem.
- **Fetched, not built.** `xtask` fetches the archive by its recorded hash,
  as plan §3 has it for third-party PE DLLs. The two DLLs are installed in
  the guest's system directory in place of any `opengl32.dll` of ours, and
  are loaded by our loader like any other DLL.
- **Zink is selected.** Mesa takes `GALLIUM_DRIVER` from the environment,
  and without it tries its D3D12 driver and then llvmpipe. minwine sets
  `GALLIUM_DRIVER=zink` in a guest's environment when the guest has not set
  it. A guest or user that sets another value (for example `llvmpipe` for a
  CPU renderer) keeps it.
- **Vulkan.** Zink loads `vulkan-1.dll` by name and starts from its
  `vkGetInstanceProcAddr`. That DLL is ours (plan M10), with its
  `VK_KHR_win32_surface` on the SDL window. Zink presents through that
  surface, so OpenGL needs nothing from the host beyond Vulkan.
- **gdi32.** `ChoosePixelFormat`, `DescribePixelFormat`, `GetPixelFormat`,
  `SetPixelFormat` and `SwapBuffers` load `opengl32.dll` and call its
  `wglChoosePixelFormat`, `wglDescribePixelFormat`, `wglGetPixelFormat`,
  `wglSetPixelFormat` and `wglSwapBuffers`, as Windows' gdi32 does.
- **Licences.**
  - Mesa: MIT, with some files under other permissive licences.
  - mesa-dist-win's build scripts: MIT.
  - LLVM, linked into `libgallium_wgl.dll` for llvmpipe: Apache-2.0 with
    the LLVM exception.

  The licence texts go with the fetched files. None of this is Wine code.

**Context.**
- Plan M10 had OpenGL "over the host GL/EGL, only if a target needs it".
  D545 selected `unvanquished`, whose renderer imports `opengl32`.
- Implementing OpenGL, or bridging WGL to the host's GL and EGL, would mean
  minwine providing:
  - contexts, pixel formats and surfaces;
  - a thunk for each of about 3,000 GL entry points.

  That is the work plan §1 avoids for Direct3D by reusing DXVK and
  vkd3d-proton.
- With Zink, the host sees only Vulkan, which DXVK and vkd3d-proton need
  anyway.
- The archive was downloaded and its DLLs inspected (architecture,
  imports, the drivers named in `libgallium_wgl.dll`, the `vulkan-1.dll`
  load). Nothing was run.

**Consequences.**
- **Plan M10.** Its OpenGL line now reads: OpenGL through Mesa's Zink
  (this entry). The host GL/EGL path is dropped. A later entry can bring it
  back if Zink limits a target.
- **First check.** Before minwine depends on it, a native run on the
  Windows runner starts a GL program on these DLLs with
  `GALLIUM_DRIVER=zink`. The runner has no GPU, so Zink runs on Mesa's
  lavapipe Vulkan driver from the same archive (`LIBGL_ALWAYS_SOFTWARE=1`).
  Unvanquished's renderer follows once the target runner (Task 45) exists.
- **Imports.** What the two DLLs import from minwine is driven by
  `api-status --corpus` over them, as for DXVK (plan M10).
- **Changing the pin.** Changing the version or the build needs an
  amendment to this entry.

Evidence: the downloaded archive (hashes above), mesa-dist-win's
`readme.md` (driver selection, Zink's Vulkan requirement), Mesa's Zink
documentation (https://docs.mesa3d.org/drivers/zink.html).
