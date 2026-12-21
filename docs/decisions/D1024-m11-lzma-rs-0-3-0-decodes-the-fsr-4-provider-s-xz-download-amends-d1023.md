# D1024. M11: lzma-rs 0.3.0 decodes the FSR 4 provider's xz download (amends D1023)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The `cli` crate depends on `lzma-rs` 0.3.0, pinned exactly, with its default
features only. `minwine fsr4 install` uses it to unpack the pinned xz file of
D1022. The download goes through minwine's own HTTP client, the
`http-client` crate (D750), and both pinned SHA-256 values are checked: the
xz file's before decoding, the DLL's after. The user asked for this on
2026-12-21.

## Why lzma-rs

- **The download is xz.** The only working source of `amdxcffx64.dll` 4.1.1
  is the mirror's xz file (D1022), and no crate in either workspace decodes
  xz (D1023).
- **Pure Rust, MIT.** `lzma-rs` 0.3.0 (github.com/gendx/lzma-rs) is the
  newest release. It builds no C code. Its only dependencies are `byteorder`
  (already in the lock) and `crc`. It is also the LZMA codec of the `zip`
  crate.
- **Not liblzma.** A C binding such as `xz2` or `liblzma` would build or link
  the C xz library, a second toolchain path for one file.
- **Not the host's `xz`.** `cargo xtask fetch-tools` may use host tools such
  as `tar --zstd` (D765), but `minwine fsr4 install` runs on testers'
  machines. It should not depend on a command being installed.

## What this rules out

- Using `lzma-rs` anywhere but the FSR provider's install without a new
  entry.
- Any download path that skips either hash check.

Amends D1023: the download now works, where D1023 left it stopped until a
decoder was chosen.
