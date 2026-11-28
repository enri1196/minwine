# D480. M9 Task 32: endpoint IDs, states and roles, the device interfaces and the read-only property store

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D483, D484, D489, D490, D507, D516
- **Superseded by:** —

**Decision.** mmdevapi's IMMDeviceEnumerator, IMMDeviceCollection,
IMMDevice, IMMEndpoint and IPropertyStore (D479) answer as Microsoft's
reference pages for those methods document. They answer over operation
114's endpoint table (`ENDPOINTS`, D467, D472, D475). Where the pages leave
a point open, minwine's choice is stated and marked **to check** with the
probe line that settles it (D477 item 2). Strings and PROPVARIANTs that
these methods return are allocated with `CoTaskMemAlloc`, which the
documentation makes the caller's to free.

The pages are the Microsoft Learn reference pages of each method named
below, plus "DEVICE_STATE_XXX Constants", "Endpoint ID Strings", "Device
Properties (Core Audio APIs)" and "PKEY_Device_FriendlyName", as read on
2026-11-28.

**1. Endpoint IDs.** "Clients should treat the contents of the endpoint ID
string as opaque [...] the string format is undefined" (IMMDevice::GetId).
The format is therefore minwine's choice. It uses the shape Windows'
endpoint IDs are commonly seen to have:
- `{0.0.0.00000000}.{<guid>}` for a playback endpoint;
- `{0.0.1.00000000}.{<guid>}` for a capture endpoint;
- `<guid>` is the endpoint's stable GUID from operation 114 (D467, D472),
  in lower case, 36 characters: 55 characters in all.

The documented properties hold:
- the ID is unique among all endpoints;
- it does not change when the device is unplugged and plugged back,
  because D472 gives a returning device its GUID back.

Endpoints are not persisted across processes (D467), so an ID is stable
within a process and, for the same SDL device name and occurrence, across
processes.

