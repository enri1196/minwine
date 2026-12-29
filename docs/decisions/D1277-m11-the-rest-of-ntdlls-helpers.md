# D1277. M11: the rest of ntdll's helpers

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1404, D1400, D1416, D1425, D1426, D1427, D1428, D1429, D1430
- **Superseded by:** —

ntdll exports 229 of package P04's 265 functions (D1270): address and OEM text, locale names, registry helpers, the loader's, paths and process parameters, registered waits and timers, event tracing, times and system information, heap extras, activation contexts, user stacks and processes. 143 are `tested`, 60 `partial`, and 26 are `stub`s that refuse with a status, each with its reason in `api/status.txt`. The other 36 are left out.

Decided by the agent that built the package, and flagged for review in the pull request.

**Sources.** Learn, the SDK headers and phnt. No native run was made: every item under "Inferred" is open. Wine 12 was run, not read, with programs of our own; what only that shows is marked "seen running Wine". An independent reviewer compared the first four families with Wine's and ReactOS's expectations; rules known only that way are inferred, and our tests have inputs of their own. Of ReactOS, `sdk/lib/rtl/assert.c`, `dll/ntdll/rtl/uilist.c` and `dll/ntdll/rtl/libsupp.c` were opened, for `RtlAssert` and `RtlDosApplyFileIsolationRedirection_Ustr`. No file of Wine was opened. A second review found that `RtlAssert`'s text, the checks of `RtlDosApplyFileIsolationRedirection_Ustr`'s arguments and the test of user stacks were too close to theirs. All three were thrown away and written anew from phnt and Learn, without opening those files again.

**One implementation of each rule.**

- Address text is `winsock`'s, for ws2_32 too. This changes ws2_32: a mapped address with a zero seventh group is hexadecimal, dotted parts take leading zeroes, and ISATAP and translated addresses are written dotted.
- Registered waits, the user DLL directories and the default search flags (D179, D908) move from kernelbase to ntdll, and kernelbase calls ntdll. So does `HeapCompact`.
- The API set table moves from `loader` to `rtl`, which both the host and ntdll use (D21, as D682 item 5 asks).
- `RtlIsTextUnicode` and advapi32's `IsTextUnicode` (D1281) share `rtl::textuni`, which now lets a text end in a NUL.
- Two private exports join D687's and D981's: `minwine_dll_notification`, which the runtime calls, and `minwine_dll_directories`, which kernelbase calls.

**Rules.**

- *Text.* A counted OEM conversion that meets an unmappable character is `STATUS_UNMAPPABLE_CHARACTER` (Learn; Wine writes `?`). A custom table of NULL or 65001 is UTF-8. `RtlIpv4StringToAddress` ends at a `:` whatever follows (Learn; Wine refuses a bad port).
- *Loader.* The search orders are Learn's. The permanent mode of `RtlSetSearchPathMode` may be set again. DLL notifications come after binding and before the first `DllMain`, and on unload after the last one; a function is taken off under the loader lock. There are no known-DLL sections (D984).
- *Waits.* `UnregisterWaitEx` waits for a running callback only when asked, as Learn says and as timers do (D346): otherwise it is FALSE with `ERROR_IO_PENDING`. Before, kernelbase always waited. `DeleteTimerQueueEx` counts the timers deleted before it whose callbacks still run: it waits for them, or answers `ERROR_IO_PENDING` (Learn: it "waits for all callback functions to complete").
- *Event tracing.* There are no sessions (D771): a write checks its arguments and reaches nobody. Trace messages, which need a session handle, are refused.
- *Time and system.* The zone is UTC and setting it is refused (D53). Product information needs major version 6 or higher (Learn). Nothing can be made critical: that takes `SeDebugPrivilege`, so the answer is `STATUS_PRIVILEGE_NOT_HELD`.
- *Heap.* `RtlCompactHeap` answers the largest committed free block and joins none (D48). `RtlZeroHeap` leaves the thread caches (D393), and `RtlFlushHeaps` empties only the calling thread's. `HeapCompact` of what is no heap sets an error. User values, tags and a caller's memory are refused.
- *Activation contexts.* A frame of the program's own is linked on the thread's stack and never freed. A frame counts as ours when it is a block of the process heap.
- *Stacks and processes.* A user stack is committed whole but for its lowest page (D795). `RtlCreateUserProcess` goes through `NtCreateUserProcess` (D991), so it is x64 only, and another parent, a debug port, a token or a job is `STATUS_NOT_SUPPORTED`.
- *Exceptions.* A continued exception that ntdll itself raised returns to ntdll. The compiler had taken `RtlRaiseException` for a call that never returns and put no code after ntdll's own.
- *Isolation redirection.* Only a bare name, or one in the system directory, is redirected. This is known from ReactOS's tests of Windows and was not observed by us. The sizes given back are phnt's: the redirected name's bytes, and what a buffer for it needs.
- *Refusals.* A call with nothing behind it answers a failure and says so once in the log. None succeeds without an effect.

