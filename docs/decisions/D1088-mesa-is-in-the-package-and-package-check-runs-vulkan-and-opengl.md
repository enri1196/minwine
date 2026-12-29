# D1088. Mesa is in the package, and package-check runs a Vulkan and an OpenGL program (amends D812, D823)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1149, D1620
- **Superseded by:** —

**Decision.** `cargo xtask package` ships Mesa's `opengl32.dll` and
`libgallium_wgl.dll` (D1087) at their pinned hashes, with their licence texts,
as it ships DXVK, vkd3d-proton and DXVK-NVAPI. `cargo xtask compat-tool
install` and `package-check` refuse a tree without one of the four components'
DLLs or licence texts. `package-check` runs, besides `hello.exe`, a Vulkan and
an OpenGL program, and prints each check that the host cannot show as SKIPPED.
The user accepted the recommendations of `docs/zink-plan.md` on 2026-12-23,
the larger package included. This amends D812 and D823; it supersedes neither.

## The package and the tool

- Mesa is in `licenses/THIRD-PARTY.txt`, in `minwine-build.txt` with its
  archive's SHA-256, and in the README, which also names Mesa's variables and
  `GALLIUM_DRIVER=llvmpipe` as a way to tell a driver's fault from minwine's.
- The layout, the launcher and the glibc floor are unchanged: the DLLs are
  Windows ones.
- D1080 has `install` check the staged DLLs' hashes. It now checks the licence
  texts' too, and that `SOURCE.txt` is there: a tool or package without them
  would break the licences' terms.
- `package-check` compares a package with this checkout's `xtask/deps.toml`, so
  a package made before a pin moved fails.

Size, built from the same commit: 19,026,512 bytes compressed before and
35,697,920 after (16.7 MB more), 108,093,181 and 170,010,852 extracted.

## What package-check shows

- **Vulkan:** `m10_vulkan_headless.exe`, without a window.
- **OpenGL:** `m10_gl_zink.exe`, through Zink and through llvmpipe. It needs a
  window, so `package-check` starts a headless sway of its own (D733) and stops
  it at the end. No program it runs gets the user's display.
- On a host with a hardware Vulkan driver, Zink runs with nothing set. On one
  with a software driver alone, Zink runs on it with `--env GALLIUM_DRIVER=zink
  --env LIBGL_ALWAYS_SOFTWARE=1`, and the graphics card is SKIPPED.
- Without a Vulkan driver, both the Vulkan program and Zink are SKIPPED.
  Without sway, OpenGL is.
- Which host it is comes from the line that the package's own `minwine` prints
  (D1087), so `package-check` has no rule of its own.
- The last line is `ok` alone only when nothing was skipped. A program that
  runs and fails is an error on every host. A skipped check is not: the
  package is not at fault, and a reader sees what was not shown.

## Workflows

- `ci.yml` stages Mesa beside DXVK, and runs `m10_gl_zink_lavapipe`,
  `m10_gl_fallback` and `m10_gl_llvmpipe` under a headless sway from Ubuntu's
  package. `m10_gl_zink` itself needs a hardware driver and stays local.
- `release.yml` installs lavapipe and sway, so that `package-check` can run its
  programs before a release is published.
- `m9-inherit-windows.yml` had D546's Mesa pin in a second copy. Its Linux job
  now reads `[mesa.archive]` from `xtask/deps.toml` and passes the URL and hash
  to its Windows job.

The sway step of `ci.yml` and the step that reads the pin were run on the
development host. None of the three workflows has run on GitHub since, and the
Windows job was only read.

## Rejected

- **Mesa as a second download:** a package that is complete without it would
  need a rule for when it is missing (plan, question 3).
- **Failing when a check cannot run:** `package-check` would be useless on a
  host without sway or a graphics card.
- **The user's own desktop for the OpenGL program:** a check should not open
  windows there.
- **A guest environment key in `case.txt`** for Zink on lavapipe: the runner has
  none, and a program that sets its own variables, as `set-llvmpipe` does
  already, needs none.
