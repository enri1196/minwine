# D1083. xtask reads its dependency pins from a TOML file (amends D10)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The pins of the archives `xtask` downloads are in one file,
`xtask/deps.toml`, which `xtask` reads at run time with the `toml` crate, and
no longer in Rust constants. The user asked for this on 2026-12-23 and made
two choices that day:

1. **The `toml` crate reads the file.** This amends D10, which chose plain
   line-based files so that `xtask` needs no `serde` or `toml` dependency.
2. **The file holds eight dependencies:** SDL3, FAudio, DXVK, vkd3d-proton,
   DXVK-NVAPI, FFmpeg, NASM and CMake, with the hashes of the staged DLLs and
   of the licence files.

## Context

The versions, URLs and hashes were spread over the constants of five source
files, some of them again as folder names in others. To see what is pinned, or
to change it, one had to know those files.

D10's reason, one fact per line, does not fit a pin: it has seven or more
values, and some have lists of files with hashes. A line format for that would
be a parser of our own for what TOML already has.

## What follows

- `toml` is pinned at 1.2.3 with only what reading needs, and `serde` at the
  version already in `Cargo.lock`. Both are dependencies of `xtask` alone:
  nothing of them reaches the runtime, a guest DLL or the package
  (`docs/dependencies.md` §1m).
- Each dependency is a required, typed field, and an unknown key is refused. A
  URL that is not https, a malformed hash and a path that is absolute or has
  `..` are refused too, with the entry's name.
- `.cargo/config.toml` still names the install prefixes of SDL3, FAudio and
  FFmpeg, because cargo cannot read them from another file.
  `docs/dependencies.md` stays the record of licences and provenance.
  `xtask`'s tests compare both with the pins, so a partial version change
  fails.
- What `xtask` does with the archives stays in Rust: build options, FAudio's
  source list, and minwine's SDL patches with their hashes, which are our own
  files and not downloads.

## What it does not change

D10 holds for every other data file: `api/`, `tests/bench/engines.txt`, the
target and corpus manifests and the rest stay line-based. The pins outside the
eight (the gamepad database, the benchmark engines, the FSR 4 provider, the
targets) stay where they are. No version, URL or hash changed.
