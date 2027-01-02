# Dependencies and pins

This record is the pin table for M9 Task 02 (`docs/m9-implementation-tasks.md`).
Every upstream input is named by an exact version, a commit or a SHA-256, and a
licence. Nothing is fetched by a build or at application start. Only
`cargo xtask fetch-tools` (and the build commands that call it),
`cargo xtask gamepad-db`, `cargo xtask message-table` and
`cargo xtask unicode-tables` download, and each file is checked against its
SHA-256 before it is unpacked or used.

The pins of SDL3, FAudio, DXVK, vkd3d-proton, DXVK-NVAPI, Mesa, Wine Mono,
FFmpeg, NASM and CMake that `xtask` downloads by (version, URL, SHA-256, folders, and the
hashes of the staged DLLs and the licences) are in `xtask/deps.toml` (D1083),
with those of the two texts tables are generated from (D1115, D1116).
Its header says what else changes with a version. The table below repeats the
archives' SHA-256, and `cargo test -p xtask` fails when the two differ.

Snapshot: 2026-11-07. "Latest" means the newest stable (non-prerelease, not
yanked) release at that time, selected by version number, not by upload order.

## 1. Pins

| Input | Pinned version | Source and identity | Licence | Consumer | Status |
|---|---|---|---|---|---|
| SDL3 | 3.4.20 (`release-3.4.20`) | GitHub archive; commit `f00dc919ca35b9756316e86c4777392de442f9b2`; archive SHA-256 `5cb56d4223a41283f3c2baf6f1263fba171692409ae405a50417a7c8e7e28deb` | Zlib | built by `cargo xtask sdl-build` with minwine's verified patches (§5, D497); bindings `sdl3-sys` 0.7.3 (§1a); always linked (D228) | fetched, verified, patched and built: `sdl3.pc` 3.4.20, Wayland on, X11 and PipeWire off (D1600), static (§5) |
| SDL3 source, crates.io | `sdl3-src` 3.4.20 | crate SHA-256 `dc5181b85760f18170dbc15b27b00d5aaaa003058bb14333ec7dd280665ef3a4`; same tree as the SDL archive (checked file for file, only `examples/` and `test/` omitted) | Zlib | equivalent source; not a Cargo dependency yet | verified equal to the upstream tag |
| FAudio | 26.11 | GitHub archive; commit `0c423758079863fc3044ba26dd00fc89c41f469e`; archive SHA-256 `8fcd197678ad1ab5c95f0901c3770d8d76c1d8b1da819f6873db599807ad7d03`; `LICENSE` (1,054 bytes) SHA-256 `18325126e220d6898c4a8d1e3896a7b8c0e10e15b9d08bc6630f403bf4981215` | Zlib | inside `xaudio2_9.dll`, which it mixes for (Task 34, D221, D1601) | fetched, verified and compiled for both widths by `cargo xtask guest-dlls` (14 core sources and its Media Foundation WMA decoder, D1602, linked static into the DLL); checked by `cargo xtask faudio-check`; licence vendored byte-identical as `guest-dlls/xaudio2_9/FAudio-LICENSE.txt` (§5) |
| DXVK | 3.2.1 (`v3.2.1`, commit `83247ae`) | GitHub release asset `dxvk-3.2.1.tar.gz`, 18,671,440 bytes, SHA-256 `18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c` (equal to GitHub's digest); the five `x64/` DLLs' hashes in `xtask/deps.toml` and `docs/m10-evidence/dxvk/README.md`; the five `x32/` DLLs' in `xtask/deps.toml` (D1170) | Zlib (`docs/third-party/dxvk/`: the tag's `LICENSE`, vendored because the release asset has none, and `SOURCE.txt`, D823) | minwine's Direct3D 8 to 11 and DXGI, loaded unmodified from System32 (D762) | fetched by `cargo xtask fetch-tools`, staged into `target/guest/system32` by `cargo xtask dxvk-stage` (each DLL and the licence hash-checked), the licence into `target/guest/licenses/dxvk` |
| vkd3d-proton | 3.2 (`v3.2`, commit `16ff748bd71a8662ac993fdf66f79370357608c4`) | GitHub release asset `vkd3d-proton-3.2.tar.zst`, 5,739,576 bytes, SHA-256 `48c7bec7ce0846d045d97998a66a9d1a34bc7643ef6dae75a3cb81e810d08d9b` (equal to GitHub's digest); the two `x64/` DLLs' hashes in `xtask/deps.toml` and `docs/m10-evidence/vkd3d-proton/README.md` | LGPL-2.1-or-later (`docs/third-party/vkd3d-proton/`: the tag's `LICENSE` and `COPYING`, and `SOURCE.txt`, the source pointer) | minwine's Direct3D 12, loaded unmodified from System32 as separate DLLs (D765) | fetched by `cargo xtask fetch-tools` (unpacked with `tar --zstd`), staged into `target/guest/system32` by `cargo xtask vkd3d-stage` (each DLL and licence file hash-checked), the licence into `target/guest/licenses/vkd3d-proton` |
| DXVK-NVAPI | 0.9.3 (`v0.9.3`, commit `9c0f214cb66b543ed6604ef04c29fde98832dc77`) | GitHub release asset `dxvk-nvapi-v0.9.3.tar.gz`, 6,547,960 bytes, SHA-256 `284033c38e463ba31d40466d650d0c411df6f64bbf8ed3d19c9ca0cadf31dfd3` (equal to GitHub's digest); `x64/nvapi64.dll`, 2,080,782 bytes, SHA-256 `b22c6acdbae08a4ff97fe846e55afb40d9730a6eec7026bfbe54bcf96607c42d`; `x64/nvofapi64.dll`, 1,409,038 bytes, SHA-256 `85f563bb7367ada7b54b6fb492c09b833fc377a397d167f396f3d9050c81f6a7`; `x32/nvapi.dll`, SHA-256 `f0ef0a3dfe69bed7d1564820eaa805d838199c1bb8af4f36e7fde99a85e74ba8` (D1170) | MIT (`docs/third-party/dxvk-nvapi/`: the asset's `LICENSE`, and `SOURCE.txt`) | NVIDIA's `nvapi64.dll` and `nvofapi64.dll` over DXVK and vkd3d-proton, loaded unmodified from System32 on a host with an NVIDIA card (D848, D1080) | fetched by `cargo xtask fetch-tools` into its own `target/deps/dxvk-nvapi-v0.9.3` (the archive has no top folder), staged into `target/guest/system32` by `cargo xtask nvapi-stage` (each DLL and the licence hash-checked), the licence into `target/guest/licenses/dxvk-nvapi`; the archive's `x64/nvapi64-tests.exe` (SHA-256 `0215e665f04ef60786f269e1ec3560db6c8966209e556d4a204dbcb1c9966dfa`) only runs from there, by `cargo xtask nvapi-check` |
| Mesa | 26.3.2 (`mesa-26.3.2`; source commit `fe31263565d032d238c603d0997ef5486e7ad02d`, named by `GL_VERSION`), built by mesa-dist-win 26.3.2 (commit `f26f614b1ffee396d64ed483c1d62d722fe759e8`) | GitHub release asset `mesa3d-26.3.2-release-msvc.7z`, 66,302,820 bytes, SHA-256 `c84f03ab5732298821e9d72c9d459f5301a1f1a98ce9a195f0e5fabfc8056d08` (equal to GitHub's digest); of its `x64/`, `opengl32.dll` SHA-256 `3dee2306041540295002b30bb483ef6f48e34560426ce4d0eb56775e7c81fb87` and `libgallium_wgl.dll` SHA-256 `147042aa7180b59697a026632c6e69f0a041a74d041a68332d281f787435f4cf`; of its `x86/` (D1149), `opengl32.dll` SHA-256 `3718ed9b74718a5ef3f991293bbf715b8aa987ec0a66761d260e4be921796845` and `libgallium_wgl.dll` SHA-256 `6ad09a13ef02ec8c2f491fc9709ea5acb204bc17babeec8788e468959968a7df` | MIT and the other licences of Mesa's `docs/license.rst`, Apache-2.0 with LLVM exceptions (LLVM), Zlib (zlib), MIT (DirectX-Headers, mesa-dist-win's scripts): `docs/third-party/mesa/`, whose `SOURCE.txt` says what was read and what is inferred | minwine's OpenGL and WGL, loaded unmodified from System32, on Vulkan through Zink (D546, D1087) | fetched by `cargo xtask fetch-tools`, which unpacks only those four DLLs with the pinned CMake; staged into `target/guest/system32` and `target/guest/syswow64` by `cargo xtask mesa-stage` (each DLL and licence file hash-checked), the licences into `target/guest/licenses/mesa`; all are in the package and the compatibility tool (D1088, D1149) |
| Wine Mono | 11.3.0 (`wine-mono-11.3.0`, commit `17dd911a3ea04f21d7e4a8dcbff580ad520607eb`) | GitHub release asset `wine-mono-11.3.0-x86.tar.xz`, 39,412,620 bytes, SHA-256 `54a1b0111c3fe4b785eae688af94d27e64995707ad648b6fee8000381b80d298` (equal to GitHub's digest and to dl.winehq.org's copy); the 2,929 staged files together, `tree_sha256` `894012dc57a00046b23ca64cc00773fdfb913b970f707484811dd625140c3fd7`; source archive `wine-mono-11.3.0-src.tar.xz`, 306,872,028 bytes, SHA-256 `9f4f03285fbeed484980efbb1eba1c19069244aea401d2ff1585e3990782edf7` (GitHub's digest, not downloaded) | MIT, Ms-PL, Apache-2.0, BSD, zlib and others; LGPL-2.1-or-later for Wine's debug-output helper in four DLLs and `support/dotnetfakedlls.inf`: `docs/third-party/wine-mono/`, whose `SOURCE.txt` says which text belongs to what. 17 files under the GPL or without a licence are left out (D1620) | .NET Framework programs, started by minwine's own `mscoree.dll` (D1621); the C# test programs' compiler | fetched by `cargo xtask fetch-tools`, staged unmodified into `target/guest/mono` by `cargo xtask mono-stage`, the licences into `target/guest/licenses/wine-mono`; in the package and the compatibility tool as `guest/mono` |
| FFmpeg | 9.1 | release archive `https://ffmpeg.org/releases/ffmpeg-9.1.tar.gz`, SHA-256 `a7a5c7219a9232e2017f7584922b50e96c1d6d7b55737184f94e394a229d13c7` (detached signature checked once against FFmpeg's release key `FCF986EA15E6E293A5644F10B4322F04D67658D8`) | LGPL-2.1-or-later (no `--enable-gpl`, no `--enable-nonfree`) | `crates/media` through `ffmpeg-next` 9.1.0 / `ffmpeg-sys-next` 9.1.1 (D945, D1004, D1005, D1007): Media Foundation's decoding | built unmodified by `cargo xtask ffmpeg-build` (`xtask/src/ffmpeg.rs`, `FFMPEG_CONFIGURE`) into `target/deps/ffmpeg-9.1-install`: five shared libraries `avutil`, `avcodec`, `avformat`, `swscale`, `swresample` with the `_minwine` suffix and an `$ORIGIN` RUNPATH, `--disable-everything` plus demuxers asf and mov, decoders wmv2, wmav2, wmapro (D1602), h264 and aac, their parsers and `h264_mp4toannexb`; configured with a neutral prefix so no host path is embedded (D1008); shipped in the package's `lib/` with `LICENSE.md`, `COPYING.LGPLv2.1`, `CREDITS` and the configure line under `licenses/ffmpeg/` (D1008) |
| NASM | 3.02 | release archive `https://www.nasm.us/pub/nasm/releasebuilds/3.02/nasm-3.02.tar.gz`, SHA-256 `f504227b2f529e658d41629075f0503b38d67d790af345f34eba4af60c6a5998` (hashed locally; upstream publishes no digest) | BSD-2-Clause | FFmpeg's x86 assembly (D1003) | built by `cargo xtask nasm-build` into `target/deps/nasm-3.02-install` (`nasm -v` checked); build tool only, nothing of it ships |
| CMake | 4.4.5 | `cmake-4.4.5-linux-x86_64.tar.gz`, SHA-256 `ed85135c5a5135b45e50423cb406dea04ca3338da0b8ef3c9ede963559680be0` (equal to the upstream `cmake-4.4.5-SHA-256.txt`) | BSD-3-Clause | builds SDL and FAudio; unpacks Mesa's `.7z` (`cmake -E tar`, D1087) | fetched, verified, runs (`cmake version 4.4.5`) |
| SDL_GameControllerDB | commit `01af257a606ebec9b932f274129c383873bbda67` (2026-11-26) | `https://github.com/mdqinc/SDL_GameControllerDB`; `gamecontrollerdb.txt` (616,066 bytes) SHA-256 `70215ee73f266b91e863fe42bd798bd5a1cee471932748c6660d9c9b97b96c7c`; `LICENSE` (884 bytes) SHA-256 `97f35b302b361680ec1e891e95d2d52097bb95abff361434916d99dc1305f127` | Zlib | `sys`'s gamepad part, through `SDL_AddGamepadMapping` (D454, D455) | fetched and verified by `cargo xtask gamepad-db`; its 753 `platform:Linux` lines vendored as the generated `crates/sys/data/gamecontrollerdb-linux.txt`, the licence beside it (`--check` regenerates and compares) |
| Windows system message texts | MicrosoftDocs/win32, commit `bc82a65f74ef2c4f2f44a3d7db5f7cfebfdc3583` | 20 Markdown pages, ten of "System Error Codes" and ten of "COM Error Codes"; each page's SHA-256 in `xtask/deps.toml` and `docs/third-party/win32-messages/SOURCE.txt`; `LICENSE` SHA-256 `7183ef9749eb9b75e710a81a4c812a9405cc184f087500581a973e5929ac3f5e`, `ThirdPartyNotices` SHA-256 `d45b694be4373592e745f6c46b3f20b8465a1e2fb9c648b1e9b19de2843ac22b` | CC BY 4.0 (`docs/third-party/win32-messages/`) | `FormatMessage` with `FORMAT_MESSAGE_FROM_SYSTEM`, through `crates/win32-messages` (D1115) | extracted, changed and written to `crates/win32-messages/src/table.rs` by `cargo xtask message-table`; the pages are not in the repository; the notice ships with kernelbase.dll |
| RFC 3454 | December 2002 | `https://www.rfc-editor.org/rfc/rfc3454.txt`, SHA-256 `eb722fa698fb7e8823b835d9fd263e4cdb8f1c7b0d234edf7f0e3bd2ccbb2c79` | the RFC's copyright statement (`docs/third-party/unicode-text/`) | nameprep's tables in `crates/rtl` (D1116) | converted by `cargo xtask unicode-tables` into `crates/rtl/src/unicode_data.rs`; the notice ships with ntdll.dll |
| Linux kernel (reference) | 7.3.3 (stable, 2026-11-06) | kernel.org `releases.json` | GPL-2.0 | host baseline (D216, D222) | pinned as reference; host runs 7.3.1-1-cachyos |
| Rust toolchain | 1.100.1 (repo pin) | `rust-toolchain.toml` | MIT / Apache-2.0 | everything | moved from 1.97.0 on 2026-12-01 for stable custom allocators (D622) |
| llvm-mingw | 20261006 (repo pin) | `docs/decisions/README.md` | per project | guest DLLs and test programs; its i686 compiler, `llvm-dlltool -m i386` and i686 import libraries for the SysWOW64 DLLs and `// arch: x86` programs (D1126, D1129) | unchanged; latest is 20261104 (see §4) |
| Rust target `i686-pc-windows-gnu` | the Rust toolchain's (1.100.1) | `rust-toolchain.toml` `targets`, installed by `rustup toolchain install` | MIT / Apache-2.0 | the 32-bit guest DLLs in `target/guest/syswow64` (D1126, D1129) | added 2026-12-16 for M11's WoW64 slice 1 |

The archive hashes are of the files as downloaded from the GitHub tag
archives. GitHub regenerates tag archives on request, so a later mismatch means
the upstream archive changed. The commit SHA is then the identity to check.

## 1a. Rust bindings (D227)

Where a maintained crate exists, the code uses it rather than hand-written FFI.

| Facility | Crate | Version | Licence | Notes |
|---|---|---|---|---|
| SDL3 | `sdl3-sys` | 0.7.3+SDL-3.4.20 (`=0.7.3`) | Zlib | pre-generated bindings; `use-pkg-config`, `link-static` |
| io_uring | `io-uring` | 0.7.15 | MIT OR Apache-2.0 | ring setup and opcode probe |
| every system call of `sys` that `rustix` wraps (files, descriptors, memory, futexes, pidfd, eventfd, inotify, memfd, sockets, PTYs, terminal window size and flush, `getrandom`, ...) | `rustix` | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | linux_raw backend; features `std`, `event`, `fs`, `mm`, `net`, `param`, `pipe`, `process`, `pty`, `rand`, `stdio`, `termios`, `thread`, `time` (D724) |
| signal dispositions and `_exit`; `clone3`, `tgkill`, `close_range`, `rt_sigprocmask`, `execve`, `arch_prctl`, `getxattrat`, `sync_file_range`, `getrusage`; OFD range locks; robust pthread mutexes; `raise` in `sys::tty`'s tests | `libc` | 0.2.191 | MIT OR Apache-2.0 | no stable `rustix` wrapper (D724) |
| `tcgetattr` and `tcsetattr` (`sys::tty`), with glibc's `struct termios` | `libc` | 0.2.191 | MIT OR Apache-2.0 | `rustix` wraps them, but its `Termios` cannot carry glibc's whole structure, which the console record stores; open (D724) |
| FAudio | none on crates.io | — | — | hand-declared in `guest-dlls/xaudio2_9/src/faudio/imports.rs` from the pinned headers, over `nt_types::abi`'s structures, whose layouts the build checks against the headers at both widths (`guest-dlls/xaudio2_9/faudio-layout.c`; Task 34, D1601) |

## 1b. Manifest parsing (D313)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `xmlparser` | 0.13.6 (`=0.13.6`, `default-features = false`) | crates.io; crate SHA-256 `66fee0b777b0f5ac1c69bb06d361268faafa61cd4682ae064a171c16c433e9e4` | MIT OR Apache-2.0 | `crates/manifest`, so the host runtime and the guest DLLs (the guest workspace's first crates.io dependency); `xtask`'s `vk-gen`, which reads the Vulkan registry with it (D754; default features, no new package) | `#![no_std]`, core only, no dependencies; a pull tokenizer that expands and fetches no entities. The namespace handling and limits are `crates/manifest`'s |

## 1c. Text output (D385)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `cosmic-text` | 0.19.0 (`=0.19.0`, `default-features = false`, features `std`, `swash`) | crates.io; crate SHA-256 `be17b688510d934ce13f48a2beba700e11583e281e0fda99c22bb256a14eda73` | MIT OR Apache-2.0 | `crates/text`, so the host runtime only (never a guest DLL) | Pure Rust. With `fontconfig` off, fontdb scans the font folders itself, so no C library is linked. Shaping is harfrust; rasterizing is swash. |
| `zeno` | 0.3.3 (`=0.3.3`, `default-features = false`, features `eval`, `std`) | crates.io; crate SHA-256 `6df3dc4292935e51816d896edcd52aa30bc297907c26167fec31e2b0c6a32524` | Apache-2.0 OR MIT | `crates/text` (D439): GetGlyphOutline's bitmaps; `crates/gdiplus` (D744): GDI+'s anti-aliased polygon coverage | swash's own rasterizer, already in cosmic-text's closure at this version; a direct dependency so a glyph's transformed outline can be filled. Adds no package to `Cargo.lock`. |
| `harfrust` | 0.5.2 (`=0.5.2`, `default-features = false`) | crates.io; crate SHA-256 `9da2e5ae821f6e96664977bf974d6d6a2d6682f9ccee23e62ec1d134246845f9` | MIT | `crates/text` (D752): usp10's ScriptShape, one item in one face | cosmic-text's shaper, already in its closure at this version; a direct dependency so an item is shaped in the realized face alone with Uniscribe's flags (direction, script, cluster level, ZWJ context, ligature features). Adds no package to `Cargo.lock`. |
| `unicode-bidi` | 0.3.18 (`=0.3.18`, `default-features = false`, feature `hardcoded-data`) | crates.io; crate SHA-256 `5c1cb5db39152898a79168971543b1cb5020dff7fe43c8dc468b0885f5e29df5` | MIT OR Apache-2.0 | `crates/uniscribe` (D752): ScriptItemize's UAX #9 levels over UTF-16 | Already in cosmic-text's closure; now direct. Adds no package. |
| `unicode-script` | 0.5.9 (`=0.5.9`, `default-features = false`) | crates.io; crate SHA-256 `aa04c955db05429d464c74d495c1ee677e1866e783a4c3747f9c0cef7756cabf` | MIT OR Apache-2.0 | `crates/uniscribe` (D752): UAX #24 scripts and minwine's `eScript` table; `xtask` (`unicode-tables` reads the scripts through it) and `crates/rtl`'s tests (D1279) | Already in the closure; now direct. Adds no package. `crates/rtl` has the generated table, not the crate; the data's licence ships (`docs/third-party/unicode-text/LICENSE-UNICODE`). |
| `unicode-linebreak` | 0.1.5 (`=0.1.5`, `default-features = false`) | crates.io; crate SHA-256 `3b09c83c3c29d37506a3e260c08c03743a6bb66a9cd432c6934ab501a190571f` | Apache-2.0 | `crates/uniscribe` (D752): ScriptBreak's UAX #14 soft breaks | Already in the closure; now direct. Adds no package. |
| `unicode-segmentation` | 1.13.3 (`=1.13.3`, `default-features = false`) | crates.io; crate SHA-256 `c6f5d3c3b1bf09027a88a6bc961fc00497d651009560b5463668dc81b0fa87a8` | MIT OR Apache-2.0 | `crates/uniscribe` (D752): UAX #29 grapheme clusters and word bounds | Already in the closure; now direct. Adds no package. |

Its closure adds 37 crates.io packages, pinned by `Cargo.lock`:
- bitflags, bytemuck, bytemuck_derive, core_maths;
- font-types 0.11 and 0.12, fontdb, harfrust;
- libm, linebender_resource_handle, log, memmap2, once_cell;
- proc-macro2, quote, rangemap;
- read-fonts 0.37 and 0.41, rustc-hash, self_cell;
- skrifa 0.40 and 0.44, slotmap, smallvec, smol_str, swash;
- syn, sys-locale, tinyvec, ttf-parser;
- unicode-bidi, unicode-ident, unicode-linebreak, unicode-script,
  unicode-segmentation;
- yazi, zeno.

The five D752 rows add no package to `Cargo.lock`; the `unsafe` lines of
their `src/` at these versions: harfrust 22, unicode-bidi 1, the other
three 0. `crates/uniscribe` is `no_std` with `alloc` and runs on the host
only (D752 §1: usp10's guest DLL has no global allocator, D682).

libc is already pinned in §1a. Their licences are MIT, Apache-2.0, Zlib
or Unicode-3.0, alone or as alternatives. self_cell is "Apache-2.0 OR
GPL-2.0-only" and is used under Apache-2.0.

## 1d. PNG icon images (D441) and JPEG pictures (D1490)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `zune-png` | 0.5.2 (`=0.5.2`, `default-features = false`) | crates.io; crate SHA-256 `5a321146329f7617ba0a5b26982cba45b7ce78163135aba78be25850aefcea80` | MIT OR Apache-2.0 OR Zlib | `crates/nt-layer` (`cursors::png`) and `crates/gdiplus` (`png`, D744), so the host runtime only (never a guest DLL) | Decodes PNG images in icon and cursor resources, which come from the guest; its `PngEncoder` (no feature needed) is GDI+'s PNG encoder for GdipSaveImageToFile (D744), adding no package. Features off: `sse` (SIMD paths not needed at 256 x 256 pixels) and `std` (only runtime CPU detection and `std::error::Error`); `log` stays off. The chunk checks, size limit and dropped ancillary chunks are minwine's (D441). The user chose it over `png` 0.18.1 on 2026-11-25. |
| `zune-jpeg` | 0.5.19 (`=0.5.19`, `default-features = false`) | crates.io; crate SHA-256 `e39092388c778273591853da532df6a144145767ed5e4f7ab7c909e1bd59ca15` | MIT OR Apache-2.0 OR Zlib | `crates/automation` (`jpeg`), so oleaut32.dll, in both widths | Decodes the JPEG files of `OleLoadPicture`. `no_std` with `alloc`, for which oleaut32 has a global allocator (D1490). Features off: `x86` and `neon` (SIMD paths), `scaled`, `std`, `log`; `arith` stays off (Windows refuses arithmetic coding). The limits of size are minwine's. The user approved it on 2026-12-27. |

Their closure adds 5 crates.io packages to `Cargo.lock`, and nothing else
(`zune-jpeg` and `zune-core` to `guest-dlls/Cargo.lock` and `fuzz/Cargo.lock`):

| Crate | Version | Crate SHA-256 | Licence | `unsafe` lines | Pulled by |
|---|---|---|---|---|---|
| `zune-png` | 0.5.2 | `5a321146329f7617ba0a5b26982cba45b7ce78163135aba78be25850aefcea80` | MIT OR Apache-2.0 OR Zlib | 12 | `nt-layer` |
| `zune-jpeg` | 0.5.19 | `e39092388c778273591853da532df6a144145767ed5e4f7ab7c909e1bd59ca15` | MIT OR Apache-2.0 OR Zlib | 224 | `automation` |
| `zune-core` | 0.5.6 | `7a0c9618cb48dd637f299644aee840956c4e0a4c758e53740bed4f0a780c595a` | MIT OR Apache-2.0 OR Zlib | 10 | zune-png and zune-jpeg (no features) |
| `zune-inflate` | 0.2.54 | `73ab332fe2f6680068f3582b16a24f90ad7096d5d39b974d1c0aff0125116f02` | MIT OR Apache-2.0 OR Zlib | 0 | zune-png (`zlib` only) |
| `simd-adler32` | 0.3.10 | `3a219298ac11a56ea9a6d2120044824d6f01aeb034955e7af7bc16858527deea` | MIT | 36 | zune-inflate's `zlib` (no default features) |

The `unsafe` counts are the lines of each crate's `src/` that contain the
word, at these versions.

## 1f. crypt32's and wintrust's DER (D739)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `der` | 0.8.3 (`=0.8.3`, `default-features = false`) | crates.io; crate SHA-256 `6a996a108feb8b427a6e12fcf6af4aa83409b79d72c15337d7741368131ee004` | Apache-2.0 OR MIT | `crates/certs`, so crypt32.dll and wintrust.dll | DER headers and lengths, read strictly; no features (no `alloc`, `oid` or `derive`). Already in both lockfiles through `rsa`, `ecdsa` and `spki`; now direct. Newest version on 2026-12-07. |
| `const-oid` | 0.10.3 (`=0.10.3`, `default-features = false`) | crates.io; crate SHA-256 `be95d4a884358a21a199689323c29e9256b4a1b315e22f183d155422041d3a9a` | Apache-2.0 OR MIT | `crates/certs` | Object identifiers checked and printed in dotted form (`ObjectIdentifierRef`), no `db`. Already in both lockfiles; now direct. Newest version on 2026-12-07. |

They add no package to either `Cargo.lock`. The `unsafe` lines of their
`src/` at these versions: `der` 9, `const-oid` 3. `x509-cert` 0.3.1
and `cms` 0.3.0-rc.2 were considered and not taken (D739 item 7: their
owned types allocate through `Global`, and their re-encodings are not the
bytes Windows verifies). `crates/certs`' tests also use the already pinned
`sha1`, `sha2`, `md-5`, `rsa`, `crypto-bigint`, `p256` and `p384` as
dev-dependencies.

The CLI uses `rsa`, `crypto-bigint`, `sha1` and `sha2` at the same versions,
with `crates/certs`, to check Valve's signature on `Steam.dll` (D1184).

## 1g. winhttp's HTTP and TLS (D750)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `hyper` | 1.13.1 (`=1.13.1`, `default-features = false`, features `client`, `http1`) | crates.io; crate SHA-256 `0b4103e2402359816f712c8d94e2258d6a1af36030e67bdec27448b22526eb0c` | MIT | `crates/http` (package `http-client`), so the host runtime only (never a guest DLL) | The HTTP/1.1 client state machine. minwine implements its runtime traits (`rt::Read`, `rt::Write`, `rt::Timer`, `rt::Executor`) on its own io_uring reactor; no hyper-util, no tokio runtime. hyper requires `tokio` with only its `sync` feature (below). |
| `http` | 1.6.0 (`=1.6.0`, `default-features = false`, features `std`) | crates.io; crate SHA-256 `a07dc2d082802d1782faa5b3c8ac252f3a4fc89f51e76c3f37dc2d1a5b857c05` | MIT OR Apache-2.0 | `crates/http` | Request and response types. |
| `http-body` | 1.1.0 (`=1.1.0`, `default-features = false`) | crates.io; crate SHA-256 `ca2a8f2913ee65f60facd6a5905613afaa448497a0230cc41ce022d93290bc2c` | MIT | `crates/http` | The body trait (`poll_frame`). |
| `http-body-util` | 0.1.5 (`=0.1.5`, `default-features = false`) | crates.io; crate SHA-256 `23169fe34a5fbcdd3f3862e78fb9b6fccd5f02a6dc6f732547005d45631ce71c` | MIT | `crates/http` | `Full`, the request body. |
| `bytes` | 1.12.2 (`=1.12.2`, `default-features = false`, features `std`) | crates.io; crate SHA-256 `776dfebd015e2d8732c684a2c71003674ccb49457b539b9e82151ba38e96dd7c` | MIT | `crates/http` | Body frames. |
| `rustls` | 0.23.48 (`=0.23.48`, `default-features = false`, features `aws_lc_rs`, `std`, `tls12`) | crates.io; crate SHA-256 `86c8de8f13bac4bb046743409c751e2343621c0293a805c143ede57c5c95c3f8` | Apache-2.0 OR ISC OR MIT | `crates/http` | TLS 1.2 and 1.3 through the sans-I/O `ClientConnection`; no `logging`. |
| `aws-lc-rs` | 1.19.0 (through rustls' `aws_lc_rs`) | crates.io; crate SHA-256 `048006790404103c488e6c5616b3e7e702a71292aadda08e8f7698a9e0d2eb53` | ISC AND (Apache-2.0 OR ISC) | rustls | The crypto provider (rustls' default; ring's provider is deprecated in rustls 0.23.48, D750 item 1). |
| `aws-lc-sys` | 0.47.0 | crates.io; crate SHA-256 `8bfbe32ac36b3c428696ce315464181bc4029d689fd58e3f2a4e58c252242f52` | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) | aws-lc-rs | Builds AWS-LC (C) with the host C compiler through the `cc` crate and pregenerated x86_64 Linux bindings. On this platform it needs no CMake, NASM, Perl or Go: a clean build with only `cc`, `gcc`, `as`, `ar` and `ld` (and a shell) on `PATH` succeeded on 2026-12-07. The `cmake` crate below is compiled but not run. |
| `rustls-native-certs` | 0.8.5 (`=0.8.5`, `default-features = false`) | crates.io; crate SHA-256 `4a073f5dc7469f984c52ad2752b63b0807745133b6de880b7b64c1ac4c48aec4` | Apache-2.0 OR ISC OR MIT | `crates/http` | The host's CA bundle (openssl-probe's paths, `SSL_CERT_FILE`, `SSL_CERT_DIR`), D750 item 7. |
| `rcgen` | 0.14.12 (`=0.14.12`, `default-features = false`, features `aws_lc_rs`, `crypto`) | crates.io; crate SHA-256 `583c44c2a24fa99b42f798a62fb22a13ec819d1d381d58a424453ebfda8e724e` | MIT OR Apache-2.0 | `crates/http`'s tests only (dev-dependency) | A test CA and server certificates generated inside the tests; no PEM. |

Each is the newest stable release on 2026-12-07. Their closure adds these
crates.io packages to `Cargo.lock` that are built on this host:
- through the client: `atomic-waker` 1.1.2, `futures-core` 0.3.34,
  `httparse` 1.10.1, `itoa` 1.0.19, `pin-project-lite` 0.2.19,
  `tokio` 1.54.1 (feature `sync` only: no runtime, I/O driver or timer;
  required by hyper 1.x, accepted by the user on 2026-12-07, D751),
  `try-lock` 0.2.5, `want` 0.3.2;
- through TLS: `rustls-pki-types` 1.16.0, `rustls-webpki` 0.103.17,
  `untrusted` 0.9.0, `openssl-probe` 0.2.2;
- build-time only, through aws-lc-sys: `cc` 1.13.0, `cmake` 0.1.58,
  `dunce` 1.0.5, `find-msvc-tools` 0.1.17, `fs_extra` 1.3.0,
  `jobserver` 0.1.35, `shlex` 2.0.1;
- test-only, through rcgen: `yasna` 0.6.0, `time` 0.3.55, `time-core`
  0.1.9, `deranged` 0.5.9, `num-conv` 0.2.2, `powerfmt` 0.2.1.

Their licences are MIT, Apache-2.0, ISC, BSD-3-Clause, MIT-0 or CC0-1.0,
alone or as alternatives. `Cargo.lock` also lists packages that are never
built here: rustls-native-certs' Windows and macOS back ends (`schannel`,
`security-framework`, `core-foundation` and their `-sys` crates, the
`windows-*` crates) and the optional dependencies of rcgen's unused
features (`x509-parser` and its parsers, `ring`). `bitflags`, `libc`,
`once_cell`, `smallvec`, `subtle` and `zeroize` were already pinned.
`guest-dlls/Cargo.lock` gains only the `winhttp` package (no crates.io
package).

Rejected (D750 item 1): `ureq` 3.6.0 (its own blocking transport outside
the reactor; the user's call of 2026-12-07), `hyper-util` and a tokio
runtime, `hyper-rustls`, `tokio-uring`/`monoio`/`compio` (a ring per
thread), `ring` 0.17.14 as the provider (deprecated in rustls 0.23.48),
`rustls-rustcrypto` (alpha), `native-tls` (OpenSSL at run time),
`webpki-roots` (a compiled-in bundle that ages with the binary).

## 1h. The Vulkan registry (D754, D763)

A generator input, never committed, never downloaded by a build:
`cargo xtask vk-gen <vk.xml>` refuses any other file, and its output,
`crates/nt-types/src/vulkan/table.rs`, is committed. It also writes
`crates/nt-types/src/vulkan/layouts.rs` (D1160) and the i686 thunks of
`vulkan-1.dll` (D1165). After a new pin, run `vk-gen --compile <include dir of the
same version>`, which needs llvm-mingw and writes `vulkan-layouts.txt` and
`vulkan-commands.txt` in `crates/nt-types/tests/data`, and review their changes and
`vulkan-unconverted.txt`'s.

| Input | Pinned version | Source and identity | Licence | Consumer |
|---|---|---|---|---|
| `vk.xml` (Vulkan-Headers' registry) | 1.4.363 (D763; was 1.3.275, D754) | Vulkan-Headers commit `6802bb4733b63ed5efd3adb308a6c885ef180ea1`, `registry/vk.xml`, SHA-256 `55ec60950cfb18c3575dcf5fd52741b2bb70eb1e466408f803a91049973ee6fb`: the same file as DXVK 3.2.1's `include/vulkan` submodule and Arch's `vulkan-headers` 1.4.363 (`/usr/share/vulkan/registry/vk.xml`) | Apache-2.0 OR MIT | `cargo xtask vk-gen` (the command table of `vulkan-1.dll` and the host, D754) |

The host's Vulkan loader, `libvulkan.so.1`, is not linked: `sys` opens it
with `dlopen` at the first Vulkan call (D754), so a host without it runs
everything but Vulkan.

## 1i. MSI packages (D885, D920)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `msi` | 0.11.1 (`=0.11.1`, default features) | crates.io; crate SHA-256 `d152e3015f63c656d51617047e0516ffa055874fc11e7bdbda83b7a96cb84354` | MIT | `crates/msi-package`, so the host only (never a guest DLL) | Reads a Windows Installer database: summary information, string pool, tables and streams, through `cfb`. Its writer is used only by the crate's tests, to build packages. Cabinets are not read by it: `crates/cab`'s reader (zune-inflate, §1d) decodes them; `cabinet.dll` and `setupapi.dll` use the same one (D1627, D1629). The `cab` crate is not used (D885). |

Its closure adds 21 crates.io packages to `Cargo.lock`. The 11 below are compiled on
Linux. The other 10 (`wasm-bindgen` and its macro, macro-support and shared crates, `js-sys`,
`bumpalo`, `futures-task`, `futures-util`, `slab`, `rustversion`) come through `web-time`'s
`js-sys` dependency, which applies only to `wasm32` targets. The lock file records them; they
are never built here.

| Crate | Version | Crate SHA-256 | Licence | `unsafe` lines | Pulled by |
|---|---|---|---|---|---|
| `msi` | 0.11.1 | `d152e3015f63c656d51617047e0516ffa055874fc11e7bdbda83b7a96cb84354` | MIT | 0 | `msi-package` |
| `cfb` | 0.16.0 | `fef29b910ef2b9dbecc60168d1568d643c633b0518af970c17e83bd5f6e2c94f` | MIT | 0 | msi |
| `byteorder` | 1.5.1 | `34fb07aac3b9f547c7af8dc897dfe73c10847b6c71130c364bdd7891d979c816` | Unlicense OR MIT | 40 | msi |
| `encoding_rs` | 0.8.44 | `89253175e704ab869b04f9db224d38630e0211a53841a79181deae0889e169f5` | (Apache-2.0 OR MIT) AND BSD-3-Clause | 193 | msi (the database code page) |
| `uuid` | 1.29.3 | `3c14b15dffa2f4bd712103e857140aa04a4f2ff6e955c77d7eb8e53ee02a3b64` | Apache-2.0 OR MIT | 25 | msi, cfb |
| `fnv` | 1.0.7 | `3f9eec918d3f24069decb9af1554cad7c880e2da24a9afd88aca000531ab82c1` | Apache-2.0 / MIT | 0 | cfb |
| `web-time` | 1.1.0 | `5a6580f308b1fad9207618087a65c04e7a10bc77e02c8e84e9b00dd4b12fa0bb` | MIT OR Apache-2.0 | 0 | cfb |
| `core_detect` | 1.0.0 | `7f8f80099a98041a3d1622845c271458a2d73e688351bf3cb999266764b81d48` | MIT/Apache-2.0 | 7 | encoding_rs |
| `multiversion_no_op` | 1.0.0 | `743fb55ba31b18fb1ecef6bdc9aa2743314978ac084044301a7eee33fb99a20d` | Apache-2.0 OR MIT | 0 | encoding_rs (proc-macro) |
| `scopeguard` | 1.2.0 | `94143f37725109f92c262ed2cf5e59bce7498c01bcc1502d7b9afe439a4e9f49` | MIT OR Apache-2.0 | 4 | encoding_rs |
| `simdutf8` | 0.1.5 | `e3a9fe34e3e7a50316060351f37187a3f546bce95496156754b601a5fa71b76e` | MIT OR Apache-2.0 | 142 | encoding_rs |

The `unsafe` counts are the lines of each crate's `src/` that contain the
word, at these versions. `msi` and `cfb` have none. D885 expected `cfb` 0.17; `msi` 0.11.1
requires 0.16 (D920).

## 1j. MSI SQL (D923)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `sqlparser` | 0.64.0 (`=0.64.0`, `default-features = false`, `features = ["std"]`) | crates.io; crate SHA-256 `92e0d273b4f8ddd14a35ed36862acbc9cc96cec578e36ee1881a9d42e0e0f2c8` | Apache-2.0 | `crates/msi-package`, so the host only (never a guest DLL) | Parses the SELECT of an `msi.dll` view with `GenericDialect`; `msi-package`'s `query` module evaluates it over the package's tables (D923). Its manifest forbids `unsafe_code` and its `src/` has no `unsafe`. The default `recursive-protection` feature (the `recursive` and `stacker` crates) is off; the parser's recursion limit bounds depth. |

Its one dependency, `log` 0.4.34 (crate SHA-256 in `Cargo.lock`), was already in `Cargo.lock`, so
the closure adds one package.

`uuid` 1.29.3 (§1i, already in the `msi` closure) is also a direct dev-dependency of
`msi-package`, pinned `=1.29.3` with no default features: the install fixture's package code
goes through `SummaryInfo::set_uuid` (D925). It adds no package to `Cargo.lock`.

## 1k. The FSR 4 provider's xz download (D1024)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `lzma-rs` | 0.3.0 (`=0.3.0`, `default-features = false`) | crates.io; crate SHA-256 `297e814c836ae64db86b36cf2a557ba54368d03f6afcd7d947c266692f71115e` | MIT | `crates/cli`, `minwine fsr4 install` only (never a guest DLL, never the runtime) | Unpacks the pinned xz file of `amdxcffx64.dll` 4.1.1 (D1022) after its SHA-256 is checked; the DLL's SHA-256 is checked after. Pure Rust, no C build. It has no default features; `enable_logging` (env_logger, log), `stream` and `raw_decoder` stay off. The download itself goes through `http-client` (§1g). |

Its closure adds 3 crates.io packages to `Cargo.lock`; `byteorder` 1.5.1
(§1i) was already there.

| Crate | Version | Crate SHA-256 | Licence | `unsafe` lines | Pulled by |
|---|---|---|---|---|---|
| `lzma-rs` | 0.3.0 | `297e814c836ae64db86b36cf2a557ba54368d03f6afcd7d947c266692f71115e` | MIT | 0 | `cli` |
| `crc` | 3.4.0 | `5eb8a2a1cd12ab0d987a5d5e825195d372001a4094a0376319d5a0ad71c1ba0d` | MIT OR Apache-2.0 | 0 | lzma-rs (the xz CRC32 and CRC64 checks) |
| `crc-catalog` | 2.5.0 | `217698eaf96b4a3f0bc4f3662aaa55bdf913cd54d7204591faa790070c6d0853` | MIT OR Apache-2.0 | 0 | crc |

## 1l. Wayland for the wl_shm presenter and the KDE output order (D1031, D1032, D1035)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `wayland-client` | 0.31.15 (`=0.31.15`, `default-features = false`, features `system`, `dlopen`) | crates.io; crate SHA-256 `e3c36a0f861ad76d0901f2800b46321410d9f73f2ea88aac0650d86c32688073` | MIT | `crates/sys`, `sdl::shm_present::wayland` and `sdl::output_order` (D1035) | The presenter's connection on SDL's `wl_display` (`Backend::from_foreign_display`), its own event queue, `wl_shm` pools and buffers, requests on SDL's `wl_surface`. Core protocol only; no `log` (no C shim), no `wayland-protocols`. |
| `wayland-sys` | 0.31.11 (`=0.31.11`, `default-features = false`, features `client`, `dlopen`) | crates.io; crate SHA-256 `d8eab23fefc9e41f8e841df4a9c707e8a8c4ed26e944ef69297184de2785e3be` | MIT | `crates/sys`, the same module and `sdl::output_order` (D1035) | Named only for `is_lib_available()`, checked before the foreign backend is made. `dlopen`: `libwayland-client.so.0` is loaded at run time, nothing is linked. |
| `wayland-scanner` | 0.31.11 (`=0.31.11`, no features) | crates.io; crate SHA-256 `338e30461b3a2b67d70eb30a6d89f8e0c93a833e07d2ae89085cd070c4a00ac0` | MIT | `crates/sys`, `sdl::output_order` (D1035) and `sdl::bars` (D1228) | Build-time proc macro: generates `kde_output_order_v1`'s interface and client code from the vendored XML below. Already in the lock as wayland-client's own scanner; held at the version wayland-client 0.31.15 uses. |
| `wayland-protocols` | 0.32.13 (`=0.32.13`, `default-features = false`, features `client`, `staging`, `unstable`) | crates.io; crate SHA-256 `23d0c813de3daa2ed6520af85a3bd49b0e722a3078506899aa9686fea58dc4b6` | MIT | `crates/sys`, `wayland` (D1647, D1649) | The protocols of minwine's own windows. Generated at build time by the `wayland-scanner` above; it adds only itself to the lock. |
| `xkbcommon-dl` | 0.4.2 (`=0.4.2`, no features) | crates.io; crate SHA-256 `d039de8032a9a8856a6be89cea3e5d12fdd82306ab7c94d74e6deab2460651c5` | MIT | `crates/sys`, `wayland::xkb` (D1649) | The declarations of libxkbcommon's functions, for the keymaps of minwine's own windows. `libxkbcommon.so.0` is loaded at run time, as SDL does; without it there are no own windows. |
| `xcursor` | 0.3.12 (`=0.3.12`, no features) | crates.io; crate SHA-256 `083a6e8d274c0502e7dc9b37f9bc26fdaf666efc9002c38815ea50d19a179aac` | MIT | `crates/sys`, `wayland::cursor` (D1649) | Finds and reads the cursor theme's files, for a compositor without `wp_cursor_shape_manager_v1` (gamescope). It adds only itself to the lock. |
| `xkeysym` | 0.2.1 | crates.io; crate SHA-256 `b9cc00251562a284751c9973bace760d86c0276c471b4be569fe6b068ee97a56` | MIT OR Apache-2.0 OR Zlib | xkbcommon-dl | The keysyms' names, constants only. |

The vendored protocol (D1035):

| File | Origin | SHA-256 | Licence | Consumer |
|---|---|---|---|---|
| `crates/sys/protocols/kde-output-order-v1.xml` | plasma-wayland-protocols 1.16.0, copied unchanged from the crate `wayland-protocols-plasma` 0.3.12 (crate SHA-256 `2b6d8cf1eb2c1c31ed1f5643c88a6e53538129d4af80030c8cabd1f9fa884d91`), `plasma-wayland-protocols/src/protocols/kde-output-order-v1.xml` | `fb7800fa589309d918f16db202d4f95b0632932bda017c0969bdaca21ee28290` | MIT-CMU (`SPDX-FileCopyrightText: 2022 Xaver Hugl`, kept in the file) | `wayland-scanner`, for `sdl::output_order` |
| `crates/sys/protocols/LICENSES/MIT-CMU.txt` | the same package, `plasma-wayland-protocols/LICENSES/MIT-CMU.txt` | `577bcdce29392adc2d1eb2233d999589e2950bd0ea5aa5e6525568794571fead` | the licence text | — |
| `crates/sys/protocols/viewporter.xml` | copied unchanged from the pinned SDL 3.4.20 source, `wayland-protocols/viewporter.xml` | `d5da5c61107c53062c7a73093bd72676a0d643fa04eb1867411126600a75fc54` | MIT (Collabora, 2013-2016; the text is in the file) | `wayland-scanner`, for `sdl::bars` (D1228) |

`wayland-scanner` adds no package to `Cargo.lock`: it was already there
for wayland-client.

D1032's closure added 8 crates.io packages to `Cargo.lock`; `libloading`,
`once_cell`, `rustix`, `bitflags`, `smallvec`, `log`, `memchr`,
`proc-macro2` and `quote` were already there.

| Crate | Version | Crate SHA-256 | Licence | `unsafe` occurrences in `src` | Pulled by |
|---|---|---|---|---|---|
| `wayland-client` | 0.31.15 | `e3c36a0f861ad76d0901f2800b46321410d9f73f2ea88aac0650d86c32688073` | MIT | 1 | `sys` |
| `wayland-backend` | 0.3.17 | `38a91b4eaddff87b1cd1074985e3713da4af2c49742d1b356b2c01670a67a078` | MIT | 212 | wayland-client (the libwayland backend) |
| `wayland-sys` | 0.31.11 | `d8eab23fefc9e41f8e841df4a9c707e8a8c4ed26e944ef69297184de2785e3be` | MIT | 37 | `sys`, wayland-backend |
| `wayland-scanner` | 0.31.11 | `338e30461b3a2b67d70eb30a6d89f8e0c93a833e07d2ae89085cd070c4a00ac0` | MIT | 3 | wayland-client (proc macro, build time); `sys` since D1035 |
| `quick-xml` | 0.41.0 | `e660451e55124f798a69a5af3f49ccfbefbd41910eefd25caf2393e1f3473ec1` | MIT | 9 | wayland-scanner (build time) |
| `dlib` | 0.5.3 | `ab8ecd87370524b461f8557c119c405552c396ed91fc0a8eec68679eab26f94a` | MIT | 15 | wayland-sys (`dlopen`) |
| `downcast-rs` | 1.2.1 | `75b325c5dbd37f80359721ad39aca5a29fb04c89279657cffdda8736d0c0b9d2` | MIT/Apache-2.0 | 0 | wayland-backend |
| `scoped-tls` | 1.0.1 | `e1cf6437eb19a8f4a6cc0f7dca544973b0b78843adbfeb3683d1a94a0024a294` | MIT/Apache-2.0 | 2 | wayland-backend (`client_system`) |

## 1m. xtask's pins file (D1083)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `toml` | 1.2.3 (`=1.2.3`, `default-features = false`, features `parse`, `serde`) | crates.io; crate SHA-256 `26b1f26e9485c1fa43ee89fe76e9f3fb9e2e52bb227f8594b4d687496b83d073` | MIT OR Apache-2.0 | `xtask` only (never the runtime, never a guest DLL, not in the package) | Reads `xtask/deps.toml` into typed fields. `display` is off, so there is no TOML writer. |
| `serde` | 1.0.229 (`=1.0.229`, `default-features = false`, features `derive`, `std`) | crates.io; crate SHA-256 `4148590afebada386688f18773da617792bf2ef03ffc1e4cbd2b1d45b023e0ba` | MIT OR Apache-2.0 | `xtask` only, as a direct dependency | The derived `Deserialize` of those types. Already in `Cargo.lock` at this version, so it adds no package. |

The closure adds 5 crates.io packages to `Cargo.lock`; `serde_core` was
already there.

| Crate | Version | Crate SHA-256 | Licence | Pulled by |
|---|---|---|---|---|
| `toml` | 1.2.3+spec-1.1.0 | `26b1f26e9485c1fa43ee89fe76e9f3fb9e2e52bb227f8594b4d687496b83d073` | MIT OR Apache-2.0 | `xtask` |
| `toml_datetime` | 1.1.3+spec-1.1.0 | `173f25c883cd2176a2d8212155638c0a60d484a9d84546d270866f40f56b6e49` | MIT OR Apache-2.0 | toml |
| `toml_parser` | 1.1.7+spec-1.1.0 | `0bb28d6e049a9766c3bd91a8326e6179f5b132dec87906bb97018ef7a2f3431a` | MIT OR Apache-2.0 | toml |
| `serde_spanned` | 1.1.3 | `9c187e0a369471c550af028cba56d4f4fa2a489ad28151ae95a4d340a2a8b782` | MIT OR Apache-2.0 | toml |
| `winnow` | 1.0.5 | `8c3b93199df0ab874cdf0c6a94f0a0dc3423fe41f1cafb62b8bd7b1deb277aef` | MIT | toml, toml_parser |

## 1n. Unicode normalization data (D1116)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `unicode-normalization` | 0.1.26 (`=0.1.26`, `default-features = false`, feature `std`) | crates.io; crate SHA-256 `75cd3fb03d5288b3ba9a1ee103ac7e9cbb59f0b03d64f8ddfcc04dd42758a85d` | MIT OR Apache-2.0; its data Unicode-3.0 | `xtask` (`unicode-tables` reads the decompositions and combining classes through it); `crates/rtl`'s tests, which compare with it | Never in the runtime or a guest DLL: `crates/rtl` has its own code over the generated tables. Unicode 18.0.0. Its dependency `tinyvec` was already in `Cargo.lock`, so it adds one package. The data's licence ships (`docs/third-party/unicode-text/LICENSE-UNICODE`). |

## 1o. PipeWire (D1600)

| Crate | Version | Source and identity | Licence | Consumer | Notes |
|---|---|---|---|---|---|
| `pipewire` | 0.10.1 (`=0.10.1`, `default-features = false`) | crates.io; crate SHA-256 `bde71084c4e25959d68f1ea54daa75e5ecdb338e5caf0b5510143b79baa32d5c` | MIT | `crates/sys`, `audio` | minwine's sound: the only audio backend. Links the system's `libpipewire-0.3.so.0` at load time; the library is not pinned and not shipped. No version feature is on, so only functions every 0.3 and 1.x library has are used. |

Building it needs the system's PipeWire headers (`libpipewire-0.3-dev`) and
libclang (`libclang-dev`), which `pipewire-sys` and `libspa-sys` read through
bindgen; libclang was already needed for FFmpeg's bindings (D1007).
`PKG_CONFIG_LIBDIR` points at the pinned SDL (§5), so `.cargo/config.toml`
gives them the library's name and its usual header folders with
`SYSTEM_DEPS_LIBPIPEWIRE_*` and `SYSTEM_DEPS_LIBSPA_*`. A system that keeps
the headers elsewhere sets `SYSTEM_DEPS_LIBPIPEWIRE_INCLUDE` and
`SYSTEM_DEPS_LIBSPA_INCLUDE` in its environment.

The closure adds 22 crates.io packages to `Cargo.lock`. `bindgen`, `nom` and
`shlex` are second versions beside the ones other crates use. Only
`pipewire`, `pipewire-sys`, `libspa`, `libspa-sys`, `nom` and
`cookie-factory` are linked into minwine; the rest runs at build time.

| Crate | Version | Crate SHA-256 | Licence | Pulled by |
|---|---|---|---|---|
| `annotate-snippets` | 0.11.5 | `710e8eae58854cdc1790fcb56cca04d712a17be849eeb81da2a724bf4bae2bc4` | MIT OR Apache-2.0 | bindgen |
| `anstyle` | 1.0.15 | `6c7a9e344b352bef7873e51ff425c2f90d5aa2a252db2b84289c93ff30beb3d7` | MIT OR Apache-2.0 | annotate-snippets |
| `bindgen` | 0.72.1 | `993776b509cfb49c750f11b8f07a46fa23e0a1386ffc01fb1e7d343efc387895` | BSD-3-Clause | libspa-sys, pipewire-sys (build time) |
| `cfg-expr` | 0.20.11 | `edd44d82755fb9210fb10d9daf8dd7e522da0efe1d5f263cffc5db07725663ff` | MIT OR Apache-2.0 | system-deps |
| `cookie-factory` | 0.3.3 | `9885fa71e26b8ab7855e2ec7cae6e9b380edff76cd052e07c683a0319d51b3a2` | MIT | libspa |
| `either` | 1.19.0 | `0e9c71c2167ca323c882b99918929403426e2373ea17242ff5653e0d5e1058be` | MIT OR Apache-2.0 | itertools |
| `equivalent` | 1.0.3 | `00d174d5400e5e8fd687ad1049e2f578285fa914201b1af7e8b112a4546bd826` | Apache-2.0 OR MIT | indexmap |
| `hashbrown` | 0.17.2 | `735eaa21a6a5ffb2e84362faaeb90c05ba8e19797ca30428478cb6ea3a4921bc` | MIT OR Apache-2.0 | indexmap |
| `heck` | 0.5.0 | `2304e00983f87ffb38b55b444b5e3b60a884b5d30c0fca7d82fe33449bbe55ea` | MIT OR Apache-2.0 | system-deps |
| `indexmap` | 2.15.0 | `79f7d9f3c5adb32b20c91a75e49ba642d67cf8a0c3df7432e685f2bfefa14b78` | Apache-2.0 OR MIT | toml |
| `itertools` | 0.13.0 | `413ee7dfc52ee1a4949ceeb7dbc8a33f2d6c088194d9f922fb8318faf1f01186` | MIT OR Apache-2.0 | bindgen |
| `libspa` | 0.10.1 | `882f7427e7989dcc9d388b7f05c4630390a1d7696f9ffa469cd4a7a48f0b4c40` | MIT | pipewire |
| `libspa-sys` | 0.10.1 | `3b6e17bdaf63ed0d5e4144022624032b41fd9733112e8c74ac26fc9bf1291924` | MIT | libspa, pipewire |
| `nom` | 8.0.0 | `df9761775871bdef83bee530e60050f7e54b1105350d6884eb0fb4f46c2f9405` | MIT | libspa |
| `pipewire` | 0.10.1 | `bde71084c4e25959d68f1ea54daa75e5ecdb338e5caf0b5510143b79baa32d5c` | MIT | `sys` |
| `pipewire-sys` | 0.10.1 | `9ce653f53e63e5b93853218092ee9a8906a5d082c92f3f1db26316955dd63ce0` | MIT | pipewire |
| `shlex` | 1.3.0 | `0fda2ff0d084019ba4d7c6f371c95d8fd75ce3524c3cb8fb653a3023f6323e64` | MIT OR Apache-2.0 | bindgen |
| `system-deps` | 7.0.8 | `396a35feb67335377e0251fcbc1092fc85c484bd4e3a7a54319399da127796e7` | MIT OR Apache-2.0 | the build scripts of libspa, libspa-sys and pipewire-sys |
| `target-lexicon` | 0.13.5 | `adb6935a6f5c20170eeceb1a3835a49e12e19d792f6dd344ccc76a985ca5a6ca` | Apache-2.0 WITH LLVM-exception | cfg-expr |
| `toml_writer` | 1.2.0+spec-1.1.0 | `009dbb7700f11c55ef83aebbe4c0e9cf1f1ac0844bd8d6f00dc38f302026e13a` | MIT OR Apache-2.0 | toml, for system-deps |
| `unicode-width` | 0.2.3 | `ca718471876992059f251e33aafc334346ada08042b7661dd1fe313a9bced557` | MIT OR Apache-2.0 | annotate-snippets |
| `version-compare` | 0.2.2 | `0d4a1f349e2ec5ca1ec3dcaa1baae4dac542a45b9d7ea1778f88ab1ed96e48c9` | MIT | system-deps |

## 1e. CI-only test inputs (D477, D511)

Downloaded only inside a GitHub Actions job, never on a development host,
never committed, and never used by a build, a test or minwine itself.

| Input | Pinned version | Source and identity | Licence | Consumer | Status |
|---|---|---|---|---|---|
| VB-CABLE (VB-Audio Virtual Cable, virtual audio driver) | Driver Pack 46 (listed by the vendor as 1.29 MB, NOV 2026) | `https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip` (the vendor's page `https://vb-audio.com/Cable/`); 1,324,680 bytes, archive SHA-256 `bc44e8974191a5a2427d6c979e2dab08dbb09925f3f435dfa2f0ba3e45b6eb90` (no vendor checksum exists; printed by the pin run 46185779708 on 2026-11-28 and pinned here and in the workflow's `VBCABLE_ZIP_SIZE`/`VBCABLE_ZIP_SHA256`); the files the install uses, pinned by SHA-256 in `VBCABLE_FILES` from the same run: `vbMmeCable64_win10.inf` `cecf9181b6c85842d707330efc594824a749a1d9e01db46eba0e60e72f0a66ee`, `vbaudio_cable64_win10.cat` `5d24c17858b49ad83bb856c66c24c5c2aecdb89cbaae2f8179c15d351124fa9f` (signed by Microsoft Windows Hardware Compatibility Publisher, EKU 1.3.6.1.4.1.311.10.3.5, WHQL), `vbaudio_cable64_win10.sys` `7ebcbbe7004d185f7b29613cd27fdc2dd71c1712224b767a74d2f66bdc33a7ef`, `vbaudio_cable64arm_win10.sys` `85c217af826c2e1d478b52afc7c2248889c8478030d44e8134bd4c23b8915216` | donationware: free for end users and personal use, a licence needed for professional or business use; minwine is a personal project (the user's decision of 2026-11-28, D511), so the free use applies | `.github/workflows/m9-inherit-windows.yml` with `audio=vbcable`: M9 Task 32's and 33's native runs from r4 on (D511) | fetched and checked only inside CI, never on a development host, never committed; installed with Windows' SetupAPI and newdev only (no devcon), no certificate trusted |
| Scream (virtual audio driver) | 4.0 (tag `4.0`, commit `aa11ca9127c52dbd84879547ce6609b4ba02522a`, released 2022-09-17) | `https://github.com/duncanthrax/scream/releases/download/4.0/Scream4.0.zip`, 614,427 bytes; archive SHA-256 `fa33e25f9a46c61e4e0cd83362c51c3d2a45c6fe4091aad7507e240e40f1a520` (printed by the pin run 46173812177 on 2026-11-28 after the blob ids matched; the releases API gives no digest for this asset); the files the install uses are checked against their git blob ids at the tag: `Install/driver/x64/Scream.inf` `bb917a70696959a2fd7a3047525658c0526b860c` (LF form), `Install/driver/x64/Scream.sys` `3520d98e7c5478a2ac6fe8ac84aff0bc05f95639`, `Install/driver/x64/scream.cat` `4310f041f6128bcb90d547d0315f561c3f90a600`, `Install/helpers/devcon-x64.exe` `ae9a38963a779c1b0f79b3d51d309a6ed42a2e42` | MS-PL | none since D511 (was `.github/workflows/m9-inherit-windows.yml` with `audio=scream`: M9 Task 32's native runs r2 and r3, D477 item 2, D508) | **retired** (D511, 2026-11-28): run r3 (46177838678) showed its catalog's and driver's signer certificate (Sectigo, expired 2023-07-06) "not within its validity period", the install hung and no endpoint appeared; the workflow no longer fetches it |

VB-CABLE's x64 Windows 10 driver package is installed the way `devcon
install vbMmeCable64_win10.inf VBAudioVACWDM` does it, through SetupAPI and
newdev called from the job's PowerShell (D511). Its catalog's signer and
EKUs are recorded (`1.3.6.1.4.1.311.10.3.5` is WHQL,
`1.3.6.1.4.1.311.10.3.5.1` attestation signing): run r3 shows
CodeIntegrity event 3085 ("will disable WHQL driver enforcement for this
boot session") on `windows-2025`, so an attestation-signed driver loads
today, and an image that enforces WHQL could refuse it; that refusal would
be recorded as the run's outcome. Since D508 the job also records,
read-only, the device's service and PnP state, the signatures' status
messages, the CodeIntegrity (3084/3085 since boot), Kernel-PnP and System
log entries, test signing, Secure Boot and memory integrity, then restarts
the audio services and polls for an endpoint for up to 60 s. Nothing on the
runner's security settings is changed; the runner user's microphone
consent for desktop programs is set to Allow, a per-user privacy setting
on an ephemeral runner (D511).

## 2. Cryptography for Tasks 36–38 (selected; Task 36's set fixed by D580, D586 and D590; Task 37's by D609; Task 38's by D617, its allocator by D623)

The plan requires mature, permissively licensed primitives and no hand-written
cryptography. The selection is the RustCrypto family (D238). It is pure Rust,
uses MIT or Apache-2.0 (BSD-3-Clause for the two curve crates), and has no C
build. Each crate is pinned at its newest published version, release
candidates included even where a stable version exists (the user's rule of
2026-11-30, D580; this replaces the earlier "highest stable version"). The
first set was resolved and type-checked with Rust 1.97.0 in a scratch crate
(102 packages, `cargo check` clean); Task 36's crates were built `no_std`
without an allocator for `x86_64-pc-windows-gnu` with `panic = "abort"` in a
scratch crate on 2026-11-30 (D580 item 5, logs in `target/m9/task-36/s1/`),
and the SHA-3 family's crates the same way after the move to build 26100
(D590 item 3, logs in `target/m9/task-36/s2a/`). crates.io was read again
that day: every Task 36 crate below is its newest release. Task 37's crates
were read on crates.io on 2026-12-01 (each its newest release and newest
stable, no newer release candidate) and built the same way (D609 item 4,
logs in `target/m9/task-37/s1/`); they share `cipher` 0.5.2, `aead` 0.6.1
and `crypto-common` 0.2.2 with `aes` 0.9.4, with no trait-version conflict.
Task 38's crates were read on crates.io on 2026-12-01 (each its newest
release; `p192` and `p224` have no 0.14 stable, so their 0.14.0-rc.15 are
taken) and built the same way, allocator-free for every crate but `rsa`,
`dsa` and `crypto-primes`, which need `alloc` (D617 item 5, logs in
`target/m9/task-38/s1/`); they share `digest` 0.11.3, `crypto-common`
0.2.2, `hybrid-array` 0.4.15, `sha3` 0.12.0 and `zeroize` 1.9.2 with the
crates above, with no trait-version conflict. `sha2` 0.11.2 is now yanked on
crates.io; Task 38's slice 2a moved both lockfiles to 0.11.3 (D617, D624).

| Crate | Version | Licence | Use | Task |
|---|---|---|---|---|
| `digest` | 0.11.3 | MIT OR Apache-2.0 | shared digest and MAC traits | 36 |
| `sha1` | 0.11.0 | MIT OR Apache-2.0 | SHA1 | 36 |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 | SHA256, SHA384, SHA512 (0.11.2 yanked; moved by Task 38 slice 2a, D617, D624); also nt-layer, which names large file security descriptors in the prefix by their SHA-256 (D937) | 36 |
| `md-5` | 0.11.0 | MIT OR Apache-2.0 | MD5 | 36 |
| `md2` | 0.11.0 | MIT OR Apache-2.0 | MD2 (legacy, in the 26100 matrix) | 36 |
| `md4` | 0.11.0 | MIT OR Apache-2.0 | MD4 (legacy, in the 26100 matrix) | 36 |
| `sha3` | 0.12.0 | MIT OR Apache-2.0 | SHA3-256, SHA3-384, SHA3-512 (D590) | 36 |
| `shake` | 0.1.0 | MIT OR Apache-2.0 | SHAKE128, SHAKE256 (D590) | 36 |
| `cshake` | 0.2.1 | MIT OR Apache-2.0 | CSHAKE128, CSHAKE256, and KMAC128/256 composed over it (D590 item 2) | 36 |
| `hmac` | 0.13.0 | MIT OR Apache-2.0 | HMAC (`HmacReset`; `SimpleHmacReset` for HMAC-SHA3, D590) | 36 |
| `cmac` | 0.8.0 | MIT OR Apache-2.0 | AES-CMAC | 36 |
| `ghash` | 0.6.0 | Apache-2.0 OR MIT | AES-GMAC's GHASH | 36 |
| `aes` | 0.9.4 | MIT OR Apache-2.0 | AES block cipher (AES-CMAC and AES-GMAC; Task 37's ciphers) | 36, 37 |
| `pbkdf2` | 0.13.0 | MIT OR Apache-2.0 | PBKDF2 (feature `hmac`) | 36 |
| `hkdf` | 0.13.0 | MIT OR Apache-2.0 | dev-dependency only: cross-checks the HKDF composition, since Windows takes PRKs and PRFs `hkdf` cannot (D586 item 2) | 36 (tests) |
| `zeroize` | 1.9.2 | Apache-2.0 OR MIT | wiping states and temporaries; every crate above with a `zeroize` feature takes it (D586) | 36 |
| `kbkdf` | 0.1.0-rc.1 | MIT OR Apache-2.0 | dev-dependency only: cross-checks the SP 800-108 composition, whose run-time output length `kbkdf` cannot take (D580 item 2) | 36 (tests) |
| `cipher` | 0.5.2 | MIT OR Apache-2.0 | block/stream cipher and mode traits (D609) | 37 |
| `des` | 0.9.0 | MIT OR Apache-2.0 | DES, 3DES, 3DES_112, DESX's core (D609) | 37 |
| `rc2` | 0.9.0 | MIT OR Apache-2.0 | RC2 with its effective key length (D609) | 37 |
| `rc4` | 0.2.0 | MIT OR Apache-2.0 | RC4 (D609) | 37 |
| `cbc` | 0.2.1 | MIT OR Apache-2.0 | CBC mode (D609) | 37 |
| `ecb` | 0.2.1 | MIT OR Apache-2.0 | ECB mode (D609) | 37 |
| `cfb-mode` | 0.9.1 | MIT OR Apache-2.0 | full-block CFB (D609) | 37 |
| `cfb8` | 0.9.1 | MIT OR Apache-2.0 | 8-bit CFB (D609) | 37 |
| `ctr` | 0.10.1 | MIT OR Apache-2.0 | CTR keystreams of the GCM and CCM compositions (D609 item 3) | 37 |
| `cbc-mac` | 0.2.0 | MIT OR Apache-2.0 | not used: CCM's CBC-MAC is `cbc` with a zero IV (D614 item 4) | — |
| `chacha20` | 0.10.2 | MIT OR Apache-2.0 | ChaCha20, through `chacha20poly1305` (D614 item 3) | 37 |
| `poly1305` | 0.9.1 | Apache-2.0 OR MIT | Poly1305, through `chacha20poly1305` (D614 item 3) | 37 |
| `xts-mode` | 0.6.0 | MIT | XTS-AES (D609) | 37 |
| `aes-kw` | 0.3.1 | MIT OR Apache-2.0 | `BCRYPT_AES_WRAP_KEY_BLOB`, RFC 3394 (D609, D610 item 5) | 37 |
| `aead` | 0.6.1 | MIT OR Apache-2.0 | trait crate of `chacha20poly1305` (and the dev-dependency AEAD crates) | 37 |
| `aes-gcm` | 0.11.1 | Apache-2.0 OR MIT | dev-dependency only: cross-checks the GCM composition, since chained calls stream data the one-shot crate cannot take (D609 item 2) | 37 (tests) |
| `ccm` | 0.6.1 | Apache-2.0 OR MIT | dev-dependency only: cross-checks the CCM composition (D609 item 2) | 37 (tests) |
| `chacha20poly1305` | 0.11.0 | Apache-2.0 OR MIT | CHACHA20_POLY1305, one-shot (26100 refuses its chained calls, D614 item 3) | 37 |
| `rsa` | 0.10.0 | MIT OR Apache-2.0 | RSA and RSA_SIGN (features `pkcs1v15`, `hazmat`; needs `alloc`, D617 item 4) | 38 |
| `dsa` | 0.7.0 | Apache-2.0 OR MIT | DSA (feature `hazmat`; needs `alloc`) | 38 |
| `crypto-primes` | 0.7.2 | Apache-2.0 OR MIT | RSA primes; primality tests of the FIPS 186 DSA parameter composition | 38 |
| `crypto-bigint` | 0.7.11 | Apache-2.0 OR MIT | constant-time modular exponentiation for finite-field DH (D617 item 3) | 38 |
| `elliptic-curve` | 0.14.3 | Apache-2.0 OR MIT | ECDH (feature `ecdh`), SEC1 points | 38 |
| `ecdsa` | 0.17.0 | Apache-2.0 OR MIT | ECDSA, r ‖ s | 38 |
| `p256` | 0.14.0 | Apache-2.0 OR MIT | NIST P-256 | 38 |
| `p384` | 0.14.0 | Apache-2.0 OR MIT | NIST P-384 | 38 |
| `p521` | 0.14.0 | Apache-2.0 OR MIT | NIST P-521 | 38 |
| `k256` | 0.14.0 | Apache-2.0 OR MIT | secP256k1 | 38 |
| `bp256`, `bp384` | 0.14.0 | Apache-2.0 OR MIT | brainpoolP256r1/t1, brainpoolP384r1/t1 | 38 |
| `p224`, `p192` | 0.14.0-rc.15 | Apache-2.0 OR MIT | nistP224, nistP192 and their aliases | 38 |
| `primeorder`, `primefield` | 0.14.0 | Apache-2.0 OR MIT | the other named curves, defined from their published parameters (D617 item 3) | 38 |
| `ml-dsa` | 0.1.2 | Apache-2.0 OR MIT | ML-DSA-44/65/87, and Composite-ML-DSA's ML-DSA half | 38 |
| `ml-kem` | 0.3.4 | Apache-2.0 OR MIT | ML-KEM-512/768/1024, and Composite-ML-KEM's ML-KEM half | 38 |
| `signature` | 3.0.0 | Apache-2.0 OR MIT | signer and verifier traits | 38 |
| `rand_core` | 0.10.1 | MIT OR Apache-2.0 | the RNG traits Task 35's entropy source implements | 38 |
| `x25519-dalek` | 3.0.0 | BSD-3-Clause | curve25519 agreement and Composite-ML-KEM `768-X25519` (no RustCrypto X25519 crate) | 38 |

Task 36's crates are taken with `default-features = false` (the hash crates'
defaults enable `alloc`) and their `zeroize` features, as dependencies of
`crates/cng`, which the guest `bcrypt.dll` links; their transitive crates
(`block-buffer`, `cfg-if`, `cmov`, `cpubits`, `cpufeatures`,
`crypto-common`, `ctutils`, `dbl`, `hybrid-array`, `inout`, `keccak`,
`polyval`, `sponge-cursor`, `typenum`, `universal-hash`) are all MIT OR
Apache-2.0. No RustCrypto crate offers KMAC; it is composed over `cshake`
(D590 item 2). `concat-kdf` 0.1.0 needs `digest` 0.10 and is not used; SP
800-56A concatenation, SP 800-108 counter mode, the TLS PRFs, CAPI_KDF and
AES-GMAC are compositions over these crates (D580 item 3). Task 37's crates
are taken with `default-features = false` and their `zeroize` features
(`xts-mode` has none); GCM, CCM and ChaCha20-Poly1305 are compositions over
`aes`/`chacha20`, `ctr`, `ghash`/`cbc-mac`/`poly1305`, and DESX over `des`
(D609 item 3). Task 38's rows above were re-checked on 2026-12-01 (D617):
`rsa` moved from 0.9.10 to 0.10.0 (on `crypto-bigint`, no `num-bigint-dig`),
`ed25519-dalek` left (no EdDSA in the 26100 matrix), and the curve, DSA,
ML-DSA and ML-KEM crates joined; finite-field DH, the FIPS 186 DSA
parameters, the named curves without a crate, HashML-DSA and the composite
algorithms are compositions over them (D617 item 3). Slice 3 (D626) names `ecdsa`'s `der` feature in the
workspace (already enabled through `bp256`/`bp384`) for the composite
signatures' DER encoding, and uses `digest`'s `XofFixedWrapper` over `shake`
for SHAKE in PSS and OAEP; no crate is added. `rsa` and `dsa` need
`alloc`, which `bcrypt.dll` did not have: the user decided D617 item 4 on
2026-12-01, and bcrypt.dll's `#[global_allocator]` is now `ptr::Heap`,
process-heap blocks wiped before they are freed, on the stable allocator
API of Rust 1.100.1 (D622, D623). oleaut32.dll has the other one, for
zune-jpeg (D1490).
Task 38's slice 2a (D624) added to `crates/cng`, and so to both lockfiles,
`rsa`, `crypto-bigint` (feature `alloc` too), `elliptic-curve`, `ecdsa`,
`p256`, `p384`, `p521`, `k256`, `bp256`, `bp384` (features `arithmetic`
and `ecdsa`: without the latter the brainpool curves have no
`ecdsa::EcdsaCurve` implementation, which the orphan rule keeps minwine
from writing, and it enables `ecdsa`'s `der`, which pulls `der` and
`const-oid` without `alloc`), `p224`, `p192`, `x25519-dalek`, `signature`
and `rand_core`, crates.io re-read on 2026-12-01 with a generic client
(every version still the newest, `target/m9/task-38/s2/cratesio/`); their
transitive crates (`base16ct`, `const-oid`, `crypto-primes`,
`curve25519-dalek` and its build-time `curve25519-dalek-derive`, `der`,
`ff`, `group`, `primefield`, `primeorder`, `rfc6979`, `sec1`, `subtle`,
`wnaf`) are Apache-2.0 OR MIT, MIT OR Apache-2.0 or BSD-3-Clause
(`target/m9/task-38/s2/crates-licences.txt`). `cargo tree -e features`
(`target/m9/task-38/s2/bcrypt-tree-features.txt`) shows no `std`,
`getrandom`, `pem`, `pkcs8` or `serde` feature; `alloc` only through `rsa`,
`crypto-bigint` and `zeroize`. Slice 2b (D625) added `dsa` 0.7.0
(`hazmat`), `crypto-primes` 0.7.2, `primefield` and `primeorder` 0.14.0 (the
23 curves without their own crate), `ml-kem` 0.3.4 (`zeroize`) and `ml-dsa`
0.1.2 (`zeroize`, `alloc`), each still its newest release on 2026-12-01
(`target/m9/task-38/s2b/cratesio/`); the lockfiles gained `dsa`, `kem`
0.3.0 and `module-lattice` 0.2.4 as built crates and `pkcs8`, `spki` and
`base64ct` as optional entries that `cargo tree` shows unbuilt; the only
`std` feature in bcrypt.dll's tree is a build-time one (`semver` under
`curve25519-dalek`'s build script). The composites need no further crate
(D617 item 3).

These enter `Cargo.lock` (the host workspace's and `guest-dlls/Cargo.lock`)
with the first crate that uses them, so no unused dependency is added early.
Task 36 records the lock entries and the test vectors that check them
(D583). `sha3`, `shake` and `cshake` (with `keccak` and `sponge-cursor`)
joined both lockfiles in slice 2b with the hash objects (D592). Task 37's
`cipher`, `des`, `rc2`, `rc4`, `cbc`, `ecb`, `cfb-mode`, `cfb8`, `xts-mode`
and `aes-kw` joined both lockfiles in its slice 2a with the cipher keys
(D613; crates.io re-read on 2026-12-01 with a generic client, every version
still the newest, no newer release candidate; `cargo tree -e features` shows
no `alloc`, `std`, `getrandom` or `block-padding` feature, and `bcrypt.dll`
has no allocator symbol). Slice 2b added `ctr` 0.10.1 (GCM's and CCM's
counters) and `chacha20poly1305` 0.11.0 (CHACHA20_POLY1305 itself, since
26100 refuses chained calls on it, D614 item 3; `default-features = false`,
`zeroize`, pulling `chacha20`, `poly1305` and `aead` without `alloc` or
`getrandom`) to `crates/cng`, and `aes-gcm` 0.11.1 and `ccm` 0.6.1 as
dev-dependencies (D614); crates.io re-read on 2026-12-01, each the newest
release, no newer release candidate. `cbc-mac` is not used (CCM's CBC-MAC
is `cbc` with a zero IV).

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
  last, because the index lists upload order, not version order. From
  2026-11-30 the rule is the newest release, release candidates included
  (D580); for Task 36's crates that is the newest stable release except
  `kbkdf` (0.1.0-rc.1).
- **Rust toolchain: not changed.** The repo pins 1.97.0. The stable channel
  publishes 1.99.1. A toolchain bump changes the clippy baseline of the whole
  workspace and needs its own task. (Later: M9 Task 38 moved the pin to
  1.100.1 on 2026-12-01, D622.)
- **llvm-mingw: not changed.** The repo pins 20261006; the latest is 20261104.
  The guest DLLs and their base and import checks must be revalidated after a
  bump, so it is a separate task.

## 5. The SDL build

`cargo xtask sdl-build` does the whole step: it fetches and verifies CMake and
SDL (as `fetch-tools` does), applies minwine's patches (below), configures with
the pinned CMake, builds with Ninja, installs into `target/deps/sdl3-3.4.20`,
and checks that the installed `sdl3.pc` names 3.4.20. SDL is always linked
(D228), so this step must run before any build of the workspace, on the
development host and in CI.

**minwine's patches (D497, D1100, D1105).** SDL is built from the verified archive with
committed patches, each checked against its own SHA-256 before use (D1026's
second patch was removed by D1033, with the GLES renderer it fixed, and D497's
by D1600, with SDL's PipeWire driver):

| Patch | SHA-256 | What it changes |
|---|---|---|
| `xtask/patches/sdl-3.4.20-wayland-released-output.patch` | `6cde329a039c024c376b184274579fb5e34d1e3230b67fd4ee5c79224e017702` | `src/video/wayland/SDL_waylandwindow.c`, `handle_surface_enter` and `handle_surface_leave`: a `wl_surface.enter` or `leave` for an output the client has already released, which libwayland passes as NULL, is ignored; SDL read through it and the program ended (D1100) |
| `xtask/patches/sdl-3.4.20-wayland-hidden-tile.patch` | `30e5e02a345e04d9d41335de97025277b3f57ff4064d35d7f692edb62aebdeee` | `src/video/wayland/SDL_waylandwindow.c`, `Wayland_HideWindow`: a hidden window is no longer tiled, so a size set while it is hidden is kept as its floating size; the next show assumed an older one and dropped the tile's size when the two were equal (D1105) |

The archive pin is unchanged. `sdl-build` unpacks the archive afresh into
`target/deps/sdl3-patched/` and applies the patches with
`patch -p1 --batch --fuzz=0` (GNU patch; a patch that does not apply exactly
stops the build), then writes a stamp of the archive and patch hashes; a tree
whose stamp matches is reused. A new tree also removes `target/deps/sdl3-build`
and runs `cargo clean -p sdl3-sys` (debug and release): `sdl3-sys`'s build script
does not watch `libSDL3.a`, so cargo would otherwise keep linking the old
library. The tree `fetch-tools` unpacks, `target/deps/SDL-release-3.4.20/`, stays
as upstream ships it. The changed code is marked as altered (Zlib's third
condition). `cargo test -p xtask` checks each patch against its pin
(`the_sdl_patches_match_their_pins`).

Evidence on the development host (2026-11-07): `target/deps/sdl3-build/CMakeCache.txt`
has `SDL_STATIC=ON`, `SDL_SHARED=OFF`, `SDL_WAYLAND=ON`, `SDL_PIPEWIRE=ON`,
`SDL_X11=OFF`, `SDL_VULKAN=OFF`, `SDL_OPENGL=OFF`, `SDL_PULSEAUDIO=OFF`,
`SDL_ALSA=OFF`. The installed `sdl3.pc` reports 3.4.20 and `libSDL3.a` is present.
`cargo xtask m9-host-check --probe-display --probe-audio` reports the version
match and the Wayland and PipeWire drivers as available, and `cargo xtask ci
--without-math-reference` exits 0.

Since 2026-12-28 (D1600) the build has `SDL_PIPEWIRE=OFF`: of SDL's audio
drivers only the dummy and disk ones are left, and `libSDL3.a` names no
PipeWire symbol. minwine uses none of them; FAudio's own tests use the dummy
one.

CI builds it in the `host` and `guest` jobs of `.github/workflows/ci.yml`, after
installing `ninja-build build-essential pkg-config libwayland-dev wayland-protocols
libxkbcommon-dev libegl-dev libdecor-0-dev libpipewire-0.3-dev`. That package set,
then with `libgles-dev`, was checked in a clean `ubuntu:24.04` container: the
build completes and every pkg-config module the configure reads is found.
`libgles-dev` was dropped with `SDL_OPENGLES=OFF` (D1033; SDL's GLES check
used its own Khronos headers anyway); `libegl-dev` stays because SDL's Wayland
configure asks pkg-config for `egl` (`cmake/sdlchecks.cmake`). The smaller set
has not been re-checked in a container. GNU `patch`, which applies
minwine's patches, comes with `build-essential` (through `dpkg-dev`); not
re-checked in a container since the patch was added.

`.cargo/config.toml` points `PKG_CONFIG_LIBDIR` at the pinned prefix, so the
system SDL3 is never used. If the prefix is missing, the build fails at link
time with `-lSDL3`.

### FAudio

minwine links FAudio's core into its own `xaudio2_9.dll` (D1601), so FAudio is
compiled as Windows code. `cargo xtask guest-dlls` does it, before the DLLs, for
x86-64 and i686, with llvm-mingw's clang, `-O3 -DNDEBUG`,
`FAUDIO_WIN32_PLATFORM` (the C runtime instead of SDL) and
`FAUDIO_DISABLE_DEBUGCONFIGURATION`; i686 also gets SSE2 mathematics and a
realigned stack. The result is
`target/deps/faudio-26.11/<target>/libminwine_faudio.a`, with `build.txt` beside
it (the archive's hash, the compiler, its options and the library's hash), and
is made again only when one of these changes. `guest-dlls/xaudio2_9/build.rs`
links it from `MINWINE_FAUDIO_DIR`, which `.cargo/config.toml` sets.

The sources are the pinned archive's, unmodified, 14 of them: `F3DAudio.c`,
`FAPOBase.c`, `FAPOFX.c`, `FAPOFX_echo.c`, `FAPOFX_eq.c`,
`FAPOFX_masteringlimiter.c`, `FAPOFX_reverb.c`, `FAudio.c`,
`FAudioFX_collector.c`, `FAudioFX_reverb.c`, `FAudioFX_volumemeter.c`,
`FAudio_internal.c`, `FAudio_internal_simd.c` and `FAudio_operationset.c`. Left
out: the platform files (`FAudio_platform_*.c`), XACT (`FACT*.c`) and
`XNA_Song.c`. The core has no third-party decoder: stb_vorbis and qoa are
included only by `FACT_internal.c` and `XNA_Song.c`.

What the core does not define comes from the DLL: FAudio's platform functions
and its log, and `malloc` and its kin over the process heap
(`src/faudio/platform.rs`), the mathematics from our ucrtbase.dll, and
`memcpy` and its kin from guest-common. FAudio opens no audio device and makes no
thread: XAudio2's output goes through minwine's WASAPI.

`cargo xtask faudio-check` (D552 item 5, D1601; part of `cargo xtask ci`) checks
that each library was made from the pinned archive (whose SHA-256 it checks) and
has exactly those members; that every FAudio file the compiler read equals its
copy in the archive; that no member or defined symbol is an XAudio2 or wrapper
name; that every undefined symbol is one of the above, and that the DLL defines
exactly the platform functions the library asks for; that
`guest-dlls/xaudio2_9/FAudio-LICENSE.txt` equals the archive's `LICENSE`; and
that `target/guest/system32` ships no XAudio2-family DLL (`xaudio2_*`,
`x3daudio*`, `xapofx*`, `xactengine*`, `faudio*`) except `xaudio2_9.dll` built
from `guest-dlls/xaudio2_9`.

`cargo xtask faudio-tests` (D552 item 3 (a), D553) builds FAudio's own
`tests/xaudio2.c`, unmodified, from the same pinned sources for the host in
`target/deps/faudio-tests-build`, with FAudio's own SDL3 platform on the pinned
SDL3 and `-Wl,--allow-multiple-definition` (D553), and runs it with
`SDL_AUDIO_DRIVER=dummy` under `timeout 300s`. Development host, 2026-11-29:
"Finished with 1159 successful tests and 0 failed tests.", exit 0. It is
evidence about FAudio, not about minwine, and is not part of `ci`.

Still open for Task 02: a clean rebuild of SDL from the pinned archive, which
has not been run.

## 6. Host system libraries (informational)

Observed on the development host; not pinned, and not used for the pinned
build: SDL3 3.4.18 (`pkg-config`), PipeWire 1.6.10, Wayland client 1.26.0,
wayland-protocols 1.50, libdecor 0.2.5, xkbcommon 1.13.2. The host kernel is
7.3.1-1-cachyos.

Task 04 refinement (D237, superseded by D1033): `SDL_OPENGLES=ON` supplied
the internal GLES2 texture renderer needed by SDL_GetWindowSurface on
Wayland. Since D1031 GDI frames go through minwine's own `wl_shm` presenter,
and SDL is built with `SDL_OPENGLES=OFF`: SDL's GLES renderer and its EGL
code are not built in, and an accidental `SDL_GetWindowSurface` fails instead
of bringing EGL back. Desktop OpenGL, Vulkan and X11 remain OFF. The original
Task 02 all-renderers-disabled build could create windows but could not attach
a framebuffer; that no longer matters, since minwine attaches its own.

After rebuilding SDL in an existing host target directory, invalidate its cached
native bundle once with `cargo clean -p sdl3-sys` before relinking the runtime.
A fresh build needs no refresh. Task 04 observed the old archive inside the
cached sdl3-sys rlib even after installing the new SDL archive.
