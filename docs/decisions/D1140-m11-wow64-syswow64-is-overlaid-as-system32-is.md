# D1140. M11 WoW64: SysWOW64 is overlaid as System32 is

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1215
- **Superseded by:** —

Under `--system32 DIR`, a folder `syswow64` beside `DIR` is
`C:\Windows\SysWOW64`, by the same rules `DIR` is `C:\Windows\System32`:

- the overlay's files win for their names, and a name it lacks is the
  prefix's own (D859);
- a change to a name directly in the folder is made in the prefix, on a
  copy, never in the overlay (D928);
- a listing shows both.

Nothing is copied into the prefix then. Without `--system32` the 32-bit DLLs
are installed in the prefix's `SysWOW64` as D1130 says. The hidden driver
DLLs (D848) stay a rule of `System32` only: they are 64-bit files.

`Vfs` derives the folder from `DIR` itself, so the run configuration and the
data a child process starts with are unchanged.

## Why

D1130 copied the 32-bit set into the prefix on every run, `--system32` or
not. Conformance gives each case its own prefix, and the unstripped
development build of the set is 600 MB, so a run of a few dozen cases
filled the disk, and every first run of a prefix waited for the copy. The
64-bit set never had this cost because it is overlaid.

## Rules out

An option of its own for the 32-bit folder: the two sets come from one
build and belong together.
