# D782. M10: MiniDumpWriteDump and GetUserName for Witcher 3's crash handler (amends D774, D307)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D786, D1193, D1254, D1358
- **Superseded by:** —

**Decision.** dbghelp gains `MiniDumpWriteDump` and advapi32 gains
`GetUserNameW` and `GetUserNameA`. They are what The Witcher 3's crash
handler calls once the game has decided to die. Launches 26 to 28 under
the headless compositor ended at `dbghelp.dll!MiniDumpWriteDump is not
implemented` (launch 26), then, with the dump written, at
`advapi32.dll!GetUserNameA is not implemented` (launch 27). Each left a
0-byte `Witcher3.dmp` in the prefix's
`AppData\Local\REDEngine\ReportQueue`. The dump is how the real cause was
found: it is D783's.

## MiniDumpWriteDump (amends D774)

D774 left `MiniDumpWriteDump` out, as it is called only after a crash.
Now it writes Learn's `minidumpapiset.h` layout:

- a `MINIDUMP_HEADER` ("MDMP", `MINIDUMP_VERSION` 42899, the stream
  count, the directory, the time stamp, the dump type as flags), then the
  directory;
- `SystemInfoStream`: AMD64, the processor count and the Windows version
  and build from the PEB, an empty service-pack string, no CPU vendor
  data (zero, inferred);
- `ExceptionStream`, when `ExceptionParam` is given: the thread id, the
  exception record and the thread's context (1232 bytes), as Learn says;
  with no `ExceptionParam` there is no exception stream (Learn);
- `ThreadListStream`: one thread, the excepting one or, with no
  `ExceptionParam`, the calling one with a context captured there. Its
  stack runs from `Rsp` to the end of the stack's region, at most 256
  KiB, and is in `MemoryListStream`;
- `ModuleListStream`: each loaded module's base, size, checksum, time
  stamp and full path, with no version or CodeView record.

It is partial against Windows. Other threads, handle data, unloaded
modules and the extra streams the dump types ask for are not written;
every `DumpType` bit is accepted. Only the calling process can be
dumped: another process is `ERROR_NOT_SUPPORTED` (inferred). The dump is
written at the file's start, not at the handle's position (inferred). The
user streams and the callback are not used (inferred). A dump of the
Witcher 3 crash read back with the game's own exception, context and
stack, which is what this is for (D783).

## GetUserNameW and GetUserNameA (amends D307)

D307 left advapi32's security family out. These two join D738's and
D747's exceptions. On success the count is the units copied with the NUL.
A buffer too small fails with `ERROR_INSUFFICIENT_BUFFER` and the count
needed with the NUL (Learn). Windows takes the name from the token
(inferred). minwine's one user is the one whose profile the loader set
up, and the loader put that name in `USERNAME`. So the name is read from
that variable: partial, since a program that changes `USERNAME` changes
the answer. With no `USERNAME` the call fails with `ERROR_NONE_MAPPED`
(inferred). A converts to the ANSI code page.

## Checks

m10_witcher_imports' I-dump:

- A dump with an exception record of the program's own has its thread,
  code, parameter and context. Its thread list has the calling thread
  with a stack, and its module list has the program.
- A dump with no exception information has no exception stream.
- `GetUserNameW` and `A` count the NUL. A small buffer is
  `ERROR_INSUFFICIENT_BUFFER` with the count needed. The name is
  `USERNAME`'s, which also holds on a plain Windows logon.
- The stream count is an observe line.

## Files

- `guest-dlls/dbghelp/src/minidump.rs` (new), `src/lib.rs`,
  `src/imports.rs` (`NtWriteFile`, `NtQueryVirtualMemory`,
  `NtQuerySystemTime`, `RtlCaptureContext`), `exports.def`.
- `guest-dlls/guest-common/src/ptr.rs` (`ExceptionRecord`,
  `MemoryBasicInformation`, `ImageDosHeader`, `ImageNtHeaders64` are Pod).
- `guest-dlls/advapi32/src/user.rs` (new), `src/lib.rs`, `src/imports.rs`
  (`GetEnvironmentVariableW`, `WideCharToMultiByte`), `exports.def`.
- `api/status.txt`, `api/scope.txt`, `api/STATUS.md`,
  `docs/m9-api-scope.tsv`.
- `tests/guest-progs/m10_witcher_imports.c`, its conformance case and the
  workflow's comment.
