# D823. `cargo xtask package`: a test build for outside testers, with its licences, a glibc-checking launcher and a privacy scan (amends D762, D812)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D866, D1008, D1055, D1088, D1123, D1174, D1420
- **Superseded by:** —

**Decision.** `cargo xtask package` builds
`target/package/minwine-<commit>-x86_64.tar.xz` and `SHA256SUMS`, a
build of minwine the user can hand to outside testers. The tarball
holds one folder, `minwine/`, laid out as D812's installed tool folder.
Extracted into Steam's `compatibilitytools.d` it is a compatibility
tool. Extracted anywhere else, `minwine/bin/minwine run <exe>` runs a
program in the default prefix. The package is release only, from a
clean tree unless `--allow-dirty` stamps it `-dirty`. Every shipped
file is scanned for the build machine's private values, and every
third-party licence and notice ships with it. `cargo xtask
package-check` extracts a package under `target/` and runs it from
there. Nothing is uploaded or installed.

## The user's calls (2026-12-11)

- **Licence: "Testing only".** minwine has no licence file and the
  repository is private. The package carries a short `NOTICE.txt`:
  copyright the project owner, for testing only, not for
  redistribution, no warranty. It names no person. It also says that
  the third-party components keep their own licences, which it does not
  limit; vkd3d-proton's LGPL is named.
- **Platforms: "Recent desktop distros".** Built on this host. SteamOS,
  the Steam Deck and container builds are later.
- **Release only, privacy, reproducibility, exclusions and testing** as
  set out below. Nothing is published, and the user's real Steam folder
  is never written by this work.

## The folder

| Path | What it is |
|---|---|
| `bin/minwine` | the launcher (below), a POSIX shell script |
| `bin/minwine-bin`, `bin/minwine-child` | the release binaries; `minwine-child` must sit beside the binary (D278), and the binary finds `../guest/system32` from its own path, so both stay in `bin/` |
| `guest/system32`, `guest/system32.profile` | the release guest DLL set, its D821 marker, DXVK's and vkd3d-proton's DLLs |
| `guest/licenses/dxvk`, `guest/licenses/vkd3d-proton` | their licences and source pointers |
| `compatibilitytool.vdf`, `toolmanifest.vdf`, `minwine-tool.txt` | D812's files, unchanged; the manifest's `/bin/minwine steam-compat %verb%` now reaches the launcher |
| `README.txt` | for testers: what minwine is, requirements, install, Steam and the command line, prefixes beside Proton's (D813, D816), logs, reporting, removal |
| `NOTICE.txt` | the testing-only notice |
| `minwine-build.txt` | the build record: commit, commit and build dates, rustc, cargo, llvm-mingw, the profiles, the guest set's marker, DXVK, vkd3d-proton, SDL (with its patch), FAudio and gamecontrollerdb pins, the glibc floor and `NEEDED` |
| `licenses/` | `THIRD-PARTY.txt` (the inventory), `RUST-CRATES.txt` and `rust-crates/`, `rust-toolchain/`, `sdl3/`, `faudio/`, `sdl-gamecontrollerdb/`, `unicode/`, `khronos-vulkan-registry/` |

Nothing else ships: no test fixtures, evidence, `docs/`, guest
programs or anything of `target/` but the binaries and the guest set.

## How it is built

- **Its own folders.** The host binaries build in
  `target/package-work/host-target`, the guest DLLs in
  `target/package-work/guest-target` into
  `target/package-work/guest/system32`. The checkout's
  `target/release` and `target/guest` and their D821 marker are not
  touched, so the user's own runs and `compat-tool install` keep the set
  they built.
- **Release only.** `cargo build --release --locked -p cli` and
  `guest::build_dlls_into` in release, which writes the D821 marker;
  `guest::require_release` then checks it, as `bench` does (D821). DXVK
  and vkd3d-proton are staged hash-checked into that folder
  (`dxvk::stage_into`, `vkd3d::stage_into`).
- **Build paths out of the files.** Rust's `--remap-path-prefix`
  through `CARGO_ENCODED_RUSTFLAGS`, for the package builds only:
  `$HOME` to `/build`, the toolchain's sysroot to `/rust`, `CARGO_HOME`
  to `/cargo`, the checkout to `/minwine`, in that order (rustc takes
  the last match). The same pairs go to C compilers as
  `-ffile-prefix-map` in `CFLAGS`. The host profile is overridden with
  `strip = "debuginfo"` and the guest's with `strip = "symbols"`
  (`--config`); the checkout's `Cargo.toml` profiles are unchanged.
  - Panic messages keep their file and line, now as `/cargo/...`,
    `/rust/...` or the crate's relative path.
  - The guest DLLs' symbol tables held the import libraries' mangled
    build paths (`___home_<user>_Projects_minwine_guest_dlls_target_..._iname`,
    from llvm-dlltool), which no remap reaches, so the package strips
    them. Exports are in the export table and stay.
  - The host's debug information is about two thirds of each binary;
    it goes. The symbol table stays, so backtraces name functions.
