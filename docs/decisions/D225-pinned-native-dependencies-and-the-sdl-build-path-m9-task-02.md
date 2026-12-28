# D225. Pinned native dependencies and the SDL build path (M9 Task 02)

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** M9
- **Amended by:** D497, D550, D1033, D1420
- **Superseded by:** —

Recorded 2026-11-07 from the M9 plan (§2, Task 02). The pins, hashes, licences
and the rejected paths are in `docs/dependencies.md`; this entry records the
choices.

- SDL3 is pinned to 3.4.20, the newest stable release. It is built from the
  upstream archive (`release-3.4.20`, hash-checked by `cargo xtask fetch-tools`)
  with CMake 4.4.5 and explicit options: static library, X11 off, Wayland on,
  PipeWire on and loaded at runtime, and no other audio or video driver. The
  `sdl3-src` crate is the same tree (verified file for file) and is recorded as
  the equivalent source.
- SDL is used through the `sdl3-sys` 0.7.3 bindings (D227), linked to this pinned
  build through `pkg-config` (`use-pkg-config`, `link-static`). The build itself
  is not done by `sdl3-sys`: its build-from-source feature has no switch for
  X11, so D217 is enforced by the explicit CMake options in
  `cargo xtask sdl-build`. The first draft of this entry rejected the bindings
  as well; that was wrong, and the user directed the change.
- FAudio 26.11 (D221) is fetched and verified now and is built against the
  pinned SDL in the XAudio2 step (Task 34). Its build options follow its own
  defaults except `BUILD_SHARED_LIBS=OFF` and `BUILD_TESTS=OFF`.
- CMake 4.4.5 is a pinned tool, downloaded and checked against the upstream
  SHA-256 manifest. The build never uses an unpinned `cmake` from `PATH`.
- Cryptography for Tasks 36–38 is the RustCrypto family (MIT or Apache-2.0,
  BSD-3-Clause for the curve crates), pinned at the highest stable version of
  each crate. The entries join `Cargo.lock` with their first consumer.
- The toolchain pin (1.97.0) and llvm-mingw (20261006) are not changed here.
  Newer releases exist (1.99.1 and 20261104). Each bump needs its own task,
  because a toolchain change touches the whole workspace and a llvm-mingw change
  revalidates the guest DLLs.
- The external crates are the ones listed in D227. Native libraries have
  bindings only where a maintained crate exists: SDL3 (`sdl3-sys`) yes, FAudio no
  (none on crates.io; Task 34 declares its small API or generates it from the
  pinned header).

Rules out: a build that fetches anything without a pinned hash, an unpinned
CMake, and an SDL build that accepts an X11 driver.
