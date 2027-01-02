# D1171. M11 D3DKMT and d3dcompiler_47 in 32-bit programs (amends D764, D807, D857, D1133)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1661
- **Superseded by:** —

gdi32's D3DKMT functions and `d3dcompiler_47.dll` are built for 32-bit programs
too, from the same sources, with the structures in both layouts. This replaces
rule 5 of D1133, which kept D3DKMT 64-bit only: it served 64-bit DXVK alone, and
the mingw headers have no `d3dkmthk.h` to derive x86 layouts from. DXVK's
32-bit DLLs now import it (D1170).

## Layouts

- The x86 layouts of the D3DKMT structures are **inferred**: Microsoft's documented
  declarations at natural alignment with 4-byte pointers and handles. No Windows
  run has shown them. `D3DKMT_CREATEDEVICE` was also compared with the offsets
  that DXVK's 32-bit d3d11.dll uses, and they agree.
- The shader reflection structures (`D3D11_SHADER_DESC` and the others of D807)
  follow the mingw headers in both widths. `m11_wow64_d3dreflect` compares the
  answers through a program built with those headers.
- `D3DKMT_OPENADAPTERFROMLUID` is 12 bytes in both widths. minwine had it at 16,
  so `D3DKMTOpenAdapterFromLuid` wrote 4 bytes past a 64-bit caller's structure
  too. That is fixed.

## What a 32-bit program is told

- `D3DKMTEnumAdapters`, `D3DKMTEnumAdapters2` and `D3DKMTQueryAdapterInfo` answer
  from the same display driver identity as in 64-bit programs (D849).
- `KMTQAITYPE_UMDRIVERNAME` is `STATUS_NOT_SUPPORTED` for every card. D857's
  answer names amdxc64.dll, AMD's 64-bit Direct3D 12 driver, and minwine has
  neither a 32-bit one nor a 32-bit Direct3D 12 (D1155).
- What is a stub in the 64-bit gdi32 is the same stub here.

`d3dcompiler_47.dll` is at `0x7D40_0000` in 32-bit processes.
