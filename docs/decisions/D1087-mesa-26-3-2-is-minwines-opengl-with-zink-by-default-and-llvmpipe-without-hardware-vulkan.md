# D1087. Mesa 26.3.2 is minwine's OpenGL, with Zink by default and llvmpipe without hardware Vulkan

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1092, D1149
- **Superseded by:** —

**Decision.** `System32` has the `opengl32.dll` and `libgallium_wgl.dll` of
mesa-dist-win 26.3.2's MSVC build, unmodified, pinned by hash and staged by
`cargo xtask mesa-stage` as DXVK's DLLs are. minwine starts every program with
`GALLIUM_DRIVER=zink`, or with `llvmpipe` and one log line on a host whose
files show no hardware Vulkan driver. A value given by `--env`, by a Steam
launch or by the program itself wins. `opengl32.dll` is no longer an absent
DLL. The user accepted the recommendations of `docs/zink-plan.md` on
2026-12-23. This amends D546 and D735; it supersedes neither.

## What changes in D546

- **The pin** moves from 26.1.1 to 26.3.2. 26.1.1 swapped red and blue in one
  `glReadPixels` case and was half as fast in a loop of many draws
  (`docs/zink-plan.md`). The native check that D546 asked for, run r3, was
  made with 26.1.1; 26.3.2 has not run on native Windows.
- **The driver default** has a second value. D546 has Zink alone; without a
  Vulkan driver Zink gives a program no pixel format at all.

## The pin and how it is unpacked

- `[mesa]` in `xtask/deps.toml` has the archive's SHA-256, equal to the digest
  GitHub publishes, and the SHA-256 of both DLLs and of each licence file.
- The archive is a `.7z`, which the `tar` of the other pins does not read. The
  CMake that is pinned already does (`cmake -E tar`), so `fetch-tools` fetches
  it first and unpacks only the two DLLs. No tool or crate is added.
- Mesa's licence texts, and those of LLVM, zlib and DirectX-Headers, which it
  links, are in `docs/third-party/mesa/`. The archive has none.
  `SOURCE.txt` there says how each component was found, and which of that is
  inferred.

## The driver default

- `GALLIUM_DRIVER` is in the environment block of the first process, in
  `minwine run` and in a Steam launch. Children inherit it. A child that a
  program starts with a block of its own has what the program put there.
- Mesa without the variable tries its Direct3D 12 driver, then llvmpipe, and
  never Zink. So the variable is set, not left out.
- A Steam launch passes on `GALLIUM_*`, `MESA_*`, `LIBGL_*`, `ZINK_*` and
  `WGL_*`, besides D1081's `DXVK_*` and `VKD3D_*`. `minwine run` takes no host
  variables, as before: use `--env`.

## The fallback

`platform::vulkan::software_only` reads files and starts nothing: no Vulkan
instance, no library. The host has no hardware Vulkan when one of these holds:

- there is no `renderD*` node in `/dev/dri`, and no `/dev/nvidiactl`;
- the Khronos loader would find no driver manifest;
- every manifest it would find names lavapipe (`vulkan_lvp`) or SwiftShader
  (`vk_swiftshader`).

The manifests are searched as loader 1.4.370 does, read in its source and
compared with `vulkaninfo`: `VK_DRIVER_FILES` alone when it is set, even to
nothing; `VK_ICD_FILENAMES` when only that is set; else
`VK_ADD_DRIVER_FILES` and the XDG folders. That NVIDIA's node stands for its
card is inferred; no NVIDIA host was tried.

Two limits follow:

- A driver that is installed but does not work is not noticed. Zink then has no
  device, as it would without this rule.
- Zink on lavapipe is not a default. It needs `--env GALLIUM_DRIVER=zink --env
  LIBGL_ALWAYS_SOFTWARE=1`, since Zink takes a CPU device only when asked.
  llvmpipe alone also draws on the processor, with one layer less.

The line appears for every program on such a host, with or without OpenGL:
the default is chosen before the program is loaded.

## What changes in D735

`opengl32.dll` leaves `docs/absent-dlls.txt`, else each `cargo xtask
guest-dlls` would write its placeholder over Mesa's file. A placeholder left
in an existing `target/` is removed by the next `guest-dlls` run, and
`check-guest-binaries` fails while there is one, so it cannot pass for Mesa's.
Without `mesa-stage` a program that imports `opengl32.dll` does not load, as
one that imports `d3d11.dll` does not without `dxvk-stage`. `compat-tool
install` refuses such a tree and names the command.

The API ledger keeps opengl32's 368 reference rows as missing and post-M9
(rule `opengl32-m10`): they say what minwine implements, and it implements none
of them.

## Cost

On the development host, release build, medians, runs interleaved:

- `hello.exe`: 2.372 and 2.376 ms before, 2.377 and 2.384 ms after (400 runs
  each, twice). The check is about 25 system calls.
- An empty program that imports `opengl32.dll`: 14.4 to 14.9 ms, against 3.4 ms
  without the import and 3.3 to 3.4 ms with the old placeholder (21 runs each,
  four times). About 11 ms is what loading Mesa costs.

## Rejected

- **Setting nothing** and letting the program or the user choose: every OpenGL
  program would run on the processor.
- **Asking Vulkan** which devices there are: exact, but it loads every driver
  at the start of every program, those without OpenGL too.
- **Always Zink:** on a host without a Vulkan driver OpenGL would fail where
  llvmpipe works.
- **Keeping the placeholder beside the pin,** to be overwritten by
  `mesa-stage`: the order of two commands would decide what a program gets.
