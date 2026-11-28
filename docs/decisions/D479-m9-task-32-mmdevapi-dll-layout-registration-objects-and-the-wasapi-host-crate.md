# D479. M9 Task 32: mmdevapi.dll's layout, its class registration, its objects and the wasapi host crate

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D493, D507, D512, D516
- **Superseded by:** —

**Decision.** Task 32's MMDevice and WASAPI objects live in one original
guest DLL, `mmdevapi.dll`, at the preferred base `0x3FF8_1900_0000`.
It imports from ntdll, kernelbase and combase only. It exports
`DllGetClassObject` and `DllCanUnloadNow` by name, and serves one class,
`CLSID_MMDeviceEnumerator`, which the registry seed registers. Its pure
logic is in a new host crate, `crates/wasapi`. Only what Microsoft's
documentation settles is taken as Windows' behaviour. Every other point
below is a default, marked "to check", with the native probe line that
will settle it (D477 item 2: run r1 on a plain runner, run r2 with
Scream). The probe has not run yet: the push and the runs need the
user's PC. This entry is slice 3 of Task 32 (the device half), taken by
the agent within the task's instructions and D477's "taken by the agent"
paragraph.

**Why one DLL.** Programs reach WASAPI only through mmdevapi:
`CoCreateInstance(CLSID_MMDeviceEnumerator)`, then `IMMDevice::Activate`
("The method is similar to the Windows CoCreateInstance function, except
that the caller does not supply a CLSID", Microsoft Learn,
"IMMDevice::Activate method"). Windows puts IAudioClient's implementation
in AudioSes.dll, but no program imports from AudioSes, and nothing in
Microsoft's API documentation names a way to reach it except
`Activate`. Keeping the clients (slice 4) beside the devices avoids a
private cross-DLL interface. **To check (r1, `dll-audioses-*`):** whether
a program could see that `audioses.dll` is missing. Until then,
`LoadLibrary("audioses.dll")` fails, as for any DLL minwine lacks.

**Imports and exports.**
- *Imports:* ntdll (heap, SRW locks, the gate), kernelbase (the process
  heap, `CreateThread`, `CreateEventW`, `WaitForSingleObject`,
  `GetModuleHandleExW`, `CloseHandle`) and combase (`CoTaskMemAlloc`,
  `CoTaskMemFree`, `CoCreateFreeThreadedMarshaler`, `CoInitializeEx`).
  These follow D103's import direction: combase is below mmdevapi.
- *Exports:* `DllGetClassObject` and `DllCanUnloadNow`, by name.
  **To check (r1, `exports-mmdevapi`):** Windows' ordinals. They are
  added in `exports.def` once r1 shows them, as dinput8's were (D460).
- `ActivateAudioInterfaceAsync` is not exported until its own slice, so
  `GetProcAddress` returns NULL rather than a stub (invariant 5). The
  seven undocumented exports stay absent (D477 item 4): a scope rule
  ahead of `mmdevapi-device` moves them to `POST`, and `ref` lines in
  `api/scope.txt` add `DllGetClassObject` and `DllCanUnloadNow`, which
  mingw-w64's import library lacks.

**The class registration.** Registry seed level 5 adds, below
`HKLM\SOFTWARE\Classes\CLSID`, the key
`{BCDE0395-E52F-467C-8E3D-C4579291692E}` (`CLSID_MMDeviceEnumerator`,
Microsoft's `<mmdeviceapi.h>`) with its subkey `InprocServer32`, whose
default value is `C:\Windows\System32\mmdevapi.dll` (REG_SZ) and whose
`ThreadingModel` is `Both`. D319's lookup then loads minwine's DLL, as
for DirectInput (D460).
- *Why `Both`.* D320 records that MMDevice objects are created and
  called in their caller's apartment, or are free-threaded. `Both` gives
  exactly that in combase: the object is made in the caller's apartment,
  STA or MTA, and needs no marshaling to be used there.
- **To check (r1, `reg-enumerator-*`):** the class key's default value
  (none is written until r1 shows it: a class name would be a guess),
  the subkey's spelling, the server path's value type (REG_SZ or
  REG_EXPAND_SZ) and the `ThreadingModel` value. A difference is a new
  seed level.
- A thread without COM: `CoCreateInstance` there is combase's answer,
  not mmdevapi's (r1 `cocreate-none-*` checks it against D318).

**The objects.** Each object is a heap block: its vtable pointers, a
reference count, and its state. Vtables are built once at process attach,
as in dinput-core (D460).
- *The class factory* answers IUnknown and IClassFactory, refuses
  aggregation (`CLASS_E_NOAGGREGATION`, Microsoft Learn,
  "IClassFactory::CreateInstance") and makes a new enumerator for each
  `CreateInstance`. `DllGetClassObject` checks the CLSID before the IID,
  as dinput's does (`CLASS_E_CLASSNOTAVAILABLE`, then `E_NOINTERFACE`).
  **To check (r1, `cocreate-*-second`):** whether Windows hands out one
  enumerator for the process. minwine makes a new one each time.
- *The enumerator and each IMMDevice* aggregate the free-threaded
  marshaler (`CoCreateFreeThreadedMarshaler`), as D320 records for
  MMDevice objects. Their `QueryInterface` for IMarshal therefore answers
  with it, and combase unmarshals them as themselves in every apartment.
  **To check (r1 and r2, `*-qi-marshal`, `*-qi-agile`):** which objects
  answer IMarshal and IAgileObject. Until then the collection and the
  property store answer neither, and no object answers IAgileObject.
- *IMMDevice and IMMEndpoint* are two interface pointers of one object,
  with one reference count. IUnknown is the IMMDevice pointer.
- `DllCanUnloadNow` answers `S_OK` exactly when no object, factory or
  `LockServer` lock is alive and the notification worker (D481) was never
  started; the worker pins the DLL.

**The wasapi host crate.** `crates/wasapi` is `no_std`, has no
dependency, and keeps the workspace's `forbid(unsafe_code)` lint. It holds
the logic that can be tested on the host:
- the endpoint ID strings (D480);
- the argument checks, states and roles (D480);
- the property-key table and the property store's answers (D480);
- the notification bookkeeping and the callbacks each record gives
  (D481);
- the HRESULT map from operation 114's statuses (D482).

The guest DLL copies values out of guest memory and calls it, as combase
calls `crates/com` (D318). It adds no external dependency, so no
dependency entry is needed. Slices 4 and 5 add the client half's logic
to the same crate.

**Rules out.**
- A separate `audioses.dll` before a program or the probe shows one is
  needed.
- Exporting `ActivateAudioInterfaceAsync`, or any undocumented export, as
  a stub.
- Treating any "to check" default above as Windows' behaviour in a test
  that compares with Windows.
