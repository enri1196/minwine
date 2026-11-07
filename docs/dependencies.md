# Dependencies and pins

This record is the pin table for M9 Task 02 (`docs/m9-implementation-tasks.md`).
Every upstream input is named by an exact version, a commit or a SHA-256, and a
licence. Nothing is fetched by a build or at application start. Only
`cargo xtask fetch-tools` downloads, and each archive is checked against its
SHA-256 before it is unpacked.

Snapshot: 2026-11-07. "Latest" means the newest stable (non-prerelease, not
yanked) release at that time, selected by version number, not by upload order.

## 1. Pins

| Input | Pinned version | Source and identity | Licence | Consumer | Status |
|---|---|---|---|---|---|
| SDL3 | 3.4.20 (`release-3.4.20`) | GitHub archive; commit `f00dc919ca35b9756316e86c4777392de442f9b2`; archive SHA-256 `5cb56d4223a41283f3c2baf6f1263fba171692409ae405a50417a7c8e7e28deb` | Zlib | built by `cargo xtask sdl-build`; bindings `sdl3-sys` 0.7.3 (§1a) | fetched and verified; build not run (§5) |
| SDL3 source, crates.io | `sdl3-src` 3.4.20 | crate SHA-256 `dc5181b85760f18170dbc15b27b00d5aaaa003058bb14333ec7dd280665ef3a4`; same tree as the SDL archive (checked file for file, only `examples/` and `test/` omitted) | Zlib | equivalent source; not a Cargo dependency yet | verified equal to the upstream tag |
| FAudio | 26.11 | GitHub archive; commit `0c423758079863fc3044ba26dd00fc89c41f469e`; archive SHA-256 `8fcd197678ad1ab5c95f0901c3770d8d76c1d8b1da819f6873db599807ad7d03` | Zlib | XAudio2 facade (Task 34, D221) | fetched and verified; not built |
| CMake | 4.4.5 | `cmake-4.4.5-linux-x86_64.tar.gz`, SHA-256 `ed85135c5a5135b45e50423cb406dea04ca3338da0b8ef3c9ede963559680be0` (equal to the upstream `cmake-4.4.5-SHA-256.txt`) | BSD-3-Clause | builds SDL and FAudio | fetched, verified, runs (`cmake version 4.4.5`) |
| Linux kernel (reference) | 7.3.3 (stable, 2026-11-06) | kernel.org `releases.json` | GPL-2.0 | host baseline (D216, D222) | pinned as reference; host runs 7.3.1-1-cachyos |
| Rust toolchain | 1.97.0 (repo pin) | `rust-toolchain.toml` | MIT / Apache-2.0 | everything | unchanged; stable channel is 1.99.1 (see §4) |
| llvm-mingw | 20261006 (repo pin) | `docs/decisions.md` | per project | guest DLLs and test programs | unchanged; latest is 20261104 (see §4) |

The archive hashes are of the files as downloaded from the GitHub tag
archives. GitHub regenerates tag archives on request, so a later mismatch means
the upstream archive changed. The commit SHA is then the identity to check.

## 1a. Rust bindings (D227)

Where a maintained crate exists, the code uses it rather than hand-written FFI.

| Facility | Crate | Version | Licence | Notes |
|---|---|---|---|---|
| SDL3 | `sdl3-sys` | 0.7.3+SDL-3.4.20 (`=0.7.3`) | Zlib | pre-generated bindings; `use-pkg-config`, `link-static` |
| io_uring | `io-uring` | 0.7.15 | MIT OR Apache-2.0 | ring setup and opcode probe |
| pidfd, timerfd, eventfd, inotify, memfd, socketpair | `rustix` | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | linux_raw backend |
| clone3, futex_waitv | `libc` | 0.2.191 | MIT OR Apache-2.0 | raw syscalls with no `rustix` wrapper |
| FAudio | none on crates.io | — | — | Task 34 declares or generates its API |

## 2. Cryptography for Tasks 36–38 (selected, not yet locked)

The plan requires mature, permissively licensed primitives and no hand-written
cryptography. The selection is the RustCrypto family. It is pure Rust, uses
MIT or Apache-2.0 (BSD-3-Clause for the two curve crates), and has no C build.
Each crate is pinned here at its highest stable version. The set was resolved
and type-checked with Rust 1.97.0 in a scratch crate (102 packages, `cargo
check` clean).

