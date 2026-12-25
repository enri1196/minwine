# D1167. M11: the rest of ntdll's helpers

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

ntdll exports 226 of package P04's 265 functions (D1160): address and OEM text, locale names, registry helpers, the loader's, paths and process parameters, registered waits and timers, event tracing, times and system information, heap extras, activation contexts, user stacks and processes. 145 are `tested`, 63 `partial`, and 18 are `stub`s that refuse with a status, each with its reason in `api/status.txt`. The other 39 are left out.

Decided by the agent that built the package, and flagged for review in the pull request.

**Sources.** Learn, the SDK headers and phnt. No native run was made: every item under "Inferred" is open. Wine 12 was run, not read, with programs of our own; what only that shows is marked "seen running Wine". An independent reviewer compared the first four families with Wine's and ReactOS's expectations; rules known only that way are inferred, and our tests have inputs of their own. Of ReactOS, `sdk/lib/rtl/assert.c`, `dll/ntdll/rtl/uilist.c` and `dll/ntdll/rtl/libsupp.c` were opened, for `RtlAssert` and `RtlDosApplyFileIsolationRedirection_Ustr`. No file of Wine was opened, and no code, table or test is taken from either.

**One implementation of each rule.**

- Address text is `winsock`'s, for ws2_32 too. This changes ws2_32: a mapped address with a zero seventh group is hexadecimal, dotted parts take leading zeroes, and ISATAP and translated addresses are written dotted.
- Registered waits, the user DLL directories and the default search flags (D179, D908) move from kernelbase to ntdll, and kernelbase calls ntdll. So does `HeapCompact`.
- The API set table moves from `loader` to `rtl`, which both the host and ntdll use (D21, as D682 item 5 asks).
- `RtlIsTextUnicode` and advapi32's `IsTextUnicode` (D1175) share `rtl::textuni`, which now lets a text end in a NUL.
- Two private exports join D687's and D981's: `minwine_dll_notification`, which the runtime calls, and `minwine_dll_directories`, which kernelbase calls.

**Rules.**

- *Text.* A counted OEM conversion that meets an unmappable character is `STATUS_UNMAPPABLE_CHARACTER` (Learn; Wine writes `?`). A custom table of NULL or 65001 is UTF-8. `RtlIpv4StringToAddress` ends at a `:` whatever follows (Learn; Wine refuses a bad port).
- *Loader.* The search orders are Learn's. The permanent mode of `RtlSetSearchPathMode` may be set again. DLL notifications come after binding and before the first `DllMain`, and on unload after the last one; a function is taken off under the loader lock. There are no known-DLL sections (D984).
- *Waits.* `UnregisterWaitEx` waits for a running callback only when asked, as Learn says and as timers do (D346): otherwise it is FALSE with `ERROR_IO_PENDING`. Before, kernelbase always waited.
- *Event tracing.* There are no sessions (D771): a write checks its arguments and reaches nobody. Trace messages, which need a session handle, are refused.
- *Time and system.* The zone is UTC and setting it is refused (D53). Product information needs major version 6 or higher (Learn).
- *Heap.* `RtlCompactHeap` answers the largest committed free block and joins none (D48). `RtlZeroHeap` leaves the thread caches (D393). User values, tags and a caller's memory are refused.
- *Activation contexts.* A frame of the program's own is linked on the thread's stack and never freed. A frame counts as ours when it is a block of the process heap.
- *Stacks and processes.* A user stack is committed whole but for its lowest page (D795). `RtlCreateUserProcess` goes through `NtCreateUserProcess` (D991), so it is x64 only, and another parent, a debug port, a token or a job is `STATUS_NOT_SUPPORTED`.
- *Exceptions.* A continued exception that ntdll itself raised returns to ntdll. The compiler had taken `RtlRaiseException` for a call that never returns and put no code after ntdll's own.
- *Refusals.* A call with nothing behind it answers a failure and says so once in the log. None succeeds without an effect.

**Where the library and phnt disagree.** `LdrSetAppCompatDllRedirectionCallback` takes 3 arguments, `LdrAddLoadAsDataTable` 4, `RtlQueryCriticalSectionOwner` 1 and `LdrInitShimEngineDynamic` 1, as llvm-mingw's i686 library has them (D1127); phnt declares 1, 5, 2 and 2.

