# D1154. M11 WoW64: kernel32's newer functions and thread stops in 32-bit programs (amends D1106, D1112, D1118, D1122, D1129, D1139)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1157, D1190, D1192, D1199
- **Superseded by:** —

The functions D1106 to D1122 added to kernel32, kernelbase and ntdll work in
32-bit programs too, and a 32-bit thread can be suspended and ended by
another thread. The two lines of work were written side by side; this entry
settles where they met. The user asked for the join on 2026-12-24.

## Where they disagreed

- **Decision numbers.** Both sides had D1106 to D1135. The WoW64 entries are
  now D1124 to D1153 (18 added to each), and every reference to them with
  them.
- **The host's FS base** (`TebBlock.wow64_host_fs`) is at TEB64 `+0x1938`:
  `+0x1928` to `+0x1937` hold D1106's stop counts.
- **`FLAG_ELEVATED`** of the process creation request is 256: 128 was taken.
- **`GetSystemDEPPolicy`** is OptIn (D1112), the documented default of client
  Windows, not AlwaysOn (D1139). A 32-bit process still has DEP on for good,
  and a 64-bit one still gets `ERROR_NOT_SUPPORTED` from
  `Get`/`SetProcessDEPPolicy`.
- **`GetMachineTypeAttributes(IMAGE_FILE_MACHINE_I386)`** is `UserEnabled |
  Wow64Container` (5). D1112 gave 0 because no x86 program ran then. The
  value is taken from Learn's flags, not observed.
- **`HPCON` values** start at 0x0C0F0010. They were past 4 GiB, which 32-bit
  code cannot hold.

## Stopping a 32-bit thread

- Whether a thread is in a 32-bit program is asked of the thread itself: its
  TEB64's `wow64_host_fs` is not 0. There is no flag for the process, since a
  thread may have no TEB, or a TEB of its own in a test.
- 32-bit code keeps D1106's counts in its TEB32: `no_stop` at `+0x1068`,
  `no_kill` at `+0x106C`, `stop_pending` at `+0x1070`. The host reads them
  there.
- A 32-bit thread ends through the 32-bit entry's own return, which puts the
  host's FS base and stack back.
- Reading or setting the registers of another 32-bit thread stays as D1143
  left it: not in the 32-bit DLLs, and `STATUS_NOT_IMPLEMENTED` below them.

## Calls converted for 32-bit code

- `NtSetInformationProcess` (`QUOTA_LIMITS` in both lengths),
  `NtQueryInformationProcess` of the same, `NtWriteVirtualMemory`,
  `NtLockVirtualMemory`, `NtUnlockVirtualMemory`,
  `NtSetInformationVirtualMemory`, `NtTerminateJobObject`,
  `MinwineAdviseVirtualMemory` and the registry quota.
- The two working-set classes of `NtQueryVirtualMemory` have a bit of
  minwine's own (0x80000000) with which the handler writes 4-byte blocks. The
  size of a working set is not known before it is read, so it cannot go
  through the thunk area. Pages past 4 GiB are left out: they are minwine's
  own 64-bit part, and an x86 block has no room for their number (inferred).
- A pointer field's 32-bit form is 4 bytes even when padding follows it. The
  conversion read the padding as its upper half.

## What stays out

- The XSTATE functions, `EnableProcessOptionalXStateFeatures` included, are
  only in the 64-bit DLLs.
- `PROCESS_INSTRUMENTATION_CALLBACK` from 32-bit code is
  `STATUS_NOT_IMPLEMENTED`: the runtime would enter the callback as 64-bit
  code.
- In a debug build the 32-bit DLLs do not fit in their 4 MiB slots because of
  their debug sections. They are relocated copies then, and their pages read
  as not shared.

## Evidence

Each `m11_k32_*` program that checks itself is built for x86 as well (cases
`m11_wow64_k32_*`). `m11_wow64_suspend` suspends and ends 32-bit threads that
run, wait, hold locks and use sockets. None of it has run on Windows yet.
