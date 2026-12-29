# D1613. LoadString reads the low word of its identifier, and wsprintf's width does not count the 0x

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Two rules of user32 that installers rely on:
- `LoadStringA` and `LoadStringW`, in user32 and kernelbase, use only the low
  word of the identifier.
- `wsprintf`, `wvsprintf` and shlwapi's `wnsprintf` pad `%#x` and `%#X` to the
  width before the `0x` goes in front: `%#04x` of 0x409 is `0x0409`. This
  replaces the inferred rule of D1324, which counted the prefix.

**Evidence.**
- Microsoft's Visual C++ 2008 redistributable calls `LoadStringA` with
  0x20000004 and 0x20000006, and its strings are 4 and 6. It ended with an access
  violation in `FindResourceW` here, which took the block number for an address.
- InstallShield's `setup.exe` (the AMD Dual-Core Optimizer that Batman: Arkham
  City ships) makes the name of a file of its own package with
  `wsprintfA("%#04x.ini")`. The package holds `0x0409.ini`; minwine made
  `0x409.ini`, and the setup ended with its error 1152.

Both programs work on Windows, so these two results are Windows'. A native run
shows the low word for kernelbase's `LoadString` (run B21, D1443). No native run has
observed user32's, or the padding of `%#x`. The padding with spaces (`%#8x`,
`%-#8x`) is inferred: the oracle has it so, and nothing else shows it.

The conformance case `m11_installer_strings` has both.
