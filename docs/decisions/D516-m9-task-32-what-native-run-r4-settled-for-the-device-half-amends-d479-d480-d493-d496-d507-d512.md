# D516. M9 Task 32: what native run r4 settled for the device half (amends D479, D480, D493, D496, D507, D512)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D519, D528
- **Superseded by:** —

**Decision.** The device-half "to check" points of D479, D480, D493, D507
and D512 that native run r4 settles are settled as below: where Windows
agrees with minwine the point is closed; where it differs minwine now
answers as Windows does (`crates/wasapi`, `guest-dlls/mmdevapi`, the host
tests and the fixtures follow); where a difference comes from the device
or from what minwine leaves out, the entry says so and keeps minwine's
answer with its reason. The client half (formats, Initialize, buffers,
render, the clock, capture, sessions) is D517. This is Task 32's slice 9,
taken by the agent within the task's instructions and D477 item 2.

**The evidence** (filed unedited, read, never edited): run r4, 46186161982,
`windows-2025` (Windows Server 2025 Datacenter 24H2, 10.0.26100.33828),
`audio=vbcable` (D511): VB-CABLE Driver Pack 46 installed, three active
endpoints, render "CABLE In 16 Ch (VB-Audio Virtual Cable)", render
"Speakers (VB-Audio Virtual Cable)" (the render default) and capture "CABLE
Output (VB-Audio Virtual Cable)" (`audio-setup/setup.txt`). The probe's
folder `docs/m9-evidence/task32-wasapi-probe-r4-windows/` and the fixtures'
folders `docs/m9-evidence/task32-wasapi-r4-windows/<program>/`. A probe line
is cited as "`<name>`", a fixture line with its program. Microsoft Learn's
"IMMDevice::OpenPropertyStore" was re-read on 2026-11-28 (updated
2024-02-22).

**1. Settled: Windows agrees.**
- *Enumeration with endpoints (D480 items 4, 5).* Render 2, capture 1, eAll 3
  for `DEVICE_STATE_ACTIVE` and `DEVICE_STATEMASK_ALL`, `Item(count)`
  `E_INVALIDARG` with NULL (`enum-*-active`, `enum-*-all`); the defaults of
  every role `S_OK` (`default-render-*`, `default-capture-*`); the argument
  answers r1 to r3 gave hold with endpoints too.
- *Endpoint IDs (D480 item 1).* `{0.0.0.00000000}.`, then the GUID in
  braces, 55 characters, lower case (`render-id {0.0.0.00000000}. len=55
  lower`). `GetDevice` of a device's own ID gives a new object with the
  same ID (`render-getdevice-own-id 0x0 other`, `-equal yes`): minwine
  makes a new object per call. `GetId(NULL)` `E_POINTER`.
- *The device (D480 items 2, 6).* `GetState` `DEVICE_STATE_ACTIVE`;
  IMMEndpoint through QueryInterface is another pointer than the device
  (`render-qi-endpoint 0x0 set other`), as minwine's two-vtable object
  gives; IAgileObject and IPropertyStore `E_NOINTERFACE` with NULL;
  `GetDataFlow` `eRender`. `Activate`: IAudioClient, IAudioClient2,
  IAudioClient3, IAudioSessionManager and IAudioSessionManager2 `S_OK`;
  IAudioRenderClient, an unknown IID and IUnknown `E_NOINTERFACE` with NULL;
  `dwClsCtx` is not read (`render-activate-local-server 0x0 set` with
  `CLSCTX_LOCAL_SERVER`); a NULL out `E_POINTER`.
- *The property store (D480 item 7, D490 item 3).* An invalid mode
  `E_INVALIDARG` with NULL (`props-*-open-bad`); a key the store lacks `S_OK`
  with `VT_EMPTY`; `GetAt(count)` `E_INVALIDARG`; `PKEY_Device_FriendlyName`
  a `VT_LPWSTR`; `PKEY_AudioEngine_DeviceFormat` a 40-byte `VT_BLOB` holding
  a `WAVEFORMATEXTENSIBLE` (`cbSize` 22) with the endpoint's channels and
  mask, on both flows.
