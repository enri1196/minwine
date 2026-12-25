# D1143. M11 WoW64: user APCs, process lists and the check of what 32-bit DLLs pass each other

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1190, D1256
- **Superseded by:** —

The project's own test programs, built for i686, say what 32-bit programs
still lack. This entry is what the first two rounds of them changed. It amends
D1129 (the checks), D1131 (APCs, stack walks), D1132 and D1135 (the calls that
were not converted).

## User APCs

32-bit code gets its APCs: `QueueUserAPC`, `NtQueueApcThread(Ex)`, timer APCs
and I/O completion routines. The host queues and takes them as it does for
64-bit code. The 32-bit ntdll runs them as D249, D251 and D252 say, with a
registration at `fs:[0]` in the place of the x64 unwind handler:

- a routine is called with `(NormalContext, SystemArgument1, SystemArgument2)`
  as `stdcall`, and ESP is taken back from EBP, whatever it popped;
- an exception passes the registration by, and an unwind through it runs the
  APCs still queued, then goes on.

## Process and image information

- `SystemProcessInformation` is given in the x86 layout, which is shorter, in
  the caller's own buffer. Its needed length is the x64 one's. Toolhelp's
  snapshots work with it.
- `SectionImageInformation` and `NtQueryMultipleValueKey` are converted.
- The loader lock's cookie has 32 bits in both kinds of process: the low 16
  bits of the thread id, then of the recursion level. With the thread id in
  the upper half, 32-bit code gave back a cut cookie, the lock stayed held,
  and no other thread of the process could start or end. The lock knows its
  owner, so the cookie is only checked. In a debug build the write-back of a
  pointer-sized result that has more than 32 bits now panics.
- An image view of a 32-bit process lies below its limit even when the
  image's own base does not. An i386 image is that process's own machine, and
  an x64 one gives `STATUS_IMAGE_MACHINE_TYPE_MISMATCH` (inferred from D445's
  rule, not observed).
- `GlobalMemoryStatus` gives at most what a 32-bit `SIZE_T` holds, and
  2 GB - 1 to a program without `LARGEADDRESSAWARE` (Learn).
- `MAXIMUM_PROCESSORS` is 32 in 32-bit code (Learn): `SetThreadIdealProcessor`
  gives it to the NT call as 64.
- One machine key store: DPAPI's machine keys are read and written through
  `Sysnative` by 32-bit code.
- `INPUTCONTEXT` is written in the program's own layout, by the host too.

## Stack reports

A crash of a 32-bit program is reported with its call stack (D843, D853):
the frames by the saved EBPs, then the words on the stack that point into a
module's code, which are not frames and are listed as such.

## A check of the imports

`cargo xtask check-guest-binaries` compares, for the 32-bit set, the argument
bytes with which each DLL imports another's function with the bytes that
function's export pops, through forwarders. Both are in the DLLs' symbol
tables (`_Name@N`). D1129's check has the exports against the SDK; nothing had
the other side. An `imports!` line with a `u64` where the export takes a
pointer built and linked, and shifted every later argument: 32-bit
`CryptGenRandom` returned TRUE and left the buffer as it was. The check found
two more, in the root certificates of wininet and in kernelbase's report of an
unhandled exception.

It also refuses an export that is another DLL's function. For a 32-bit DLL's
export `X` the linker looks for `_X` before `_X@N`, and finds the import
library of a DLL that exports `X` too. comdlg32's `DllGetClassObject` was
shell32's, so no 32-bit program could make a file dialog, and user32's
`LoadString` was kernelbase's. Such a name is exported as `X = own_X`, a
label from `own_entry!`.

## Not there yet

Of the calls D1135 lists, these remain: another thread's x86 `CONTEXT`,
`NtSetTimerEx`, `NtGetWriteWatch`, `NtQueryOpenSubKeysEx`,
`NtQueryDirectoryObject`, `NtSetInformationProcess` and `NtCreateUserProcess`.
`NtNotifyChangeMultipleKeys` takes one more key at most.

A 32-bit process takes about 30 ms to start and a 64-bit one 8 ms (stripped
DLLs, a program that only exits): the host reads each PE32 image whole and
copies it, where it maps a PE32+ one from its file.

## Tests

- `m11_process_calls` and its twin `m11_wow64_process_calls`: each call above
  that a program can see, and in 32-bit code an APC that raises to a frame
  outside the wait.
- The twins `m11_wow64_pipes`, `m11_wow64_copyfile`, `m11_wow64_iocp`,
  `m11_wow64_dirnotify`, `m11_wow64_timer` and `m11_wow64_dpapi` of M9's and
  M11's own cases.
- Unit tests of the conversions, the cookie, the image view, the x86 stack
  walk and the check.
