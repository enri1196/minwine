# D986. ntdll builds process parameter blocks with RtlCreateProcessParametersEx, RtlCreateProcessParameters, RtlDestroyProcessParameters and the normalize pair

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's ntdll exports `RtlCreateProcessParametersEx`,
`RtlCreateProcessParameters`, `RtlDestroyProcessParameters`,
`RtlNormalizeProcessParams` and `RtlDeNormalizeProcessParams`. A block is
one process-heap allocation holding the `RTL_USER_PROCESS_PARAMETERS`
structure, its eight strings and a copy of the environment. The logic is in
`rtl::procparams`, and the exports are in ntdll's `procparams.rs`.

## Why

The PS PC SDK packer in God of War Ragnarök's helpers maps
`\KnownDlls\ntdll.dll` (D984). It then died with
`unhandled exception 0xC0000005 at 0x0`, from `call *%r10` with r10 NULL.
What the gdb traces under minwine show is filed in
`docs/m11-evidence/pspc-appmgr/nullcall-trace.txt`.

## Observed under minwine (not on Windows)

- **The call's arguments** are `RtlCreateProcessParametersEx`'s eleven:
  - an output pointer;
  - the image path `\??\C:\ProgramData\...\runtime.dll`;
  - NULL for `DllPath`, `CurrentDirectory` and `CommandLine`;
  - a copy of the process environment;
  - NULL for `WindowTitle`, `DesktopInfo`, `ShellInfo` and `RuntimeData`;
  - `Flags` 1, `RTL_USER_PROC_PARAMS_NORMALIZED`.
- **Where r10 comes from.** It is a function table entry that the packer
  fills by name. The packer compares the `\KnownDlls` copy's `.text` with
  the loaded ntdll's and finds no difference. It then walks the loaded
  ntdll's export names, hashes each one, and compares the hashes with its
  own constants inside its virtual machine. A name that ntdll lacks leaves
  its entry NULL. `RtlCreateProcessParametersEx` was missing, and it is the
  first such entry the packer calls.
- **Other missing names.** The trace holds the hashes of 17 other names
  that minwine's ntdll lacks, for example `NtCreateThread`,
  `NtReadVirtualMemory`, `NtSetInformationProcess`, `DbgUiRemoteBreakin` and
  `LdrInitializeThunk`. The evidence file lists them all. This decision adds
  only the process parameter family. The others are left for when the
  packer calls them, each under its own decision.

## Inferred, not observed

No native run has called these functions. The rules come from phnt's
prototypes and from ReactOS, which was read for behaviour only and not
copied.

- **The defaults.** A NULL argument stands for:
  - `DllPath`, `CurrentDirectory`: the calling process's values;
  - `Environment`: the calling process's block;
  - `CommandLine`: `ImagePathName`;
  - `WindowTitle`, `DesktopInfo`, `ShellInfo`: an empty, NUL-terminated
    string;
  - `RuntimeData`: an empty string with no buffer.

  The current directory's handle, `ConsoleHandle` and `ConsoleFlags` are
  copied from the calling process. The standard handles are zero.
- **The layout.**
  - The structure comes first. The strings follow, each 8-byte aligned, in
    this order: current directory, DLL path, image path, command line, window
    title, desktop, shell, runtime data. The environment's copy comes last.
  - The current directory gets a trailing backslash when it lacks one, and
    room for `MAX_PATH` units.
  - The image path and the command line get room for their length and a
    NUL. The other strings get the larger of that and their own
    `MaximumLength`.
  - `Length` and `MaximumLength` count the structure and the strings, not
    the environment.
  - `Environment` points at the copy, and `EnvironmentSize` is the copy's
    size in bytes.
- **The forms.**
  - With `RTL_USER_PROC_PARAMS_NORMALIZED` in `Flags`, the buffers hold
    addresses and the flag is set. Without it, the buffers are offsets from
    the block and the flag is clear.
  - `RtlCreateProcessParameters` is the `Ex` form with `Flags` 0.
  - The normalize pair converts the eight string buffers. It skips NULL
    buffers, leaves a block that is already in the target form unchanged,
    and returns the block, or NULL for NULL.
- **The memory.** The block comes from the process heap, and
  `RtlDestroyProcessParameters` frees it there and returns
  `STATUS_SUCCESS`.
- **Failures.**
  - A string longer than a `UNICODE_STRING` can hold returns
    `STATUS_NAME_TOO_LONG`.
  - When there is no memory, the call returns `STATUS_NO_MEMORY`.
  - A bad pointer faults in the guest, as it does on Windows.

## The native probe that would settle it

`tests/guest-progs/m11_procparams.c` prints `info.*` lines where Windows'
answer is inferred:
- whether the backslash is added;
- the room given to the current directory;
- whether the environment is copied, and where;
- whether `EnvironmentSize` is set;
- `Length` against `MaximumLength`;
- whether the block is its own page allocation;
- whether `ConsoleHandle` is inherited.

A run of the program on Windows 26100 through the manual workflow would
show those answers. That run needs the user's yes and is proposed, not run.

## What this rules out

- A NULL or fake-success stub for these names.
- Code written for the packer specifically.
- Implementing the other missing names under this decision.
