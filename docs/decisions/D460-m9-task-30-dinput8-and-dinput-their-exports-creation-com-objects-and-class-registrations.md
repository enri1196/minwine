# D460. M9 Task 30: dinput8 and dinput, their exports, creation, COM objects and class registrations

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `dinput8.dll` and `dinput.dll` are two guest DLLs, built
from one shared guest library crate. Their COM objects are thin shells:
each object holds a host device or instance id, and every method that
needs state goes to the runtime through window-bridge operation 113
(D462). Creation, version checks, interface identity, reference counts,
class factories and the prefix's class registrations follow native probe
runs r1 to r3 of `m9_dinput_probe` (runs 45863108281, 45864977950 and
45870533287; `docs/m9-evidence/task30-dinput-probe-r{1,2,3}-windows`,
digested rule by rule with line names in
`docs/m9-evidence/task30-dinput-probe-digest.md`). This follows D459.

**The DLLs.**
- `dinput8.dll`, preferred base `0x3FF8_1700_0000`: `DirectInput8Create`
  (ordinal 1), `DllCanUnloadNow` (2) and `DllGetClassObject` (3), at
  Windows' ordinals (r2 `exports-dinput8`: base 1, alphabetical).
  `DllRegisterServer` (4), `DllUnregisterServer` (5) and `GetdfDIJoystick`
  (6) stay post-M9 (D459): absent, so `GetProcAddress` returns NULL.
- `dinput.dll`, preferred base `0x3FF8_1800_0000`: `DirectInputCreateA`
  (1), `DirectInputCreateEx` (2), `DirectInputCreateW` (3),
  `DllCanUnloadNow` (4) and `DllGetClassObject` (5); its registration
  exports (6, 7) stay post-M9.
- Both import ntdll, kernelbase and user32 only (no ole32: class
  factories and `IUnknown` need no COM runtime). Their `unsafe` stays in
  `ptr.rs`/`imports.rs` (invariant 4).

**Creation** (r2 `create8-*`, `dicreate-*`, `dicreateex-*`).
- `DirectInput8Create(hinst, version, riid, ppv, outer)` checks, in
  order:
  1. ppv NULL: `E_POINTER`.
  2. riid: only `IID_IDirectInput8W`, `IID_IDirectInput8A` and
     `IID_IUnknown` are served; any other is `E_NOINTERFACE`.
  3. hinst: NULL, or not the base of a loaded module, is `E_INVALIDARG`.
  4. version: exactly 0x0800 succeeds; 0 is `DIERR_NOTINITIALIZED`
     (0x80070015); 1 to 0x07FF are `DIERR_BETADIRECTINPUTVERSION`
     (0x80070481); above 0x0800 is `DIERR_OLDDIRECTINPUTVERSION`
     (0x8007047E).

  Every failure writes NULL to `*ppv`. A non-NULL `outer` answers `S_OK`
  with `*ppv` NULL and the outer object untouched, as r2 shows
  (`create8-outer-di8w 0x0 null outer-calls=0`). This is followed even
  though a caller then has nothing to use. Unlike Windows, minwine leaks
  no object in that case (r2's `DllCanUnloadNow` stayed `S_FALSE` after
  it).
- `DirectInputCreateA/W(hinst, version, ppv, outer)`: versions 0x0300 to
  0x0700 succeed; 0x0800 and above are `DIERR_OLDDIRECTINPUTVERSION`;
  NULL hinst is `E_INVALIDARG`; ppv NULL is `E_POINTER`. r2 tried only
  0x300, 0x500, 0x700 and 0x800. By minwine's rule, by analogy with
  DirectInput8Create, 0 is `DIERR_NOTINITIALIZED` and 1 to 0x02FF are
  `DIERR_BETADIRECTINPUTVERSION`.
- `DirectInputCreateEx(hinst, version, riid, ppv, outer)` serves
  `IID_IDirectInput{,2,7}{A,W}` for any accepted version (the IID need
  not match the version). Any other IID, `IID_IDirectInput8*` included,
  is `E_NOINTERFACE` with `*ppv` left untouched. That check comes before
  the version check, as r2 shows.

**Objects and identity** (r2 `qi8-*`, `qi7-*`, `qidev8-*`, `refs8`,
`lt-*`).
- *One object, two pointers.* An IDirectInput8 object has a W pointer and
  an A pointer.
  - `IUnknown` is the W pointer, from either.
  - QueryInterface answers W, A and `IUnknown` and nothing else: no
    legacy interface, no `IClassFactory`.
  - The A and W pointers share one reference count.
- *Legacy objects* (dinput.dll) also have a W pointer and an A pointer.
  The W pointer serves `IDirectInputW`, `IDirectInput2W`,
  `IDirectInput7W` and `IUnknown`, and the A pointer their A forms, since
  each version's vtable extends the one before. A legacy object never
  answers `IDirectInput8*`, and an IDirectInput8 object never answers a
  legacy IID.
