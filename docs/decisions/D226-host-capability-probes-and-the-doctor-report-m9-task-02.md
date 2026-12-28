# D226. Host capability probes and the doctor report (M9 Task 02)

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** M9
- **Amended by:** D1420
- **Superseded by:** —

Recorded 2026-11-07 (M9 Task 02, D216–D218).

- `crates/sys` gains audited probes (`uring`, `process`, `timer`, `notify`,
  `fd`, `kernel`, and `sdl`; `sdl` is always built, see D228). They use the bindings of
  D227 (`io-uring`, `rustix`, `libc`, `sdl3-sys`), so layouts are the crates'
  own types, and descriptors are owned (`OwnedFd`) and close-on-exec. Each probe
  creates its object, reads what it needs, and drops it. The io_uring probe maps
  its ring and releases it at once, and submits no request.
- The descriptor-hygiene checks are one sequential integration test
  (`crates/sys/tests/descriptor_probes.rs`). The open-descriptor count is
  process-wide, so those checks cannot share a binary with parallel tests.
- `crates/platform` (new, safe, no unsafe code) holds the classification.
  Every check names its layer (kernel ABI, device access, compositor, backend,
  library version), so a report never presents a feature as passed when it was
  not run. A profile is supported only when all its checks are available.
  Profiles: `linux-core` (D216, D218), `console` (no display, D220),
  `gui-wayland` (D217), `audio-pipewire` (D217).
- `minwine doctor [--json] [--probe-display] [--probe-audio]` prints the report
  (schema `minwine-doctor/1`). Display and audio are initialised only when
  requested. Exit status 0 means the linux-core profile is supported.
- `cargo xtask m9-host-check` builds `minwine`, writes the JSON to
  `target/m9/task-02/host-check.json`, prints the text report, and fails when
  linux-core is not supported.
- The probe calls never change the host: no module is loaded and no sysctl is
  written. A sysctl value is reported as evidence (`kernel.io_uring_disabled`).
- `cargo xtask check-platform-deps`: the platform crate must not reach the
  runtime, NT, loader, PE, guest or CLI crates. `sys` is a leaf for this check.
- The JSON is written by hand (no serialisation dependency, D10).

Rules out: a report that treats an unrun SDL check as available, and a probe
that changes host configuration or initialises a display without a request.
