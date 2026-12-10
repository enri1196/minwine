# D765. M10: vkd3d-proton 3.2, pinned, unmodified, in minwine's System32 as the system's Direct3D 12

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's Direct3D 12 is vkd3d-proton 3.2's two x64 DLLs,
`d3d12.dll` and `d3d12core.dll`, loaded unmodified from the release
archive. They are staged into minwine's System32, beside DXVK's DXGI
(D762), where Windows keeps its own Direct3D 12. `cargo xtask fetch-tools`
downloads and verifies the archive, and `cargo xtask vkd3d-stage` copies
the two DLLs after checking each one's hash, with vkd3d-proton's licence
and a pointer to its source. This is plan M10's "vkd3d-proton for D3D12,
the same way" as DXVK. This release, the newest, was chosen for the
step on 2026-12-10. The research is in `docs/m10-evidence/vkd3d-proton/README.md`.

## The pin

- **Release.** vkd3d-proton v3.2 (2026-12-04), the newest at the time:
  `vkd3d-proton-3.2.tar.zst` from the GitHub release, 5,739,576 bytes,
  SHA-256 `48c7bec7ce0846d045d97998a66a9d1a34bc7643ef6dae75a3cb81e810d08d9b`
  (equal to GitHub's published asset digest). Tag `v3.2` is commit
  `16ff748bd71a8662ac993fdf66f79370357608c4`.
- **x64 only.** `d3d12.dll` (151,566 bytes, SHA-256
  `c53ef84c0948df474b71c50c70dfd3e885101af3a5582c276a48e181e760c90b`)
  and `d3d12core.dll` (6,721,550 bytes, SHA-256
  `9718e470804f3f1bd78fa2cb6af8dbecbb1b2184d2becab35b513723be8a5340`)
  from `x64/`. `x86/` and `setup_vkd3d_proton.sh` are never staged.
- **The archive is zstd.** `m9::fetch` unpacks a `.tar.zst` pin with
  `tar --zstd`, so the host needs `zstd` for this one pin; the other pins
  stay gzip.

## The licence: LGPL-2.1, unmodified and separate

vkd3d-proton is LGPL-2.1-or-later (its `COPYING`), not permissive like
DXVK. Plan §8 invariant 5 and D89 allow an LGPL component used as
unmodified separate DLLs, and plan §9 says how: the upstream DLLs ship
separately, with the licence text and a pointer to the source, recorded in
its D entry (this one).

- **Unmodified.** The bytes staged are the release's, checked one by one.
  minwine never patches, rebuilds or links them: they are separate PE
  files that programs load at run time, as on Windows.
- **The licence text travels with them.** `docs/third-party/vkd3d-proton/`
  holds the tag's `LICENSE` (the LGPL-2.1 text, 26,530 bytes, SHA-256
  `dc626520dcd53a22f727af3ee42c770e56c97a64fe3adb063799d8ab032fe551`) and
  `COPYING` (the notice, 800 bytes, SHA-256
  `f51ad4bf5a3bd2b5f383fe28150b23d01e6f5d7b620b194150e7c6a620c43c1f`),
  byte for byte, and `SOURCE.txt`, the source pointer: the repository,
  the tag, its commit and the release asset. `xtask` checks the two
  hashes. `vkd3d-stage` copies the three files into
  `target/guest/licenses/vkd3d-proton/` whenever it stages the DLLs, so
  any copy of the staged tree carries them. The release archive itself
  has no licence file.
- **No Wine code.** vkd3d-proton is a fork of Wine's vkd3d, an
  independent library, not Wine's DLLs (D1). Plan §1 and D89 name
  vkd3d-proton as the D3D12 layer. minwine reads its source for behaviour only, as D762 does
  DXVK's.

## Where the DLLs go: System32

