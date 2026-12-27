# D1440. M11: thirteen small system DLLs are typed, and a thread's MMCSS association is its own

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1442
- **Superseded by:** —

**Decision.** psapi, version, userenv, powrprof, wtsapi32, mpr, shfolder, cfgmgr32, sensapi, imagehlp, avrt, wsock32 and iphlpapi are converted as wintrust was (D1362; `docs/plans/typed-guest-dlls.md`, row B): their exports, their imports and their own functions say in their types what a pointer or a handle is. version has only forwarders, so nothing changed in it. The defects below, in avrt, imagehlp, iphlpapi and powrprof, are repaired. It amends D770 (avrt, powrprof), D884 (how imagehlp reads the file), D907 (`IcmpSendEcho`) and D958 (`GetIfTable2`).

**Types for every DLL** (guest-common):
- `FileHandle` is the handle of a file, a pipe, a console or a device. It becomes a `Handle` freely, and a `Handle` becomes one only with `FileHandle::of`. `FileHandle::INVALID` is `INVALID_HANDLE_VALUE`.
- `Socket` is a `SOCKET`, with `Socket::INVALID`.
- `GuestPtr::probe_write` faults if the address cannot be written, and leaves the memory as it is.

**Types of the DLLs.** `HAvrt` (avrt), `HIcmp`, `CompartmentId` and `MibIfTable2` (iphlpapi), `HEnum` and `WnetError` (mpr), `ConfigRet` and `DevInst` (cfgmgr32), `PowerInformationLevel` (powrprof), `Image` with the owners of its section and view (imagehlp).

**avrt.**
- `AvSetMmThreadCharacteristics` wrote `*TaskIndex` with the DLL's lock held. When the address was bad and the program handled the exception, the lock stayed taken, and every later call of the process hung. The program's memory is now touched without the lock, and a bad address faults before there is an association.
- An association ends once. Two threads that ended one at once could both succeed, and the second could end the association that another thread had just been given.
- Only the thread that made an association ends it. Learn: the function "must be called from the same thread" that made it; "Otherwise, the function will fail." That the error is `ERROR_INVALID_HANDLE` is inferred.
- An association ends with its thread. After 256 threads that had ended without a revert, no thread got one any more.
- `*TaskIndex` is 0 or an index that a call gave; another value is `ERROR_INVALID_TASK_INDEX` (Learn). That an index given for one task is taken with another task's name is inferred.

**imagehlp.** It read through the program's handle: it moved the file pointer, read, and put it back. Threads that shared a handle got wrong answers, a program that was reading the file lost its place, and an `Indices` that could not be written left the pointer moved. The file is now read through a mapping, as in D1362. Its size is asked once for each call. Nothing is open any more when the program's memory faults. That Windows leaves the pointer alone is inferred still.

**iphlpapi.**
- `IcmpSendEcho` did not look at the handle. One that is none is `ERROR_INVALID_PARAMETER` (Learn), after the check of the reply's size (inferred). An event that the program made itself passes.
- `GetIfTable2` and `GetIfTable2Ex` with a `Table` that cannot be written left the table's block behind.

**powrprof.** `ProcessorInformation` with an `InputBuffer` was answered. Learn: it "must be NULL; otherwise the function returns ERROR_INVALID_PARAMETER". It is `STATUS_INVALID_PARAMETER`, as the function returns an `NTSTATUS` (inferred).

**What stays the same.** Every other answer, last error and output. No defect was found in the other nine DLLs.

**What is left.** cfgmgr32 does not use `pszFilter`, does not refuse filter flags that exclude each other, and does not refuse a NULL `PropertyBuffer` with a size. Learn gives no code for these, so they wait for `m11_small_probe`, which prints what Windows answers to these and to everything inferred here. The registry keys in userenv are `Handle` until there is a type for them.

**What it rules out.** Writing to the program's memory while a DLL's own lock is held, and moving the file pointer of a handle that the program passed.

**Checks.**
- Cases `m11_small_edges` and `m11_wow64_small_edges` have 27 checks each. With the old DLLs 14 fail in each width, in every run. With the new ones 20 runs in each width pass.
- A throwaway program made random calls to all of the DLLs but version, 626,553 lines of answers in each width. The old and the new DLLs give the same lines. What was repaired is left out.
- `ImageEnumerateCertificates` takes 25 µs (108 to 127 before), `ImageGetCertificateHeader` 24 (67 to 89), and `ImageGetCertificateData` with 9,000 bytes 36 (58 to 76). In a 32-bit program they take 35, 35 and 66 (111 to 114, 75, 66 to 68). avrt's calls take the same time.
- Nothing was run on Windows.
