# D493. M9 Task 32: ActivateAudioInterfaceAsync: the operation, the completion thread, paths, interfaces and parameters (amends D479, D483)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D507, D512, D516
- **Superseded by:** —

**Decision.** mmdevapi exports `ActivateAudioInterfaceAsync` by name. A
call checks its four pointers, copies the path and the activation
parameters, and returns an operation object at once. One new thread per
call, in the MTA, does the activation, completes the operation and calls
the program's `IActivateAudioInterfaceCompletionHandler::ActivateCompleted`
exactly once. `GetActivateResult` answers `E_ILLEGAL_METHOD_CALL` until
then, and the activation's result after. The two default device
interfaces (`DEVINTERFACE_AUDIO_RENDER`, `DEVINTERFACE_AUDIO_CAPTURE` as
GUID text) give a *following* client (D494); an endpoint's
`\\?\SWD#MMDEVAPI#<endpoint id>#<interface class>` path gives a *fixed*
one. IAudioClient, IAudioClient2 and IAudioClient3 are activated; every
other path, interface and parameter is refused as below. This carries out
D477 item 4. It is slice 6 of Task 32, taken by the agent within the
task's instructions; what the pages leave open is marked **to check**
with the `m9_wasapi_probe` line that settles it (D477 item 2: r1 on a
plain runner, r2 with Scream). The probe has not run yet.

The pages, read on 2026-11-28 on Microsoft Learn: "ActivateAudioInterfaceAsync
function", "IActivateAudioInterfaceAsyncOperation",
"IActivateAudioInterfaceAsyncOperation::GetActivateResult",
"IActivateAudioInterfaceCompletionHandler",
"IActivateAudioInterfaceCompletionHandler::ActivateCompleted",
"IAgileObject", "DEVINTERFACE_XXX GUIDs", "Automatic Stream Routing",
"AUDIOCLIENT_ACTIVATION_PARAMS", "AUDIOCLIENT_ACTIVATION_TYPE" and
"IMMDevice::Activate".

**1. The export (amends D479).** `exports.def` gains
`ActivateAudioInterfaceAsync` by name, as D479 lists the others: Windows'
ordinals wait for r1 (`exports-mmdevapi`). `api/status.txt` lists it
`partial` (the "to check" points below), and the ledger row of
`mmdevapi-device` moves from `missing` to `partial`. D479's rule that
`DllCanUnloadNow` answers `S_OK` only while nothing pins the DLL now
also counts the first call of this function (item 5). mmdevapi imports
`CoUninitialize` from combase as well.

