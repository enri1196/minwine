# D512. M9 Task 32: what native run r3 settled for mmdevapi (amends D479, D481, D493, D496, D507)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D516, D528
- **Superseded by:** —

**Decision.** Native run r3 settles six more points of mmdevapi, and
minwine now answers each as Windows does: `DllCanUnloadNow` counts only
the objects, class factories and locks the program holds besides the
enumerator (the notification worker, registrations and pins no longer
count); ActivateAudioInterfaceAsync answers a NULL operation pointer with
`E_POINTER`, takes its reference on the handler before it reads the IID,
answers an unknown IID with `E_NOINTERFACE` and a blob it cannot copy with
`STG_E_INVALIDPARAMETER`; `GetActivateResult` faults on a NULL pointer,
writing the interface before the result; the operation's IUnknown is
another pointer than the operation; the class's server is spelt
`%SystemRoot%\System32\MMDevApi.dll`. The fixtures' native mode observes
what a run cannot settle and skips what needs an endpoint the runner
lacks, instead of failing.

**The evidence** (filed unedited, read, never edited): run r3,
46177838678, `audio=scream`, Windows Server 2025 10.0.26100.33828 as in
r1 and r2, and again no audio endpoint (D511):
`docs/m9-evidence/task32-wasapi-probe-r3-windows/m9_wasapi_probe-stdout.txt`
(cited as "r3 `<name>`") and the fixtures' own native output
`docs/m9-evidence/task32-wasapi-r3-windows/<program>/<program>-stdout.txt`
(`m9_mmdevice` exit 11, `m9_wasapi_activate` exit 4). The fixture sources
compared are those of r2 (14fe480) and r3 (bc7b81f), read with `git show`.
Microsoft Learn pages re-read on 2026-11-28: "DllCanUnloadNow function"
(updated 2024-02-22), "ActivateAudioInterfaceAsync function" (2026-08-21),
"IActivateAudioInterfaceAsyncOperation::GetActivateResult" (2024-02-22)
and "IUnknown::QueryInterface" (2024-02-22).

**1. DllCanUnloadNow (amends D479, D481 and D507 items 1 and 2).**
`m9_mmdevice` asks it at three points in both runs:

| point | what the program holds | r2 | r3 |
|---|---|---|---|
| A | the enumerator, on the families' MTA thread; r2 asks after two `GetDefaultAudioEndpoint` calls, r3 right after `CoCreateInstance` | S_OK | S_FALSE |
| B | nothing (every device, collection and the enumerator released) | S_OK | S_OK |
| C | the enumerator again; the worker started by a registration; every client unregistered; the enumerator released | S_FALSE | S_OK |

