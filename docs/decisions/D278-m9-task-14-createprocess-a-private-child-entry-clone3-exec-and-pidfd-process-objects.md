# D278. M9 Task 14: CreateProcess through a private child entry, a clone3/exec stub and pidfd-backed process objects

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** D328, D532, D534, D991, D1110, D1138, D1326
- **Superseded by:** —

**Decision.** `CreateProcessW` resolves and validates in kernelbase, then makes
one private `Local` call, `MinwineCreateProcess`, which the parent's runtime
serves on the calling thread: it checks the image and the directory, exports
the inheritable handles (D271, D277), prepares every byte the child needs, and
starts a fresh executable runtime with `clone3(CLONE_PIDFD |
CLONE_CLEAR_SIGHANDLER)` followed at once by `execve` of a private binary,
`minwine-child`, which takes no arguments and finds the Task 13 bootstrap
socket at descriptor 3 and a status pipe at descriptor 4. The child builds its
runtime and NT layer from the bootstrap, acknowledges, and runs the image.
The parent holds a process object per child: a pidfd for lifetime, waits and
signalling, readiness of that pidfd through the Task 10 reactor
(`Reactor::poll`), `waitid` for reaping, and the child's D94 terminal record
on the status pipe for the full 32-bit exit code. No process runs another's NT
calls; the parent never runs the Windows loader in a forked copy of itself;
closing a process handle kills nothing and a parent's exit kills no child
(`PR_SET_PDEATHSIG` is never set).

## The Windows surface (what is real in M9, what is not)

- **Implemented:** `CreateProcessW`, `CreateProcessA` (the strings converted
  with the ANSI code page, `CREATE_UNICODE_ENVIRONMENT` still read as for W),
  `CreateProcessInternalW` (its token argument must be NULL, else
  `ERROR_NOT_SUPPORTED`), `GetExitCodeProcess`, `TerminateProcess` of a child,
  `OpenProcess`, `GetProcessId`, `GetProcessTimes`,
  `InitializeProcThreadAttributeList`, `UpdateProcThreadAttribute`,
  `DeleteProcThreadAttributeList`; in ntdll `NtOpenProcess` and
  `NtGetNextProcess`.
- **Private call:** `MinwineCreateProcess(Request)`, number 101, `Local`,
  argc 1; `NtOpenProcess` 102 `Broker` 4; `NtGetNextProcess` 103 `Broker` 5.
  The request block's layout is in `docs/abi.md` ("M9 CreateProcess"). The
  call is not exported (a `Minwine*` name).
- **Post-M9 (no consumer, an ABI larger than the need):** `NtCreateUserProcess`,
  `NtCreateProcess`, `NtCreateProcessEx` (a process object from a section with
  no thread, the fork primitive), `RtlCreateUserProcess`,
  `CreateProcessAsUserW` (no tokens). Their ledger rows move to POST.

## Name resolution and arguments (kernelbase; Microsoft Learn, CreateProcessW)

- `lpApplicationName` given: used as given, relative to the current directory
  when it is not a full path; no search, no default extension.
- `lpApplicationName` NULL: the module is the first token of
  `lpCommandLine`: up to the closing quote when it starts with one, else up to
  the first white space; an unquoted name containing spaces is tried as each
  longer prefix that ends before a space, in order ("c:\program files\sub
  dir\program name" tries `c:\program`, `c:\program files\sub`, ...). A name
  with no extension gets `.exe`; a name ending in a period gets none. A name
  without a path is searched in: the directory of the creating executable, the
  current directory, `GetSystemDirectory`, `C:\Windows\System`, the Windows
  directory, then `PATH` (`SearchPathW`).
- `lpCommandLine` is passed to the child unchanged (the child's
  `GetCommandLineW` is the exact string); NULL uses the application name. The
  W function may write to `lpCommandLine`, documented, and does not.
- Environment: NULL is the creator's current block (as it is now, after any
  `SetEnvironmentVariable`); a block is copied up to its double NUL, UTF-16
  with `CREATE_UNICODE_ENVIRONMENT`, else ANSI converted.
- Current directory: NULL is the creator's; otherwise a full path to an
  existing directory, else `ERROR_DIRECTORY` (267).
