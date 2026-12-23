# D1008. FFmpeg ships in the package's `lib/`, built without host paths (amends D1004, D823)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1082
- **Superseded by:** —

**Decision.** `cargo xtask package` copies the five FFmpeg libraries
(D1004) into the tool folder's `lib/`, each under its SONAME
(`libavcodec_minwine.so.63` and so on), where the binaries' first RUNPATH
entry, `$ORIGIN/../lib` from `bin/minwine-bin`, finds them. Their NEEDED
entries are allowed by name (a `_minwine`-suffixed soname of the five), they
go through the same glibc floor and NEEDED checks as the binaries, and
`licenses/ffmpeg/` carries FFmpeg's `LICENSE.md`, `COPYING.LGPLv2.1`,
`CREDITS` and a `BUILD.txt` with the source, its hash and the configure
options. NASM ships nothing (D1003).

The package's host build gives `-Wl,-rpath,$ORIGIN/../lib` in its own
`CARGO_ENCODED_RUSTFLAGS`, which replace `.cargo/config.toml`'s rustflags,
so a packaged binary's RUNPATH is that one entry, without the build tree's;
the package refuses a binary without it.

`ffmpeg-build` configures with the neutral prefix `/opt/minwine-ffmpeg` and
`--x86asmexe=nasm` (the pinned NASM first on `PATH`), and installs with
`make install prefix=<target/deps/ffmpeg-9.1-install>`. FFmpeg embeds its
configure line and data folder in every library
(`avutil_configuration()`), so the old absolute prefix and NASM path put the
build user's home into the shipped files, which the package's privacy scan
(D823) refuses. The build now fails if a library holds the checkout's path.

Rules out: a static FFmpeg, `LD_LIBRARY_PATH` in the launcher, and stripping
the configure string by patching FFmpeg (D1004 builds it unmodified).
`compat-tool install` (D812) does not copy `lib/` yet; an installed tool
outside the checkout does not find FFmpeg until it does.
