# D762. M10: DXVK 3.2.1, pinned, unmodified, in minwine's System32 as the system's Direct3D

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M10
- **Amended by:** D823, D856, D1170
- **Superseded by:** —

**Decision.** minwine's Direct3D 8, 9, 10 and 11 and DXGI are DXVK
3.2.1's x64 DLLs, loaded unmodified from the release archive. They are
staged into minwine's System32, where Windows keeps its own Direct3D.
`cargo xtask fetch-tools` downloads and verifies the archive, and
`cargo xtask dxvk-stage` copies the five DLLs after checking each one's
hash. This is D754's slice 4 and plan M10's "DXVK ... loaded unmodified
as PE DLLs from a pinned release". The user chose this release on
2026-12-09.

## The pin

- **Release.** DXVK v3.2.1 (2026-12-08), the newest at the time:
  `dxvk-3.2.1.tar.gz` from the GitHub release, 18,671,440 bytes, SHA-256
  `18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c`
  (equal to GitHub's published asset digest).
- **Licence.** zlib/libpng, permissive, as plan §8 and D89 ask of a reused
  component.
- **x64 only.** `d3d8.dll`, `d3d9.dll`, `d3d10core.dll`, `d3d11.dll` and
  `dxgi.dll` from `x64/`. `x32/` is never staged, since 32-bit guests are
  a non-goal.
- The hashes of the five DLLs are in
  `docs/m10-evidence/dxvk/README.md`, `docs/dependencies.md` and
  `xtask/src/dxvk.rs`.

## Where the DLLs go: System32

The DLLs are installed as the system's Direct3D, not beside each program.

- **Windows' layout (observed: documented).** `d3d9.dll`, `d3d11.dll` and
  `dxgi.dll` are operating-system DLLs in System32. Programs do not ship
  them, and the standard search order finds them there after the
  program's own directory.
- **Every program finds them.** A game runs under minwine as it would on
  Windows, with nothing copied into its folder.
- **A program's own copy still wins.** A program that ships a
  `d3d11.dll` or `dxgi.dll` of its own (a wrapper or an overlay) loads it
  first, by the same search order as on Windows.
- **"Unmodified" holds** either way: the bytes staged are the release's,
  checked one by one.

Conformance runs use `target/guest/system32` as System32 (`--system32`),
so staging writes there, beside the guest DLLs. `guest-dlls` writes only
its own DLLs and the absent ones (D735), and none of DXVK's names is
either, so a rebuild leaves DXVK in place.

## Fetch and stage

- `xtask`'s `m9::Pin` list gains `DXVK`: the URL, the archive hash and
  `target/deps/dxvk-3.2.1/x64/d3d11.dll` as the check path.
  `cargo xtask fetch-tools` fetches it with the rest, and nothing else
  downloads it.
- `cargo xtask dxvk-stage` fetches the archive if needed, checks the
  SHA-256 of each of the five DLLs against `xtask/src/dxvk.rs`, and copies
  them into `target/guest/system32`. A mismatch stops with nothing
  copied.
- The DXVK conformance cases need a staged System32. Their programs fail
  with a line naming `cargo xtask dxvk-stage` when `d3d11.dll`,
  `dxgi.dll` or `d3d9.dll` is missing.

## The test programs

DXVK's own test applications left its tree. They now live in
`doitsujin/dxvk-tests`, and its two triangle programs compile HLSL at run
time with `D3DCompile` (`d3dcompiler_47.dll`) and run until their window
is closed (observed: their source). minwine has no HLSL compiler, and
plan M10 adds `d3dcompiler_47` only for a target that ships HLSL source.
The conformance runner compares output, not images. So the frames are
checked by minwine's own self-checking guest programs:

- **`m10_dxgi_factory`.** The DXGI factory, its adapter and its outputs.
- **`m10_d3d11_triangle`.** Draws a triangle with D3D11, first into a
  texture with no window and then into a swap chain's back buffer. It
  reads each frame back through a staging texture and compares pixels
  with the expected image, within a tolerance. The shaders are SM4 DXBC,
  assembled by hand in the program with the container's checksum.
- **`m10_d3d9_triangle`.** The same with D3D9's fixed-function pipeline,
  so no shader is needed. It reads the back buffer back with
  `GetRenderTargetData`.

The native run (a `windows-2025` workflow, on Microsoft's WARP) checks
the same programs against Windows' own Direct3D: the bytecode, the
checksum and the expected pixels.

## Rules out

- **Building DXVK from source, or patching it.** The release's DLLs are
  used as they are.
- **Staging DXVK beside each program**, or copying it into a program's
  folder. Windows does not work that way, and System32 serves every
  program.
- **The 32-bit DLLs.**
- **Wine's `d3d*`/`dxgi`, `wined3d` or vkd3d** (D1).
- **A `d3dcompiler_47` to run `dxvk-tests`' triangle programs**, for now.
  It needs an HLSL compiler, which plan M10 schedules only when a target
  ships HLSL source. `dxgi-adapters` and `d3d11-formats` from that
  repository need no compiler and can be added later, built from its
  pinned commit.