- Standard handles (replaced by D328, which measured Windows): with `STARTF_USESTDHANDLES` the three handles of
  `STARTUPINFO` become the child's when they are inherited; otherwise (and for
  a handle not inherited, or NULL) the child's standard handle is its own host
  stream, as D271 tag 7 encodes (a recorded difference until the console
  object, Task 40: Windows gives such a child an invalid or NULL value).
- Attribute lists (`STARTUPINFOEX`, `EXTENDED_STARTUPINFO_PRESENT`): our own
  opaque layout (a 24-byte header, 24 bytes per attribute: the same sizes
  `InitializeProcThreadAttributeList` reports on Windows x64).
  `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` filters the inherited handles to the
  listed ones (each must be inheritable, else `ERROR_INVALID_PARAMETER`); it
  needs `bInheritHandles`. Every other attribute is accepted by
  `UpdateProcThreadAttribute` when its size is right and refused by
  `CreateProcess` with `ERROR_NOT_SUPPORTED`.

## Creation flags

| flag | disposition |
|---|---|
| `CREATE_SUSPENDED` | supported: the initial thread's gate (below) |
| `CREATE_UNICODE_ENVIRONMENT`, `EXTENDED_STARTUPINFO_PRESENT` | supported |
| `CREATE_NO_WINDOW` | accepted: no child of minwine has a console window |
| `CREATE_NEW_CONSOLE`, `DETACHED_PROCESS` | accepted, recorded difference until Task 40: the child keeps the host streams; both together `ERROR_INVALID_PARAMETER` (documented) |
| `CREATE_NEW_PROCESS_GROUP`, `CREATE_DEFAULT_ERROR_MODE`, `CREATE_BREAKAWAY_FROM_JOB`, `CREATE_PRESERVE_CODE_AUTHZ_LEVEL`, `INHERIT_PARENT_AFFINITY`, `CREATE_SEPARATE_WOW_VDM`, `CREATE_SHARED_WOW_VDM`, the six priority classes, the `PROFILE_*` flags | accepted, no effect: no console control events, a child starts with the default error mode, no jobs, no priorities, no 16-bit or profiling support (Windows ignores or documents no observable effect for the program) |
| `DEBUG_PROCESS`, `DEBUG_ONLY_THIS_PROCESS`, `CREATE_PROTECTED_PROCESS`, `CREATE_SECURE_PROCESS` | `ERROR_NOT_SUPPORTED`, before anything is created |
| any other bit | `ERROR_INVALID_PARAMETER` |

## Validation before creation (returned as the CreateProcess error)

The runtime opens and reads the image through the NT layer: not found gives
the open's status (`ERROR_FILE_NOT_FOUND`, `ERROR_PATH_NOT_FOUND`), a file
that is not a PE image or not an x64 executable `STATUS_INVALID_IMAGE_FORMAT`
(`ERROR_BAD_EXE_FORMAT`, 193). A 32-bit image is a non-goal (plan §1) and gets
the same error, where Windows would run it under WOW64. The directory must
open as a directory (`ERROR_DIRECTORY`). An inheritable object that cannot be
transferred fails the creation (D276 point 1), and so does an inheritable
process or thread handle (kinds 9 and 10 stay reserved, below).

## The launch

1. Under the NT-layer lock: the family (created on first use, D272), the
   child's process and thread ids from its allocator, the export (all
   inheritable handles or the list's). Outside it: the image and directory
   checks, a close-on-exec `SOCK_SEQPACKET` pair, a close-on-exec pipe for the
   status (its write end nonblocking), a close-on-exec pipe for an `execve`
   error, the child binary's path, argv (`minwine-child` alone) and envp (the
   host environment) as C strings, all allocated before the clone; the two
   child descriptors are moved to numbers of at least 5.
2. `clone3` with `CLONE_PIDFD | CLONE_CLEAR_SIGHANDLER` and `SIGCHLD`, no
   `CLONE_VM`/`CLONE_VFORK` (a shared address space would need an assembly
   stub; the page-table copy is measured with the 1,000-iteration loop). The
   child runs only the stub in `sys::process`: `dup3` of the bootstrap end to
   3 and of the status end to 4 (no `O_CLOEXEC`), `close_range(5, ~0,
   CLOSE_RANGE_CLOEXEC)` so no other inherited descriptor survives `execve`
   (0 to 2 stay: the host standard streams), an empty signal mask, `execve`;
   on failure it writes `errno` to the error pipe and `_exit(127)`. No
   allocation, lock, logging or Rust standard library call runs there.
