# D907. M11: Clair Obscur's kernel32, setupapi, iphlpapi, ole32, shell32, ws2_32 and vcruntime140 gaps

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1138, D1359, D1440, D1441, D1442, D1487
- **Superseded by:** —

**Decision.** minwine exports the 16 Win32 functions Clair Obscur:
Expedition 33 imports from kernel32, setupapi, iphlpapi, ole32, shell32,
ws2_32 and vcruntime140 that it lacked, each with Windows' documented
contract. Two NT pieces carry the kernel32 ones: a new call,
`NtIsProcessInJob` (number 177, `Broker`, two arguments), and the
`ThreadTimes` class (1) of `NtQueryInformationThread`, which was
`STATUS_NOT_IMPLEMENTED`. The game's other 40 missing imports (of 56)
are D904's 15 (advapi32 and crypt32), D905's 19 (user32, gdi32, dwmapi
and imm32) and the six `opengl32` `wgl*` functions, which stay absent
(below).

## What each function does

- **kernel32** (kernelbase code, kernel32 `k32_` jumps, as native run
  49113584341 shows for all six):
  - `IsProcessInJob`: `NtIsProcessInJob`'s two success statuses as TRUE
    and FALSE, its errors as the last error. The NT call checks
    `PROCESS_QUERY_LIMITED_INFORMATION` on the process and
    `JOB_OBJECT_QUERY` on a job (Learn); a NULL job means any job.
  - `GetThreadTimes`: `ThreadTimes`. The creation time is recorded when
    the thread is registered (the process's for the main thread); the exit
    time when it ends; kernel and user time come from the host thread's
    `/proc/self/task/<tid>/stat` (`sys::process::thread_times`), frozen at
    exit.
  - `SetThreadGroupAffinity`: minwine has one processor group. Group 0
    with zero reserved words sets the mask as `SetThreadAffinityMask` does
    (recorded, not applied, D75) and returns the previous mask in group 0.
  - `CreateMemoryResourceNotification` / `QueryMemoryResourceNotification`:
    an unnamed notification event per handle, waitable as Learn's object
    is, signaled at creation when its condition holds;
    `QueryMemoryResourceNotification` reads the event (`NtQueryEvent`).
  - `WerRegisterRuntimeExceptionModule`: counted up to
    `WER_MAX_REGISTERED_RUNTIME_EXCEPTION_MODULES` (16); the 17th is
    `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)` (Learn).
- **setupapi**: `SetupDiGetClassDevsExW` is `SetupDiGetClassDevsW` on this
  computer, adding into a given set when one is passed (Learn: its handle
  is returned). `SetupDiGetDevicePropertyW` gives the monitor properties
  `SetupDiGetDeviceRegistryPropertyW` gives (D825) under their
  `DEVPKEY_Device_*` keys, and `DEVPKEY_Device_InstanceId`; another key is
  `ERROR_NOT_FOUND` (Learn). `CM_Get_Device_IDW` gives the instance id of
  a `DevInst` from these sets.
- **iphlpapi**: `IcmpCreateFile` gives a handle (an unsignaled event of
  the process) that `IcmpCloseHandle` closes. `IcmpSendEcho` sends
  nothing: it fails with `ERROR_NOT_SUPPORTED` after Learn's reply-buffer
  minimum. iphlpapi now imports ntdll.
- **ole32**: `PropVariantCopy` (combase code, ole32 forwards, as
  `PropVariantClear`) makes the deep copy Learn describes, by the same
  per-type plan `PropVariantClear` frees by: strings, BSTRs (by length),
  CLSIDs, blobs, CLIPDATA, versioned streams and vectors are copied,
  interfaces get `AddRef`, a SAFEARRAY goes through oleaut32's
  `SafeArrayCopy`.
- **shell32**: `ShellExecuteExW` is `ShellExecuteW`'s D789 answer in the
  structure: FALSE, `hInstApp` `SE_ERR_NOASSOC`, `ERROR_NO_ASSOCIATION`;
  nothing is started.
- **ws2_32**: `InetNtopW` at ordinal 34 (Windows' 10.0.26100.9818
  ordinal, D749's evidence) is `inet_ntop` in UTF-16, the size in
  characters.
- **vcruntime140**: `__RTtypeid` reads the object's complete object
  locator (`crt::cxxeh::rtti::type_id`) and returns its type descriptor.

## Observed and inferred

Observed: only that the six kernel32 functions are kernelbase code (run
49113584341). The rest follows Learn where Learn says it; what Learn does
not say is inferred and listed here, for a native run of
`m11_clair_gaps` (which prints each as an "observe" line):

- `NtIsProcessInJob`'s name, number of arguments and statuses are phnt's
  (`STATUS_PROCESS_IN_JOB` 0x124, `STATUS_PROCESS_NOT_IN_JOB` 0x123).
- `ThreadTimes`' class number 1 and 32-byte `KERNEL_USER_TIMES` (phnt).
- `SetThreadGroupAffinity`: group other than 0 or reserved words set are
  `ERROR_INVALID_PARAMETER`; the previous affinity is read first; a NULL
  `GroupAffinity` is `ERROR_NOACCESS`.
- The memory notification levels: low below 32 MB per 4 GB of memory, at
  most 64 MB, high at three times that (older Learn text; the page no
  longer gives them). Type 2 is `ERROR_INVALID_PARAMETER`; a NULL state
  pointer the same. The handle's rights (`SYNCHRONIZE |
  EVENT_QUERY_STATE`).
- `WerRegisterRuntimeExceptionModule`: a NULL name is `E_INVALIDARG`; the
  name is not checked against WER's registry list.
- `PropVariantCopy`: a type `PropVariantClear` refuses is
  `STG_E_INVALIDPARAMETER` with the destination zeroed; on any failure
  the destination is cleared.
- `ShellExecuteExW`: a `cbSize` other than 112 is `ERROR_ACCESS_DENIED`.
- `SetupDiGetClassDevsExW`: a machine name is `ERROR_INVALID_MACHINENAME`,
  a non-NULL `Reserved` `ERROR_INVALID_PARAMETER`, a bad set handle
  `ERROR_INVALID_HANDLE`. `SetupDiGetDevicePropertyW`: the order of its
  checks. `CM_Get_Device_IDW`: a buffer shorter than the id is
  `CR_BUFFER_SMALL` with nothing written, an id exactly as long is written
  without its NUL; the check order.
- `IcmpCreateFile`'s handle kind; `IcmpCloseHandle` of a closed handle
  `ERROR_INVALID_HANDLE`; `IcmpSendEcho`'s short-buffer code
  `ERROR_INSUFFICIENT_BUFFER`.
- `__RTtypeid` of NULL: Windows throws `std::bad_typeid`.

## Limits

- `limit memory-notification`: minwine's available memory is all of it
  (`GlobalMemoryStatusEx`), so a notification's state is fixed at
  creation; Windows' object is a system-wide event that follows memory.
- `limit wer-service`: no WER service, so a registered module is never
  loaded or called (as `WerSetFlags`, D738).
  `WerUnregisterRuntimeExceptionModule` is not exported.
- `limit icmp-echo`: minwine's sockets are TCP and UDP only; no echo
  request is sent, so `IcmpSendEcho` is a `stub` the target needs. An
  ICMP path (a host ping socket) is not decided.
- `limit rtti-throw`: vcruntime140 cannot raise `std::bad_typeid` or
  `std::__non_rtti_object` yet; `__RTtypeid(NULL)` ends the process
  visibly (`STATUS_NOT_IMPLEMENTED`), as `__RTDynamicCast`'s failed
  reference cast does (D772).
- `limit devinst-namespaces`: setupapi's `DevInst` values (monitor index
  + 1, D825) and cfgmgr32's (its root is 1, D770) are separate; a
  `DevInst` from one is not the other's device.
- `ShellExecuteExW` starts nothing (D789's limit).

## opengl32

The brief for this work asked for the six `wgl*` imports to fail the
documented way if minwine has no GL path. D546 says OpenGL comes from
Mesa's Windows build, not from a minwine opengl32, and `opengl32.dll` is
an absent DLL (D735): a static import binds to a fail-closed thunk that
logs the call. That stays: no minwine opengl32 is written here. gdi32's
pixel-format functions call opengl32's `wgl*` (D905), so they fail until
Mesa's opengl32 is installed. Whether minwine should ship its own
`opengl32` front end is a question for the user, not decided here.

## What this rules out

- A success stub for `IcmpSendEcho` that pretends a reply or a timeout.
- Filling `GetThreadTimes` with the process's times.
- Reporting host memory pressure through the notifications before the
  memory status itself reports it.