**Inferred, for a native run to settle.**

- Text: the statistical test of `RtlIsTextUnicode` and the NUL at its end; the checksum form of 8.3 names; the refusal of other locale flags; where an address's terminator is after a part that is too long; an IPv4 part of over 32 bits wraps, and an octal one ends at 8.
- Registry: an expanded `REG_EXPAND_SZ` comes as `REG_SZ`; a missing optional key succeeds; the statuses for short buffers and wrong types.
- Loader: a mapping is found by time stamp, entry, size and checksum; a header checksum of 0 is wrong when the file's is not; an API set is present when its host is in System32; unknown flags are `STATUS_INVALID_PARAMETER`; the first unload has the sequence 0; `LdrGetFailureData` has the last failed `LdrLoadDll`.
- Paths: the numbers of the dispositions, the statuses of the `_Ustr` functions, the `.DLL` default of privatized names, and the roots `RtlGetLengthWithoutLastFullDosOrNtPathElement` refuses. A name with a leading dot has no extension.
- Events: a new activity id is the time and a LUID; handles of classic providers are no event handles; the error without a session.
- System: a cutover without a time this year is the next one; the version packing of the device family, the elevation flags, and the registry place of a portable system.
- Heap: `RtlEnumProcessHeaps` stops at a failure; the statuses of `RtlUsageHeap`; the first secure memory callback that says TRUE ends the search.
- Activation contexts: the place of the frame in the caller's 0x48 bytes, and that frames above a deactivated one go with it. That `RtlIsActivationContextActive` counts every frame was seen running Wine.
- A page size or alignment of 0 for `RtlCreateUserStack` is refused (seen running Wine). `RtlAssert`'s prompt is a breakpoint exception when nobody answers. `RtlOwnerAcesPresent` looks for OWNER RIGHTS entries that are not only inherited. App container paths have a directory of their own in the session.

**Left out, with the reason.**

- No declaration and no rule: `EtwEventWriteNoRegistration`, `EtwEventWriteStartScenario`, `EtwEventWriteEndScenario`, `LdrCreateOutOfProcessImage`, `LdrDestroyOutOfProcessImage`, `LdrFindCreateProcessManifest`, `RtlApplicationVerifierStop`, `RtlCheckProcessParameters`, `RtlConvertUiListToApiList`, `RtlFreeUserThreadStack`, `RtlNtdllName`, `RtlOsDeploymentState`, `WerReportExceptionWorker`, `WerReportSQMEvent`, and 14 of the pool: `TpAllocJobNotification`, `TpCallbackDetectedUnrecoverableError`, `TpCallbackIndependent`, `TpDisablePoolCallbackChecks`, `TpPoolFreeUnusedNodes`, `TpReleaseJobNotification`, `TpSetDefaultPoolMaxThreads`, `TpSetDefaultPoolStackInformation`, `TpSetPoolMaxThreadsSoftLimit`, `TpSetPoolThreadCpuSets`, `TpSetPoolWorkerThreadIdleTimeout`, `TpTimerOutstandingCallbackCount`, `TpTrimPools`, `TpWaitForJobNotification`.
- phnt says they are internal to Windows' pool, whose thread data is not here: `TpCaptureCaller`, `TpCheckTerminateWorker`.
- Declared, but the declaration does not say what a program would see: `RtlCanonicalizeDomainName` (nor who owns the result), `RtlFindClosestEncodableLength`, `RtlKnownExceptionFilter`, `RtlQueryValidationRunlevel`, `LdrStandardizeSystemPath`.
- They return nothing, so doing nothing would be a silent success: `RtlCheckForOrphanedCriticalSections`, `RtlDetectHeapLeaks`, `RtlUpdateClonedCriticalSection`, `LdrSetDllManifestProber`.

**Tests.** Unit tests in `crates/rtl` and `crates/winsock`; the cases `m11_b_p04_*`, for x64 and x86, compared with Wine where it has the functions, and self-checking (`_checks`) where it lacks them or differs.

**Ruled out.** A second copy of a rule that kernelbase had; a success for a call that did nothing; new NT calls: `NtCompareObjects`, for one, would let `RtlIsCurrentProcess` know every handle.
