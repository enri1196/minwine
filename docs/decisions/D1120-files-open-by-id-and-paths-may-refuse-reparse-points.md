# D1120. Files open by id, and paths may refuse reparse points

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1158, D1261
- **Superseded by:** —

**Decision.** `NtCreateFile` and `NtOpenFile` take
`FILE_OPEN_BY_FILE_ID` and `OBJ_DONT_REPARSE`. On them kernelbase builds
`OpenFileById`, `GetFileInformationByName`, `CreateFile3`,
`CreateDirectory2`, `RemoveDirectory2` and `DeleteFile2`. The user agreed the
scope on 2026-12-24.

**File ids.** minwine's file ids are numbers of the process (Linux opens no
file by inode without a privilege). An open by id therefore finds only a file
whose id this process was given, by a handle query or a directory listing: the
file system layer keeps the path each id was seen at, follows renames made
through this process's handles, and checks the device and inode at the open. A
file another process renamed or replaced is not found. The 128-bit id is the
same number.

- Documented: the id has 8 or 16 bytes, the root handle names the volume, or a
  device's name precedes the id; the file must exist.
- Inferred: an id no file has is `STATUS_INVALID_PARAMETER`
  (`ERROR_INVALID_PARAMETER`), as is another disposition than `FILE_OPEN`; no
  volume at all is `STATUS_OBJECT_PATH_SYNTAX_BAD`. An object id is
  `STATUS_OBJECT_NAME_NOT_FOUND`: minwine's files have none.

**Reparse points.** With `OBJ_DONT_REPARSE` a path that leads through a
symbolic link the guest can see as a reparse point (D833) is
`STATUS_REPARSE_POINT_ENCOUNTERED` (0xC000050B). A drive letter, itself an
object-manager link, does not count, and a plain host link is what it leads
to, as everywhere.

- Documented: the 24H2 SDK's prototypes, structures and flags, and that a path
  whose redirection is disallowed fails.
- Inferred: the error is 4395 (`ERROR_REPARSE_POINT_ENCOUNTERED`). Learn names
  it `ERROR_PATH_REDIRECTED` and no SDK gives that a value. An undefined
  flag is `ERROR_INVALID_PARAMETER`, `dwSize` of `CreateFile3` is not checked
  (as `CreateFile2`'s is not), and `CreateDirectory2` fails with
  `INVALID_HANDLE_VALUE` (Learn's example; its text says zero).

**`GetFileInformationByName`** opens the file itself, not what a link leads to.
Inferred: a short buffer is `ERROR_BAD_LENGTH`; `EffectiveAccess` is every
right; the `Lx*` members are 0; a directory is not case sensitive, and that
class on a file is `ERROR_INVALID_PARAMETER`.

**Ruled out.** Ids made of inode numbers: they would not open a file either,
and would change the ids programs already see.
