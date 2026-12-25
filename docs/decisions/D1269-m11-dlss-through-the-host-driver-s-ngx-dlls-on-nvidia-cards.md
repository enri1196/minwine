# D1269. M11: DLSS through the host driver's NGX DLLs, on NVIDIA cards only (amends D848, D849, D1080)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

With an NVIDIA card under NVIDIA's own driver, a program finds what DLSS needs:

- **`_nvngx.dll` and `nvngx.dll`** in `System32`, as links to the files that
  NVIDIA's Linux driver installs for Proton and Wine. They are NVIDIA's, so
  minwine never ships, copies or downloads them.
- **`nvofapi64.dll`** (optical flow, for frame generation) of the pinned
  DXVK-NVAPI 0.9.3, staged and shipped beside `nvapi64.dll`. This ends D1080's
  "not staged until DLSS is worked on".
- **`HKLM\SYSTEM\CurrentControlSet\Services\nvlddmkm\NGXCore`**, in memory and
  read-only like the class keys (D845), naming `C:\Windows\System32`.
- **`KMTQAITYPE_WDDM_2_7_CAPS`** (70) from `D3DKMTQueryAdapterInfo`: hardware
  scheduling supported, enabled, and enabled by default.

On any other host the files are hidden (D848's rule), the key is absent and the
query is `STATUS_NOT_SUPPORTED`. The work is pull request 36's.

## Hardware scheduling is answered for NVIDIA only

D849 leaves the WDDM capability types unanswered. This one is answered because
Streamline reads `HwSchEnabled`, which frame generation depends on. As submitted,
the pull request gave the same answer for every card. Proton gives it only under
NVIDIA's proprietary driver, and minwine has nothing that shows what AMD's Windows
driver answers for a given card, so AMD cards keep D849's answer.

## Turning it off

`MINWINE_DLSS=0` (or `off`) in the environment of a run hides the three DLLs and
leaves out the key, as `MINWINE_FSR_UPGRADE=0` does for FSR (D1021). The scheduling
answer and `nvapi64.dll` stay. The switch is there because minwine's own tests cannot
show DLSS working.

## Where the facts come from

- **The key.** Read in the binaries of DLSS games: the ones that name `_nvngx.dll`
  (`sl.common.dll` and games linking NGX) hold
  `Services\nvlddmkm\NGXCore` with `NGXPath`, and
  `SOFTWARE\NVIDIA Corporation\Global\NGXCore` with `FullPath`. That the first is
  enough is inferred from those names. The key also has a `FullPath` value, which
  they look for only under `SOFTWARE`.
- **The files.** NVIDIA's driver README lists both under `/usr/lib/nvidia/wine`.
  minwine also looks in the `lib64`, Debian multiarch and NixOS folders; a driver
  installed elsewhere gives no DLSS.
- **The query's number and layout.** Microsoft's metadata, through `windows-sys`,
  has the number and the 32-bit size. The bits' positions are the pull request's.

## Tested and not tested

- **Tested** without an NVIDIA card: the links, the hiding, the key, the query and
  the switch, with invented cards (`m11_gpu_driver` and its variants).
- **Reported, not verified:** the pull request's author says DLSS worked on their
  card with the version before these changes (told by the user, 2026-12-25). No log
  is filed, and the game and the DLSS features used are not known.
- **Not tested** by minwine: NVIDIA's DLLs loading, DLSS rendering, frame
  generation.

## Rules out

- Shipping, copying or downloading NVIDIA's NGX files.
- Telling a card of another vendor's that hardware scheduling is on, without
  evidence of what its Windows driver answers.
