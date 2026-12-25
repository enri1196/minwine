# D1172. M11 Vendor DLLs hidden in SysWOW64, and synthesized modules in 32-bit processes (amends D848, D1130, D1135)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Two rules of 64-bit processes now hold for 32-bit ones. A vendor's DLL is in
SysWOW64 only beside that vendor's driver, as D848 says for System32. And a missing
DLL that `docs/known-dlls.txt` marks `synth` is synthesized when a DLL
imports it statically (D54), which D1130 and D1135 had left out.

## Vendor DLLs

`nvapi.dll` is hidden in SysWOW64 (lookup, listing and load) unless a card runs
under NVIDIA's own driver. On Windows the display driver's package installs
it, so a program takes its presence as the sign of an NVIDIA card. minwine has no
32-bit ADL (`atiadlxy.dll`), so AMD's name is simply not there.

## Synthesized modules

- DXVK-NVAPI's nvapi.dll imports `D3D12CreateDevice` from d3d12.dll statically,
  and there is no 32-bit d3d12.dll (D1155). On Windows there always is one.
  Without a module in its place nvapi.dll could not load at all, and with it
  every 32-bit game that asks for NVAPI on an NVIDIA card would lose it.
- `docs/known-dlls.txt` therefore lists `d3d12.dll` as `synth`, and a 32-bit
  process gets a PE32 header-only image for it (`pe::synthetic_header32`). A call
  through the import ends the process and names the function, as D54 says.
- D1130's reason for leaving synthesized modules out was that none had a 32-bit
  build. D1135 made the 32-bit thunk that they need, so the reason is gone.
- 64-bit processes get the same entry. It matters only when vkd3d-proton is not
  staged.

## What a game sees

Before anything imports it, `LoadLibrary("d3d12.dll")` in a 32-bit program fails
with `ERROR_MOD_NOT_FOUND`. After nvapi.dll is loaded it returns the
synthesized module, and `GetProcAddress` for `D3D12CreateDevice` is NULL. In both
cases a game that checks takes its Direct3D 11 path.