- **Clean tree.** `git status --porcelain`, untracked files included,
  must be empty; otherwise the package is refused unless
  `--allow-dirty`, which names it `minwine-<commit>-dirty-x86_64` and
  says so in `minwine-build.txt`.
- **xz.** GNU tar with `--sort=name`, owner and group 0, the commit's
  time as every mtime, POSIX headers without atime or ctime, then
  `xz -T0 -9`. xz rather than zstd: every desktop distribution's `tar`
  and archive manager unpack it with no extra package, which is what a
  tester extracting by hand needs. zstd would unpack faster; the
  package is extracted once.
- **`SHA256SUMS`** beside the tarballs lists every
  `minwine-*.tar.xz` in `target/package/`.

## The launcher and the glibc floor

The binaries name glibc symbol versions. On an older glibc the dynamic
loader stops them before `main` with "version `GLIBC_2.43' not found",
which a tester cannot act on.

- `package` reads the floor from the built binaries
  (`readelf --version-info`: the highest `GLIBC_x.y` named) and
  their `NEEDED` (`readelf -d`). It refuses a `NEEDED` library other
  than glibc's or libgcc's.
- `bin/minwine` runs `getconf GNU_LIBC_VERSION`. Below the floor it
  prints "minwine: this build needs the GNU C library (glibc) 2.43 or
  newer, and this system has 2.31." and a pointer to the README, and
  exits 1. A C library that is not glibc gets the same refusal. Without
  `getconf` it cannot tell, and runs the binary. Otherwise it `exec`s
  `bin/minwine-bin` with the same arguments, so the process Steam
  tracks is minwine's.
- **This build (run p1):** the floor is glibc 2.43, set by `acosf`,
  `asinf`, `atan2f` and `log10f` (`GLIBC_2.43`); the next highest are
  `GLIBC_2.39` (`pidfd_getpid`, `pidfd_spawnp`, weak) and `GLIBC_2.38`
  (`strlcpy` and the C23 `__isoc23_*` functions). The host has glibc
  2.44. `NEEDED` is `libc.so.6`, `libm.so.6` and `libgcc_s.so.1`, for
  both binaries. Vulkan, Wayland, libdecor, xkbcommon and PipeWire are
  opened at run time.

## Licences

`licenses/THIRD-PARTY.txt` lists each component, its licence, how it
ships and where its texts are.

| Component | Licence | Shipped as | Texts |
|---|---|---|---|
| DXVK 3.2.1 | zlib/libpng | five DLLs, unmodified (D762) | `guest/licenses/dxvk/` |
| vkd3d-proton 3.2 | LGPL-2.1-or-later | two DLLs, unmodified, replaceable (D765) | `guest/licenses/vkd3d-proton/`: `COPYING`, `LICENSE`, and `SOURCE.txt` with the tag and commit of the exact source, as the LGPL needs |
| SDL 3.4.20 | zlib, and its bundled code's own | linked statically, with minwine's patch (D497) | `licenses/sdl3/`: `LICENSE.txt`, hidapi's licences, yuv2rgb's, the patch, and `NOTICES-IN-SOURCES.txt` |
| FAudio 26.11 | zlib | 14 core objects, linked statically (D550) | `licenses/faudio/LICENSE` |
| SDL_GameControllerDB | zlib | its Linux mappings, compiled in (D455) | `licenses/sdl-gamecontrollerdb/LICENSE` |
| Unicode data 16.0.0 | Unicode License v3 | tables generated by `tools/nls`, compiled in (D177, D185) | `licenses/unicode/` |
| Vulkan registry 1.4.363 | Apache-2.0 OR MIT | the command table generated from vk.xml (D754, D763) | `licenses/khronos-vulkan-registry/NOTICE.txt` (taken under MIT) |
| Rust standard library | MIT OR Apache-2.0, and its dependencies' | linked into every binary and DLL | `licenses/rust-toolchain/`: the toolchain's `COPYRIGHT-library.html` and `licenses/` |
| Rust crates | as each declares | compiled in | `licenses/RUST-CRATES.txt`, `licenses/rust-crates/<name>-<version>/` |

