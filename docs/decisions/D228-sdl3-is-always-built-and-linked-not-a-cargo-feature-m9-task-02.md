# D228. SDL3 is always built and linked, not a cargo feature (M9 Task 02)

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** M9
- **Amended by:** D1647
- **Superseded by:** —

Recorded 2026-11-07 on the user's direction ("now sdl builds but it should not
be a feature").

- `sdl3-sys` (D227, pinned SDL 3.4.20 through `PKG_CONFIG_LIBDIR`, D225) is a
  plain dependency of `sys`. `sys::sdl` is always compiled. The `sdl` cargo
  features of `sys`, `platform` and `cli` are removed, and `cargo xtask
  m9-host-check` no longer takes `--sdl`.
- Reason: Wayland through SDL3 is the production video path and PipeWire through
  SDL3 the production audio path (plan §1, §4; D217). A build without SDL is not
  a supported runtime, so a feature that switches SDL off would only hide a
  missing dependency. The development host and CI need the pinned SDL installed
  (`cargo xtask sdl-build`, `docs/dependencies.md` §5) before any build.
- `platform` reports the linked SDL version and pin unconditionally. The
  `SdlFacts::NotBuilt` state and the report's `sdl.built` and `sdl.reason`
  fields are removed. The driver probes still run only when requested
  (`--probe-display`, `--probe-audio`), so a console profile never initialises
  video or audio.
- Headless SDL drivers remain explicit test configuration (plan §4, D217). They
  are never a silent fallback.
- CI: the `host` and `guest` jobs of `.github/workflows/ci.yml` install the SDL
  build packages and run `cargo xtask sdl-build` before any cargo command that
  links `sys`. The `cxx-fixtures` workflow builds only guest programs and is
  unchanged. The SDL build is not cached yet; a cache keyed on the pin is a later
  optimisation.

Rules out: an optional `sdl` feature, a default build that compiles without SDL
(which would make the GUI profile untestable on a build that cannot open a
window), and the `NotBuilt` report state.