3. The parent reads the error pipe: end of file means `execve` succeeded; an
   `errno` is the creation error (`ENOENT` `STATUS_OBJECT_NAME_NOT_FOUND`,
   `EACCES` `STATUS_ACCESS_DENIED`, other `STATUS_UNSUCCESSFUL`), logged once
   with `Runtime::log`, and the child is reaped. Then it sends the bootstrap and
   waits for the ack outside every NT and runtime lock.
4. `minwine-child`: refuses any argument and a missing or wrong descriptor 3 or
   4 (exit 2, nothing else); installs descriptor 4 as its D94 terminal channel
   (`sys::terminal::initialize`); receives the bootstrap; claims the guest
   range; builds its NT layer (`children::nt_layer`), gateway and runtime;
   starts the timer scheduler if `NtLayer::has_family_timers` (D277); then
   acknowledges (0). Any failure before that acknowledges its NTSTATUS and
   exits. The image, command line (exact UTF-16; text that is not valid UTF-16
   is refused with `STATUS_INVALID_PARAMETER`, a recorded limit of the
   loader's `String` parameters), environment block (exact) and directory come
   from the bootstrap; the prefix too, so a child runs in its parent's prefix.
5. After the ack the parent commits the export, inserts the process and thread
   handles (a failure here kills and reaps the child it just made, and
   returns the error), and arms the pidfd's readiness poll. A failed ack, an
   end of file or a refusal rolls back: the export is dropped (its member
   reservation and references, D271), the child is killed if it still runs and
   reaped, every descriptor is closed. Nothing that is not ours is killed.

Loader, import and `DllMain` failures after the ack end the already created
child with their status as its exit code (the D94 record), as on Windows,
where `CreateProcess` succeeds and the child then fails (for example
`STATUS_DLL_NOT_FOUND`).

## CREATE_SUSPENDED

The child's initial thread, after its runtime and thread registration and
before any guest code (ntdll's process attach, `DllMain`, TLS callbacks, the
entry), reads the bootstrap socket for one 16-byte `MWRESUME` record. The
parent's initial-thread handle keeps a suspend count (1 when created
suspended); `NtResumeThread` lowers it and, at 0, sends the record once;
`NtSuspendThread` before that raises it (`STATUS_SUSPEND_COUNT_EXCEEDED` past
127). The rest of the child's runtime is not stopped (no `SIGSTOP`): only that
thread waits. If its parent ends first, a suspended child stays suspended, as
on Windows. Suspending the started initial thread of another process is
`STATUS_NOT_SUPPORTED`.

## Exit status, waits and reaping

- The child's terminal outcome is its D94 record (kind and full NTSTATUS),
  written once on descriptor 4. At the pidfd's readiness the parent, on the
  reactor thread and without the NT-layer lock, reads the child's times from
  `/proc` while it is a zombie (`waitid(WNOWAIT)`), reaps it
  (`waitid(P_PIDFD, WEXITED)`), and takes the exit code in this order: the
  code of a `TerminateProcess` this process sent, when the child died of
  `SIGKILL`; the record's status; a normal exit's 8-bit code (no record: the
  child entry ended before its channel); `STATUS_CONTROL_C_EXIT` for `SIGINT`;
  `STATUS_UNSUCCESSFUL` for any other signal death. Then it records the exit
  time and sets the process object's event: process and initial-thread
  handles are waitable and signal then.
- If the reactor refuses the poll (the ring disabled, D257), one host thread
  per child blocks in `waitid(WNOWAIT)` and does the same.
- A pidfd's readiness alone carries no code; the status pipe and `waitid`
  give it. Every child is reaped by its parent; a child whose parent ended is
  reparented by the kernel and reaped there.

## Objects and identity

- `Object::Process` stays the current process. A child is a process object
  (type name `Process`) and its initial thread a thread object (`Thread`) in
  the creator's handle table: duplicable, closable, waitable;
  `NtQueryInformationProcess` gives `ProcessBasicInformation` (exit status,
  `STILL_ACTIVE` before the exit; the process and parent ids; `PebBaseAddress`
  0, since another process's memory is not readable here) and `ProcessTimes`;
  `NtQueryInformationThread` gives `ThreadBasicInformation` for the initial
  thread, whose exit is the process's (a recorded limit: an initial thread
  that ends before its process signals late).