r2's lines: `differs unload S_FALSE while objects or the worker live got
0x0 want 0x1` (point A, the same text at C passed); r3's: `differs unload
S_OK while only the enumerator lives (D507) got 0x1 want 0x0` (A) and
`differs unload S_FALSE once the worker started (D481) got 0x0 want 0x1`
(C); B passed in both. Both runs had no endpoint, so no device or
collection lived at any point; the code between B and C is the same in
both sources, on the same Windows build. So Windows' answer is not a
function of what the program holds: the same state gave S_FALSE in one run
and S_OK in the other, at C, and right after `CoCreateInstance` (r3's A)
it was S_FALSE where r2's A, after calls that wait for the endpoint
service, was S_OK. The rule this reads as, an inference: mmdevapi counts
work of its own that ends shortly (the enumerator's setup, a registration
or unregistration in flight) besides the objects the program holds, and
both the worker and a past registration leave nothing that lasts (r3's
C). D507's reading of r2 (S_FALSE after a registration, item 1) was one
sample of that transient, and D481's "the worker pins the DLL" is not
Windows' answer for `DllCanUnloadNow`.

minwine answers the settled state, deterministically: `S_OK` exactly when
no object, class factory or `LockServer` lock is alive, the process's
enumerator excepted (D507). The notification worker, a registration and
the pins (the enumerator's, the worker's, the completion threads') do not
count; the pins still keep the code mapped whatever
`CoFreeUnusedLibraries` does with the answer (the page: "When it returns
S_OK, CoFreeUnusedLibraries frees the DLL"). Devices, collections,
clients and session objects still count (D479; to check with an
endpoint). A live registration is not counted (to check: no run asked
then).

**2. ActivateAudioInterfaceAsync (amends D493 items 2 to 4 and 7, and
D507 item 3).**
- *A NULL operation pointer* is `E_POINTER` (r3 `async-null-operation
  0x80004003`), after the NULL path and handler checks.
- *The handler's reference before the IID.* r3's probe asks the NULL
  handler, path, operation pointer and IID in that order with one handler
  and ends with `async-null-handler-refs-after 2`; r3's own
  `m9_wasapi_activate` asks the NULL path, handler and IID and then a
  handler that is not agile (which keeps none: r1 to r3
  `async-render-default-not-agile-handler-refs-after 1`) and ends with
  `differs call the handler not kept got 0x2 want 0x1`. One reference is
  kept by the NULL path or the NULL IID, none by the NULL operation
  pointer. minwine takes it as the IID's: Windows takes its reference on
  the handler (after the agility check) before it reads the IID, and the
  access violation leaves it held (an inference: a fault skips the release
  an error return makes). The fixture now checks each step's count under
  minwine and observes it natively.
- *An unknown IID* is `E_NOINTERFACE`, before the device (r3's
  `m9_wasapi_activate`: `differs interfaces an unknown IID got 0x80004002
  want 0x80070057`, with no render endpoint). IAudioSessionManager and
  IAudioEndpointVolume stay `E_INVALIDARG` (D507); minwine gives
  `E_INVALIDARG` to every audio interface IMMDevice::Activate knows that
  is not a client (the session managers, IAudioEndpointVolume,
  IAudioMeterInformation, IDeviceTopology; the last three to check) and
  `E_NOINTERFACE` to every other IID.
- *A blob that cannot be copied.* r3's `m9_wasapi_activate` printed one
  `differs params the call S_OK got 0x80030057 want 0x0`
  (`STG_E_INVALIDPARAMETER`): one of its seven parameter cases failed the
  call itself. The probe's four (`async-params-loopback`, `-default`,
  `-badsize`, `-empty`) were accepted at the call in r1 to r3, and so were
  the fixture's `VT_I4` and unknown-type cases, whose results passed. The
  case is the blob of 12 bytes with no data, the one PROPVARIANT that
  cannot be copied; the storage-family code is the copy's (an inference:
  the line did not name its case, and the fixture's call lines now do).
  minwine answers a `VT_BLOB` with a non-zero size and no data with
  `STG_E_INVALIDPARAMETER` from the call, no operation, no completion, and
  releases the handler's reference (whether Windows keeps it is observed).
- *GetActivateResult with NULL pointers* faults (r3
  `async-getresult-null-result fault 0xc0000005`,
  `async-getresult-null-interface fault 0xc0000005` with
  `async-getresult-null-interface-result untouched`), so the interface is
  written before the result. minwine writes `*activatedInterface` first
  and `*activateResult` after, with no NULL check, so a NULL pointer
  faults in the caller; each store writes its last byte first, so the
  fault is an access violation at a non-zero address, never a debug
  build's NULL check (as D507 did for the IID). D493 item 4's and D507's
  `E_POINTER` are gone.
- *The operation's IUnknown* is another pointer than the operation (r3's
  `m9_wasapi_activate`: `differs complete IUnknown is the operation got
  0x0 want 0x1`; QueryInterface for IUnknown itself succeeded). COM asks
  only that every query for IUnknown on one object give one pointer
  ("IUnknown::QueryInterface"). minwine's operation now carries a second
  vtable, 80 bytes in, whose pointer QueryInterface for IUnknown answers,
  through the operation and through its IMarshal alike.

**3. The registration (amends D507 item 5).** r3
`reg-enumerator-default-exact 0 1 MMDeviceEnumerator class` confirms the
class name's case (seed level 6 already writes it). r3
`reg-enumerator-inproc-raw 0 2 %SystemRoot%\System32\MMDevApi.dll` gives
the server's directory, which matches, and the file name's case, which did
not: seed level 5 now writes `%SystemRoot%\System32\MMDevApi.dll`. A store
seeded before this keeps its value (seeds never overwrite; the case of a
file name changes nothing that loads).

**4. The fixtures' native mode (amends D496 item 2 and D507 item 6).**
- `m9_mmdevice` natively prints `observe unload-<point> <hr>` instead of
  checking `DllCanUnloadNow` (points `only-enumerator` and `after-notify`
  again a second later, `-after-1s`, which tests item 1's reading in r4;
  `devices` and `registered` when they apply) and never fails on it; under
  minwine it checks item 1's rule at the same points, a live registration
  included. With no endpoint of a flow it prints `observe
  no-default-render` / `observe no-default-capture`, skips the checks that
  need that endpoint (found by name, an endpoint in the enumeration) and
  wants `E_NOTFOUND` with NULL written from `GetDefaultAudioEndpoint`
  (D507), so a runner without a device no longer fails the enumerate and
  defaults families.
- `m9_wasapi_activate` checks item 2's settled answers natively and under
  minwine (the NULL operation pointer, the NULL IID's reference, the
  unknown IID, the blob, `GetActivateResult`'s faults and the untouched
  result, IUnknown's identity through the operation and IMarshal), names
  every activation's call line after its case, and observes natively what
  item 2 infers: `observe call-handler-refs-<null-path|null-operation|
  null-iid> <n>`, `observe params-blob-without-data-handler-refs <n>` and
  `observe complete-getresult-null-result-interface set|untouched`.

**Still to check** (r4 has VB-CABLE's endpoints, D511): every device
family of D480 and D483 to D494; `DllCanUnloadNow` with devices, clients
or a registration alive, and whether its transient answers settle within a
second; which NULL call keeps the handler's reference; the parameter case
and whether its failure keeps the handler; the interfaces of item 2 other
than the two r1 to r3 asked; the per-apartment question and Release counts
of the one enumerator; an IMarshal-only handler; the SWD paths and the
empty path.

**Rules out.**
- A `DllCanUnloadNow` check of Windows' answer at a fixed point in a
  fixture's native mode, or a minwine answer that depends on timing.
- `E_POINTER` from `GetActivateResult` or `E_INVALIDARG` for a NULL
  operation pointer; `E_INVALIDARG` for an IID that is no audio interface.
- A native mode that fails because the runner has no endpoint.
