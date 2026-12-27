# D1442. M11: the small system DLLs answer as Windows was seen to, and an MMCSS association is not its thread's own

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** What D1440 inferred about avrt, imagehlp, iphlpapi and powrprof was asked of Windows, and so were cfgmgr32, mpr, userenv, wsock32 and wtsapi32 where Learn is silent. The answers are in native runs L1 (52143568863), B1 (52145632100), B2 (52146463468) and B3 (52146704447), under `docs/m11-evidence/typed/`. The DLLs now give them, in both widths. This amends D1440, D770 and D778 (avrt, powrprof, cfgmgr32), D858 (wtsapi32), D1137 (mpr), D737 (userenv), D884 (imagehlp), D907 and D909 (iphlpapi) and D806 (wsock32's `recv`).

**What of D1440 was wrong.**
- avrt: an association does not belong to the thread that made it. Any thread sets its priority and ends it, also after its thread has ended. Learn says that this fails; Windows does not fail it. An association still ends once.
- avrt: the end of a thread does not end its association. The handle stays good until somebody ends it.
- imagehlp: Windows does read through the handle's file pointer, and threads that share a handle get wrong answers there too. The old DLL was no worse than Windows. The mapping of D1440 stays, for it answers the same and never moves the pointer, but its two race checks are gone from the test, because Windows fails them.

**avrt.**
- `*TaskIndex` is a new index for 0 and for 0xFFFFFFFF. Another value is good while a living thread has it for the same task, and `ERROR_INVALID_TASK_INDEX` otherwise.
- A second association in one thread is `ERROR_THREAD_ALREADY_IN_TASK`. A task name that is none comes before a bad index, and that before the second association.
- The end of `INVALID_HANDLE_VALUE` succeeds and ends nothing.

**imagehlp.** A handle for overlapped I/O is read. An empty file is `ERROR_INVALID_PARAMETER`, not `ERROR_BAD_EXE_FORMAT`. Memory that cannot be used, and a NULL `Certificate` with room, are `ERROR_INVALID_PARAMETER` in 64 bits and a fault in 32. Success sets the last error to 0.

**cfgmgr32.** Bad pointers, flags and filters have Windows' codes in Windows' order. A device instance ID has three parts that are not empty, and no space or comma; anything else is `CR_INVALID_DEVICE_ID`. The root has its instance ID as a property.

**iphlpapi.** `IcmpCloseHandle` closed whatever handle it was given, so it closed the program's event or file. An ICMP handle is now minwine's own and nothing else passes for one: `ERROR_INVALID_PARAMETER` from `IcmpSendEcho`, `ERROR_INVALID_HANDLE` from `IcmpCloseHandle`. A reply buffer with no room for the data is `IP_GENERAL_FAILURE`. Compartment 0 is the default one, and one that is not there is `ERROR_NOT_FOUND`.

**mpr.** NULL is `ERROR_INVALID_ADDRESS`. A name that starts with `LPT` or `COM` and goes on is a port, `ERROR_FILE_NOT_FOUND`. Without a connection nothing looks at the length. Connected, remembered and recent connections can be listed, and there are none.

**powrprof.** A level that only asks refuses an input, and an output that is NULL or has no room, with `STATUS_INVALID_PARAMETER`. So is every level after 96.

**userenv.** The pseudo-handle of the thread's token (-5) is none while the thread does not impersonate, and each bad token is `ERROR_INVALID_HANDLE`. A buffer that is too short gets as much as it holds, with a NUL.

**wsock32.** `recv` and `recvfrom` take `MSG_PARTIAL`. (ws2_32's take it too, as B1 shows: D1441.)

**wtsapi32.** A window has as many registrations as were made. An end without one is `ERROR_FILE_NOT_FOUND`, and a window of another process `ERROR_WINDOW_OF_OTHER_THREAD`. There is still no `WM_WTSSESSION_CHANGE`.

**What differs from Windows, and stays.**
- Limits of minwine: no device tree, so the lists of cfgmgr32 are empty; no echo is sent; no adapters (`ERROR_NO_DATA`, also with a `Reserved` that is not NULL, where Windows says `ERROR_BUFFER_OVERFLOW`); the power levels but `ProcessorInformation` are `STATUS_NOT_SUPPORTED`.
- Where Windows faults, minwine refuses: an ICMP handle that is none, `GetIfTable2(NULL)` (Learn: `ERROR_INVALID_PARAMETER`), and in 32 bits a NULL for mpr. The second end of a WNet enumeration is `ERROR_INVALID_HANDLE`, where Windows corrupts its heap.
- An mpr name that cannot be read faults (D14), as in 32-bit Windows. 64-bit Windows says `ERROR_INVALID_ADDRESS`.
- avrt: a `TaskIndex` that can be read but not written faults before there is an association. Windows faults after it, and the thread keeps one whose handle nobody knows.
- `WTSUnRegisterSessionNotification` raises `RPC_S_CALL_CANCELLED` in 32-bit programs on Windows. minwine does not.
- Some Windows functions set the last error to 0, or to 997, when they succeed. Only imagehlp's do here, for nobody can rely on the others.
- An option of `getsockopt` that fails, and some options that are missing, are ws2_32's (D1441).

**What is still inferred.** The bound of 256 enumerations and 256 ICMP handles is minwine's own. `RESOURCE_GLOBALNET` and `RESOURCE_CONTEXT` are `ERROR_NO_NETWORK` from Learn: the probe does not ask, because it would search the network.

**What it rules out.** Tests of these DLLs that expect what Windows was not seen to do. A handle type of a DLL that takes any NT handle for its own.

**Checks.**
- `m11_small_edges` has 67 checks and `m11_wow64_small_edges` 63. All pass on Windows (B3), and on minwine 20 times of 20 in each width. With D1440's DLLs 40 and 33 fail.
- `m11_small_probe` printed the same as B2 in 373 lines in 64 bits, and 364 in 32. The 113 and 122 others are the differences listed above; 54 of them in each width are the power levels that minwine does not support.
- 14 neighbour cases pass.