- *Devices* follow the same pattern:
  - an IDirectInputDevice8 object has W and A pointers;
  - a legacy device's W pointer serves `IDirectInputDevice{,2,7}W`;
  - neither kind answers the other's interfaces;
  - `IDirectInputEffect` is never served (no effects, D459 item 4).
- *Lifetimes.* AddRef and Release return the new count (`refs8 2 3 2 1
  0`). A device holds no reference to its IDirectInput object: it keeps
  working after that object is released (r2 `lt-orphan-*`).
  Releasing a device's last reference unacquires it and frees its host
  device. Objects may be used from any thread (ThreadingModel `Both`;
  r2 `lt-thread-*`).
- *`CreateDevice` with an outer object* answers `S_OK` with an ordinary
  device (`cd8w-outer`). The outer object is ignored.

**Initialize** (r2 `init8-*`, `cf8-uninit-*`, `cfdev8-*`).
- An object made by a class factory or `CoCreateInstance` is
  uninitialized. Until Initialize:
  - EnumDevices, CreateDevice (output NULL) and GetDeviceStatus answer
    `DIERR_NOTINITIALIZED`;
  - FindDevice answers `DIERR_DEVICENOTREG`;
  - a device's GetCapabilities answers `DIERR_NOTINITIALIZED`, and its
    Acquire `E_INVALIDARG`.
- `IDirectInput8::Initialize` applies DirectInput8Create's hinst and
  version rules. Calling it again with 0x0800 is `S_OK`; with a bad
  version it fails and the object stays initialized.
- `IDirectInputDevice8::Initialize(hinst, version, guid)` follows the
  same rules, plus `DIERR_DEVICENOTREG` for an unknown GUID. Initializing
  again with another device's GUID is `S_OK`: the object becomes that
  device and loses its data format, cooperative level and acquisition.
  This last part is minwine's rule; r2 did not show what the device
  becomes.
- Legacy objects initialize with versions 0x0300 to 0x0700; a later
  `Initialize(0x0800)` is `DIERR_OLDDIRECTINPUTVERSION`.

**Class factories and unloading** (r2 `gco8-*`, `cf8-*`, `legacy-*`).
- `DllGetClassObject`:
  - ppv NULL is `E_POINTER`.
  - The CLSID is checked first. dinput8 serves `CLSID_DirectInput8` and
    `CLSID_DirectInputDevice8`; dinput serves `CLSID_DirectInput` and
    `CLSID_DirectInputDevice`. Anything else is
    `CLASS_E_CLASSNOTAVAILABLE` with NULL.
  - The IID must be `IID_IClassFactory` or `IID_IUnknown`; anything else
    is `E_NOINTERFACE` with NULL.
- `IClassFactory::CreateInstance`:
  - an outer object is `CLASS_E_NOAGGREGATION` with NULL;
  - the DirectInput factories serve the IDirectInput IIDs of their DLL,
    and anything else is `E_NOINTERFACE`;
  - the device factories serve their device IIDs.
- `LockServer` counts locks. `DllCanUnloadNow` is `S_OK` exactly when no
  object, factory or lock is alive. That is how dinput.dll counts in r2;
  dinput8's own count was hidden there by the aggregation leak above.

**Class registrations.** The registry seeds gain a level, as D304
foresaw for COM. It adds the four classes below `HKLM\SOFTWARE\Classes\CLSID`,
in Windows' shape (r2 `reg-*`):

| class | CLSID | default value | server |
|---|---|---|---|
| CLSID_DirectInput8 | `{25E609E4-B259-11CF-BFC7-444553540000}` | `Microsoft DirectInput8` | `dinput8.dll` |
| CLSID_DirectInputDevice8 | `{25E609E5-B259-11CF-BFC7-444553540000}` | `Microsoft DirectInput8` | `dinput8.dll` |
| CLSID_DirectInput | `{25E609E0-B259-11CF-BFC7-444553540000}` | `Microsoft DirectInput` | `dinput.dll` |
| CLSID_DirectInputDevice | `{25E609E1-B259-11CF-BFC7-444553540000}` | `Microsoft DirectInputDevice` | `dinput.dll` |

Each class key has one subkey, spelled `InProcServer32`. Its default
value is the REG_SZ full path `C:\Windows\System32\<dll>`, and its
`ThreadingModel` is REG_SZ `Both`. With D319's lookup,
`CoCreateInstance(CLSID_DirectInput8)` then loads minwine's dinput8, as
the bundled SDL2 and SDL3 need. A prefix created before the new level
gets these keys when it is next opened (seeds only add what is missing).

**What this rules out.** A DirectInput object that answers another
generation's interfaces; a device that keeps its IDirectInput alive;
DllRegisterServer writing the registry (the seeds do); a success stub for
any export in scope; and Wine's or ReactOS's tables, names or registry
data.