**Where the library and phnt disagree.** `LdrSetAppCompatDllRedirectionCallback` takes 3 arguments, `LdrAddLoadAsDataTable` 4, `RtlQueryCriticalSectionOwner` 1, `LdrInitShimEngineDynamic` 1 and `RtlGetLocaleFileMappingAddress` 3, as llvm-mingw's i686 library has them (D1127); phnt declares 1, 5, 2, 2 and 4.

**Inferred, for a native run to settle.**

- Text: the statistical test of `RtlIsTextUnicode`, the NUL at its end, and that a reversed text's tests, asked for alone, make it TRUE; the checksum form of 8.3 names; the refusal of other locale flags; where an address's terminator is after a part that is too long; an IPv4 part of over 32 bits wraps, and an octal one ends at 8.
- Registry: an expanded `REG_EXPAND_SZ` comes as `REG_SZ`; a missing optional key succeeds; the statuses for short buffers and wrong types.
- Loader: a mapping is found by time stamp, entry, size and checksum; a header checksum of 0 is wrong when the file's is not; an API set is present when its host is in System32; unknown flags are `STATUS_INVALID_PARAMETER`; the first unload has the sequence 0; `LdrGetFailureData` has the last failed `LdrLoadDll`.
- Paths: the numbers of the dispositions, the statuses of the `_Ustr` functions, the `.DLL` default of privatized names, and the roots `RtlGetLengthWithoutLastFullDosOrNtPathElement` refuses. A name with a leading dot has no extension.
- Events: a new activity id is the time and a LUID; handles of classic providers are no event handles; the error without a session.
- Waits: a DllMain called at the process's exit is not kept waiting for a pool, wait or timer callback, since the exit has ended the threads that ran them.
- System: a cutover without a time this year is the next one, and one with a year is its date also when it has passed; the version packing of the device family, the elevation flags, and the registry place of a portable system.
- Heap: `RtlEnumProcessHeaps` stops at a failure; the statuses of `RtlUsageHeap`; the first secure memory callback that says TRUE ends the search.
- Activation contexts: the place of the frame in the caller's 0x48 bytes, and that frames above a deactivated one go with it. That `RtlIsActivationContextActive` counts every frame was seen running Wine.
- A page size or alignment of 0 for `RtlCreateUserStack` is refused (seen running Wine). `RtlAssert` and `RtlApplicationVerifierStop` raise a breakpoint also when no debugger is there. `RtlOsDeploymentState` ignores its flags. `RtlDosApplyFileIsolationRedirection_Ustr` refuses a call without a name, without a string for the answer, or with two and no way to say which it used; its flags given back are 0. `RtlOwnerAcesPresent` looks for OWNER RIGHTS entries that are not only inherited. App container paths have a directory of their own in the session.

**Left out, with the reason.**

- No declaration in phnt or the SDK's headers, and no rule: `EtwEventWriteNoRegistration`, `EtwEventWriteStartScenario`, `EtwEventWriteEndScenario`, `LdrCreateOutOfProcessImage`, `LdrDestroyOutOfProcessImage`, `LdrFindCreateProcessManifest`, `RtlCheckProcessParameters`, `RtlConvertUiListToApiList`, `RtlFreeUserThreadStack`, `WerReportExceptionWorker`, `WerReportSQMEvent`, and 14 of the pool: `TpAllocJobNotification`, `TpCallbackDetectedUnrecoverableError`, `TpCallbackIndependent`, `TpDisablePoolCallbackChecks`, `TpPoolFreeUnusedNodes`, `TpReleaseJobNotification`, `TpSetDefaultPoolMaxThreads`, `TpSetDefaultPoolStackInformation`, `TpSetPoolMaxThreadsSoftLimit`, `TpSetPoolThreadCpuSets`, `TpSetPoolWorkerThreadIdleTimeout`, `TpTimerOutstandingCallbackCount`, `TpTrimPools`, `TpWaitForJobNotification`.
- phnt says they are internal to Windows' pool, whose thread data is not here: `TpCaptureCaller`, `TpCheckTerminateWorker`.
- Declared, but the declaration does not say what a program would see: `RtlCanonicalizeDomainName` (nor who owns the result), `RtlFindClosestEncodableLength`, `RtlKnownExceptionFilter`, `RtlQueryValidationRunlevel`, `LdrStandardizeSystemPath`.
- `RtlComputeImportTableHash` is a stub: phnt gives the size (16 bytes) and the revision (1) of its hash, but not how it is computed.
- They return nothing, so doing nothing would be a silent success: `RtlCheckForOrphanedCriticalSections`, `RtlDetectHeapLeaks`, `RtlUpdateClonedCriticalSection`, `LdrSetDllManifestProber`.

**Tests.** Unit tests in `crates/rtl` and `crates/winsock`; the cases `m11_b_p04_*`, for x64 and x86, compared with Wine where it has the functions, and self-checking (`_checks`) where it lacks them or differs.

**Ruled out.** A second copy of a rule that kernelbase had; a success for a call that did nothing; new NT calls: `NtCompareObjects`, for one, would let `RtlIsCurrentProcess` know every handle.
