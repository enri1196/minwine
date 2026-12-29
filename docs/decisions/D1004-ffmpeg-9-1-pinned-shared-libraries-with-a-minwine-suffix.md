# D1004. FFmpeg 9.1, pinned, as shared libraries with a `_minwine` suffix (amends D945)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1008, D1602
- **Superseded by:** —

**Decision.** D945's FFmpeg is release 9.1
(https://ffmpeg.org/releases/ffmpeg-9.1.tar.gz, sha256
a7a5c7219a9232e2017f7584922b50e96c1d6d7b55737184f94e394a229d13c7; its
signature was checked once against key FCF986EA15E6E293A5644F10B4322F04D67658D8
from ffmpeg.org). `cargo xtask ffmpeg-build` (`xtask/src/ffmpeg.rs`) builds
it unmodified as LGPL shared libraries (`avutil`, `avcodec`, `avformat`,
`swscale`, `swresample`) with `--build-suffix=_minwine`, an `$ORIGIN`
RUNPATH, `--disable-everything` and only what the targets need: demuxers
asf and mov, decoders wmv2, wmav2, h264 and aac, their parsers and
h264_mp4toannexb. No network, no programs, no autodetected system library.

The suffix keeps a system FFmpeg of the same soname from ever being picked
up. The build writes `lib<name>.so` linker scripts (`INPUT(lib<name>_minwine.so)`)
so ffmpeg-sys-next's `-l<name>` finds the suffixed libraries.
`.cargo/config.toml` sets `FFMPEG_DIR` and an `$ORIGIN`-relative RUNPATH for
the host binaries and test binaries.

Consequences: CI runs `nasm-build` and `ffmpeg-build` (D1003). The
package (D823) must ship the five libraries in `lib/` and allow their
NEEDED entries: not yet done, so `cargo xtask package` refuses the binary
until it is (the package's NEEDED check stops it, which is the intended
visible failure). More codecs are added by name, each a new entry.

Rules out: GPL or nonfree parts, a static FFmpeg, a system FFmpeg.