**2. The call's own answers.** The page's return table names `S_OK`
("The underlying object and asynchronous operation were created
successfully") and, only "On versions of Windows previous to Windows
10", `E_ILLEGAL_METHOD_CALL`. So the function itself fails only when
nothing could be created:
- a NULL `deviceInterfacePath`, `riid`, `completionHandler` or
  `activationOperation` is `E_POINTER`, nothing is created and nothing is
  called. **To check (r1 and r2 `async-null-handler`, and the new
  observation lines `async-null-path`, `async-null-iid`,
  `async-null-operation`):** no page names these codes;
- no memory for the operation, or no thread: `E_OUTOFMEMORY`, and the
  operation is released before the answer, so no completion comes;
- otherwise `S_OK` with the operation in `*activationOperation`.

Everything about the path, the interface, the parameters and the device
is the activation's *result*, read through `GetActivateResult` after the
completion. GetActivateResult's page says that result "may depend on the
requested interface. For additional information, see IMMDevice::Activate",
whose codes (`E_NOINTERFACE`, `E_INVALIDARG`,
`AUDCLNT_E_DEVICE_INVALIDATED`, `E_OUTOFMEMORY`) are used below. The path
and the parameters are copied during the call: they are `[in]` pointers
the program may free when the call returns. A bad pointer faults in the
caller, as an `[in]` pointer does on Windows.

**3. The agile handler.** The handler's page: "The implementation must
be agile (aggregating a free-threaded marshaler)". The function's page
gives `E_ILLEGAL_METHOD_CALL` for a non-agile handler only "On versions of
Windows previous to Windows 10", and minwine is Windows 10 19045's API
(`api/apiset.txt`). So minwine neither asks the handler for IAgileObject
or IMarshal nor refuses it: it calls the handler directly on the
completion thread, without marshaling (D320 has no proxy for this
interface, and an agile handler needs none). A non-agile handler called
from the MTA is the program's breach of the page's rule. **To check (r1
and r2 `async-render-default-not-agile`).** No STA is needed for the call:
the page asks for one only "previous to Windows 10".

**4. The operation object.** One heap object with
IActivateAudioInterfaceAsyncOperation's vtable
(`{72A22D78-CDE4-431D-B8CC-843A71199B6D}`), one reference count, and the
free-threaded marshaler aggregated: Windows implements it ("Implemented by
Windows and returned from the function"), the handler receives it on
another thread, and D320 makes an object with the marshaler agile in
every apartment. `QueryInterface` answers IUnknown, the interface itself
and IMarshal; every other IID is `E_NOINTERFACE` with NULL, IAgileObject
included, as D479 rules for the other objects. **To check (the new lines
`async-render-default-op-qi-agile`, `async-render-default-op-qi-marshal`).**
- *References.* The program receives one. The completion thread holds its
  own until the handler returned. The operation holds a reference on the
  handler from the call until the operation is freed: "Windows holds a
  reference to the application's IActivateAudioInterfaceCompletionHandler
  interface until the operation is complete and the application releases
  the IActivateAudioInterfaceAsyncOperation interface". It holds the
  activated client's reference until it is freed, too.
- *GetActivateResult(activateResult, activatedInterface).*
  - NULL for either is `E_POINTER`, nothing written. **To check:** no page
    names it, no probe line.
  - Before the operation is complete: `E_ILLEGAL_METHOD_CALL`
    (`0x8000000E`), "The method was called before the asynchronous
    operation was complete", nothing written. **To check (the new line
    `async-render-default-early-get`):** what Windows writes.
  - After: `S_OK`; `*activateResult` is the activation's result;
    `*activatedInterface` is the requested interface with a new reference
    for the caller when the result succeeded, and NULL otherwise (the
    page: it "may be NULL if activateResult is not a success code";
    minwine always gives NULL then). Each call gives its own reference.
- *Completion* is the moment the result is stored, just before the
  handler is called: the handler's own `GetActivateResult` answers (the
  page: "An application calls this method after Windows calls the
  ActivateCompleted method"). A call racing the completion may answer
  either; once the handler has been called it always answers.

**5. The completion thread.** The page: "Windows calls a method in the
application's IActivateAudioInterfaceCompletionHandler interface from a
worker thread in the COM Multi-threaded Apartment (MTA) when the
activation results are available."
- Each call makes one thread with `CreateThread`. It enters the MTA
  (`CoInitializeEx(COINIT_MULTITHREADED)`), activates (items 6 to 8),
  stores the result, calls `ActivateCompleted(operation)` once and
  ignores its answer, releases its reference on the operation, leaves the
  MTA (`CoUninitialize`) and ends. The handler is never called on the
  calling thread, even when the answer is known during the call.
- *Why a thread per call, not D481's worker.* D481's worker is the only
  reader of operation 114's notifications and holds its client lock in
  callbacks; a completion handler may block or call into mmdevapi
  (Initialize, GetActivateResult), which would delay device notifications.
  Activations are rare, and a thread per call keeps them independent. The
  thread is the guest's own (D469).
- *Unloading.* The first call pins the DLL (`GetModuleHandleExW` with
  `GET_MODULE_HANDLE_EX_FLAG_PIN`), as D481's worker does, so a completion
  thread can never run in an unloaded DLL; `DllCanUnloadNow` then answers
  `S_FALSE` for the process's life (item 1).
- No consent prompt exists in minwine, so `E_ACCESSDENIED` (the page's
  "user has not given consent") is never a result.

**6. The paths.**
- *The default device interfaces.* `{E6327CAD-DCEC-4949-AE8A-991E976A79D2}`
  (`DEVINTERFACE_AUDIO_RENDER`) and `{2EEF81BE-33FA-4800-9670-1CD474972C3F}`
  (`DEVINTERFACE_AUDIO_CAPTURE`), as `StringFromIID` writes them (the
  function's page and "Automatic Stream Routing" say to make the string
  with it). Passing either "activates the requested interface on the
  default audio [render or capture] device" (DEVINTERFACE_XXX GUIDs). The
  hex digits are taken in either case. **To check (r1 and r2
  `async-render-default-lower`).** The same GUID without braces is
  refused (below). **To check (the new line
  `async-render-default-nobraces`).** The client follows the default
  (D494). With no default of that flow the result is `E_NOTFOUND`, the
  enumerator's "No device is available" (GetDefaultAudioEndpoint).
  **To check (r1 `async-render-default`, on a runner without a device).**
- *An endpoint's device interface path.* `\\?\SWD#MMDEVAPI#`, then an
  endpoint ID exactly as `IMMDevice::GetId` gives it (D480 item 1's parse,
  the GUID's hex digits in either case), then `#`, then the interface class
  of the endpoint's flow: `DEVINTERFACE_AUDIO_RENDER` for a render
  endpoint, `DEVINTERFACE_AUDIO_CAPTURE` for a capture one, in braces, hex
  digits in either case, then the end. The prefix's letters are taken in
  either case: device interface paths are names Windows compares without
  case. **To check (r2 `async-render-swd-path`, and the new lines
  `async-render-swd-upper` and `async-capture-swd-path`).** The client is
  fixed on that endpoint, as an `IMMDevice::Activate` client is (D483).
  An endpoint in the table but not active is `AUDCLNT_E_DEVICE_INVALIDATED`
  (IMMDevice::Activate's "The user has removed either the audio endpoint
  device or the adapter device").
- *The process-loopback virtual device* `VAD\Process_Loopback`
  (`VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`): loopback capture is left out
  (D477 item 1), so the result is `E_INVALIDARG`, as D483 item 4 answers
  the `LOOPBACK` stream flag, and the first such request is logged once as
  `restriction wasapi-process-loopback absent: ...`. **To check (the new
  lines `async-process-loopback`, `async-process-loopback-noparams`).**
- *Anything else* names no audio device: `E_NOTFOUND`, the code
  `IMMDeviceEnumerator::GetDevice` gives for an ID that "does not identify
  an audio device that is in this system" (D480 item 1). This covers an
  empty string, a bare endpoint ID, an SWD path with the other flow's
  class, a well-formed SWD path whose endpoint is not in the table, and
  any other text. **To check (r1 and r2 `async-bogus`, r2
  `async-render-endpoint-id`, and the new line
  `async-render-swd-wrong-class`).**

**7. The interfaces.** IAudioClient, IAudioClient2 and IAudioClient3 give
the client (D483 item 2: one object, the requested interface's pointer).
Every other IID is `E_NOINTERFACE`, IMMDevice::Activate's "The object does
not support the requested interface type". That includes
IAudioSessionManager and IAudioSessionManager2, which programs reach
through `IMMDevice::Activate` (D489), and IAudioEndpointVolume, which the
function's page lists among the "explicitly safe" activations but D477
item 1 leaves out. **To check (r2 `async-render-default-sessmgr`,
`async-render-default-epvol`).**

**8. The activation parameters.** The function's page refers to
IMMDevice::Activate's *pActivationParams* and, from Windows 10 build
20348, AUDIOCLIENT_ACTIVATION_PARAMS. A PROPVARIANT is read as `vt` (u16
at 0), `blob.cbSize` (u32 at 8) and `blob.pBlobData` (pointer at 16).
- NULL: no parameters.
- `VT_EMPTY`: no parameters. **To check (the new line
  `async-params-empty`):** Windows may want NULL.
- `VT_BLOB` with `cbSize` 12 (`sizeof(AUDIOCLIENT_ACTIVATION_PARAMS)`: the
  4-byte `ActivationType` and the 8-byte union of
  AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS) and a non-NULL `pBlobData`:
  `AUDIOCLIENT_ACTIVATION_TYPE_DEFAULT` (0) is "Default activation", the
  same as NULL; `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK` (1) is
  loopback, left out: `E_INVALIDARG` with item 6's restriction line; any
  other type is "invalid data": `E_INVALIDARG`.
- Any other `vt`, another size, or NULL data: `E_INVALIDARG`, "points to
  invalid data" (IMMDevice::Activate).
- **To check (the new lines `async-params-default`,
  `async-params-loopback`, `async-params-badsize`):** Windows' codes.

**9. The order of the results**, for a path that is not refused at once:
the path (item 6), then the parameters (item 8), then the interface (item
7), then the device (no default `E_NOTFOUND`, an endpoint not active
`AUDCLNT_E_DEVICE_INVALIDATED`), then the client (`E_OUTOFMEMORY`). **To
check:** no probe line combines two faults.

**10. The probe (D477 item 2).** The `activate-async` family of
`tests/guest-progs/m9_wasapi_probe.c` gains the observation-only lines
named above, in its style: `async-null-path`, `async-null-iid`,
`async-null-operation`, `async-render-default-early-get`,
`async-render-default-nobraces`, `async-render-swd-upper`,
`async-capture-swd-path`, `async-render-swd-wrong-class`,
`async-process-loopback`, `async-process-loopback-noparams`,
`async-params-empty`, `async-params-default`, `async-params-loopback`,
`async-params-badsize`, `async-render-default-op-qi-agile` and
`async-render-default-op-qi-marshal`; and on each case the completion's
apartment (`apt=` on its `completed` line), the completions counted 300 ms
later (`<case>-completions`) and the handler's references after the
release. They print HRESULTs, relations and counts only.

**Rules out.**
- A stub or a synchronous result for a path, an interface or a parameter.
- A completion on the calling thread, or more than one.
- Refusing a non-agile handler on Windows 10's API.
- Process-loopback capture, IAudioEndpointVolume or the session managers
  presented through this function.
- Treating any "to check" choice above as Windows' behaviour in a test
  that compares with Windows.
