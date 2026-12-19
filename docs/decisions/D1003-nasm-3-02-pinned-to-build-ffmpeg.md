# D1003. NASM 3.02, pinned, to build FFmpeg (amends D945)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask nasm-build` builds NASM 3.02 from
https://www.nasm.us/pub/nasm/releasebuilds/3.02/nasm-3.02.tar.gz (sha256
f504227b2f529e658d41629075f0503b38d67d790af345f34eba4af60c6a5998) into
`target/deps/nasm-3.02-install`, and `ffmpeg-build` (D1004) passes it as
`--x86asmexe`. NASM is a build tool only: nothing of it ships.

Context: FFmpeg's x86 assembly (the H.264 and AAC paths above all) needs an
assembler; a host NASM varies by distribution and CI image. NASM is
BSD-2-Clause. The build checks `nasm -v` reports 3.02.

Rules out: building FFmpeg with `--disable-x86asm` (slow decoding), and
relying on the host's nasm or yasm.
