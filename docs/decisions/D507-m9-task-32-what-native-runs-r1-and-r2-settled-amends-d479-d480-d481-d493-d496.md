# D507. M9 Task 32: what native runs r1 and r2 settled (amends D479, D480, D481, D493, D496)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D512, D516
- **Superseded by:** —

**Decision.** The "to check" points of D479 to D497 that the two native
runs of `m9_wasapi_probe` settle are settled as below. Where Windows
agrees with minwine's choice, the point is closed. Where Windows differs,
minwine now answers as Windows does, and the code (`crates/wasapi`,
`guest-dlls/mmdevapi`, the registry seed), the fixtures and their cases
follow. Every point that needs an endpoint stays "to check": neither run
had one. This is Task 32's slice 7, taken by the agent within the task's
instructions and D477 item 2 ("The design entries that depend on them [...]
are recorded after the runs").

**The evidence** (filed unedited, read, never edited):
- r1: run 46173802511, plain `windows-2025` (Windows Server 2025
  Datacenter 24H2, 10.0.26100.33828), no audio device:
  `docs/m9-evidence/task32-wasapi-probe-r1-windows/`.
- r2: run 46174330441, `audio=scream`: the probe's folder
  `docs/m9-evidence/task32-wasapi-probe-r2-windows/` and the fixtures'
  folders `docs/m9-evidence/task32-wasapi-r2-windows/<program>/`. Scream's
  device installed with status OK, but Windows made no audio endpoint
  (`audio-setup/setup.txt`: `audio-endpoints present 0 ok 0`), so r2 is a
  second run without an endpoint (D508 follows up).
- The probe's stdout is byte-identical in r1 and r2. A line is cited below
  by its name, as "r1/r2 `<name>`".

Microsoft Learn pages re-read on 2026-11-28: "ActivateAudioInterfaceAsync
function" (updated 2026-08-21), "IActivateAudioInterfaceAsyncOperation::
GetActivateResult" (2024-02-22), "IMMDeviceEnumerator::GetDevice"
(2026-08-28), "IMMDeviceEnumerator::EnumAudioEndpoints" (2024-02-22),
"IMMDeviceEnumerator::GetDefaultAudioEndpoint" (2024-02-22) and
"DllCanUnloadNow function" (2024-02-22).

**1. Settled: Windows agrees.**
- *Registration (D479).* The class key opens under `HKCR\CLSID` and its
  `InprocServer32` subkey too (`reg-enumerator-open 0`,
  `reg-enumerator-inproc-open 0`); `ThreadingModel` is REG_SZ `Both`
  (`reg-enumerator-threading 0 1 both`). Registry names compare without
  case, so the subkey's stored spelling stays unknown.
- *The enumerator's interfaces (D479).* `CoCreateInstance` in an STA and in
  the MTA: `S_OK`; QI IUnknown gives the same pointer, IMarshal another one
  (the aggregated free-threaded marshaler), IAgileObject, IMMDevice and
  IMMDeviceCollection `E_NOINTERFACE` with NULL (`cocreate-*-qi-*`). On a
  thread without COM, `CO_E_NOTINITIALIZED` with NULL (`cocreate-none`),
  combase's answer (D318).
- *The undocumented exports (D477 item 4, D479).* None of the seven has a
  name on Windows either (`has-export-* no`); `GetProcAddress` by name is
  NULL in both.
- *Enumeration without an endpoint (D480 items 4, 5, 9).* eRender, eCapture
  and eAll with `DEVICE_STATE_ACTIVE` or `DEVICE_STATEMASK_ALL`: `S_OK`, a
  count of 0, `Item(0)` `E_INVALIDARG` with NULL (`enum-*-active`,
  `enum-*-all`); a flow of 3, a mask of 0x10 or 0xFFFFFFFF: `E_INVALIDARG`
  with NULL; a NULL out: `E_POINTER` (`enum-null-out`).
- *Defaults without an endpoint (D480 items 4, 9).* `E_NOTFOUND` with NULL
  for every role of eRender and eCapture (`default-render-*`,
  `default-capture-*`); eAll, and a flow of 3, `E_INVALIDARG` with NULL
  (`default-all-*`, `default-bad3-*`: D480's choice for eAll holds); a
  NULL out `E_POINTER` (`default-null-out`).
- *GetDevice (D480 item 1).* A NULL ID: `E_POINTER` with NULL
  (`getdevice-null`); a well-formed ID of no endpoint: `E_NOTFOUND` with
  NULL (`getdevice-shape-unknown`).
- *Registration of notification clients (D481).* `E_POINTER` for NULL,
  `E_NOTFOUND` for a client never registered and after the last
  unregistration; no AddRef or Release at any step; the same pointer
  registered twice needs two unregistrations; an unregistration through
  another enumerator succeeds (`notify-*`). D481's choices hold. Releasing
  the enumerator ends nothing (`notify-refs-b-after-enum-release 1`); with
  item 2's one enumerator the question no longer arises.
- *ActivateAudioInterfaceAsync (D493).* The call answers `S_OK` and the
  completion comes once, on another thread, in the MTA, with
  `GetActivateResult` `S_OK` in the handler (`async-*-completed yes
  other-thread get=0x0 ... apt=0x1`, `async-*-completions 1`); the handler
  holds no reference of Windows' after the operation's release
  (`async-*-handler-refs-after 1`); the operation answers IMarshal through
  the free-threaded marshaler and not IAgileObject (`op-qi-marshal 0x0 set
  other`, `op-qi-agile 0x80004002 null`); an early `GetActivateResult`
  answers `E_ILLEGAL_METHOD_CALL` (`async-render-default-early-get
  0x8000000e`, but see item 3 for what it writes). The default render and
  capture interfaces with no device: `E_NOTFOUND` with no interface
  (`async-render-default`, `async-capture-default`); the GUID in lower case
  is the same device interface (`async-render-default-lower` is
  `E_NOTFOUND`, not item 3's answer for a path that names no device);
  IAudioClient3 is an accepted interface (`-client3` reaches the device).
  `VAD\Process_Loopback` without parameters: `E_INVALIDARG`
  (`async-process-loopback-noparams`).
- *DllCanUnloadNow after a notification registration (D481).* `S_FALSE`
  (run r2's `m9_mmdevice` printed no `differs` line for that check).

**2. Changed: one enumerator per process, and DllCanUnloadNow (amends
D479).** `CoCreateInstance` gives the same object twice in a thread
(`cocreate-sta-second same`, `cocreate-mta-second same`), and its last
Release by the program answers 1 (`cocreate-*-release 1`): Windows keeps a
reference. `DllCanUnloadNow` answers `S_OK` while the program holds the
enumerator (run r2's `m9_mmdevice`: `differs unload S_FALSE while objects
or the worker live got 0x0 want 0x1`, the only object alive being the
enumerator, since no endpoint existed). So minwine's factory now hands out
one enumerator per process: made at the first `CreateInstance`, holding
the DLL's own reference, never freed, and not counted by
`DllCanUnloadNow`. Since combase's `CoFreeUnusedLibraries` frees a DLL that
answers `S_OK` (D322), the DLL pins itself (`GetModuleHandleExW` with
`GET_MODULE_HANDLE_EX_FLAG_PIN`) when the enumerator is made, without
counting that pin against unloading, so the code can never leave under the
program's reference. Whether the one enumerator is per process or per
apartment is to check (the probe compared within one thread); minwine's is
per process, which the free-threaded marshaler makes usable in every
apartment (D320). Devices, collections, clients, session objects, factories
and locks still count (D479's rule; to check with an endpoint), and so do
the worker and `ActivateAudioInterfaceAsync`'s pin (Windows agrees for the
worker, item 1). The Release counts Windows returns beyond that (r1/r2
`notify-enum-release 3`) are not modelled: to check.

**3. Changed: ActivateAudioInterfaceAsync (amends D493 items 2 to 4 and
6 to 9).**
- *The call's own answers (item 2).* A NULL path or handler is
  `E_INVALIDARG` with `*activationOperation` untouched
  (`async-null-path 0x80070057 untouched`, `async-null-handler`). A NULL
  IID faults: the probe's family ended with an access violation inside that
  call (`family-exception-activate-async 0xc0000005` right after
  `async-null-path`), so minwine reads the IID at once and a NULL one
  faults in the caller (its last field is read first, so the fault is an
  access violation at address 12, never a debug build's NULL check). A
  NULL operation pointer is not observed (the family ended first):
  minwine answers `E_INVALIDARG` with nothing done, to check.
- *A handler that is not agile (item 3).* Windows Server 2025 refuses a
  handler that answers neither IAgileObject nor IMarshal:
  `E_ILLEGAL_METHOD_CALL`, `*activationOperation` NULL, no completion, no
  reference kept (`async-render-default-not-agile-call 0x8000000e null`,
  `-completions 0`, `-handler-refs-after 1`), although the page names that
  answer only "On versions of Windows previous to Windows 10". minwine now
  asks the handler for IAgileObject, then IMarshal, releases what it gets,
  and refuses as Windows when neither answers. The probe's agile handler
  answers IAgileObject only; a handler that answers only IMarshal (the
  page's "aggregating a free-threaded marshaler") is accepted, to check.
- *An early GetActivateResult (item 4).* Before the completion Windows
  writes NULL to `*activatedInterface` and leaves `*activateResult`
  untouched (`async-render-default-early-get 0x8000000e result-untouched
  null`); minwine does the same. NULL pointers to `GetActivateResult` stay
  minwine's `E_POINTER`, to check: run r2's `m9_wasapi_activate` ended with
  an access violation (exit -1073741819) at the first call that passed
  NULL (its last line is the check just before it), which suggests Windows
  faults there, but D496 does not let a fixture's native output settle a
  point; the probe asks it in r3 (item 6).
- *Paths that name no device (item 6).* `HRESULT_FROM_WIN32(ERROR_FILE_
  NOT_FOUND)` (`0x80070002`), not `E_NOTFOUND`: `async-bogus` and the
  render GUID without braces (`async-render-default-nobraces`). minwine
  gives it for every path that is neither a default interface, an
  endpoint's SWD path nor `VAD\Process_Loopback`; the empty string, a bare
  endpoint ID and SWD paths of the wrong class or of no endpoint are to
  check (no run had an endpoint).
- *Interfaces (item 7).* IAudioSessionManager and IAudioEndpointVolume are
  `E_INVALIDARG` even with no device (`async-render-default-sessmgr`,
  `-epvol`): the interface is judged before the device. minwine answers
  `E_INVALIDARG` for every interface but IAudioClient, IAudioClient2 and
  IAudioClient3; an unknown IID is to check. IAudioEndpointVolume stays
  left out (D477 item 1).
- *Parameters and the order (items 8, 9).* With no device, the parameters
  never answer: the process-loopback type, a blob of 8 bytes, the default
  type and `VT_EMPTY` on the render default are all `E_NOTFOUND`
  (`async-params-loopback`, `-badsize`, `-default`, `-empty`). The order is
  now: the path, the interface, the device, then the parameters. Which
  parameters Windows refuses, with which code, is to check with a device;
  minwine keeps D493 item 8's answers at that step.
- *Process loopback.* With its parameters (this process, include tree)
  Windows activates a client even without a device
  (`async-process-loopback 0x0 ... result=0x0 interface`). Loopback capture
  stays out of minwine (D477 item 1, the user's answer of 2026-11-27): the
  answer stays `E_INVALIDARG` with `restriction wasapi-process-loopback
  absent: ...`, now logged only when the loopback parameters are what is
  refused. This is a recorded difference from Windows, not a guess.

**4. Changed: the enumerator's argument answers (amends D480 items 1 and 4).**
- `EnumAudioEndpoints` with a mask of 0 is `E_INVALIDARG` with NULL, for
  every flow (`enum-*-zero 0x80070057 null`), not an empty collection.
- `GetDefaultAudioEndpoint` with a role out of range is `E_INVALIDARG` and
  leaves `*ppEndpoint` untouched (`default-*-bad3 0x80070057 untouched`,
  even with a bad flow too), although the page says `*ppDevice` is NULL on
  failure; every other failure writes NULL. The role is checked first.
- `GetDevice` of a string that is not an endpoint ID's shape is
  `E_INVALIDARG` with NULL (`getdevice-bogus 0x80070057 null`; run r2's
  `m9_mmdevice` the same for `""`), which the page does not list; a
  well-formed ID of no endpoint stays `E_NOTFOUND`. Which other texts
  Windows counts as malformed is to check; minwine's test is D480 item 1's
  parse. (The re-read page now also accepts, from build 26100, an
  endpoint's `PKEY_AudioEndpoint_StableId`, a property minwine does not
  have: out of Task 32's set.)

**5. Changed: exports and the registration (amends D479).**
- *Ordinals.* `mmdevapi.dll` exports `ActivateAudioInterfaceAsync` at 17,
  `DllCanUnloadNow` at 35 and `DllGetClassObject` at 36 (`export-mmdevapi
  17`, `35`, `36`), now in `exports.def` as dinput8's are (D460).
  Windows' table starts at 2 and has 37 slots with five names
  (`exports-mmdevapi 2 37 5`); `DllRegisterServer` (37) and
  `DllUnregisterServer` (38) and the 30 slots without a name stay absent
  (invariant 5), so minwine's table starts at 17. Only the names and their
  ordinals are visible through `GetProcAddress`.
- *The class name.* The class key's default value is REG_SZ
  `MMDeviceEnumerator class` (`reg-enumerator-default 0 1
  mmdeviceenumerator class`). The probe prints values in lower case, so
  the case written is the class's own spelling, to check (r3 prints it
  exactly). Registry seed level 6 adds it.
- *The server's value type.* REG_EXPAND_SZ (`reg-enumerator-inproc-default
  0 2 mmdevapi.dll`), not REG_SZ. Seed level 5 now writes
  `%SystemRoot%\System32\mmdevapi.dll` as REG_EXPAND_SZ; combase expands it
  (D319). The probe printed the file name only, so the directory part is
  to check (r3 prints the unexpanded value). A store seeded at level 5
  before this entry keeps its REG_SZ `C:\Windows\System32\mmdevapi.dll`:
  seeds never overwrite (D304), and it names the same DLL.
- *Kept differences.* Windows has `AudioSes.dll` (base 1, 12 slots, five
  names) and `AVRT.dll` (20 named exports) (`exports-audioses`,
  `exports-avrt`); minwine still has no `audioses.dll` (D479: no program
  imports it). `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\
  Audio\Render` and `\Capture` exist on Windows, empty without endpoints
  (`reg-mmdevices-*`); minwine does not create them (no program in the
  corpus or the targets reads them; to revisit if one does).

**6. The fixtures and the probe (amends D496 items 1 and 2).**
- *Why `m9_wasapi_activate` crashed natively.* With no render default the
  complete family went on as if an interface had come; its last printed
  line is `differs complete the same object each time`, and the next call
  is `GetActivateResult(NULL, p)`, which faulted on Windows (item 3). Its
  native mode now wants `E_NOTFOUND` wherever a render device would be
  activated, skips what needs a client or an endpoint ID, prints `observe
  no-default-render` instead of failing on the missing default, and never
  makes the calls no run has observed on Windows (`GetActivateResult`
  with a NULL pointer, a NULL operation pointer). Its call family checks
  items 3's NULL answers, the NULL IID's access violation under `__try` (so
  minwine's own fault is checked too) and a handler that is not agile.
- *`m9_mmdevice`* checks the one enumerator, the mask of 0, the untouched
  pointer for a bad role, `E_INVALIDARG` for a malformed ID and
  `E_NOTFOUND` for a well-formed one, and `DllCanUnloadNow` `S_OK` while
  only the enumerator lives; `S_FALSE` while devices live stays D479's
  rule, checked only when a device exists.
- *The other native-mode fixtures* (`m9_wasapi`, `m9_wasapi_capture`,
  `m9_wasapi_session`, Task 33's `m9_winmm`) were audited for the same
  fault: each skips before any device call when there is no default
  (`skipped native no-default-*`), and `m9_winmm` needs no device (its
  NULL-pointer calls are ones r1's `m9_winmm_probe` answered without a
  fault). No change.
- *The probe for r3.* The activate-async family's calls that may fault run
  under `__try` and print `fault <code>`: `async-null-operation` (now before
  the NULL IID), `async-null-iid`, and the new
  `async-getresult-null-result` and `async-getresult-null-interface` on a
  completed operation. The registry family adds
  `reg-enumerator-default-exact` (the class name in its own case) and
  `reg-enumerator-inproc-raw` (the server value unexpanded when it starts
  with `%`, else `literal`).

**Still to check** (an endpoint, or a line r3 adds): every device family
of D480 and D483 to D494 (IDs' shape and case, properties, the client, the
formats, render, capture, the clock, sessions, notification delivery,
following clients); the per-apartment question and Release counts of the
one enumerator; DllCanUnloadNow with devices or clients alive; a NULL
operation pointer and NULL `GetActivateResult` pointers; an IMarshal-only
handler; an unknown IID through ActivateAudioInterfaceAsync; the empty
path and the SWD forms; the parameters' codes with a device; the class
name's case and the server's directory.

**Rules out.**
- Treating a point that needs an endpoint as settled by these runs.
- A per-call enumerator, or one `DllCanUnloadNow` counts, against r1, r2
  and r2's `m9_mmdevice`.
- `E_NOTFOUND` for a path that names no device, `E_NOINTERFACE` for a
  refused interface, or parameter refusals before the device check, in
  ActivateAudioInterfaceAsync.
- Process-loopback capture presented through ActivateAudioInterfaceAsync
  because Windows activates it (D477 item 1 stands).
- A fixture's native mode that calls what no run has observed on Windows
  where Windows might fault.
