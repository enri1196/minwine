# D833. ReOpenFile and symbolic links: marked host symlinks as reparse points, and a token without the symlink privilege (amends D282, D302)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D1304
- **Superseded by:** —

**Decision.** kernelbase exports `ReOpenFile`, `CreateSymbolicLinkW` and
`CreateSymbolicLinkA`, and kernel32 forwards them. `ReOpenFile` is an
`NtCreateFile` relative to the original handle with no name. The NT layer
opens the file that handle names again, provided it is still the same
file. A symbolic link is stored as a host symlink whose text carries a
marker, and the NT layer presents it as an `IO_REPARSE_TAG_SYMLINK`
reparse point. `FSCTL_SET_REPARSE_POINT` makes one and
`FSCTL_GET_REPARSE_POINT` reads it back. minwine's token stays D798's
standard user's: it does not hold `SeCreateSymbolicLinkPrivilege`. So
`CreateSymbolicLinkW` creates only with
`SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE` and developer mode on, and
fails with `ERROR_PRIVILEGE_NOT_HELD` (1314) otherwise. The NT layer
checks no privilege (D89).

The behaviour comes from native run 48995863837 of
`m11-three-games-windows`, the `reopen-*` and `symlink-*` lines of
`docs/m11-evidence/three-games/run-48995863837/m11_filemem_probe-stdout.txt`.
Each point below says whether it was observed or inferred.

## 1. ReOpenFile

Observed in the run:

- the reopen is a new handle with its own file position;
- the sharing checks are a new open's: share none, share read only,
  `DELETE` access and an exclusive original each give 32;
- `FILE_ATTRIBUTE_NORMAL`, `FILE_ATTRIBUTE_HIDDEN` and the `SECURITY_*`
  flags give 87, while `FILE_FLAG_*` flags are accepted;
- a directory gives 5, with or without backup semantics;
- an anonymous pipe's read end gives 231;
- an event, `INVALID_HANDLE_VALUE` and a forged handle give 6;
- NULL gives 161;
- a file renamed after the open gives 6.

kernelbase refuses bits `0x001F_FFFF` of `dwFlagsAndAttributes` (the
attributes and the SQOS bits) with 87. It maps the flags as `CreateFileW`
does, always adds `FILE_NON_DIRECTORY_FILE`, and calls `NtCreateFile` with
`RootDirectory` set to the original handle, `ObjectName` NULL and
`FILE_OPEN`. Inferred: that Windows' kernelbase passes a NULL name. The
observed 161 for a NULL handle is what a NULL root with a NULL name gives.

The NT layer (`NtLayer::reopen_target`) treats a root that is a file
handle (not a directory, not a pipe end) with no name, or an empty one, as
a reopen of the path that handle holds. The open must find the same host
file, by device and inode. A different file, or no file at all, gives
`STATUS_INVALID_HANDLE`, matching the observed 6 after a rename. That
mechanism is minwine's rule; the run shows only the result.

A directory root still goes through the relative-name path, where
`FILE_NON_DIRECTORY_FILE` gives `STATUS_FILE_IS_A_DIRECTORY` (5). A pseudo
handle or another object type gives `STATUS_OBJECT_TYPE_MISMATCH` (6).

A pipe end goes to D282's client open, which now checks first whether the
client end has been taken. A taken one gives `STATUS_PIPE_NOT_AVAILABLE`
(231), ahead of the direction check that used to answer 50. This amends
D282's order. Reopening the read end of a `CreatePipe` pair is the
observed case; a named pipe's handle is inferred to answer the same way.

## 2. Symbolic links (amends D302)

Observed in the run, with the privilege held:

- **Attributes.** `SYMBOLIC_LINK_FLAG_DIRECTORY` makes a directory link
  (`0x410`) and its absence a file link (`0x420`). The target's kind does
  not matter.