- *Notification registration (D481).* Every `notify-*` line as in r1 to r3.
- *ActivateAudioInterfaceAsync with a device (D493, D507, D512).* The render
  and capture defaults, the GUID in lower case, IAudioClient3, and the SWD
  paths of both flows (`async-render-swd-path`, `-swd-upper`,
  `async-capture-swd-path`) activate a client; the SWD path with the other
  flow's class, a bare endpoint ID, the GUID without braces and a bogus
  path are `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)` (minwine's answer for
  every path that names no device, D507); IAudioSessionManager and
  IAudioEndpointVolume `E_INVALIDARG`; the completion on another MTA thread
  once. `m9_wasapi_activate` natively: the NULL path and the NULL operation
  pointer keep no reference on the handler and the NULL IID keeps one
  (`observe call-handler-refs-null-path 0x1`, `-null-operation 0x1`,
  `-null-iid 0x2`), which is D512's inference; a blob without data keeps
  none (`observe params-blob-without-data-handler-refs 0x1`), as minwine;
  `GetActivateResult` with a NULL result pointer writes the interface
  before it faults (`observe complete-getresult-null-result-interface
  set`), as D512 ordered the stores.
- *DllCanUnloadNow with devices alive (D479).* `S_FALSE`
  (`m9_mmdevice`: `observe unload-devices 0x1`).