| Crate | Version | Licence | Use |
|---|---|---|---|
| `sha1` | 0.11.0 | MIT OR Apache-2.0 | SHA-1 (legacy hash, bcrypt algorithm list) |
| `sha2` | 0.11.1 | MIT OR Apache-2.0 | SHA-2 family |
| `md-5` | 0.11.0 | MIT OR Apache-2.0 | MD5 (legacy) |
| `hmac` | 0.13.0 | MIT OR Apache-2.0 | HMAC |
| `pbkdf2` | 0.13.0 | MIT OR Apache-2.0 | PBKDF2 |
| `hkdf` | 0.13.0 | MIT OR Apache-2.0 | HKDF |
| `aes` | 0.9.4 | MIT OR Apache-2.0 | AES block cipher |
| `cipher` | 0.5.2 | MIT OR Apache-2.0 | cipher traits |
| `cbc` | 0.2.1 | MIT OR Apache-2.0 | CBC mode |
| `ctr` | 0.10.1 | MIT OR Apache-2.0 | CTR mode |
| `aes-gcm` | 0.11.1 | Apache-2.0 OR MIT | AES-GCM |
| `rsa` | 0.9.10 | MIT OR Apache-2.0 | RSA |
| `ecdsa` | 0.17.0 | Apache-2.0 OR MIT | ECDSA |
| `p256` | 0.14.0 | Apache-2.0 OR MIT | NIST P-256 |
| `p384` | 0.14.0 | Apache-2.0 OR MIT | NIST P-384 |
| `ed25519-dalek` | 3.0.0 | BSD-3-Clause | Ed25519 |
| `x25519-dalek` | 3.0.0 | BSD-3-Clause | X25519 agreement |
| `digest` | 0.11.3 | MIT OR Apache-2.0 | shared digest traits |

These enter `Cargo.lock` with the first crate that uses them (Tasks 36–38),
so no unused dependency is added now. Task 36 records the lock entries and the
test vectors that check them.

## 3. Rejected build paths

- **`sdl3-sys`'s own build.** Its bindings are used (§1a), but its build
  scripts are not: the default features use the system SDL (3.4.18 here), and
  its build-from-source feature has no switch for X11. The pinned SDL is built
  by `cargo xtask sdl-build` with explicit options and linked through
  `pkg-config` (`PKG_CONFIG_LIBDIR`, §5).
- **System SDL3 3.4.18.** It is not the pin. The system package stays unused by
  the build.
- **Generating SDL bindings with bindgen.** Not needed: `sdl3-sys` ships them.

## 4. Latest-version findings

- SDL3: 3.4.20 is the newest stable release. Pinned.
- FAudio: 26.11 is the newest tag. Pinned.
- CMake: 4.4.5 is the newest stable release. Pinned.
- Kernel: 7.3.3 is the newest stable release. Pinned as the reference; the
  host runs 7.3.1, which meets the 7.3 minimum.
- RustCrypto: each crate pinned at its highest stable version. `sha1`
  needed a correction: `0.11.0` is newer than the `0.10.7` the index lists
  last, because the index lists upload order, not version order.
- **Rust toolchain: not changed.** The repo pins 1.97.0. The stable channel
  publishes 1.99.1. A toolchain bump changes the clippy baseline of the whole
  workspace and needs its own task.
- **llvm-mingw: not changed.** The repo pins 20261006; the latest is 20261104.
  The guest DLLs and their base and import checks must be revalidated after a
  bump, so it is a separate task.

## 5. The SDL build (blocked here)

`cargo xtask sdl-build` does the whole step: it fetches and verifies CMake and
SDL (as `fetch-tools` does), configures with the pinned CMake, builds with Ninja,
installs into `target/deps/sdl3-3.4.20`, and checks that the installed
`sdl3.pc` names 3.4.20. Configure was run by hand with these options in this
session and reported `Video drivers: dummy offscreen wayland(dynamic)`,
`Audio drivers: disk dummy pipewire(dynamic)`, and no X11. The compile
step was refused by the automated permission classifier, so no SDL build
output exists yet, and the `sdl` feature has not been linked.

Until the build exists, `cargo build --features sdl` fails at link time with
`-lSDL3`: `.cargo/config.toml` points `PKG_CONFIG_LIBDIR` at the pinned prefix,
and the system SDL3 has no static library to link. This is intended.

The user must allow the compile step (for example, a Bash permission for
`cmake --build` in this repository) or run `cargo xtask sdl-build` and report
the result. Then `cargo xtask m9-host-check --sdl` checks the version and the
Wayland and PipeWire drivers on the development host.

## 6. Host system libraries (informational)

Observed on the development host; not pinned, and not used for the pinned
build: SDL3 3.4.18 (`pkg-config`), PipeWire 1.6.10, Wayland client 1.26.0,
wayland-protocols 1.50, libdecor 0.2.5, xkbcommon 1.13.2. The host kernel is
7.3.1-1-cachyos.
