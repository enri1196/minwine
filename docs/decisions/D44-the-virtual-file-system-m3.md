# D44. The virtual file system (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** —
- **Superseded by:** —

Plan §4.4 in detail (`broker::vfs`, `sys::fs`):

- **Namespace.** `\??\C:\Windows\System32\` is a read-only view of the `--system32` directory, `\??\C:\app\` of the exe's directory, and `\??\C:\work\` is read-write. `\DosDevices\` and `\GLOBAL??\` are accepted spellings of `\??\`. `\??\NUL` and `\Device\Null` are a null device. `\??\CON`, `CONIN$` and `CONOUT$` are `STATUS_NOT_SUPPORTED` until a console object exists (M4). Everything else, including `C:\` and `C:\Windows`, is `STATUS_OBJECT_PATH_NOT_FOUND`.
- **Normalization**, before policy and without touching the host:
  - `.`, `..`, empty components, control characters and `<>:"/\|?*` are `STATUS_OBJECT_NAME_INVALID`, as NTFS refuses them. So are components over 255 units and unpaired surrogates.
  - A colon (an alternate data stream) is refused as plan §4.4 says. Windows and the oracle answer `STATUS_OBJECT_NAME_NOT_FOUND` for a stream of a missing file. That case is kept out of goldens and covered by unit tests.
  - A trailing backslash requires a directory.
  - A relative name needs a directory handle as `RootDirectory`. A file handle there is `STATUS_NOT_A_DIRECTORY`, and other objects `STATUS_OBJECT_TYPE_MISMATCH`. A name that is not absolute and has no root is `STATUS_OBJECT_PATH_SYNTAX_BAD`.
- **Host resolution.**
  - The path is walked one component at a time from the root's directory fd, each step an `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS` (`sys::fs::open_beneath`, which always sets them). No host path string is built.
  - Names match the exact spelling first, then the smallest case-insensitive match (Unicode simple uppercase). A created file keeps the guest's spelling.
  - A symlink anywhere, or an escape, is `STATUS_ACCESS_DENIED`.
  - Files are probed with `O_NONBLOCK`, so a planted FIFO cannot block the broker. Anything that is not a regular file or a directory is `STATUS_ACCESS_DENIED`.
  - Directories are created with `mkdirat` of one validated component.
- **Opens.**
  - Generic rights are mapped. `MAXIMUM_ALLOWED` grants `FILE_ALL_ACCESS` in `C:\work` and read and execute elsewhere. Rights that modify anything are `STATUS_ACCESS_DENIED` under the read-only roots.
  - Only synchronous I/O, as the plan says: no `FILE_SYNCHRONOUS_IO_*` flag is `STATUS_NOT_SUPPORTED`. A synchronous open without `SYNCHRONIZE` is `STATUS_INVALID_PARAMETER`, as on Windows.
  - Delete-on-close, open-by-id and EAs are `STATUS_NOT_SUPPORTED`. `ACCESS_SYSTEM_SECURITY` is `STATUS_PRIVILEGE_NOT_HELD`.
  - Share modes are validated but not enforced (one process).
  - The six dispositions and their `IO_STATUS_BLOCK.Information` values follow Windows.

M4 changed three points: the console names fail as without a console (D57), delete-on-close is supported (D58), and a missing name directly in `C:\` or `C:\Windows\` is `STATUS_OBJECT_NAME_NOT_FOUND` (D58).