- **SDL's notices** are read from the patched source tree: every
  source file CMake compiled into `libSDL3.a` (its
  `CMakeFiles/SDL3-static.dir` objects), every comment that holds
  "copyright", "public domain" or an SPDX tag, except SDL's own zlib
  header, each distinct block once with its files. That covers libm
  (Sun), imKStoUCS (X.Org), xdg-user-dirs (Red Hat), SDL_rotate and the
  rest. hidapi offers a choice of licences; its BSD one is shipped with
  the original and the choice text, not its GPL-3 one. FAudio's 14 core
  sources bundle no foreign code (stb and qoa are used only by
  `XNA_Song.c` and `FACT_internal.c`, which are not linked).
- **The crates** come from `cargo metadata --offline --locked
  --filter-platform`: for the host, the crates package `cli` reaches
  through normal dependencies; for the guest DLLs, the guest-dlls
  workspace's members likewise. Dev- and build-dependencies are left
  out, proc macros kept. For each crate with a `source` (minwine's own
  path crates have none): its `license` and `license_file` fields and
  its licence files, copied from the registry source Cargo already
  unpacked: top-level `LICENSE*`, `LICENCE*`, `COPYING*`,
  `COPYRIGHT*`, `NOTICE*` and `UNLICENSE*`, a top-level `LICENSES/`
  folder, and the `license_file`. No network is used. A crate with no
  licence field and no licence file, or with a licence field and no
  text in its source, is listed as a gap, never guessed.
- **DXVK's licence (amends D762).** The release asset has no licence
  file. The tag's `LICENSE` was fetched once and vendored as
  `docs/third-party/dxvk/LICENSE`, with `SOURCE.txt`, as D765 did for
  vkd3d-proton. `cargo xtask dxvk-stage` now checks its SHA-256 and
  copies both into `target/guest/licenses/dxvk`, so `compat-tool
  install` carries it too.
- **The gaps of this build:** two crates declare a licence but ship no
  text in their crate source: harfrust 0.5.2 (MIT) and zune-inflate
  0.2.54 (MIT OR Apache-2.0 OR Zlib). Both are listed in
  `THIRD-PARTY.txt` and `RUST-CRATES.txt`; MIT needs the copyright
  holder's notice, which the crates' upstream repositories have and
  their packages omit. No crate has an unknown licence.

## The privacy scan

Before anything is packed, every staged file is read in full and
searched, as UTF-8 and as UTF-16LE, for:

- the build user's home path (as given and canonical), user name and
  the host name;
- the git identity (`user.name`, `user.email`);
- from Steam, read only: the SteamID64s, account names and persona
  names in `config/loginusers.vdf`, the account IDs (also derived from
  the SteamID64s), and the `userdata/` folder names;
- from every minwine prefix on the machine
  (`~/.local/share/minwine/prefix`, and `steamapps/compatdata/*/minwine`
  in each Steam library of `libraryfolders.vdf`): the user SIDs in the
  registry files and the system UUID (D797), as bytes and as text in
  RFC and GUID order. Proton's `pfx/` is not read (D816).

Numbers match only between non-digits. Values under 4 characters, or
under 6 digits, are not searched. A link in the tree is a finding too.
A finding names the file, the kind of value and the offset, never the
value, and stops the package. `package-check` scans the extracted copy
again.

## package-check

`cargo xtask package-check [TARBALL]` (default: the current commit's
package) checks the tarball against `SHA256SUMS` and extracts it twice
under `target/package-work/check/`, then runs only the extracted
copies, under `timeout`, with `HOME` a scratch folder:

1. `cli/minwine/bin/minwine --version`;
2. `bin/minwine run --console=none target/guest-progs/hello.exe`, whose
   output must equal the `hello` conformance case's golden, and which
   must have made the default prefix under the scratch `HOME`;
3. from `steam/compatibilitytools.d/minwine`: the tool's files, then
   `bin/minwine steam-compat getcompatpath` and `getnativepath` with
   `STEAM_COMPAT_DATA_PATH` a scratch `compatdata/4000000`, which must
   give `Z:\...` and `<compatdata>/minwine/drive_c/users`;
4. the launcher with a stand-in `getconf` answering `glibc 2.31`, which
   must refuse with status 1 and the message;
5. the privacy scan of the extracted copy.

Steam is never started, and nothing is written outside `target/`.

## compat-tool (amends D812)