**2. Changed: Windows differs.**
- *A NULL IID to `IMMDevice::Activate` faults (amends D480 item 6).* The
  device family ended with `family-exception-device 0xc0000005` right after
  `render-activate-null-out`, at `Activate(NULL, ...)`. minwine reads the
  IID's last field first, as D507 did for ActivateAudioInterfaceAsync, so a
  NULL IID is an access violation at address 12 in the caller (never a
  debug build's NULL check); the out-pointer check comes before it.
- *The property store's modes and writes (amends D480 item 7).*
  `STGM_WRITE` and `STGM_READWRITE` give the store (`props-*-open-write
  0x0 set`, `-readwrite 0x0 set`). The runner's user is an administrator,
  and the page restricts only "a client that is not running as an
  administrator" to read-only access without naming what it answers; minwine
  gives the store for the three modes and keeps it read-only: `SetValue`
  answers `E_ACCESSDENIED` (`props-*-setvalue-read-store 0x80070005`, and
  `m9_mmdevice`'s `SetValue on the read-only store got 0x80070005`), not
  `STG_E_ACCESSDENIED`, and `Commit` `S_OK` (`m9_mmdevice`'s `Commit ... got
  0x0`). A program that opens a store for writing only to read works; a
  write fails visibly. What a non-administrator gets is to check.
- *The activation parameters on a device path (amends D493 item 8 and
  D507 item 3).* With a device, every parameter the probe and the fixture
  passed on the render default activates a client: the default type, the
  process-loopback type, `VT_EMPTY` (`async-params-*`), an unknown type, a
  blob of 8 bytes and `VT_I4` (`m9_wasapi_activate`'s `params ... got 0x0
  want 0x80070057` lines). minwine no longer judges the parameters on a
  device path (`activate::plan` keeps `Ok`; the `params` function is gone);
  only a blob that cannot be copied fails, at the call (D512), and
  `VAD\Process_Loopback` keeps its own rule (left out, D477 item 1).
- *DllCanUnloadNow counts the program's references to the enumerator
  (amends D507 item 2 and D512 item 1).* With only the enumerator held,
  `S_FALSE` right after `CoCreateInstance` and again a second later
  (`m9_mmdevice`: `observe unload-only-enumerator 0x1`, `-after-1s 0x1`),
  as in r3; `S_OK` once the program released it (`unload-nothing-alive
  0x0`, `unload-after-notify 0x0`, `-after-1s 0x0`, as in r2 and r3).
  Three readings at the one point against r2's single `S_OK` at another
  (after two GetDefaultAudioEndpoint calls on a runner without a device,
  still unexplained): minwine now answers `S_FALSE` while the enumerator's
  count is above the DLL's own reference. The registration point
  (`unload-registered 0x1`) had the enumerator held too, so whether a
  registration counts stays to check; D512's rule (it does not) holds. The
  answer still depends on no timing.

**3. Kept, with the reason.**
- *IMarshal on IMMDevice.* Windows answers `E_NOINTERFACE`
  (`render-qi-marshal 0x80004002 null`): its devices are marshaled by the
  standard marshaler and audio proxies minwine does not have (combase's
  subset, D320). Dropping the aggregated free-threaded marshaler would turn
  a program's working cross-apartment use of a device into
  `REGDB_E_IIDNOTREG`, so minwine keeps it (D479, D320); the QueryInterface
  answer is a recorded difference.
- *The left-out activations.* IAudioEndpointVolume, IAudioMeterInformation
  and IDeviceTopology activate on Windows (`render-activate-epvol`,
  `-meter`, `-topology` `0x0 set`; the endpoint volume reports 16 channels
  on the stereo "Speakers" endpoint, `epvol-count 16`); D477 item 1 (the
  user's answer of 2026-11-27) leaves them out, so minwine keeps
  `E_NOINTERFACE`. Process-loopback capture stays out (D507).
- *The property keys.* Windows' render endpoint has 63 keys and its capture
  endpoint 51 (`props-*-count`). Among them the "Device Properties" page's
  `PKEY_Device_DeviceDesc` ("Speakers", 8 characters),
  `PKEY_DeviceInterface_FriendlyName` ("VB-Audio Virtual Cable", 22) and
  `PKEY_Device_ContainerId` (`VT_CLSID`); the friendly name, 33 characters,
  is the two put together as "DeviceDesc (InterfaceFriendlyName)". SDL
  gives one name per device and no adapter or container, so D480 item 7's
  reason holds: minwine keeps two keys, the friendly name (SDL's name) and
  the device format, and invents no other.
- *The device format's value.* Windows reports the device's own format,
  VB-CABLE's 24-bit PCM at 48000 Hz, stereo, mask 0x3, and derives the mix
  format from it: the same rate, channels and mask in 32-bit float (`mix`).
  The device side of minwine's shared engine is PipeWire's graph, float at
  48000 Hz (D473); the same derivation gives a device format equal to the
  mix format, which is D490 item 3's value. It stays.
- *Release counts* of the one enumerator (`notify-enum-release 4` with
  endpoints, 3 without): not modelled (D507).

**4. The fixtures (amends D496 item 2 and D512 item 4).** `m9_mmdevice`
checks the write modes' store, `E_ACCESSDENIED` from `SetValue`, `S_OK`
from `Commit` and the NULL IID's access violation under `__try` (cflag
`-fasynchronous-unwind-tables` added); natively it observes
IAudioMeterInformation's and IAudioEndpointVolume's answers (`observe
activate-meter <hr>`, `-epvol`) instead of checking D477's left-outs;
under minwine its unload family checks item 2's rule (`S_FALSE` at
`only-enumerator` and `registered`). `m9_wasapi_activate`'s params family
wants a client for every parameter on the default render path (with no
device, `E_NOTFOUND` as before), and asks `VAD\Process_Loopback` with its
parameters (Windows' `S_OK` natively; minwine's `E_INVALIDARG` with the
restriction line its case wants). The probe for a next run asks the NULL
IID under `__try` (`render-activate-null-iid fault <code>`), so the
capture endpoint's device lines and `default-again` come, and adds the
`endpoints` family (D517).

**Still to check.** The capture endpoint's ID and device lines, and
`default-again` (r4's device family ended at the NULL IID); whether a
registration counts for DllCanUnloadNow with the enumerator released; what
a non-administrator's write-mode store answers; the per-apartment question
of the one enumerator; an IMarshal-only handler; a WAVE_MAPPER or default
change, device loss and the methods' order of IMMNotificationClient (no run
has a hotplug); the physical session (D477 item 3).

**Rules out.**
- Judging ActivateAudioInterfaceAsync's parameters on a device path.
- `STG_E_ACCESSDENIED` from the store, or a refused write mode.
- `E_POINTER` for a NULL IID to `IMMDevice::Activate`.
- A DllCanUnloadNow that ignores the program's references to the
  enumerator.
- Inventing endpoint properties SDL cannot supply because Windows has them.
