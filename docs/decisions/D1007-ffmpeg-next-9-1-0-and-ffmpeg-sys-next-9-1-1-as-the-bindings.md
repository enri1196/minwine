# D1007. ffmpeg-next 9.1.0 and ffmpeg-sys-next 9.1.1 as the FFmpeg bindings (amends D945)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `sys::media` reaches FFmpeg (D1004) through the crates
ffmpeg-next `=9.1.0` (features codec, format, software-scaling,
software-resampling; no default features) and ffmpeg-sys-next 9.1.1 (held by
Cargo.lock), both WTFPL. ffmpeg-next's `StreamIo` gives a custom
read/seek source and its safe wrappers cover demuxing, decoding, swscale
and swresample, so `sys::media` needs no `unsafe` of its own.
ffmpeg-sys-next links against `FFMPEG_DIR` (the pinned build) and runs
bindgen, so the build host needs libclang.

Rules out: hand-written FFI to FFmpeg, and FFmpeg's C API anywhere outside
`crates/sys`.