- `TerminateProcess` of a child needs `PROCESS_TERMINATE`; it records the code
  (the first one wins) and sends `SIGKILL` through the pidfd; a process that
  has already ended gives `STATUS_PROCESS_IS_TERMINATING`
  (`ERROR_ACCESS_DENIED`). `TerminateProcess` of the current process is
  unchanged.
- `OpenProcess`/`NtOpenProcess`: the current process's id gives a real handle
  to the current process; the id of a child this process created and still
  holds an object for gives a handle to that object; the id of another live
  member of the family gives `STATUS_NOT_SUPPORTED` (a recorded limit: process
  records in the arena are a follow-up); any other id
  `STATUS_INVALID_PARAMETER` (`ERROR_INVALID_PARAMETER`, Windows' answer for
  an id with no process). `NtGetNextProcess` enumerates the current process,
  then the children this process holds, in creation order, then
  `STATUS_NO_MORE_ENTRIES`.
- `GetProcessTimes`: the creation time the runtime records at start (for a
  child, the parent's system time at its creation), the exit time at the reap,
  kernel and user time from `getrusage(RUSAGE_SELF)` for the current process and
  from `/proc/<pid>/stat` for a child (live, or as a zombie before the reap).
- Ids come from the family allocator (D272): never reused within the family;
  pidfds keep each child's host pid from being reused while its object lives.
- An inheritable process or thread handle still fails a creation with
  inheritance (`STATUS_NOT_SUPPORTED`; record kinds 9 and 10 stay reserved);
  giving them family identities is a follow-up with the arena process
  records.

## Namespace

A child launches in its parent's prefix and family (D273); separate root
launches keep D273's limit and nothing here claims named-object
interoperability across roots.

## Ledger

`CreateProcessA`, `CreateProcessW`, `CreateProcessInternalW`,
`GetExitCodeProcess`, `TerminateProcess`, `OpenProcess`, `GetProcessId`,
`GetProcessTimes`, `NtOpenProcess`, `NtGetNextProcess` are Task 14's (the
identity rows move from T13, whose follow-up names Task 14);
`InitializeProcThreadAttributeList`, `UpdateProcThreadAttribute`,
`DeleteProcThreadAttributeList` move from POST to Task 14 (the handle-list
filtering needs them). `NtCreateProcess`, `NtCreateProcessEx`,
`RtlCreateUserProcess` and `CreateProcessAsUserW` move to POST.
`GetStartupInfoW`/`A` stay as they are (M4, tested, POST). The rules change in
`docs/m9-scope-rules.tsv`; the ledger is regenerated with `docs/m9-ledger.awk`.

## Rules out

- `fork` (or `clone` without `exec`) running the Windows loader, or any Rust
  allocation, lock, SDL call or logging between `clone3` and `execve`.
- A private launcher option in `minwine run`'s argument list, or reading a user
  argument as one: the child binary has no arguments, and the Windows command
  line travels only in the bootstrap.
- `PR_SET_PDEATHSIG`, killing a child when its handle closes, or `SIGSTOP` of a
  whole runtime for `CREATE_SUSPENDED`.
- Treating pidfd readiness as an exit code, or an 8-bit host status as the
  Windows code when a record exists.

## Choices left to the user (defaults in force)

- `CREATE_NEW_CONSOLE`/`DETACHED_PROCESS` accepted with the host streams until
  Task 40 (alternative: refuse with `ERROR_NOT_SUPPORTED`).
- `OpenProcess` of a family member that is not the caller's own child:
  `STATUS_NOT_SUPPORTED` until arena process records (a layout version 3 with
  an exit cell and a holder bitmap per member) are built.
- The exit code of an unrecorded signal death: `STATUS_CONTROL_C_EXIT` for
  `SIGINT`, `STATUS_UNSUCCESSFUL` otherwise.

**Unverified natively until the `m9_createprocess` run:** the search order and
`.exe` rules beyond the documented cases, the error codes for a missing image,
a non-image, a bad directory and conflicting flags, `ERROR_ACCESS_DENIED` for
terminating an ended process, `STILL_ACTIVE` before exit, and the handle-list
attribute without `bInheritHandles`.