- `install` and `package` lay the folder out through one function,
  `compattool::stage(&Build, dest, commit)`, from `Build::checkout`
  (`target/release`, `target/guest`) or the package's folders. What
  `install` writes is unchanged: its `bin/minwine` is still the binary,
  since the user's own machine needs no glibc check.
- **The marker logic accepts a package.** The extracted folder has
  `minwine-tool.txt`, so `compat-tool uninstall` removes it and
  `compat-tool install` replaces it. `compat-tool status` names its
  commit and guest set, and calls it different from the checkout's
  build, since `bin/minwine` differs.

## Run p1 (2026-12-11)

`cargo xtask package --allow-dirty` at 8f15bdab with this entry's
changes uncommitted, so the package is
`minwine-8f15bdab17fe-dirty-x86_64.tar.xz`. Logs:
`target/package-work/package.log`, `package-check.log`.

- **Size:** 14,095,592 bytes compressed; 82,715,561 bytes in 428 files
  extracted, far below D812's estimate of about 800 MB for an installed
  tool (not re-measured here). The package's guest DLLs are stripped and
  its host binaries lose their debug information: 19.0 and 18.7 MB,
  against 64.9 and 63.3 MB for the checkout's release builds.
- **Licences:** 165 crates (73 host only, 85 guest only, 7 both), 163
  with their texts; SDL's notices from 290 compiled sources, 45 distinct
  blocks, including the 24 generated Wayland protocol sources.
- **Privacy scan:** 31 values (home, user, host, git identity 2, one
  Steam ID, account ID, account name and persona name, two prefix SIDs,
  one prefix UUID in five forms) in both encodings: none found in 428
  files. The rebuilt binaries hold `/cargo/...` and `/rust/...` paths
  only. The one `/home/` string left is upstream's own: vkd3d-proton's
  release DLLs name their maintainer's build paths
  (`../../../home/<maintainer>/git/vkd3d-proton/...`), as shipped
  unmodified.
- **package-check:** the tarball matched `SHA256SUMS`; the extracted
  `bin/minwine --version` printed `minwine 0.0.0`; `run hello.exe`
  printed the golden "hello from minwine" and made the default prefix
  under the scratch `HOME`; from the scratch `compatibilitytools.d`,
  `getcompatpath` gave the `Z:\...` path and `getnativepath C:\users`
  `<compatdata>/minwine/drive_c/users`; with `getconf` answering 2.31
  the launcher printed its refusal and exited 1; the extracted copy
  scanned clean. `compat-tool status --steam-root` on the scratch Steam
  root reads the extracted folder's marker and guest set.

## Open

- **The owner's name.** The notice says "the minwine project owner".
  Whether the copyright line should name a person is the user's call.
- **glibc 2.43 is a high floor**, set by four libm functions
  (`acosf`, `asinf`, `atan2f`, `log10f`) that glibc 2.43 versioned
  anew. Older distributions would need a build against an older glibc
  or those symbols pinned to an older version. The kernel floor, 7.3
  (D216), is stricter still, and `bin/minwine` does not check it:
  `minwine doctor` reports it.
- **SteamOS, the Steam Deck, Flatpak Steam and container builds**
  (a Steam Linux Runtime build, D812) are later, by the user's call.
- **Data observed from Windows** (the API set schema, keyboard layouts,
  Steam interface slots) is compiled in as facts gathered by minwine;
  its licensing is not assessed here.
- **Signing.** `SHA256SUMS` proves the download, not who made it.

## Rules out

- Publishing: no release, upload or push; the tarball stays in
  `target/package/`.
- Installing into the user's Steam folder or starting Steam as part of
  packaging or checking.
- Guessing a licence: an unknown one is a listed gap.
- Shipping a debug build, or a set whose marker does not match.

## Files

- `xtask/src/package.rs` (new): `package`, `package-check`, the
  notices, the launcher, the README and notice texts, the scan, their
  tests.
- `xtask/src/compattool.rs`: `Build`, `stage`, `MARKER` shared.
- `xtask/src/guest.rs`: `build_dlls_into`.
- `xtask/src/dxvk.rs`: the licence, `stage_into`; `xtask/src/vkd3d.rs`:
  `stage_into`; `xtask/src/m9.rs`: `SDL_PATCHED_DIR` shared.
- `xtask/src/main.rs`: the commands and their help.
- `docs/third-party/dxvk/LICENSE`, `docs/third-party/dxvk/SOURCE.txt`
  (new).
- `docs/dependencies.md` (DXVK's row), `docs/status.md`.
