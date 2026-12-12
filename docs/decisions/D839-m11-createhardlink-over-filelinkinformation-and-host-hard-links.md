# D839. M11: CreateHardLink over FileLinkInformation and host hard links

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`NtSetInformationFile(FileLinkInformation)` gives a file a further name: a
host hard link (`linkat`, `sys::fs::link_in`). `CreateHardLinkW`/`A` in
kernelbase (kernel32 forwards them) open the existing file for its
attributes (`FILE_WRITE_ATTRIBUTES`, `FILE_OPEN_REPARSE_POINT`, all
sharing) and set that class with `ReplaceIfExists` false.

**The NT call** (`crates/nt-layer/src/files.rs`, `link`):
- `FILE_LINK_INFORMATION` has `FILE_RENAME_INFORMATION`'s layout (the
  `ReplaceIfExists` byte, `RootDirectory`, `FileNameLength`, the name at
  20), the same length checks (an odd, empty or too-long name is
  `STATUS_INVALID_PARAMETER`) and the same name resolution: no separator
  stays in the file's directory, otherwise relative to `RootDirectory` or
  an absolute NT path; another drive is `STATUS_NOT_SAME_DEVICE`.
- No access right on the source handle is needed (a rename needs
  `DELETE`). A handle opened without `DELETE` keeps no host name, so the
  link is made from the file's current name, checked to be the same file.
- A directory is `STATUS_FILE_IS_A_DIRECTORY` (Win32 5).
- An existing name, in any case, is `STATUS_OBJECT_NAME_COLLISION` (183)
  without `ReplaceIfExists`. With it, the target is replaced in one step:
  the link is made under a private name in the target's directory and
  renamed over it; a directory target is `STATUS_ACCESS_DENIED`, and a
  target any process has open is refused as for a rename (D292 rule 12).
  Linking a file onto its own name with replace does nothing.

**Evidence.** No native run observed hard links; run 48995863837 had no
hard-link rows. The rules are from the documented API (CreateHardLink's
errors, FILE_LINK_INFORMATION's layout) and NTFS' known statuses, and are
inferred where the bullets above do not name Wine: `CreateHardLinkW`'s
answers for an existing file or directory (183), a missing source (2), a
missing directory (3) and the link count are also Wine's, whose output is
the golden of conformance case `m11_hardlink` (`cargo xtask oracle`). The
last error after success is not compared. The no-right rule, the replace
path and the directory status through the NT call are inferred.

**Ragnarok's `CreateSymbolicLinkW`.** The lookup misses of God of War
Ragnarok's run (2026-12-12, 16:10) came before commit 61dca02b (D833),
which implemented `CreateSymbolicLinkW`/`A`, `GetCurrentPackageId` and the
NUMA functions (D832); they are not missing now.

**Tests.** `sys::fs::tests::hard_links_are_further_names_of_one_file`,
`nt_layer::tests::m9_share::a_link_is_a_further_name_and_replaces_only_when_asked`
(collisions, replace, rule 12, directories, another drive, bad lengths, a
short buffer, a stale handle, a process handle), conformance `m11_hardlink`.

**Rules out.** `CreateHardLinkTransacted*` and `FileLinkInformationEx`
(class 72, POSIX semantics), which stay unimplemented.
