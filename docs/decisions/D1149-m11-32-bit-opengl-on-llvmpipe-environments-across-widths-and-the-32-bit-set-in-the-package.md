# D1149. M11 32-bit OpenGL on llvmpipe, environments across widths, and the 32-bit DLL set in the package (amends D1087, D1088, D1129)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1155, D1173
- **Superseded by:** —

32-bit programs get OpenGL from the x86 `opengl32.dll` and
`libgallium_wgl.dll` of the Mesa archive that D1087 pins, always on llvmpipe.
A child process of the other width gets the environment of its own width. The
32-bit guest DLL set has a marker of its own (D821), and `cargo xtask package`
and `compat-tool install` ship it.

## OpenGL

- `cargo xtask mesa-stage` puts the archive's two x86 DLLs, by their own
  hashes, into the `syswow64` folder beside System32. They import only
  kernel32, user32, gdi32, advapi32, shell32, version, ntdll and ole32, which
  the 32-bit set has (D1134, D1137).
- Zink cannot run in a 32-bit process: there is no 32-bit `vulkan-1.dll`. So
  the 32-bit environment has `GALLIUM_DRIVER=llvmpipe` wherever the 64-bit one
  says `zink`, a value the user gave included. `GALLIUM_DRIVERW6432` keeps the
  replaced value for a 64-bit child, as `ProgramW6432` keeps `ProgramFiles`.
- What D1085, D1089 and D1092 added for Mesa is in the i686 DLLs:
  `HeapWalk`, the ANSI hooks' text, the pixel formats, `GetGlyphOutlineA` and
  the paced `SwapBuffers`. The frame that ends a paced swap when an exception
  leaves `wglSwapBuffers` is a registration on the `fs:[0]` chain, as the
  window procedures' is (D1131).
- `PROCESS_HEAP_ENTRY` is 28 bytes on i386 (`minwinbase.h`), its union at
  offset 12. A busy block's three reserved DWORDs follow the 4-byte `hMem`.
  As on x64, `HeapWalk` writes those three and never `hMem` (D1093); that
  32-bit Windows does the same is inferred, and so is the 28-byte
  `RTL_HEAP_WALK_ENTRY`.

## Environments

Microsoft's "WOW64 Implementation Details" gives the variables: a 32-bit
process has `PROCESSOR_ARCHITECTURE=x86`, `PROCESSOR_ARCHITEW6432`,
`ProgramFiles` and `CommonProgramFiles` in the `(x86)` folders, and
`ProgramW6432` and `CommonProgramW6432`. Before this entry only the first
process got them. A child of the other width kept its parent's.

`loader::process::x86` now rewrites the block at each process start, from
64-bit to 32-bit and back, whether it is inherited or given to
`CreateProcess`. A block that a program gives gets the variables even where
it lacks them; that is inferred, not observed.

## The package

- `guest-dlls` writes `target/guest/syswow64.profile`. `package`,
  `compat-tool install` and `package-check` refuse a tree without the 32-bit
  release set or its marker, as they refuse one without the 64-bit set.
- The package grows by the 32-bit set and by Mesa's 52 MB of x86 DLLs before
  compression.
- D1129's rule that no release run takes the 32-bit set ends here.

## Ruled out

- Leaving Mesa's x86 DLLs out of the package. A 32-bit OpenGL program would
  work from a checkout and fail for a tester.
- A 32-bit `vulkan-1.dll` in this slice. The host's Vulkan returns 64-bit
  pointers and maps memory above 4 GiB, so it needs thunks of its own.

Cases `m11_wow64_gl`, `m11_wow64_gl_default`, `m11_wow64_gl_exports` (the x64
program's golden, unchanged), `m11_wow64_gl_exports_selfcheck` and
`m11_environment_width`.