- **The data.**
  - The tag is `0xA000000C`.
  - The print name comes first, then the substitute name right after it,
    with no NUL between them.
  - `DataLength` is 12 plus the two names.
  - An absolute target has flags 0 and the substitute `\??\` plus the
    target.
  - A relative target, including `.\x`, `sub/x` and `\??\C:\x`, has flags
    1 and the substitute equal to the print name and to the target.
- **FindFirstFile and opens.**
  - `FindFirstFile` reports the link with size 0 and `dwReserved0` equal
    to the tag.
  - An open follows the link.
  - Opening a directory link whose target is a file gives 267; a file link
    to a directory gives 5; a missing target gives 2.
- **Errors.**
  - An existing name gives 183.
  - An empty target gives 4392 (`STATUS_IO_REPARSE_DATA_INVALID`).
  - A missing parent gives 3.
  - A NULL link or target gives 87.
  - Unknown flags (4, `0x80000000`) are accepted.
  - Success sets the last error to 0.
- **Deleting.** `DeleteFile` on a directory link gives 5;
  `RemoveDirectory` removes it and keeps the target.
- **Without the privilege** (removed with `SE_PRIVILEGE_REMOVED`):
  - 1314, even for an existing name;
  - with `SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE` and developer mode
    on (the runner's `AllowDevelopmentWithoutDevLicense` was 1), it
    creates.

**kernelbase** (`symlink.rs`):

1. It checks for NULL names.
2. It checks the privilege rule (§3).
3. It builds the link's NT path and the substitute name:
   - `RtlDetermineDosPathNameType_U` decides whether the target is
     absolute; drive-absolute, UNC and `\\?\`/`\\.\` targets count as
     absolute (inferred);
   - an absolute target's substitute is its NT path from
     `RtlDosPathNameToNtPathName_U`;
   - any other target's substitute is the target as given, with flags 1.
4. It creates the link with `NtCreateFile`: `DELETE |
   FILE_WRITE_ATTRIBUTES`, `FILE_CREATE`, `FILE_OPEN_REPARSE_POINT`, and
   `FILE_DIRECTORY_FILE` or `FILE_NON_DIRECTORY_FILE` by the flag.
5. It sets the data with `FSCTL_SET_REPARSE_POINT`. A failed set deletes
   the new name, so nothing is left behind (inferred).

**The NT layer** (`crates/nt-layer/src/reparse.rs`, `vfs.rs`,
`fsctl.rs`):

- **How a link is stored.** It is a host symlink whose text starts with a
  marker:
  - `/./././` plus the host path for an absolute target;
  - `./././` plus the substitute name for a relative one. `\` becomes `/`,
    and a `/` in the name becomes U+2215 so that it reads back as written.
  - A directory link's text ends in `/.`.

  The host kernel follows the text to the same file the Windows link
  names, and a marked text reads back without loss. A host symlink without
  the marker stays transparent, as D97 made the prefix's symlinks: it is
  followed and never reported as a reparse point.
- **Absolute targets.** They are resolved through the drive mapping once,
  at `FSCTL_SET_REPARSE_POINT` (`Vfs::host_path`). Reading back rebuilds
  the DOS path from the host path (`Vfs::dos_path`): `C:\Windows\System32`,
  `C:\work`, `C:` for `drive_c`, `Z:` for anything else. UNC and other
  non-drive targets give `STATUS_NOT_SUPPORTED`.
- **`FSCTL_SET_REPARSE_POINT`** (0x900A4) checks, in order:
  - it needs `FILE_WRITE_DATA` or `FILE_WRITE_ATTRIBUTES`;
  - a non-empty directory gives `STATUS_DIRECTORY_NOT_EMPTY`;
  - a file with data or any other tag gives `STATUS_NOT_SUPPORTED`;
  - `IO_REPARSE_TAG_INVALID` (0xC0000276) for a tag of 0 or 1;
  - `IO_REPARSE_DATA_INVALID` (0xC0000278, 4392) for lengths that do not
    add up, names outside the buffer, an empty substitute or more than
    16 KiB.

  If the checks pass, the empty file or directory is replaced by the
  symlink.
- **`FSCTL_GET_REPARSE_POINT`** answers a marked link's data, print name
  first. It gives `STATUS_BUFFER_TOO_SMALL` under 8 bytes and
  `STATUS_BUFFER_OVERFLOW` with the data cut. D302's "always
  `STATUS_NOT_A_REPARSE_POINT`" still holds for everything else.
- **Metadata.** Path queries, handle queries opened with
  `FILE_OPEN_REPARSE_POINT`, and listings show a marked link as a
  directory or file of size 0 with `FILE_ATTRIBUTE_REPARSE_POINT`.
  `FileAttributeTagInformation` gives the tag. A directory listing's
  `EaSize` carries the tag, which kernelbase copies to `dwReserved0`.
- **`FILE_OPEN_REPARSE_POINT`** opens the link itself (`O_PATH |
  O_NOFOLLOW`).
- **Deleting.** A delete disposition on the link removes the symlink.
- **Opening through.** An open follows the link. A directory link to a
  file answers `STATUS_NOT_A_DIRECTORY` (267).

## 3. The token

minwine's process token is D798's standard user: it does not hold
`SeCreateSymbolicLinkPrivilege` (LUID 35). The runner's elevated
administrator token did hold it, which is not the common case for a game's
user.

kernelbase asks the token by enabling the privilege with
`NtAdjustPrivilegesToken`:

- `STATUS_NOT_ALL_ASSIGNED` means it is not held;
- if it was held, it is put back as it was.

Without the privilege, `CreateSymbolicLinkW` needs the flag and
`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock`
`AllowDevelopmentWithoutDevLicense` set to a nonzero DWORD, read with
`RegGetValueW`. A new prefix has no such value, so links fail with 1314
unless a program or the user sets it. Inferred: that Windows' kernelbase
reads that value itself. The run shows only that, with it set to 1, the
flag lets a token without the privilege create.

The NT layer makes no privilege check. It is not a security boundary
(D89), and the rule lives where the program sees it.

## Divergences from the run

Each of these is known and is in the status line's comment:

- **`ReOpenFile` in kernel32** is a forwarder to kernelbase. The run's
  `reopen-kernelbase-same-address` is "no", so on Windows kernel32 has a
  stub of its own; minwine answers "yes".
- **Relative targets that Windows cannot open.** A relative target with a
  `/` or a `\??\` prefix (Windows 123) opens as 2 under minwine. The text
  names a path below the link's directory that does not exist.
- **A directory link made without the flag.** A link created without
  `SYMBOLIC_LINK_FLAG_DIRECTORY` to a directory opens through under
  minwine, where Windows gives 5.
- **Print names.** An absolute target's print name is rebuilt from the
  host path, so the drive letter and the names have the case on disk, and
  a path through another drive mapping reads back as `C:` or `Z:`.
- **A `.` at the end.** A relative target ending in `\.` reads back as a
  directory link.
- **Substitute offsets.** The run's `substitute-offset` values depend on
  its paths' lengths; minwine's equal `PrintNameLength`, as the run shows.

## What this rules out

- Recording links in a side file or in extended attributes. The host
  symlink is the link, so host tools see it and the kernel resolves it.
- Following ordinary host symlinks as reparse points.
- Giving minwine's token `SeCreateSymbolicLinkPrivilege`, or seeding
  developer mode in new prefixes. If games need links, that is a new
  decision with its evidence.