`GetDevice` parses exactly that shape. The GUID's hex digits are accepted
in either case. Any other string, or a well-formed ID that names no
endpoint of the table, is `E_NOTFOUND` ("The device ID does not identify
an audio device that is in this system"). An absent endpoint is still in
the system, with state `DEVICE_STATE_NOTPRESENT`, so `GetDevice` finds it.
**To check (r2, `render-id`, `capture-id`, `getdevice-*`):** the shape,
the case, and whether Windows compares the ID case-sensitively.

**2. States.** Operation 114's *active* endpoint is
`DEVICE_STATE_ACTIVE` (1). Its *absent* endpoint is
`DEVICE_STATE_NOTPRESENT` (4): the page gives that state to an endpoint
whose "audio adapter [...] has been removed from the system", which is
what an SDL device removal is. minwine never reports
`DEVICE_STATE_DISABLED` (2): nothing in minwine disables an endpoint. It
never reports `DEVICE_STATE_UNPLUGGED` (8) either: "only a device with
jack-presence detection can be in this state", and SDL reports none.
`GetState` reads the state at the time of the call.

**3. Roles.** SDL knows one default per direction (D467). That endpoint
is the default for `eConsole`, `eMultimedia` and `eCommunications`. This
is the page's rule: "If only a single rendering or capture device is
available, the system always assigns all three [...] roles to that
device", and a user who sets a default in the control panel sets all
three.

**4. IMMDeviceEnumerator.**
- `EnumAudioEndpoints(dataFlow, dwStateMask, ppDevices)`:
  - `ppDevices` NULL is `E_POINTER`;
  - `dataFlow` other than `eRender`, `eCapture` or `eAll`, or a mask with
    bits outside `DEVICE_STATEMASK_ALL` (0xF), is `E_INVALIDARG` ("out of
    range"), and `*ppDevices` is NULL on every failure;
  - otherwise the collection holds the endpoints of that flow whose state
    is in the mask. It is a snapshot taken at the call, in the order of
    operation 114's table.
  - **To check (r1, r2, `enum-*`):** a mask of 0 (minwine: an empty
    collection, since it names no state), and the order.
- `GetDefaultAudioEndpoint(dataFlow, role, ppEndpoint)`:
  - NULL `ppEndpoint` is `E_POINTER`;
  - a role outside the three, or a flow other than `eRender` and
    `eCapture`, is `E_INVALIDARG`, because the page takes only those two
    flows;
  - no default is `E_NOTFOUND` with `*ppEndpoint` NULL;
  - the answer is that endpoint's own IMMDevice, a new object on each
    call.
  - **To check (r1, `default-all-*`):** `eAll`. **To check (r2,
    `default-again`):** whether Windows returns the same object twice.
- `GetDevice(pwstrId, ppDevice)`: NULL `pwstrId` or `ppDevice` is
  `E_POINTER`; else item 1. `*ppDevice` is NULL on every failure with a
  non-NULL `ppDevice`.
- `RegisterEndpointNotificationCallback` and its counterpart: D481.

**5. IMMDeviceCollection.** `GetCount` (NULL: `E_POINTER`) gives the
snapshot's count. `Item(n, ppDevice)`:
- NULL `ppDevice` is `E_POINTER`;
- `n` not below the count is `E_INVALIDARG` with `*ppDevice` NULL;
- otherwise a new IMMDevice for that endpoint.

**6. IMMDevice and IMMEndpoint.**
- `GetId` gives a `CoTaskMemAlloc` copy of the ID; NULL is `E_POINTER`.
- `GetState`: item 2; NULL is `E_POINTER`.
- `IMMEndpoint::GetDataFlow` gives `eRender` or `eCapture`; NULL is
  `E_POINTER`.
- `QueryInterface`: IUnknown, IMMDevice, IMMEndpoint, and IMarshal
  through the free-threaded marshaler (D479).
- `Activate(iid, dwClsCtx, pActivationParams, ppInterface)`:
  - NULL `ppInterface` is `E_POINTER`;
  - an endpoint that is not active is `AUDCLNT_E_DEVICE_INVALIDATED`,
    the page's answer when "the user has removed [...] the audio endpoint
    device";
  - any interface this DLL does not provide is `E_NOINTERFACE` ("The
    object does not support the requested interface type").
  - `*ppInterface` is NULL on every failure.
  - Until slice 4, that includes IAudioClient, IAudioClient2 and
    IAudioClient3, and until slice 5 IAudioSessionManager and
    IAudioSessionManager2. This is a **temporary** answer: those
    interfaces are in D477's set. Each such request is logged once per
    process as `restriction wasapi-audio-client absent (slice): ...`, so
    the gap is visible.
  - IAudioEndpointVolume, IAudioMeterInformation and IDeviceTopology
    stay `E_NOINTERFACE` (D477 item 1).
  - **To check (r2, `activate-*`):** the NULL IID (minwine:
    `E_POINTER`), a `dwClsCtx` without an in-process server (minwine
    ignores `dwClsCtx`), and what Windows answers for each left-out
    interface.

**7. The property store.** `OpenPropertyStore(stgmAccess,
ppProperties)`:
- NULL `ppProperties` is `E_POINTER`;
- `STGM_READ` (0) gives the store;
- `STGM_WRITE` (1) and `STGM_READWRITE` (2) are `E_ACCESSDENIED`: the page
  restricts a client that is not an administrator "to read-only access",
  and a minwine program runs as the user (D89);
- any other value is `E_INVALIDARG` ("not a valid access mode").
- **To check (r2, `props-*-open-*`):** the HRESULT Windows gives for
  the write modes.

The store reads the endpoint at each call, so a name SDL changes is seen.
It holds one documented property:
- `PKEY_Device_FriendlyName` (`{a45c254e-df1c-4efd-8020-67d146a850e0}`,
  14), `VT_LPWSTR`: SDL's device name, the name operation 114 reports
  (D467). That is the name a user sees for the device, which is the
  page's meaning ("the friendly name of the endpoint device").

The store's methods:
- `GetCount` gives 1, and `GetAt(0)` gives that key.
- `GetAt` at or past the count is `E_INVALIDARG`, and NULL is
  `E_POINTER`.
- `GetValue` of a key the store lacks is `S_OK` with `VT_EMPTY` ("If the
  PROPERTYKEY referenced in key is not present in the property store,
  this method returns S_OK and the vt member [...] is set to VT_EMPTY").
  A NULL key or PROPVARIANT is `E_POINTER`.
- The string is a `CoTaskMemAlloc` block, so `PropVariantClear` frees it.
- `SetValue` and `Commit` are `STG_E_ACCESSDENIED`, the two pages'
  answer for a read-only store.

"Device Properties" says all endpoints have `PKEY_Device_DeviceDesc`,
`PKEY_DeviceInterface_FriendlyName`, `PKEY_Device_InstanceId` and
`PKEY_Device_ContainerId` too. SDL gives one name and no device instance
or container, so their values would be invented: they are left out
(`VT_EMPTY`) until a later entry derives them. **To check (r2,
`props-*-key`, `props-*-value`):** which keys an endpoint has, their
types and their sizes. `PKEY_AudioEngine_DeviceFormat` comes with the mix
format (slice 4).

**8. Ownership.** Every string `GetId` returns and every PROPVARIANT
`GetValue` fills is allocated with `CoTaskMemAlloc`. The caller frees
them with `CoTaskMemFree` and `PropVariantClear`, as GetId's page and the
"Device Properties" example say. Interface pointers are counted
references.

**9. The table.** Each call that needs endpoints reads operation 114's
`ENDPOINTS` in pages of 64 records. It starts again when the generation
changes between pages, up to 8 times; after that it answers from the
last complete read. When the audio part could not start, the table is
empty: `EnumAudioEndpoints` gives an empty collection and
`GetDefaultAudioEndpoint` `E_NOTFOUND`, which is what Windows answers
with no endpoint (r1 on a runner without audio checks this).

**Rules out.**
- Parsing, or giving meaning to, an ID's text beyond item 1.
- Reporting a property whose value SDL cannot supply.
- A writable property store.
- Silent success for an interface the DLL does not provide.
