# D227. Library bindings: use the maintained crates where they exist (M9 Task 02)

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** M9
- **Amended by:** D724
- **Superseded by:** —

Recorded 2026-11-07 on the user's direction ("use sdl3-sys, and similar bindings
for all the others if available").

| Facility | Binding | Pin | Licence | Used by |
|---|---|---|---|---|
| SDL3 | `sdl3-sys` (pre-generated bindings, no bindgen or libclang at build time) | `=0.7.3` (SDL 3.4.20), features `use-pkg-config`, `link-static`, default features off | Zlib | `sys::sdl` (always linked, D228): version, hints, video and audio driver probes |
| io_uring | `io-uring` | `=0.7.15` | MIT OR Apache-2.0 | `sys::uring`: ring setup and `IORING_REGISTER_PROBE` |
| pidfd, timerfd, eventfd, inotify, memfd, socketpair | `rustix` (linux_raw backend) | `=1.1.6`, features `std`, `event`, `fs`, `net`, `process`, `time` | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | `sys::{process,timer,notify,fd}`; errors converted to `io::Error` |
| clone3, futex_waitv | `libc` (raw syscall; no `rustix` wrapper) | `=0.2.191` | MIT OR Apache-2.0 | `sys::process::clone3_present`, `sys::kernel::futex_waitv_present` |
| FAudio | none on crates.io | — | — | Task 34 |
| Cryptography | RustCrypto (D225, `docs/dependencies.md` §2) | pinned in §2 | MIT or Apache-2.0 | Tasks 36–38 |
| Build tool | CMake 4.4.5 from the pinned archive (D225), driven by `xtask` | — | BSD-3-Clause | `cargo xtask sdl-build` |
| Hashing and downloads in `xtask` | `sha256sum`, `curl`, `tar` (system tools) | — | — | `cargo xtask fetch-tools` |

Notes:
- The workspace resolves the pins in `[workspace.dependencies]`. `sdl3-sys` is a
  required dependency of `sys` (D228); the SDL build is not a cargo feature.
  Building the workspace therefore needs the pinned SDL installed by
  `cargo xtask sdl-build`. Without it the link fails at `-lSDL3`, which is
  intended: the system SDL3 (`/usr/lib64/libSDL3.so`, 3.4.18) has no static
  library, so it cannot be picked up silently.
- `.cargo/config.toml` sets `PKG_CONFIG_LIBDIR` to `target/deps/sdl3-3.4.20/lib/pkgconfig`.
  `PKG_CONFIG_LIBDIR` replaces the default search path; `PKG_CONFIG_PATH` would
  still reach the system package.
- Using the bindings lowers the unsafe surface of `sys`: the ring, the
  descriptors and the pidfd are `io-uring`/`rustix` types with owned descriptors.
  What remains unsafe in `sys`: the two raw syscalls (`clone3`, `futex_waitv`),
  and the SDL calls in `sys::sdl`.
- `xtask` keeps `sha256sum`, `curl` and `tar` (D10: no new crates in `xtask`).
  Replacing `sha256sum` with `sha2` would need an amendment to D10.
