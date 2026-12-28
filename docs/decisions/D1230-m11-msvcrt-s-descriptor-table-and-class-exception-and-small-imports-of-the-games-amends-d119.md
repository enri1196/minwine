# D1230. M11: msvcrt's descriptor table and class exception, and small imports of the games (amends D119)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1256, D1464
- **Superseded by:** —

msvcrt.dll exports its descriptor table as `__pioinfo` and its class
`exception`, in both widths. This replaces D119's descriptor array "with no
fixed limit": the table has at most 2048 descriptors. setupapi, shlwapi and
advapi32 get the few functions that the files of BioShock and Batman: Arkham
City import and minwine did not have.

No Windows run has shown any of this. The sources are Microsoft's
documentation where it covers a function, and otherwise what is named below.

## msvcrt: the descriptor table

`d3dx9_43.dll` and `d3dx11_43.dll` import `__pioinfo` and `__badioinfo`.

- `__pioinfo` is an array of 64 pointers to blocks of 32 `ioinfo` entries. A
  block is allocated when the ones before it are all in use, so a program can
  open 2048 descriptors; `_open` then fails with `EMFILE`.
- An entry has 56 bytes on x64 and 36 on x86: the handle, the flag byte
  `osfile`, the byte read ahead `pipech`, `lockinitflag`, and a critical
  section. The layout is the one public programs that reach into the table
  declare (Perl's `win32.h`). It is inferred for today's msvcrt.dll.
- `pipech` is a line feed when no byte is read ahead. A free entry has the
  handle -1.
- **`lockinitflag` stays 0** and the critical section is never initialized:
  one lock guards the whole table. A program that enters an entry's lock by
  itself would fail; none is known here.
- `__badioinfo` is a free entry. It stands for descriptor -1.

`_getdrives` forwards to ucrtbase's.

## msvcrt: the class `exception`

The same two DLLs import its constructors, destructor, assignment, `what` and
vtable. An object is `{vtable, text, whether the text is its own}`, 24 bytes on
x64 and 12 on x86.

- Construction from a text copies it; the form with an `int` keeps the pointer.
- A copy copies the text if the source owns its text.
- `what` without a text is "Unknown exception".
- The vtable has the deleting destructor and `what`, and a type descriptor for
  `.?AVexception@@`, so a thrown object is caught by its type.

## setupapi

`paul.dll`, the copy protection both games ship and which runs as it is, imports
these.

- `SetupDiGetDeviceInterfaceDetailA` and `CM_Get_Device_IDA` answer as the W
  forms, with the text in the ANSI code page.
- `CM_Get_Parent` gives the root of the device tree for every device, and
  `CR_NO_SUCH_DEVNODE` for the root. **Limit `device-parents`:** Windows has
  buses and controllers between them. minwine has no such devices to name, and
  invents none.

## shlwapi and advapi32

The setups of Batman's redistributables import these.

- `PathRemoveBlanksA` and `W` remove spaces at both ends of a path, in place.
- `InitiateSystemShutdownA`, `W`, `ExA` and `ExW` return FALSE with
  `ERROR_ACCESS_DENIED`, always. A Windows program does not turn off the host,
  as with `ExitWindowsEx` (D1136). The error is inferred from the message
  `shutdown.exe` prints for a user without the right.

## Tests

`m11_msvcrt_exception` and `m11_setup_imports`, with their x86 twins
`m11_wow64_…`. The first may run on Windows, where it also shows the entry size.
The second must not: a Windows that allows it would shut down.
