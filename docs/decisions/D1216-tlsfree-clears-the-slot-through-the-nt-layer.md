# D1216. M11: TlsFree clears the slot in every thread through NtSetInformationThread (amends D75)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1252
- **Superseded by:** —

**`NtSetInformationThread(ThreadZeroTlsCell)` writes 0 to one TLS cell of
every live thread, and `TlsFree` calls it. kernelbase no longer keeps a list
of TEBs.** This replaces D75's sentence that the class is
`STATUS_NOT_IMPLEMENTED` and that kernelbase zeroes the cell itself.

## The defects

kernelbase listed each thread's TEB at `DLL_THREAD_ATTACH` and took it off at
`DLL_THREAD_DETACH`. That missed three cases:

- A thread that another one ends (`TerminateThread`, D1106) runs no detach.
  Its freed TEB stayed in the list, and the next `TlsFree` wrote to it: the
  program ended with 0xC0000005 in kernelbase. This is as old as D1106; it
  was reproduced in both widths on a build without D1190 to D1194.
- A thread made with `THREAD_CREATE_FLAGS_SKIP_THREAD_ATTACH` was never in
  the list, so it kept the old value in a slot that was allocated again.
- `TlsFree` gave the index back before it zeroed the cells. A thread that got
  the index in between and set a value could lose it.

## The rule

- `TlsFree` holds the PEB lock, has the cell zeroed, and only then clears the
  index's bit. A failure of the call is `TlsFree`'s failure, and the index
  stays allocated.
- The NT layer checks the arguments and calls a hook the runtime installs.
  Without the hook the class is `STATUS_NOT_IMPLEMENTED`.
- The runtime writes through its thread table, with the table's lock held. A
  thread is in the table from before it runs until it has left guest code for
  good, and it leaves the table before its TEB is unmapped, however it ends.
  A TEB that is not in the table yet is new, so all its cells are 0.
- In a 32-bit process the cells are the TEB32's, 4 bytes wide. The TEB64's
  are not touched.
- A cell from 64 on lies in the heap block behind the thread's
  `TlsExpansionSlots`. Its own thread sets that pointer and takes it away as
  it ends, both with the PEB lock, so no block is freed while a cell in it is
  written. A thread that another one ends leaves its block allocated.
  A pointer the program broke is passed over.

`RtlExitUserProcess` takes the PEB lock before it stops the other threads
(D75), so none of them is stopped inside `TlsFree`.

## What Windows does

Documented: `TlsFree` and `TlsAlloc` give a slot whose values are zero, and
`ThreadZeroTlsCell` is class 10. Everything else about the class is
**inferred**, not observed:

| arguments | status |
|---|---|
| a length other than 4 | `STATUS_INFO_LENGTH_MISMATCH` |
| another thread's handle | `STATUS_INVALID_PARAMETER` |
| a cell from 64 + 1024 on | `STATUS_INVALID_PARAMETER` |
| a handle without `THREAD_SET_INFORMATION` | `STATUS_ACCESS_DENIED` |

`m11_tls_free` and `m11_wow64_tls_free` print these lines with "(rule)". The
programs are self-checking and can run on Windows to settle them.

## Not changed

Fiber-local storage does not use TEBs: ntdll keeps its own list of the
threads' arrays, on the heap. A thread that another one ends leaves its array
allocated and listed, so `FlsFree` still reaches valid memory. It costs one
array per ended thread.
