# D1084. The DLL set beside minwine is the System32 of every run (amends D97)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M10
- **Amended by:** D1215
- **Superseded by:** —

**Decision.** When `--system32` is not given and `../guest/system32` beside the
`minwine` binary holds a guest DLL set, that folder is the run's System32
overlay, as if `--system32` named it. `steam-compat` already runs every game
that way (D812, D813). The user chose this on 2026-12-23 (question 1 of
`docs/zink-plan.md`).

This replaces D97's rule that an ordinary run copies missing DLLs into the
prefix and uses the prefix's copies.

## Why

The copy step knew six DLLs: `ntdll`, `kernelbase`, `kernel32`, `user32`,
`ucrtbase` and `msvcrt`. The set has 91 files today. So under plain
`minwine run`, from a checkout or from the package, `LoadLibrary` of
`vulkan-1.dll`, `d3d11.dll` or `d3d12.dll` failed, and a program importing
`gdi32.dll` got thunks that end it. No graphics program could work without
`--system32`.

A prefix's copies were also never refreshed. After an update an old prefix kept
running the old DLLs, with a notice.

## What counts as a guest DLL set

A folder with all six DLLs named above, as files. They are what every run
needs, so a folder that lacks one could not be the overlay of a new prefix.

A folder that is absent, empty or lacks one of the six is not a set, and the run
goes as before D1084: the DLLs it does hold are copied into the prefix where
missing, the prefix's own System32 is used, and a line names what is in neither
place and how to get it. This is also how a binary without a guest folder
beside it runs.

Whether DLLs outside the six are there is not checked. A set without them is
an older or partly staged build, and the loader names the DLL that is missing.

## Consequences

- **The overlay's rules apply to ordinary runs:** its files win for the names it
  has, the prefix's System32 answers for the rest (D859), and what a program
  changes in System32 lands in the prefix (D928). Child processes get the same
  overlay.
- **Existing prefixes** always run the DLLs of the `minwine` that runs them. The
  copies earlier builds put there stay, unused. Nothing removes them.
- **A new prefix gets no copies.** D97's "an installed prefix can run without the
  build DLL directory" holds only for prefixes that already have them.
- **A DLL the user put in the prefix's System32 under a name the set has is not
  used any more**, as already under Steam. A program's own copy still belongs
  beside its exe.
- **`--system32 DIR` is unchanged,** and wins over the folder beside the binary.
  Every `xtask` command that runs programs passes it, but for `package-check`,
  which runs the package as a tester does.
- **`--steam`** takes the Steam client's DLLs from the same folder as before. The
  FSR 4 provider is still linked into the prefix's System32 (D1022), and
  programs see it there through the overlay.
- **The start is faster:** the copy step read the prefix's and the build's copy
  of all six DLLs at every run to compare them, and only the overlay's DLLs are
  mapped from their files (D1064). `hello.exe` on a warm prefix, release build,
  80 interleaved samples: median 4.04 ms before (interquartile range 0.17),
  1.71 ms after (0.05).

## Ruled out

- **Copying the whole set into each prefix:** about 100 MB for each prefix once
  Mesa is in it, and stale after every update.
- **Leaving it:** OpenGL and Direct3D would work only with `--system32` and from
  Steam.

## Tests

`the_system32_overlay` (unit) and
`the_dll_set_beside_the_binary_is_the_system32_of_an_ordinary_run` in
`crates/cli`: no folder, an empty one, a partial and a whole set, an older copy
in the prefix, and `--system32`.
