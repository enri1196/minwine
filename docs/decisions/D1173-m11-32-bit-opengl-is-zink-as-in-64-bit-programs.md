# D1173. M11 32-bit OpenGL is Zink, as in 64-bit programs (amends D1149)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** A 32-bit program has the OpenGL driver a 64-bit one has (D1087):
Zink over the graphics card's Vulkan, or llvmpipe with one log line on a host
without hardware Vulkan. D1149's rewrite of `GALLIUM_DRIVER` from `zink` to
`llvmpipe` in a 32-bit environment, and `GALLIUM_DRIVERW6432`, are gone. So a
value that the user or the program gives wins in both widths, `zink` included.

**Context.** D1149 had llvmpipe alone, because there was no 32-bit
`vulkan-1.dll`. D1165 to D1167 added it. D1155 left it to a later decision to
turn Zink on; this is that decision. The rest of D1149 (the staged DLLs, the
other variables of the two environments, the package) stays.

**What was checked.** The programs of the 64-bit OpenGL cases, built for x86,
on an AMD card (RADV) and on lavapipe: contexts, the window, the swap interval,
the swap bracket with an exception through it, the pixel formats, a host without
a driver, and the fallback (`m11_wow64_gl_*`). With nothing set the renderer is
Zink. These ran under minwine only; no Windows run is behind them.

**Address space.** Measured on RADV, in a process without
`LARGE_ADDRESS_AWARE` (2 GiB), as what is not free, with the release DLLs:

| after | DXVK, D3D11 | Zink |
|---|---|---|
| 192 textures | 107 MiB | 80 MiB |
| and 64 static buffers of 1 MiB | not measured | 144 MiB |
| and 64 dynamic buffers of 1 MiB | 187 MiB | 208 MiB, the static ones included |

The textures are of 4 MiB in the D3D11 program. There 960 of them, 3.75 GiB,
leave no more mapped than 192 do. D3D9 with 480 managed textures, about 2.5 GiB
of data, stays at 117 to 133 MiB. DXVK's own 32-bit defaults do this: chunks of at
most 16 MiB, fewer compiler threads and a smaller descriptor heap. So minwine
gives 32-bit programs no DXVK or Zink setting of their own.

**Rules out.** A driver choice by the program's width, and a DXVK
configuration for 32-bit programs without a program that needs one.