- **Windows' layout.** `d3d12.dll` is an operating-system DLL in
  System32 (observed: Learn lists it as the DLL of `D3D12CreateDevice`).
  The in-box `D3D12Core.dll` sits beside it (inferred: the Agility SDK's
  design; `m10_d3d12_device` prints where the core was loaded from, and
  the native run shows Windows' answer). A program finds both by the
  standard search order after its own directory.
- **DXGI is DXVK's.** `d3d12core.dll` imports `CreateDXGIFactory1` from
  `dxgi.dll`, and its swap chain is DXVK's interop: DXVK's
  `IDXGIFactory::CreateSwapChain*` on a Direct3D 12 command queue asks
  the queue for `IDXGIVkSwapChainFactory`, and vkd3d-proton's swap chain
  takes its surface from DXVK's `IDXGIVkSurfaceFactory`
  (`vkCreateWin32SurfaceKHR` on vkd3d-proton's instance). Both are
  minwine's `vulkan-1.dll` underneath (observed: both sources, and the
  runs below). So `vkd3d-stage` needs `dxvk-stage` too, and the D3D12
  programs say so when `dxgi.dll` is missing.
- **A rebuild keeps them.** Neither name is a guest DLL of minwine's or an
  absent DLL (D735), so `guest-dlls` never overwrites them.

## Agility SDK programs and `D3D12SDKVersion`

A program built with the Agility SDK exports `D3D12SDKVersion` and
`D3D12SDKPath`, and ships Microsoft's `D3D12Core.dll` in that path (The
Witcher 3's DX12 build: `bin/x64_dx12/D3D12_0/`). On Windows, the
system's `d3d12.dll` reads the two exports and loads the newer core from
the program's folder (observed: Learn, "Agility SDK").

vkd3d-proton's `d3d12.dll` does not (observed: its `libs/d3d12/main.c`):

- It loads `d3d12core.dll` by name, so the search order finds the
  program's own directory and then System32. A subfolder such as
  `D3D12_0` is never searched, so Microsoft's core there is never loaded,
  and the D3D12 that runs is vkd3d-proton's.
- `ID3D12SDKConfiguration::SetSDKVersion` succeeds and changes nothing,
  and `D3D12GetInterface(CLSID_D3D12SDKConfiguration)` is answered by
  `d3d12.dll` itself, before any core is loaded.
- A program that puts a `D3D12Core.dll` beside its executable makes
  `d3d12.dll` load that one first. Microsoft's core lacks vkd3d-proton's
  `CLSID_VKD3DCore`, so `d3d12.dll` frees it and loads
  `<System32>\d3d12core.dll` by full path. minwine's loader keys modules
  by base name, and the second load works because the first was freed:
  `m10_d3d12_agility` checks it (observed: runs under minwine).
- vkd3d-proton's core exports `D3D12SDKVersion` = 619. Nothing in
  minwine compares a program's version with it.

**The Witcher 3** (its DX12 build, `bin/x64_dx12/`): the executable
exports `D3D12SDKVersion` and `D3D12SDKPath`, and ships Microsoft's core
as `D3D12_0\D3D12Core.dll`. It reaches `d3d12.dll` and `dxgi.dll` through
Streamline's `sl.interposer.dll`, which loads both by name. Under minwine:

1. `d3d12.dll` is System32's, vkd3d-proton's (nothing named `d3d12.dll`
   is in the game's folder), and `dxgi.dll` is DXVK's;
2. neither export is read, so `D3D12_0\` is never searched and
   Microsoft's `D3D12Core.dll` is never loaded or mapped;
3. `LoadLibraryA("d3d12core.dll")` finds no `d3d12core.dll` beside the
   executable (the game's is one folder down), so it loads System32's,
   vkd3d-proton's, and the device is vkd3d-proton's whatever SDK version
   the game asked for.

If a later build moved `D3D12Core.dll` up beside the executable, step 3
would take the app-local path above, which ends on System32's core too.

So minwine needs no Agility SDK handling of its own: whatever SDK
version a program asks for, it gets vkd3d-proton.

## Fetch and stage

- `xtask`'s `m9::Pin` list gains `VKD3D_PROTON`: the URL, the archive hash
  and `target/deps/vkd3d-proton-3.2/x64/d3d12core.dll` as the check path.
  `cargo xtask fetch-tools` fetches it with the rest, and nothing else
  downloads it.
- `cargo xtask vkd3d-stage` fetches the archive if needed, checks the
  SHA-256 of both DLLs and of the vendored licence files against
  `xtask/src/vkd3d.rs`, and copies the DLLs into `target/guest/system32`
  and the licence files into `target/guest/licenses/vkd3d-proton/`. A
  mismatch stops with nothing copied.

## The test programs

vkd3d-proton's own tests (`tests/d3d12*.c`, thousands of cases) and demos
need its meson build, `widl` and, for the demos, a window loop that runs
until closed. The conformance runner compares output, not images. So the
frames are checked by minwine's own self-checking programs, as D762's:

- **`m10_d3d12_device`.** Device creation and its documented answers:
  `D3D12CreateDevice` with `ppDevice` NULL is `S_FALSE`; one node; the
  adapter's LUID; `CheckFeatureSupport`'s feature levels, shader model,
  root signature version, options and architecture, with a wrong size
  and a wrong node `E_INVALIDARG`; the Agility SDK's
  `ID3D12SDKConfiguration`.
- **`m10_d3d12_triangle`.** The triangle of `m10_frame.h` with Direct3D 12:
  a root signature, a pipeline state from SM 5.0 DXBC the program
  assembles with the container checksum (`m10_dxbc.h`; Direct3D 12 takes
  DXBC of shader model 5.x, Learn), a direct queue and a fence; the frame
  copied to a readback buffer and compared pixel by pixel. Without a
  window, and ("window") on a flip-model swap chain made from the queue
  through DXVK's DXGI, read back before the first of five presents.

- **`m10_d3d12_agility`** (with `m10_d3d12core_standin.dll`). The
  Agility SDK paths above, checked: the program exports
  `D3D12SDKVersion` and `D3D12SDKPath` (`.\D3D12_0\`, The Witcher 3's
  layout) and runs a copy of itself with a stand-in `D3D12Core.dll` in
  the SDK path, then beside the executable. The stand-in exports what
  Microsoft's core exports by name, answers no interface and records in
  an environment variable whether it was loaded, asked and freed. Both
  runs must make a device on System32's `d3d12core.dll`; the SDK path's
  stand-in must never load, the app-local one must load, be asked and be
  freed.

The native run (`.github/workflows/m10-vkd3d-windows.yml`, `windows-2025`,
Microsoft's Basic Render Driver or WARP) runs the same programs against
Windows' own Direct3D 12: the bytecode, the checksum and the expected
pixels. `m10_d3d12_agility`'s checks are vkd3d-proton's behaviour, which
Windows does not share (it honours `D3D12SDKPath`); there the run records
what Windows' `d3d12.dll` does with a core that answers nothing.

## Bring-up (observed: runs under minwine, 2026-12-10)

Staged as above, on lavapipe (llvmpipe, LLVM 23.1.5) and RADV (RX 9070 XT):
every check of the three programs passes, headless and in a window on the
Wayland desktop. vkd3d-proton reports feature level 11_1 and shader model
6.0 on lavapipe, 12_2 and 6.7 on RADV. No lavapipe skip is needed.

- **Vulkan.** The command and extension filter of D754 and D763 already
  passes all vkd3d-proton asks for: its headers are Vulkan 1.4.362, older
  than minwine's 1.4.363 registry.
- **The pNext headroom.** `vulkan-1.dll` copies at most 64 structures of
  a `pNext` chain (D754's `MAX_CHAIN`, `crates/vulkan/src/engine.rs`) and
  refuses a longer one with `VK_ERROR_INITIALIZATION_FAILED`.
  vkd3d-proton's `VkPhysicalDeviceFeatures2` chain on RADV is about 51
  structures (from its source: one per feature struct it knows that the
  device's extensions enable), so 13 remain. A newer vkd3d-proton or a
  driver with more extensions can reach 64, and then `vkCreateDevice`
  fails: raising the limit is a later decision amending D754, taken when
  a pin moves.

## Rules out

- **Building vkd3d-proton from source, patching it, or linking it.**
- **Staging it beside each program**, or into a program's folder.
- **Agility SDK handling in minwine** (reading `D3D12SDKVersion` or
  `D3D12SDKPath`, or redirecting `D3D12Core.dll`): vkd3d-proton's
  `d3d12.dll` already ends on its own core.
- **The 32-bit DLLs.**
- **Wine's d3d12, vkd3d (the Wine library) or `wined3d`** (D1).
- **Honouring a program's `D3D12SDKPath`** by loading Microsoft's
  `D3D12Core.dll`: that is Windows' D3D12 runtime, not a translation
  layer, and it needs a Windows kernel-mode driver.
