# Task 30: digest of native runs r2 and r3 of `m9_dinput_probe`

Source: `docs/m9-evidence/task30-dinput-probe-r2-windows/m9_dinput_probe-stdout.txt`
(3410 lines, workflow run 45864977950, Windows Server 2025 Datacenter 24H2,
10.0.26100.33828, x64 probe, en-US, no game controller, source `404e6dc`).
r1 (`task30-dinput-probe-r1-windows/`, run 45863108281, source `f016d21`) is
identical outside the injected families (skipped in r1 by the si-check bug),
except `joy-on-mouse-state-80` / `joy-on-mouse-state2-272` (`nonzero=23` in
r1, `24` in r2; see 10). Everything below is what Windows showed; nothing
comes from Wine. "Lnnn" is a line number in the r2 stdout.

Run r3 (`task30-dinput-probe-r3-windows/`, run 45870533287, source `820c7f4`,
3924 lines, every family ran) is covered in section 13. Outside its new
lines, r3 is **identical to r2** except the expected differences: the
probe's fixed names (`*-eo-*-bad-0x20`, `*-bad-0x40000000`, the `pr-*`
names), the arbitrary absolute-mode base in `dm-abs-before`/`-after`/
`-events` (r3: -591402487, -1538588665; the +4,+3 deltas are the same), and
three extra `keys-down-at-end 0` lines from the new injected families. Line
numbers up to L1745 are the same in r2 and r3; "r3:Lnnn" cites r3.

## 0. Conventions and HRESULTs

| hex | names used below |
|---|---|
| 0x00000000 | S_OK / DI_OK |
| 0x00000001 | S_FALSE = DI_NOEFFECT = DI_BUFFEROVERFLOW = DI_NOTATTACHED = DI_PROPNOEFFECT |
| 0x80004001 | E_NOTIMPL = DIERR_UNSUPPORTED ("UNS") |
| 0x80004002 | E_NOINTERFACE = DIERR_NOINTERFACE |
| 0x80004003 | E_POINTER |
| 0x80040110 | CLASS_E_NOAGGREGATION = DIERR_NOAGGREGATION |
| 0x80040111 | CLASS_E_CLASSNOTAVAILABLE |
| 0x80040154 | REGDB_E_CLASSNOTREG = DIERR_DEVICENOTREG |
| 0x800401f0 | CO_E_NOTINITIALIZED |
| 0x80040207 | DIERR_NOTBUFFERED |
| 0x80070002 | DIERR_OBJECTNOTFOUND = DIERR_NOTFOUND ("NF") |
| 0x80070005 | E_ACCESSDENIED = DIERR_OTHERAPPHASPRIO = DIERR_READONLY ("RO") = DIERR_HANDLEEXISTS |
| 0x80070006 | E_HANDLE |
| 0x8007000c | DIERR_NOTACQUIRED |
| 0x80070015 | DIERR_NOTINITIALIZED ("NI") |
| 0x8007001e | DIERR_INPUTLOST |
| 0x80070057 | E_INVALIDARG = DIERR_INVALIDPARAM ("INV") |
| 0x800700aa | DIERR_ACQUIRED ("ACQ") |
| 0x8007047e | DIERR_OLDDIRECTINPUTVERSION ("OLD") |
| 0x80070481 | DIERR_BETADIRECTINPUTVERSION ("BETA") |

Probe-side caveat (not Windows): the probe's `J()` name builder uses a
16-slot rotating buffer, and nested `J3`/`J` calls in a loop overwrite the
slot holding the prefix. Line names in the `props` family (L1747-L3100) are
therefore cumulative garbage and some repeat; the `props` table in 8 was
rebuilt from line order (per device: 31 properties x [dev, ofs, id] get
before format; then per property get dev/ofs/id, set dev, read-back, set
ofs, read-back, set id, read-back, after format and again while acquired).
The same bug renames the last two `EnumObjects` filters to
`*-vendordefined-bad-0x20` and `*-vendordefined-bad-0x40000000` (they are the
0x20 and 0x40000000 filters). Fixed in r3 (`KEEP`, names
`pr-<dev>-<prop>-<how>-<phase>[-set|-after]`); section 8 now cites r3's
names, and r3 confirms every value of the r2 reconstruction.

## 1. `dlls`

- Both load from System32 with error 0 (`load-dinput8 loaded 0`,
  `location-dinput8 system32`, same for dinput).
- `dinput8.dll` export directory: Base 1, 6 functions, 6 names, DLL name
  `DINPUT8.dll` (`exports-dinput8 1 6 6 DINPUT8.dll`). Ordinals by name,
  alphabetical: 1 `DirectInput8Create`, 2 `DllCanUnloadNow`,
  3 `DllGetClassObject`, 4 `DllRegisterServer`, 5 `DllUnregisterServer`,
  6 `GetdfDIJoystick`. No forwarders, no two ordinals sharing an address.
- `dinput.dll`: Base 1, 7/7, name `DINPUT.dll`: 1 `DirectInputCreateA`,
  2 `DirectInputCreateEx`, 3 `DirectInputCreateW`, 4 `DllCanUnloadNow`,
  5 `DllGetClassObject`, 6 `DllRegisterServer`, 7 `DllUnregisterServer`.
  No forwarders. No `GetdfDIJoystick` in dinput.dll.
- `GetdfDIJoystick()` returns a static `DIDATAFORMAT` (same pointer on the
  second call, `dfjoy-again same`): dwSize 32, dwObjSize 24, dwFlags 0x1
  (DIDF_ABSAXIS), dwDataSize 80, 44 objects (`dfjoy-head 32 24 0x1 80 44 set`),
  equal object for object to the documented `c_dfDIJoystick`
  (`dfjoy-vs-documented same`): 8 axes `GUID_X/Y/Z/Rx/Ry/RzAxis, Slider, Slider`
  at 0..28 step 4, dwType 0x80ffff03 (OPTIONAL|ANYINSTANCE|AXIS), dwFlags 0x100
  (DIDOI_ASPECTPOSITION); 4 `GUID_POV` at 32..44, 0x80ffff10, flags 0;
  32 buttons with pguid NULL at 48..79, 0x80ffff0c, flags 0 (`dfjoy-0`..`dfjoy-43`).

## 2. `registry` (HKCR\CLSID, L69-L100)

| class | CLSID | default value (REG_SZ) | InprocServer32 default | ThreadingModel |
|---|---|---|---|---|
| CLSID_DirectInput8 | {25E609E4-B259-11CF-BFC7-444553540000} | `Microsoft DirectInput8` | REG_SZ full path, file `dinput8.dll`, no `%` | REG_SZ `Both` |
| CLSID_DirectInputDevice8 | {25E609E5-...} | `Microsoft DirectInput8` | REG_SZ full path `dinput8.dll` | `Both` |
| CLSID_DirectInput | {25E609E0-...} | `Microsoft DirectInput` | REG_SZ full path `dinput.dll` | `Both` |
| CLSID_DirectInputDevice | {25E609E1-...} | `Microsoft DirectInputDevice` | REG_SZ full path `dinput.dll` | `Both` |

Each CLSID key has exactly one value (default, type 1) and exactly one
subkey, enumerated as **`InProcServer32`** (capital P; opened
case-insensitively as `InprocServer32`). The subkey has exactly two values,
`(default)` and `ThreadingModel`, both type 1 (REG_SZ, not REG_EXPAND_SZ)
(`reg-*-values`, `reg-*-subkeys`, `reg-*-inproc-values`). Note the
DirectInputDevice8 class's name is `Microsoft DirectInput8`, not
"...Device8".

## 3. `create8` and `create-legacy`

### DirectInput8Create(hinst, version, riid, ppv, outer) (L102-L265)

Check order shown by the 3 x 9 x 6 matrix (`create8-{self,null,bogus}-<ver>-<iid>`):
1. **riid**: anything but IID_IDirectInput8W, IID_IDirectInput8A, IID_IUnknown
   gives 0x80004002 E_NOINTERFACE, whatever hinst and version (e.g.
   `create8-null-0x0-IID_IDirectInput7W 0x80004002`,
   `create8-self-0x800-IID_IDirectInputDevice8W 0x80004002`).
2. **hinst**: NULL or a non-module value (0x12340000) gives 0x80070057
   E_INVALIDARG for every version (`create8-null-0x800-IID_IDirectInput8W`,
   `create8-bogus-0x800-...`). Windows checks that hinst is a real module.
3. **version**: exactly 0x0800 succeeds. 0 gives 0x80070015
   DIERR_NOTINITIALIZED (`create8-self-0x0-*`); 0x300, 0x500, 0x700, 0x7FF give
   0x80070481 DIERR_BETADIRECTINPUTVERSION; 0x801, 0x900, 0xFFFF give
   0x8007047E DIERR_OLDDIRECTINPUTVERSION.
- On every failure `*ppv` is set to NULL (all print `null`).
- ppv NULL: 0x80004003 E_POINTER (`create8-null-out`).
- **Aggregation (outer != NULL)**: returns **S_OK with `*ppv` = NULL**, outer
  never called, for riid IDirectInput8W and IUnknown (`create8-outer-di8w 0x0
  null outer-calls=0`, `create8-outer-unknown ...`). Surprising; see 11.

### QueryInterface of IDirectInput8W (L271-L284)

| IID | hr | pointer |
|---|---|---|
| IID_IDirectInput8W | S_OK | same as the object |
| IID_IDirectInput8A | S_OK | **other** pointer (separate A interface) |
| IID_IUnknown | S_OK | same as the W pointer |
| IDirectInput7W/7A/2W/2A/W/A, IDirectInputDevice8W, IClassFactory, random | 0x80004002 | NULL |

IUnknown from the A interface == IUnknown from W == the W pointer
(`qi8-unknown-a-vs-w same`, `qi8-unknown-vs-w same`). AddRef/Release from a
fresh object (refcount 1): `refs8 2 3 2 1 0`.

### dinput8 DllGetClassObject and the class factories

- CLSID_DirectInput8 or CLSID_DirectInputDevice8 with IID_IClassFactory or
  IID_IUnknown: S_OK; with any other IID: 0x80004002, NULL.
- Any other CLSID (incl. CLSID_DirectInput): 0x80040111
  CLASS_E_CLASSNOTAVAILABLE, NULL, whatever the IID (CLSID checked first:
  `gco8-random-random 0x80040111`). ppv NULL: E_POINTER (`gco8-null-out`).
- CLSID_DirectInput8 factory CreateInstance: IDirectInput8W and 8A S_OK;
  IDirectInputDevice8W 0x80004002 NULL (`cf8-create-dev8w`); any outer ->
  0x80040110 CLASS_E_NOAGGREGATION, NULL, outer never called
  (`cf8-create-outer-*`). LockServer TRUE/FALSE: S_OK.
- CLSID_DirectInputDevice8 factory CreateInstance(IDirectInputDevice8W): S_OK.

### Uninitialized objects (from a factory or CoCreateInstance)

- IDirectInput8 not initialized: EnumDevices, CreateDevice (out NULL),
  GetDeviceStatus -> 0x80070015 DIERR_NOTINITIALIZED; **FindDevice ->
  0x80040154 DIERR_DEVICENOTREG** (`cf8-uninit-*`).
- IDirectInputDevice8 not initialized: GetCapabilities -> 0x80070015;
  **Acquire -> 0x80070057** (`cfdev8-acquire-uninit`).

### IDirectInput8::Initialize(hinst, version) (`init8-*`)

Same version rule as DirectInput8Create: 0 -> NI, 0x300..0x7FF -> BETA,
0x800 -> S_OK, 0x801+ -> OLD; NULL or bogus hinst with 0x800 -> E_INVALIDARG.
Initialize twice with 0x800: S_OK both; then Initialize(0x700) -> BETA, and
the object stays initialized (`init8-twice-enum 0x0 2`).

### IDirectInputDevice8::Initialize(hinst, version, guid) (`cfdev8-*`)

version 0 -> NI; (0x800, GUID_SysKeyboard) -> S_OK; again -> S_OK; then
(0x800, GUID_SysMouse) -> **S_OK** (re-initializing to another device is
accepted; what the device then is was not probed); random GUID -> 0x80040154.

### DllCanUnloadNow

- dinput8: S_OK at start (`create8-canunload-start 0x0`), then S_FALSE from
  `create8-canunload-after-creates` to the very end (`lt-canunload-end-dinput8
  0x1`), even with every object released. The aggregated DirectInput8Create
  calls (S_OK, NULL pointer) are the only creations between the two lines that
  the probe could not release; a leaked inner object is the likely cause.
  **Ambiguous**: the run does not show whether dinput8 counts objects and
  locks normally. `cf8-canunload-locked`/`-unlocked` are both S_FALSE and so
  say nothing.
- dinput: S_OK at start, S_FALSE while a class factory is held
  (`legacy-canunload-factory 0x1`), S_OK at the end (`legacy-canunload-end`,
  `lt-canunload-end-dinput 0x0`): ordinary object/lock counting.

### CoCreateInstance (`cocreate-*`, each on its own thread)

Without CoInitialize: 0x800401F0 CO_E_NOTINITIALIZED (COM's answer). From an
STA and from the MTA: CLSID_DirectInput8 / IID_IDirectInput8W -> S_OK
uninitialized (EnumDevices -> NI), Initialize(self, 0x800) -> S_OK, EnumDevices
-> 2 devices, final Release -> 0. CLSID_DirectInputDevice8 /
IID_IDirectInputDevice8W -> S_OK, GetCapabilities -> NI, Initialize(self,
0x800, GUID_SysKeyboard) -> S_OK, GetCapabilities -> S_OK, Release -> 0.

### dinput.dll creation (L364-L520)

- DirectInputCreateA/W(hinst, v, ppv, NULL): 0x300, 0x500, 0x700 -> S_OK;
  0x800 -> 0x8007047E OLD, NULL. ppv NULL -> E_POINTER. hinst NULL (0x700) ->
  E_INVALIDARG, NULL. (Other versions not probed.)
- DirectInputCreateEx(hinst, v, riid, ppv, NULL): IID_IDirectInput{,2,7}{A,W}
  -> S_OK for 0x300, 0x500 and 0x700 alike (the IID does not have to match the
  version: 0x300 + IDirectInput7A works). IDirectInput8A/W and random ->
  0x80004002 with **`*ppv` untouched** (unlike DirectInput8Create), for every
  version including 0x800 (IID checked before version). 0x800 with a legacy IID
  -> OLD, NULL.
- QI from IDirectInput7W (`qi7-*`): every W IID (IDirectInputW, 2W, 7W) and
  IUnknown -> same pointer; every A IID -> one other pointer; IDirectInput8A/W
  -> E_NOINTERFACE NULL. From a DirectX 3 IDirectInputW (0x300): QI to 7W and
  2W succeeds (`qi3-di7w`, `qi3-di2w`).
- IDirectInput7W::CreateDevice(GUID_SysKeyboard) -> S_OK. CreateDeviceEx:
  IDirectInputDevice{,2,7}{A,W} and IUnknown -> S_OK; IDirectInputDevice8A/W,
  IDirectInputEffect, random -> E_NOINTERFACE NULL. QI from that device: W IIDs
  and IUnknown same, A IIDs other, Device8A/W, Effect, random -> E_NOINTERFACE.
- A DI8 device (IDirectInputDevice8W): QI to IDirectInputDeviceW, 2W, 7W ->
  E_NOINTERFACE; 8A -> other; 8W -> same (`qidev8-*`).
- dinput DllGetClassObject: CLSID_DirectInput and CLSID_DirectInputDevice with
  IClassFactory or IUnknown -> S_OK; CLSID_DirectInput8, CLSID_DirectInputDevice8,
  random -> 0x80040111 NULL.
- Legacy factory CreateInstance: IDirectInputW, IDirectInput7W -> S_OK
  (uninitialized: EnumDevices -> NI); IDirectInput8W -> E_NOINTERFACE NULL.
  Initialize(self, 0x700) -> S_OK; afterwards Initialize(self, 0x800) -> OLD.
  Device factory CreateInstance(IDirectInputDeviceW) -> S_OK;
  Initialize(self, 0x700, GUID_SysKeyboard) -> S_OK.

## 4. `enum` and `semantics`

### EnumDevices (IDirectInput8W and 8A give identical counts; L522-L700)

Device order is always **mouse first, then keyboard**.

| dwDevType filter | 0 | ATTACHEDONLY | FORCEFEEDBACK | INCLUDEALIASES | INCLUDEPHANTOMS | INCLUDEHIDDEN | all five | 0x2 | 0x80000000 |
|---|---|---|---|---|---|---|---|---|---|
| 0 (all) | 2 | 2 | 0 | 6 | 2 | 2 | 0 | INV | INV |
| DI8DEVCLASS_DEVICE (1) | 0 | 0 | 0 | 0 | 0 | 0 | 0 | INV | INV |
| DI8DEVCLASS_POINTER (2) | 1 | 1 | 0 | 3 | 1 | 1 | 0 | INV | INV |
| DI8DEVCLASS_KEYBOARD (3) | 1 | 1 | 0 | 3 | 1 | 1 | 0 | INV | INV |
| DI8DEVCLASS_GAMECTRL (4) | 0 | 0 | 0 | 0 | 0 | 0 | 0 | INV | INV |
| DI8DEVTYPE_MOUSE (0x12) | 1 | 1 | 0 | 3 | 1 | 1 | 0 | INV | INV |
| DI8DEVTYPE_KEYBOARD (0x13) | 1 | 1 | 0 | 3 | 1 | 1 | 0 | INV | INV |
| DI8DEVTYPE_GAMEPAD (0x15), JOYSTICK (0x14) | 0 | 0 | 0 | 0 | 0 | 0 | 0 | INV | INV |
| 0xFF | INV | INV | INV | INV | INV | INV | INV | INV | INV |

Rules: valid flag bits are DIEDFL_ATTACHEDONLY 0x1, FORCEFEEDBACK 0x100,
INCLUDEALIASES 0x10000, INCLUDEPHANTOMS 0x20000, INCLUDEHIDDEN 0x40000; any
other bit -> 0x80070057 with no callback. FORCEFEEDBACK filters out keyboard
and mouse (0 devices, S_OK). Only INCLUDEALIASES adds devices; INCLUDEHIDDEN
alone does not. Unknown type 0xFF -> INV. NULL callback -> INV
(`enum8w-null-callback`). Callback returning DIENUM_STOP after the first ->
S_OK with one call (`enum8w-stop 0x0 1`).

### Device instances (`enum8w-dev-*`, `enum8a-dev-*`, `enum7-dev-*`, `enum3-dev-*`)

| | mouse | keyboard |
|---|---|---|
| guidInstance | GUID_SysMouse | GUID_SysKeyboard |
| guidProduct | GUID_SysMouse | GUID_SysKeyboard |
| dwDevType, DI8 | 0x112 = DI8DEVTYPE_MOUSE \| DI8DEVTYPEMOUSE_UNKNOWN<<8 | 0x413 = DI8DEVTYPE_KEYBOARD \| DI8DEVTYPEKEYBOARD_PCENH<<8 |
| dwDevType, legacy 0x0700 and 0x0300 | 0x102 = DIDEVTYPE_MOUSE \| DIDEVTYPEMOUSE_UNKNOWN<<8 | 0x403 = DIDEVTYPE_KEYBOARD \| DIDEVTYPEKEYBOARD_PCENH<<8 |
| tszInstanceName / tszProductName | `Mouse` / `Mouse` | `Keyboard` / `Keyboard` |
| guidFFDriver | GUID_NULL | GUID_NULL |
| wUsagePage, wUsage | 0, 0 | 0, 0 |

No DIDEVTYPE_HID bit. dwSize passed to the callback: 1100 (W) / 580 (A) for
DI8, and 1100 also through an IDirectInput7W and a DirectX 3 IDirectInputW
(`enum3-dev-0 size=1100`), i.e. the full structure even for version 0x0300.
Aliases (with INCLUDEALIASES), in this order: SysMouse, SysMouseEm
(6F1D2B80-...), SysMouseEm2 (...81), SysKeyboard, SysKeyboardEm (...82),
SysKeyboardEm2 (...83); an alias has its own guidInstance, guidProduct of the
base device, same type and names (L704-L710).

Legacy EnumDevices through IDirectInput7W (`enum7-<type>-<flags>`): type 0 ->
2, DIDEVTYPE_DEVICE 1 -> 0, MOUSE 2 -> 1, KEYBOARD 3 -> 1, JOYSTICK 4 -> 0,
DIDEVTYPE_HID 0x10000 -> 0 (accepted), 0x12 and 0xFF -> INV; flags 0 and
ATTACHEDONLY accepted, flag 0x2 -> INV. Through DX3 IDirectInputW
(`enum3-*`): the same counts (0x12, 0xFF -> INV).

### GetDeviceStatus, FindDevice

| call | hr |
|---|---|
| GetDeviceStatus(GUID_SysKeyboard), (GUID_SysMouse) | S_OK |
| GetDeviceStatus(GUID_SysKeyboardEm) | **0x1 DI_NOTATTACHED** |
| GetDeviceStatus(GUID_Joystick), random, GUID_NULL | 0x80040154 |
| GetDeviceStatus(NULL) | 0x80004003 |
| FindDevice(NULL, NULL, NULL) | 0x80004003 |
| FindDevice(GUID_DEVINTERFACE_HID, NULL name, &g) | 0x80070057 |
| FindDevice(HID, L"", &g), (HID, bogus `\\?\hid#...` path, &g) | 0x80040154, out GUID untouched |
| FindDevice(HID, L"x", NULL) | 0x80004003 |

### EnumDevicesBySemantics (L732-L740)

With a one-action DIACTIONFORMATW (DIKEYBOARD_A, genre 0x01000000): S_OK,
callback once for the keyboard (device pointer set, dwFlags 0x1
DIEDBS_MAPPEDPRI1, dwRemaining 1) then once for the mouse (flags 0, remaining
0); **keyboard first**, the reverse of EnumDevices. Same with
DIEDBSFL_ATTACHEDONLY and DIEDBSFL_AVAILABLEDEVICES. NULL format, NULL callback,
flags 0x80000000 -> 0x80070057. It is implemented, not a stub.

## 5. `device` (L741-L1192)

### CreateDevice

| GUID | IDirectInput8W | 8A | GetDeviceInfo inst / prod / type |
|---|---|---|---|
| GUID_SysKeyboard | S_OK | S_OK | SysKeyboard / SysKeyboard / 0x413 |
| GUID_SysMouse | S_OK | S_OK | SysMouse / SysMouse / 0x112 |
| GUID_SysKeyboardEm, Em2 | S_OK | S_OK | the alias GUID / SysKeyboard / 0x413 |
| GUID_SysMouseEm, Em2 | S_OK | S_OK | the alias GUID / SysMouse / 0x112 |
| GUID_Joystick, random, GUID_NULL | 0x80040154, NULL | same | |
| NULL guid / NULL out | 0x80004003 | | |
| outer != NULL | **S_OK, device returned, outer never called** (`cd8w-outer`) | | |

### GetCapabilities (dwSize -> result; words printed from offset 0)

| dwSize | keyboard | mouse |
|---|---|---|
| 0 | INV, nothing written | INV |
| 24 (DIDEVCAPS_DX3) | S_OK; flags 0x5, type 0x413, axes 0, buttons 128, POVs 0; bytes 24+ untouched | S_OK; flags 0x5, type 0x112, axes 3, buttons 5, POVs 0 |
| 44 (DIDEVCAPS) | as above + FFSamplePeriod, FFMinTimeResolution, FirmwareRevision, HardwareRevision, FFDriverVersion all 0; byte 44+ untouched | same pattern |
| 45 | INV, nothing written | INV |

dwFlags 0x5 = DIDC_ATTACHED | DIDC_EMULATED. **Keyboard dwButtons = 128, but
EnumObjects lists 127 keys** (`kbd-caps-44`, `kbd-eo-native-all 0x0 127`).
A DirectX 3 device (DirectInputCreateW 0x300) reports type 0x403, same other
values, and enumerates **128** objects (`dx3-caps-*`, `dx3-enumobjects 0x0 128`);
r3 shows the extra one is DIK 0x73 (DIK_ABNT_C1, `Non-US / ?`), see 13.2.

### GetDeviceInfo

W device: dwSize 1100 (DIDEVICEINSTANCEW) and 1080 (DX3 W) -> S_OK, nothing
written beyond dwSize (1080: no guidFFDriver/usage); 0, 1104, 580 (A size) ->
INV, nothing written. A device: 580 and 560 -> S_OK; 1100 -> INV. Values as
in 4. Legacy DX3 device: 1080 and 1100 both S_OK.

### EnumObjects counts (W; filters; before and after SetDataFormat identical)

| filter | keyboard | mouse |
|---|---|---|
| DIDFT_ALL | 127 | 8 |
| AXIS / RELAXIS / ABSAXIS | 0 / 0 / 0 | 3 / 3 / 0 |
| BUTTON / PSHBUTTON / TGLBUTTON | 127 / 127 / 0 | 5 / 5 / 0 |
| POV, NODATA, FFACTUATOR, FFEFFECTTRIGGER, OUTPUT, COLLECTION | 0 | 0 |
| ALIAS (0x08000000), VENDORDEFINED (0x04000000) | 127 | 8 (the bits do not filter) |
| 0x20, 0x40000000 | INV | INV |

A device: same totals (127, 8), dwSize 316, first `Esc` / `X-axis`.

### Mouse objects (`mouse-eo-native-obj-*`)

| # | guidType | dwOfs | dwType | dwFlags | name |
|---|---|---|---|---|---|
| 0 | GUID_XAxis | 0 | 0x001 (RELAXIS, inst 0) | 0x100 | `X-axis` |
| 1 | GUID_YAxis | 4 | 0x101 (inst 1) | 0x100 | `Y-axis` |
| 2 | GUID_ZAxis | 8 | 0x201 (inst 2) | 0x100 | `Wheel` |
| 3..7 | GUID_Button | 12..16 | 0x304..0x704 (PSHBUTTON, inst 3..7) | 0 | `Button 0`..`Button 4` |

dwFlags 0x100 = DIDOI_ASPECTPOSITION. All full-size fields 0: dwFFMaxForce,
dwFFForceResolution, wCollectionNumber, wDesignatorIndex, wUsagePage, wUsage,
dwDimension, wExponent, wReportId; dwSize echoes 576.

### Keyboard objects (`kbd-eo-native-obj-0`..`126`)

Rule: guidType GUID_Key, **dwOfs = DIK code**, dwType = DIDFT_PSHBUTTON |
DIDFT_MAKEINSTANCE(DIK) = (DIK << 8) | 0x04, dwFlags 0, every other field 0,
dwSize 576, ascending DIK order. The 127 DIK codes: 0x01-0x53 (83 keys),
0x56, 0x57, 0x58, 0x7E, 0x90, 0x99, 0x9C, 0x9D, 0xA0, 0xA1, 0xA2, 0xA4, 0xAE,
0xB0, 0xB2, 0xB5, 0xB7, 0xB8, 0xC5, 0xC7, 0xC8, 0xC9, 0xCB, 0xCD, 0xCF, 0xD0,
0xD1, 0xD2, 0xD3, 0xDB, 0xDC, 0xDD, 0xDE, 0xDF, 0xE3, 0xE5-0xED. Absent among
others: 0x00, 0x54, 0x55, 0x59-0x7D, 0x7F-0x8F (incl. DIK_F13-F15 0x64-0x66,
DIK_KANA 0x70, DIK_CONVERT 0x79, DIK_YEN 0x7D), 0x91-0x98, 0xB3 (DIK_NUMPADCOMMA),
0x8D (DIK_NUMPADEQUALS).

Names (en-US layout, GetKeyNameText style; ` ` is a space):
01 Esc, 02-0B `1`..`0`, 0C `-`, 0D `=`, 0E Backspace, 0F Tab, 10-19 Q W E R T
Y U I O P, 1A `[`, 1B `]`, 1C Enter, 1D **Ctrl**, 1E-26 A S D F G H J K L,
27 `;`, 28 `'`, 29 `` ` ``, 2A **Shift**, 2B `\`, 2C-32 Z X C V B N M, 33 `,`,
34 `.`, 35 `/`, 36 Right Shift, 37 **`*`**, 38 **Alt**, 39 Space, 3A Caps Lock,
3B-44 F1-F10, 45 Num Lock, 46 Scroll Lock, 47 Num 7, 48 Num 8, 49 Num 9,
4A **`-`**, 4B Num 4, 4C Num 5, 4D Num 6, 4E **`+`**, 4F Num 1, 50 Num 2,
51 Num 3, 52 Num 0, 53 **Num Del**, 56 `\`, 57 F11, 58 F12, **7E F15**,
90 Prev Track, 99 Next Track, 9C Num Enter, 9D Right Ctrl, A0 Mute,
A1 Calculator, A2 Play/Pause, A4 Media Stop, AE Volume -, B0 Volume +,
B2 Web/Home, B5 Num /, B7 Prnt Scrn, B8 Right Alt, C5 Pause, C7 Home, C8 Up,
C9 Page Up, CB Left, CD Right, CF End, D0 Down, D1 Page Down, D2 Insert,
D3 Delete, DB Left Windows, DC Right Windows, DD Application, DE Power,
DF Sleep, E3 Wake, E5 Search, E6 Favorites, E7 Refresh, E8 Web Stop,
E9 Forward, EA Back, EB My Computer, EC Mail, ED Media.
(0x7E is DIK_ABNT_C2 in `<dinput.h>` but is named "F15" here.)

### Before vs after SetDataFormat, and custom formats

EnumObjects output is byte-identical before SetDataFormat, after the standard
format, and **after a custom format**: `fmt-kbd-custom-obj-*` (A at 0, B at 1)
and `fmt-mouse-custom-obj-*` (buttons at 0 and 1, Y axis at 4) still list all
127 / 8 objects with their native dwOfs (A at 30, X at 0). With c_dfDIMouse
(4 buttons), `Button 4` is still listed at dwOfs 16. DIDEVICEOBJECTINSTANCE
dwOfs is the offset in the device's native format (as Microsoft documents),
not the application format; objects outside the format are still
enumerated. r3 (13.1) shows that DIPH_BYOFFSET lookups and GetDeviceData
records use the application format's offsets instead.

### GetObjectInfo (`*-oi-*`)

| case | result |
|---|---|
| DIPH_BYOFFSET before any SetDataFormat (DIK_A / DIMOFS_X) | 0x80070002 NF |
| BYOFFSET after the standard format, dwSize 576 | S_OK, full record as in EnumObjects |
| dwSize 552 (DX3 W) | S_OK, fields up to tszName |
| dwSize 0, dwSize 580 | INV, nothing written |
| DIPH_BYID (id from EnumObjects) | S_OK |
| DIPH_BYUSAGE (kbd 7/4, mouse 1/0x30) | 0x80004001 UNS |
| DIPH_DEVICE, dwHow 7 | INV |
| absent offset 0x400, absent id (BUTTON inst 0xFE00) | NF |

### Other methods (keyboard and mouse identical; format set, not acquired)

| method | hr |
|---|---|
| Poll | 0x8007000C NOTACQUIRED (acquired: 0x1, see 9 `data-acquire`) |
| SendDeviceData(1 record) | 0x8007000C, count left 1 (acquired: 0x80004001, count set to 0; 13.6) |
| GetForceFeedbackState | 0x80004001, **out DWORD set to 0** |
| SendForceFeedbackCommand(DISFFC_RESET) | 0x80004001 |
| CreateEffect(GUID_ConstantForce) | 0x80004001, out NULL |
| EnumEffects(DIEFT_ALL) | S_OK, 0 callbacks |
| GetEffectInfo(GUID_ConstantForce) | 0x80040154 |
| EnumCreatedEffectObjects | S_OK, 0 |
| Escape | 0x80004001 (also acquired, 13.6) |
| BuildActionMap(NULL,...), SetActionMap(NULL,...) | 0x80070057 |
| GetImageInfo(NULL) | 0x80004003 |

### Reads before format / before acquire

No format: GetDeviceState(16 bytes) -> 0x8007000C; GetDeviceData -> 0x80040207
NOTBUFFERED, count untouched (`kbd-noformat-*`). With format, not acquired,
BUFFERSIZE 0: same two codes (`kbd-format-*`). With BUFFERSIZE 8, not
acquired: GetDeviceData -> 0x8007000C (`da-*-read-unacquired`). So
**NOTBUFFERED is checked before NOTACQUIRED**.

## 6. `format` (L1194-L1409)

Standard formats:

| device | c_dfDIKeyboard | c_dfDIMouse | c_dfDIMouse2 | c_dfDIJoystick | c_dfDIJoystick2 | GetdfDIJoystick() |
|---|---|---|---|---|---|---|
| keyboard | S_OK | INV | INV | S_OK | S_OK | S_OK |
| mouse | S_OK | S_OK | S_OK | S_OK | S_OK | S_OK |

The mouse formats fail on the keyboard because their X and Y axes are not
DIDFT_OPTIONAL; every object of the other formats is optional (or a mouse
button the mouse has). Validation (each line changes one field of the standard
format):

| change | kbd | mouse |
|---|---|---|
| lpdf NULL | E_POINTER | E_POINTER |
| dwSize 0, 36 (+4), 24 (32-bit size) | INV | INV |
| dwObjSize 16 (32-bit size), 28 (+4) | INV | INV |
| dwDataSize not a multiple of 4 (+2) | INV | INV |
| dwNumObjs 0 | S_OK | S_OK |
| rgodf NULL (dwNumObjs > 0) | E_POINTER | E_POINTER |
| dwFlags DIDF_ABSAXIS\|DIDF_RELAXIS, or 4 | INV | INV |
| dwFlags 0 | S_OK | S_OK |
| custom (dwDataSize 8): 1-byte button at ofs 8 | INV | INV |
| button at ofs 7 (last byte) | S_OK | S_OK |
| two objects at the same offset | **S_OK** | S_OK |
| axis at ofs 1 (kbd: optional, no axis exists; mouse: required X) | S_OK | INV |
| axis at ofs 4 | S_OK | S_OK |
| required object of a kind the device lacks (kbd: X axis; mouse: POV) | INV | INV |
| same, DIDFT_OPTIONAL | S_OK | S_OK |
| required button instance 0x3F0 that does not exist | INV | INV |
| SetDataFormat while acquired | 0x800700AA ACQ | ACQ |

Acquire with no SetCooperativeLevel ever called (default level) -> S_OK.
GetDeviceState size must equal dwDataSize exactly: std keyboard 256 -> S_OK
(256 zero bytes, byte 256+ untouched); 252 and 260 -> INV with the buffer
untouched; std mouse 16 -> S_OK, 12 / 20 / 20 (DIMOUSESTATE2 size) -> INV
untouched; custom 8-byte format: 8 -> S_OK (8 zero bytes), 4 and 12 -> INV.
Exactly dwDataSize bytes are written.

## 7. `coop` (L1411-L1745)

SetCooperativeLevel results (keyboard and mouse; windows: null, `top` = A,
`child` of A, `thread` = top-level window of another thread of the process,
`destroyed`, `desktop` = GetDesktopWindow()):

| flags | null | top | child | thread | destroyed | desktop |
|---|---|---|---|---|---|---|
| any combination that is not exactly one of FG/BG plus one of EX/NE, optionally + NOWIN (tested: 0, FG, BG, EX, NE, NOWIN, FG+BG, EX+NE, FG+NOWIN, BG+NOWIN, EX+NOWIN, NE+NOWIN, FG+BG+EX+NE, FG+NE+0x20) | INV | INV | INV | INV | INV | INV |
| FG+EX, FG+NE (+NOWIN) | E_HANDLE | S_OK | E_HANDLE | S_OK | E_HANDLE | S_OK |
| BG+NE | S_OK | S_OK | E_HANDLE | S_OK | E_HANDLE | S_OK |
| BG+EX (+NOWIN) | E_HANDLE | UNS | E_HANDLE | UNS | E_HANDLE | UNS |
| BG+NE+NOWIN, keyboard | **UNS** | UNS | E_HANDLE | UNS | E_HANDLE | UNS |
| BG+NE+NOWIN, mouse | S_OK | S_OK | E_HANDLE | S_OK | E_HANDLE | S_OK |

Order: (1) flag shape -> INV; (2) window: a non-null hwnd must be a live
top-level window (child, destroyed -> 0x80070006 E_HANDLE); a null hwnd is
allowed only with BG+NE, FG or EX with null -> E_HANDLE; (3) BG+EX -> UNS, and
on the keyboard BG+NOWINKEY -> UNS. The desktop window and another thread's
window are accepted. While acquired: SetCooperativeLevel -> ACQ
(`coop-*-set-while-acquired`).

Acquire (`coop-*-acq-<flags>-{fg,notfg}`), keyboard and mouse identical except
the BG+NE+NOWIN row:

| level | A foreground | B (same process) foreground |
|---|---|---|
| FG+NE, FG+EX, FG+NE+NOWIN, FG+EX+NOWIN | S_OK | 0x80070005 DIERR_OTHERAPPHASPRIO |
| BG+NE (mouse also BG+NE+NOWIN) | S_OK | S_OK |
| BG+EX, BG+EX+NOWIN (kbd also BG+NE+NOWIN) | set fails UNS | |

Two exclusive devices of the same kind in one process, both FG+EX on A:
**both Acquire -> S_OK**, a third NE device -> S_OK, re-Acquire of the second
-> 0x1 (already acquired) (`coop-*-two-ex-*`; also `dx-mouse2-acquire`,
`dx-kbd2-acquire` while the first is acquired). After a failed BG+EX set the
previous level (FG+EX) stays in force (`*-ex-bg-acquire 0x0`). Exclusivity
against another process was not probed.

## 8. `props` (r3:L1746-L3122, names `pr-<kbd|mouse>-<prop>-<dev|ofs|id>-<pre|fmt|acq>`, `...-set`, `...-after`)

Rebuilt from r3's names. It agrees value for value with the r2
reconstruction from line order (r2 L1747-L3100); the only difference is
`pr-*-appdata-id-fmt` (r3 0x1234, r2 0xFFFFFFFFFFFFFFFF), because r3 reads by
id after the by-offset set: **an object's APPDATA is one value whether
addressed by offset or by id**. Nothing in the r2 table was inferred wrongly.

Legend: OK = S_OK, S1 = 0x1, UNS, NF, INV, RO, ACQ, NI as in 0. "pre" =
before SetDataFormat, "fmt" = after c_dfDIKeyboard / c_dfDIMouse, "acq" =
same, acquired. Object = DIPH_BYOFFSET (DIK_A / DIMOFS_X) and DIPH_BYID (the
id EnumObjects gave), which agree after format. **Before format every
BYOFFSET get is NF** (`pr-*-*-ofs-pre 0x80070002`); BYID already works.

| property | get DEVICE | get object (K = kbd A, M = mouse X) | set DEVICE fmt / acq | set object fmt / acq |
|---|---|---|---|---|
| 1 BUFFERSIZE | 0 (default); reads back what was set | UNS | OK / ACQ | UNS / ACQ |
| 2 AXISMODE | **0 pre, 1 after a DIDF_RELAXIS format** | UNS | set REL: K **S1**, M OK / ACQ | UNS / ACQ |
| 3 GRANULARITY | UNS | K UNS; M **1** (pre via id) | RO / RO | RO / RO |
| 4 RANGE | UNS | K UNS; M **-2147483648, 2147483647** | UNS / ACQ | UNS / ACQ |
| 5 DEADZONE | UNS | UNS | **OK** (get stays UNS) / ACQ | UNS / ACQ |
| 6 SATURATION | UNS | UNS | OK (get stays UNS) / ACQ | UNS / ACQ |
| 7 FFGAIN | **10000** | UNS | OK / **OK** (10000) | UNS / UNS |
| 8 FFLOAD | UNS | UNS | RO / RO | RO / RO |
| 9 AUTOCENTER | UNS | UNS | UNS / ACQ | UNS / ACQ |
| 10 CALIBRATIONMODE | UNS | UNS | OK (get stays UNS) / ACQ | UNS / ACQ |
| 11 CALIBRATION | UNS | UNS | UNS / ACQ | UNS / ACQ |
| 12 GUIDANDPATH | UNS | UNS | RO / RO | RO / RO |
| 13 INSTANCENAME | **UNS** | UNS | UNS / UNS | UNS / UNS |
| 14 PRODUCTNAME | **UNS** | UNS | UNS / UNS | UNS / UNS |
| 15 JOYSTICKID | UNS | UNS | UNS / ACQ | UNS / ACQ |
| 16 GETPORTDISPLAYNAME | UNS | UNS | RO / RO | RO / RO |
| 17 (undefined) | UNS | UNS | UNS / UNS | UNS / UNS |
| 18 PHYSICALRANGE, 19 LOGICALRANGE | UNS | UNS | UNS / ACQ | UNS / ACQ |
| 20 KEYNAME | INV | K **`A`** (pre via id); M UNS | INV / INV | UNS / ACQ |
| 21 CPOINTS | UNS | UNS | UNS / ACQ | UNS / ACQ |
| 22 APPDATA | UNS | pre via id **NI**; after format **0xFFFFFFFFFFFFFFFF**; reads back a set value | UNS / ACQ | **OK** (0x1234 read back) / ACQ |
| 23 SCANCODE | INV | K **0x1e**; M UNS | INV / INV | UNS / ACQ |
| 24 VIDPID | UNS | UNS | RO / RO | RO / RO |
| 25 USERNAME | **S1, empty string** | UNS | RO / RO | RO / RO |
| 26 TYPENAME | UNS | UNS | RO / RO | RO / RO |
| 27-31 | UNS | UNS | UNS / UNS | UNS / UNS |

Derived order for SetProperty: header and dwHow validity (incl. DEVICE on an
object-only property -> INV) > read-only (RO) > "never settable here" (UNS for
INSTANCENAME, PRODUCTNAME, 17, 27-31, and FFGAIN on an object) > acquired
(ACQ) > per-property support (UNS / OK / S1). FFGAIN on the device is settable
while acquired. BYOFFSET resolution (NF) comes before the device-only check
(pre-format BUFFERSIZE by offset -> NF, after format -> UNS).

Header validation (DIPROP_BUFFERSIZE, get and set, both devices, all INV):
dwHeaderSize 0; dwHeaderSize 20; dwSize 16 (header only); dwSize 24
(DIPROPDWORD + 4); DIPH_DEVICE with dwObj 1; dwHow 7; **NULL header -> INV**
(not E_POINTER). Property ids: a real GUID pointer, 0 and 0x20 -> UNS
(L2401-L2417, L3078-L3094). Which header check wins is not shown (one fault
per call).

BUFFERSIZE values 0, 1, 4, 1000, 0xFFFFFFFF: set S_OK, read back exactly
(`pr-*-buffersize-0x*`). Set while acquired -> ACQ.

Mouse, r3 additions (c_dfDIMouse set, unacquired; r3:L3100-L3122):

| line | result |
|---|---|
| `pr-mouse-z-granularity-ofs` (DIMOFS_Z) | S_OK **120** |
| `pr-mouse-z-range-ofs` | S_OK -2147483648, 2147483647 |
| `pr-mouse-b0-granularity-ofs`, `-b0-range-ofs` (DIMOFS_BUTTON0) | UNS |
| `pr-mouse-abs-set` (AXISMODE ABS) / `-abs-axismode-dev` | S_OK / 0 |
| `pr-mouse-abs-x-granularity-ofs`, `-abs-z-granularity-ofs` | 1, 120 (unchanged by ABS) |
| `pr-mouse-abs-x-range-ofs`, `-abs-z-range-ofs` | LONG_MIN..LONG_MAX (unchanged) |
| `pr-mouse-abs-eo-*` in ABS mode | same 8 objects, X/Y/Z still dwType 0x001/0x101/0x201 (RELAXIS); filter ABSAXIS 0, RELAXIS 3 |

So ABS mode changes only the data (section 9), not the objects' types or
properties.

## 9. Injected-data families (r2 L3101-L3362; r3 identical, see header)

All on window A (foreground), keyboard c_dfDIKeyboard, mouse c_dfDIMouse,
FG+NE unless stated. Every record has dwTimeStamp inside the GetTickCount
interval around the injection (`ts=in`) and uAppData 0xFFFFFFFFFFFFFFFF
(the APPDATA default). `keys-down-at-end 0` after every family.

### data-keyboard (BUFFERSIZE 8)
- GetDeviceState: byte[DIK_A] 0x80 while held, 0x00 after release.
- A tap -> 2 records: dwOfs 0x1e, dwData 0x80 then 0x00, sequence +1.
- DIGDD_PEEK returns the same records and keeps them (`dk-peek-kept yes`); the
  next read removes them; a third read -> S_OK, 0.
- rgdod NULL, *pdwInOut INFINITE: with PEEK -> S_OK, count 2, nothing removed;
  without -> S_OK, count 2, buffer emptied. NULL buffer with count 1 on an empty
  buffer -> S_OK, 0.
- cbObjectData 16 (DX3), 20 (32-bit), 32, 0 -> INV, count untouched; only 24
  (sizeof DIDEVICEOBJECTDATA, x64) is accepted.
- Asking for 1 record of 2 -> S_OK, 1 record (the oldest), the other stays.
- A key held 700 ms -> exactly 2 records. SendInput does not auto-repeat (11
  WM_KEYDOWN for 11 presses, `dk-wm-keydown 11`), so DirectInput's repeat
  behaviour is **not shown**.
- Right Ctrl (VK + scan 0x1D + EXTENDEDKEY) -> dwOfs 0x9D; scan-only + EXTENDED
  -> 0x9D; **VK-only (wScan 0) -> no record** (but WM_KEYDOWN arrives); same
  for C VK-only (`dk-c-vk 0x0 0`). Left Shift -> 0x2A; B scan-only -> 0x30.
  DirectInput keys on the scan code.
- Sequence numbers: consecutive per event; flushed events and the VK-only
  presses still consume numbers (`dk-cb24-0 seq=+3` after a flushed B tap;
  `dk-lshift-0 seq=+3` after the undelivered VK-only Right Ctrl tap).

### data-overflow (BUFFERSIZE 4)
Round 1: taps A, B, C = 6 events (A down, A up, B down, B up, C down, C up)
without a read. Read (cap 16) -> **0x1 DI_BUFFEROVERFLOW with 3 records: B up,
C down, C up** (the newest 3; the oldest 3 dropped); next read S_OK, 0
(`do-read`, `do-next`). Round 2, same 6 events: PEEK -> 0x1 and the same newest
3 (B up seq +4 after the previous C up, so dropped events consumed numbers);
the following real read -> **S_OK** with the same 3 records, i.e. **the PEEK
reported and cleared the overflow flag**. A NULL-buffer INFINITE flush after
another overflow -> 0x1 with count 3; again -> S_OK 0. So a buffer of
BUFFERSIZE 4 held 3 records (capacity BUFFERSIZE - 1, oldest dropped); r3's
`do-cap-*` confirms BUFFERSIZE - 1 for 1, 2, 3 and 8 (13.3). BUFFERSIZE 0 set while unacquired -> S_OK; then GetDeviceData while
acquired -> 0x80040207, count untouched.

### data-mouse (BUFFERSIZE 16)
- Relative move (4,3): GetDeviceState lX 4, lY 3; a second GetDeviceState ->
  0,0 (state deltas reset by each read). Records: X data 4 and Y data 3 with
  the **same sequence number**. SetCursorPos produces no data.
- Two moves (2,0), (3,0) unread: state lX 5 (accumulated); two X records 2 and
  3, sequence +1 each.
- AXISMODE ABS (unacquired) -> S_OK, reads back 0. In ABS mode lX/lY are a
  **running accumulator with an arbitrary base** (-1017120487, -629014522), not
  the cursor position (`dm-abs-before-vs-cursor other`); a (4,3) move adds
  exactly 4, 3 to state and record values (`dm-abs-delta 4 3`,
  `dm-abs-events-minus-before X:4 Y:3`); X and Y records share one sequence.
  The base is not reproducible across runs (see r1 note in 10).
- Wheel WHEEL_DELTA -> lZ 120, one Z record data 120 (dwOfs 8).
- Left button: rgbButtons[0] 0x80 / 0x00, records dwOfs 12 (B0) 0x80 / 0x00;
  right button: rgbButtons[1], dwOfs 13 (B1).
- **An absolute injected move (MOUSEEVENTF_ABSOLUTE|VIRTUALDESK) produces no
  DirectInput data**: state 0,0 and no record (`dm-absinj-*`).
- One sequence counter shared by the keyboard and mouse devices: key A down,
  move, key A up, move -> `dm-interleave k+0 m+1 k+2 m+3`.

### data-notify (keyboard, BUFFERSIZE 8)
- SetEventNotification(ev) -> S_OK. **Setting the same handle again ->
  0x80070005 DIERR_HANDLEEXISTS**: once a non-NULL handle is installed, any
  non-NULL handle is refused, the same one included; NULL must clear it first.
  The later `dn-set-manual` (ev2 while ev still installed, unacquired) also gets
  0x80070005, which is why `dn-wait-manual` times out (258): ev2 was never
  installed.
- Neither SetEventNotification nor Acquire signals the event (258).
- Key down signals the auto-reset event once (0, then 258 on a second wait);
  key up signals again.
- While acquired: SetEventNotification(ev2) and (NULL) -> 0x800700AA ACQ
  (acquired checked before handle-exists).
- Unacquire does not signal (258).
- SetEventNotification(NULL) -> S_OK, again -> S_OK. Handle 0x1234 ->
  0x80070006 E_HANDLE. With notification cleared, input signals nothing.

### data-focus (kf = FG+NE, kb = BG+NE, both on A, BUFFERSIZE 8)
- With A foreground both receive a tap; kb read 2 records.
- After B (same process) comes to the foreground: kf GetDeviceData and
  GetDeviceState -> **0x8007001E DIERR_INPUTLOST** (count and state byte
  untouched), again on a second read; Acquire -> 0x80070005. kb keeps receiving
  (C tap -> 2 records while B is foreground).
- Back to A, before re-acquiring: kf read -> **0x8007000C NOTACQUIRED** (not
  INPUTLOST any more). r3's `data-lost` (13.5) settles why: the focus coming
  back does not end INPUTLOST; the failed Acquire (0x80070005) did.
  Reacquire -> S_OK (not 0x1).
- **The buffer survives the loss and the re-Acquire**: after reacquiring, kf
  returns the A tap made before the loss and never read
  (`df-fg-read-reacquired`), and later a B tap made just before a loss
  (`df-fg-read-after-loss`, seq +3 because the C events delivered only to kb
  consumed two numbers). Events during the loss are not added to kf.
- Background delivery with another process in the foreground: **not probed**.

### data-exclusive (FG+EX on A)
- Mouse acquired: cursor hidden (GetCursorInfo flags 0x1 -> 0x0), **no
  ClipCursor** (clip `none`), cursor moved to client (172,109) of A = the
  centre of A's **window** rectangle (A at 60,60 size 360x280 -> screen
  240,200), confirmed by r3 against GetWindowRect
  (`dx-mouse-acquired-cursor-rel window-centre not-before`); on Unacquire the
  cursor returns to where it was before the Acquire (13.4). No WM_MOUSEMOVE / WM_LBUTTONDOWN / WM_LBUTTONUP reach
  A (`dx-mouse-msgs-acquired move=0 ldown=0 lup=0`), data still arrives
  (X 3, Y 2 same sequence, B0 down/up). A second FG+EX mouse device in the
  process acquires S_OK, then as FG+NE S_OK. Unacquire restores the cursor
  (0x1) and the messages.
- Keyboard acquired FG+EX: **no WM_KEYDOWN / WM_KEYUP / WM_CHAR reach A**
  (`dx-kbd-msgs-acquired keydown=0 keyup=0 char=0`) while the records arrive;
  second FG+EX keyboard S_OK; after Unacquire messages return. FG+NE+NOWINKEY
  -> set S_OK, acquire S_OK, messages delivered. The Windows key was never
  pressed, so NOWINKEY's effect is **not shown**.

### data-acquire (both devices, A foreground)
Acquire before SetDataFormat -> 0x80070057. Unacquire when not acquired ->
0x1 (twice). Acquire -> S_OK, again -> 0x1. Poll while acquired -> **0x1**
(DI_NOEFFECT; not a polled device). GetDeviceData acquired -> S_OK 0.
SetDataFormat, SetCooperativeLevel, SetProperty(BUFFERSIZE) while acquired ->
0x800700AA. After Unacquire: GetDeviceData -> 0x8007000C (count untouched),
GetDeviceState -> 0x8007000C, Poll -> 0x8007000C.

## 10. `joystick`, `lifetime`, `configure`

- **joystick**: no game controller on the runner. EnumDevices(GAMECTRL,
  ATTACHEDONLY) and (GAMECTRL, 0) -> S_OK 0; CreateDevice(GUID_Joystick) ->
  0x80040154 NULL. The keyboard and the mouse accept c_dfDIJoystick (80 bytes),
  c_dfDIJoystick2 (272) and Windows' own GetdfDIJoystick format; acquire S_OK;
  GetDeviceState writes exactly 80 / 272 bytes. Keyboard: 16 nonzero bytes =
  the four POV DWORDs, i.e. **an unmapped POV reads 0xFFFFFFFF** (the rest 0).
  Mouse: 24 nonzero (r3 also 24; r1: 23). Inferred, not printed: the POVs plus lX/lY,
  since the joystick formats are DIDF_ABSAXIS and X/Y then carry the absolute
  accumulator of 9 (data-mouse), whose bytes differ between runs (one zero
  byte in r1). Exact field values not printed.
- **lifetime**: a device does not AddRef its IDirectInput8 (AddRef with a
  device alive -> 2, releases -> 1, 0). A device whose IDirectInput8 is fully
  released still works: SetDataFormat, SetCooperativeLevel(NULL, BG+NE),
  Acquire, GetDeviceState, Unacquire all S_OK; its own refcount 2, 1, 0.
  Device refcount: AddRef 2, 3; QI(IUnknown) (same pointer as the device) -> 4;
  AddRef 5; releases 4, 3, 2, 1, 0 (`lt-dev-refs 2 3 5 3 2 1`). A device
  created on one thread is used and released on another with S_OK throughout.
  Releasing devices then the IDirectInput8 -> 0, 0, 0.
- **configure**: ConfigureDevices(NULL, NULL, 0, NULL) -> 0x80004003
  E_POINTER, returns at once (`configure-null-ended yes`).

## 11. Surprises / things that differ from Microsoft's documentation

1. DirectInput8Create with a non-NULL outer unknown returns **S_OK and a NULL
   interface** (`create8-outer-*`); CreateDevice with an outer returns S_OK and
   a normal device (`cd8w-outer`); only the class factory refuses aggregation
   (CLASS_E_NOAGGREGATION).
2. After those aggregation calls, dinput8's DllCanUnloadNow stays S_FALSE for
   the rest of the process with every object released (likely a leak in 1;
   same in r3).
3. Version errors: DI8 versions below 0x800 give DIERR_BETADIRECTINPUTVERSION,
   above give DIERR_OLDDIRECTINPUTVERSION, 0 gives DIERR_NOTINITIALIZED; IID
   is checked before hinst, hinst before version. DirectInputCreateEx leaves
   `*ppv` untouched on E_NOINTERFACE; DirectInput8Create nulls it.
4. Uninitialized IDirectInput8::FindDevice -> DIERR_DEVICENOTREG (not
   NOTINITIALIZED); uninitialized device Acquire -> E_INVALIDARG.
5. GetDeviceStatus(GUID_SysKeyboardEm) -> DI_NOTATTACHED although CreateDevice
   on the alias succeeds.
6. EnumDevicesBySemantics is implemented (S_OK, keyboard first with
   DIEDBS_MAPPEDPRI1, then the mouse).
7. Mouse subtype is DI8DEVTYPEMOUSE_UNKNOWN (0x112 / legacy 0x102), not
   TRADITIONAL. Usage page/usage are 0. Legacy enumeration (0x0300) still
   passes the 1100-byte DIDEVICEINSTANCEW.
8. Keyboard GetCapabilities dwButtons is 128 while EnumObjects lists 127 keys:
   DirectInput 8 leaves out DIK 0x73 (DIK_ABNT_C1, "Non-US / ?"), which the
   DirectX 3 and 7 keyboards list (128). Scan code 0x7E is named "F15".
9. Two offset spaces (documented, but easy to get wrong): EnumObjects and
   GetObjectInfo report dwOfs in the device's **native** format whatever the
   data format, and list objects that are not in the format; DIPH_BYOFFSET
   (GetObjectInfo and properties) and GetDeviceData records use the
   **application format's** offsets. A native offset that equals another
   object's format offset finds that other object (13.1). DIDFT_ALIAS and
   DIDFT_VENDORDEFINED do not filter. BYOFFSET fails (NF) before
   SetDataFormat; BYUSAGE is E_NOTIMPL on these non-HID devices.
10. The keyboard accepts c_dfDIJoystick/Joystick2; overlapping objects in a
    custom format are accepted; NULL rgodf is E_POINTER.
11. SetCooperativeLevel: BACKGROUND+EXCLUSIVE is E_NOTIMPL (DIERR_UNSUPPORTED)
    on keyboard and mouse; keyboard BACKGROUND+NOWINKEY is E_NOTIMPL; a child or
    destroyed window is E_HANDLE; the desktop window is accepted; NULL hwnd is
    allowed for BG+NE only.
12. Two FG+EX devices of the same kind in one process both acquire S_OK.
13. An exclusive keyboard suppresses WM_KEYDOWN/WM_KEYUP/WM_CHAR to the window.
    An exclusive mouse hides the cursor, puts it at the centre of the
    window rectangle, suppresses mouse messages, does not clip, and on
    Unacquire puts the cursor back exactly where it was before the Acquire.
14. Properties on the system devices: INSTANCENAME and PRODUCTNAME are
    E_NOTIMPL (get and set); USERNAME gets S_FALSE with an empty string;
    DEADZONE/SATURATION/CALIBRATIONMODE set on the device return S_OK but get
    E_NOTIMPL; AXISMODE set on the keyboard returns DI_PROPNOEFFECT; mouse X/Y
    and Z RANGE are LONG_MIN..LONG_MAX, GRANULARITY 1 (X/Y) and 120 (Z), in
    REL and ABS mode alike; buttons have neither; APPDATA defaults to
    0xFFFFFFFFFFFFFFFF; a NULL DIPROPHEADER is E_INVALIDARG; any DWORD
    BUFFERSIZE (even 0xFFFFFFFF) is accepted. ABS mode leaves the axes typed
    DIDFT_RELAXIS in EnumObjects.
15. GetForceFeedbackState fails E_NOTIMPL yet writes 0 to its out DWORD;
    GetEffectInfo answers DIERR_DEVICENOTREG; EnumEffects succeeds with 0.
    SendDeviceData on an acquired keyboard/mouse is E_NOTIMPL and sets
    `*pdwInOut` to 0 (unacquired: NOTACQUIRED, count kept).
16. Record sizes: a DI8 device accepts only the 24-byte DIDEVICEOBJECTDATA (16
    and 20 -> E_INVALIDARG). A DirectX 3 or 7 device accepts only the 16-byte
    record, and for 20 or 24 returns **S_OK without writing anything or
    changing `*pdwInOut`** (13.7).
17. BUFFERSIZE N holds **N - 1** records (N = 1 holds none; confirmed for 1, 2,
    3, 4, 8); on overflow the oldest are dropped and DI_BUFFEROVERFLOW is
    returned once; a PEEK reports and clears it.
18. Sequence numbers come from one counter shared by all devices; one mouse
    event's X and Y records share one number; dropped, flushed and undelivered
    events (VK-only keys, keys absent from the format) consume numbers.
19. VK-only injected keys (wScan 0) give no DirectInput record; absolute
    injected mouse moves give no DirectInput data; absolute axis mode is an
    accumulator with an arbitrary base (different in every run), not screen
    coordinates.
20. SetEventNotification refuses even the same handle while one is set
    (DIERR_HANDLEEXISTS); neither Acquire nor Unacquire signals the event.
21. DIERR_INPUTLOST lasts until the next Acquire: it survives repeated reads
    and the window regaining the foreground; a failed Acquire turns it into
    DIERR_NOTACQUIRED; a successful one resumes with the buffer intact
    (records from before the loss are still there). Destroying the cooperative
    window gives the same INPUTLOST.
22. The registry subkey is spelled `InProcServer32`; DirectInputDevice8's class
    name is "Microsoft DirectInput8".
23. Poll on keyboard/mouse: DI_NOEFFECT when acquired, NOTACQUIRED otherwise.
    Unacquire on a lost device returns 0x1.
24. GetDeviceData with `*pdwInOut` 0 (with or without DIGDD_PEEK) returns S_OK
    and 0 and leaves the records.

## 12. Not observed (no device on the runner, or not probed)

- Any game controller or joystick: XInput pads in DirectInput (IG_ paths,
  VID/PID, the HID layout), DIPROP_GUIDANDPATH/VIDPID/PRODUCTNAME/RANGE/
  DEADZONE on a joystick, Poll on a polled device, joystick data, force
  feedback on a capable device, real GetdfDIJoystick data from a device.
- DIPH_BYID (GetObjectInfo or properties) for an object absent from the
  data format; GetObjectInfo BYID before SetDataFormat.
- Whether a non-PEEK GetDeviceData with a wrong record size (20/24) on a
  legacy device consumes records; legacy-version mouse devices; DirectInput
  7 formats with axes (only c_dfDIKeyboard on legacy devices).
- Why the hidden exclusive-mouse cursor moved (2,2) for an injected (3,2)
  move (pointer ballistics is a guess; DirectInput's own data was 3,2).
- Background delivery and acquisition while another process owns the
  foreground; exclusivity against another process; DISCL_NOWINKEY's effect on
  the Windows key; Alt/F10/Esc handling under exclusive mode.
- Keyboard auto-repeat (SendInput does not repeat).
- Losing a device in other ways than focus and window destruction (e.g. a
  device unplugged, the desktop switch).
- Escape/effects with a real effect structure; SendDeviceData with other
  flags.
- DirectInputCreate versions other than 0x300/0x500/0x700/0x800; DI8 versions
  between 1 and 0x2FF; IDirectInputDevice8::Initialize with other versions;
  what a device re-initialized to another GUID becomes.
- DllRegisterServer/DllUnregisterServer, RunControlPanel (never called),
  ConfigureDevices with real arguments, BuildActionMap/SetActionMap/
  GetImageInfo with real arguments.
- dinput8 DllCanUnloadNow counting without the aggregation leak.
- 32-bit (WOW64) behaviour: the probe is x64 only.
- Non-en-US key names.

## 13. Run r3 (new lines only; r3 stdout line numbers)

### 13.1 Moved formats: `moved` (r3:L3123-L3196) and `data-moved` (r3:L3472-L3504)

Formats (source `set_moved`): keyboard DIK_A at 4, DIK_B at 9, dwDataSize
12, DIDF_RELAXIS; mouse first button (any instance) at 0, X at 8, Y at 12,
dwDataSize 16, DIDF_RELAXIS. SetDataFormat S_OK for both.

Where each API finds and reports an object:

| API | addressed by | reports | evidence |
|---|---|---|---|
| EnumObjects | - | all 127 / 8 objects, **dwOfs native** (A 30, B 48; X 0, Y 4, Button 0 12); objects absent from the format still listed with native dwOfs, none 0xFFFFFFFF | `mv-kbd-eo-a ... ofs=30`, `mv-kbd-eo-all 0x0 127 others=125 others-ffffffff=0 first-other-ofs=1`, `mv-mouse-eo-all 0x0 8 others=5 ... first-other-ofs=8` |
| GetObjectInfo DIPH_BYOFFSET | **format offset** | the object's record with **native** dwOfs | `mv-kbd-a-oi-fmtofs 0x0 ... ofs=30`; `mv-mouse-x-oi-fmtofs 0x0 GUID_XAxis ofs=0` |
| GetObjectInfo BYOFFSET by native offset | treated as a format offset | NF if no format object there, **else the object the format puts there** | `mv-kbd-a-oi-natofs 0x80070002`; `mv-mouse-b0-oi-natofs` (12) -> Y-axis; `mv-mouse-x-oi-natofs` (0) -> Button 0; `mv-mouse-y-oi-natofs` (4) -> NF |
| GetProperty/SetProperty BYOFFSET | format offset, same lookup | kbd KEYNAME `A`/`B`, SCANCODE 0x1e/0x30, APPDATA by 4/9; by 30/48 NF. Mouse by 12 -> Y's GRANULARITY 1 and RANGE; by 0 -> Button 0 -> UNS; by 4 -> NF | `mv-kbd-*-fmtofs`, `-natofs`; `mv-mouse-b0-granularity-natofs 0x0 1`, `mv-mouse-x-granularity-natofs 0x80004001` |
| APPDATA set by offset | format offset | per object: Button 0 set 0xA1 via 0; via 12 sets **Y's** to 0xB2; Button 0 keeps 0xA1 | `mv-mouse-b0-appdata-after-natset-fmtofs 0x0 0xa1`, `-natset-natofs 0x0 0xb2`; kbd set via 30 -> NF, A keeps 0xa1 |
| object absent from the format, by its native offset | | NF (kbd DIK_C 0x2E; mouse button 1 at 13) | `mv-kbd-absent-oi-natofs`, `mv-mouse-absent-oi-natofs 0x80070002` |
| GetDeviceState | | exactly dwDataSize: kbd 12 S_OK, 256 INV untouched; mouse 16 S_OK | `mv-kbd-state-12`, `mv-kbd-state-native-size-256 0x80070057` |
| GetDeviceState data | | kbd A held -> byte 4 = 0x80; B held -> byte 9 = 0x80; mouse move (4,3) -> LONG 4 at 8, LONG 3 at 12; left button -> byte 0 = 0x80 | `dmv-kbd-state-a-held-12 ...00000000 80...`, `dmv-kbd-state-b-held-12`, `dmv-mouse-state-move-16`, `dmv-mouse-state-left-held-16` |
| GetDeviceData records | | **dwOfs = format offset**: kbd 0x4 (A), 0x9 (B); mouse 0x8 (X 4) and 0xc (Y 3) with one sequence number, 0x0 (left 0x80 / 0) | `dmv-kbd-a-events-0 ofs=0x4`, `dmv-mouse-move-events-*`, `dmv-mouse-left-events-*` |
| input for an object absent from the format | | **no record and no state change** (kbd C; mouse right button and wheel); the event still consumes a sequence number (next A down `seq=+3`) | `dmv-kbd-c-events 0x0 0`, `dmv-kbd-state-c-held-12` all 0, `dmv-kbd-a-after-c-events-0 seq=+3`, `dmv-mouse-absent-events 0x0 0` |

So the rule an implementation needs: keep two offsets per object, the native
one (EnumObjects/GetObjectInfo `dwOfs`) and the format one (BYOFFSET lookup,
state placement, record `dwOfs`); BYOFFSET resolves through the format only.

### 13.2 `legacy-objects` (r3:L3197-L3208)

DI8 keyboard: 127 objects (`lo8-count 127`). DirectX 3 keyboard
(DirectInputCreateW 0x300) and DirectX 7 keyboard (DirectInputCreateEx
IDirectInput7W, CreateDeviceEx IDirectInputDevice7W): **128 objects each**:
all 127 of DI8 (`lo3-missing end`, `lo7-missing end`) in the same order
(`lo*-order same`) plus one extra at index 86, between DIK 0x58 and 0x7E:
`GUID_Key ofs=115 type=0x7304 flags=0x0 name=Non-US / ?` = DIK 0x73
(DIK_ABNT_C1) (`lo3-extra-86`, `lo7-extra-86`). Object 127 is DIK 0xED `Media`
in both. Record fields otherwise identical (dwSize 576 through the W
interface).

### 13.3 Overflow capacity `do-cap-*` (r3:L3296-L3325)

Keyboard, FG+NE, BUFFERSIZE N set unacquired, then N + 2 key events in the
order A down, A up, B down, B up, C down, C up, A down, ... (source: key
`(i/2)%3`, down on even i), then one read (cap 32) and one more:

| N | sent | read | records kept | next |
|---|---|---|---|---|
| 1 | 3 | 0x1, 0 | none | S_OK 0 |
| 2 | 4 | 0x1, 1 | B up | S_OK 0 |
| 3 | 5 | 0x1, 2 | B up, C down | S_OK 0 |
| 8 | 10 | 0x1, 7 | B up, C down, C up, A down, A up, B down, B up | S_OK 0 |

With r2's N = 4 (6 events -> 3 kept): **a buffer of BUFFERSIZE N holds N - 1
records, the newest; older ones are dropped; the next read returns
DI_BUFFEROVERFLOW (0x1) once.** BUFFERSIZE 1 accepts the property but never
delivers a record (only the overflow code).

### 13.4 Exclusive mouse cursor (r3:L3436-L3455)

- At Acquire (FG+EX): cursor at **exactly the centre of A's window rectangle**
  as GetWindowRect gives it ((left+right)/2, (top+bottom)/2):
  `dx-mouse-acquired-cursor-rel window-centre not-before`, client (172,109).
  Hidden (`cursor-flags=0x0`), not clipped.
- While acquired, after the injected (3,2) move and a left click: the cursor
  is at (+2,+2) from the window centre (`dx-mouse-acquired-end-cursor-rel
  other 2,2`); the records still say X 3, Y 2. Windows does not re-centre the
  cursor after each move; why it moved 2,2 is not shown.
- After Unacquire: shown again (0x1), and **back at the exact pre-Acquire
  position** (`dx-mouse-unacquired-cursor-rel before is-before`,
  `-cursor-vs-acquire other`).

### 13.5 `data-lost` (r3:L3799-L3832)

Keyboard FG+NE on A, BUFFERSIZE 8, one A tap, then B to the foreground:
- GetDeviceData -> 0x8007001E DIERR_INPUTLOST twice (`dl-read-lost-1`, `-2`),
  count untouched.
- **A back in the foreground, no Acquire: still INPUTLOST** on two reads and
  on GetDeviceState (byte untouched 0xcc) (`dl-read-back-*`, `dl-state-back`).
  Focus return does not end the loss.
- Acquire -> S_OK; the read returns the A tap made before the loss
  (`dl-read-reacquired 0x0 2`, seq `first`): the buffer is kept.
- Loss again; GetDeviceState first -> INPUTLOST, then GetDeviceData ->
  INPUTLOST; with A back, GetDeviceState still INPUTLOST; Unacquire -> **0x1**
  (the device counts as not acquired).
- With r2's `df-fg-acquire-not-fg` / `df-fg-read-back`: INPUTLOST lasts until
  the next Acquire call; a successful Acquire resumes; a failed one
  (0x80070005) leaves DIERR_NOTACQUIRED.

Destroyed window: a top-level window W (the probe's) in the foreground, a
keyboard FG+NE on W, acquired, an A tap, DestroyWindow(W) (A becomes the
foreground):
- GetDeviceData -> INPUTLOST twice, GetDeviceState -> INPUTLOST
  (`dl-w-read-1`, `-2`, `dl-w-state`).
- Acquire -> 0x80070005 (DIERR_OTHERAPPHASPRIO), then GetDeviceData ->
  0x8007000C (`dl-w-acquire-after`, `dl-w-read-3`).
- SetCooperativeLevel(A, FG+NE) -> S_OK, A foreground, Acquire -> S_OK, and
  the read returns the tap made in W before the destruction (`dl-w-read-a
  0x0 2`): the buffer survives the window and the new cooperative level.

### 13.6 Count 0 and acquired-only calls

- Keyboard with 2 records waiting: GetDeviceData(cb 24, buffer, `*pdwInOut`
  0, DIGDD_PEEK) -> S_OK 0; same without PEEK -> S_OK 0; a following read
  returns both records (`dk-peek-count0 0x0 0`, `dk-count0 0x0 0`,
  `dk-count0-rest 0x0 2`, r3:L3265-L3269). `dk-count0-rest-0 seq=+3` again
  shows the VK-only C tap consuming two numbers.
- Empty buffer, PEEK, count 0 -> S_OK 0 (`da-*-peek-count0`).
- Acquired SendDeviceData(1 record: DIK_A / DIMOFS_BUTTON0, 0x80) ->
  0x80004001 with `*pdwInOut` set to 0 (`da-kbd-senddevicedata-acquired
  0x80004001 0`, r3:L3844; mouse the same). Acquired Escape -> 0x80004001.

### 13.7 `legacy-data` (r3:L3505-L3798)

A DirectX 3 keyboard (DirectInputCreateW 0x300, CreateDevice) and a
DirectX 7 keyboard (DirectInputCreateEx 0x700 IDirectInput7W, CreateDeviceEx
IDirectInputDevice7W), each c_dfDIKeyboard, FG+NE on A, BUFFERSIZE 8: all
S_OK (`ld3-setup`, `ld7-setup 0x0 0x0 0x0`), Acquire S_OK. Both behave the
same:
- **Record size 16** (DIDEVICEOBJECTDATA_DX3: dwOfs, dwData, dwTimeStamp,
  dwSequence; no uAppData): an A tap gives two 16-byte records, dwOfs 0x1e,
  0x80 then 0x00, consecutive sequence numbers, timestamps in the interval
  (`ld3-cb16-peek-*`, `ld3-cb16-*`). A NULL-buffer flush with cb 16 -> S_OK 0.
- **cb 20 and cb 24 -> S_OK, `*pdwInOut` unchanged (32; INFINITE stays
  4294967295 for a NULL-buffer flush) and nothing written** (every record
  still 0xcc: `ld3-cb20-peek 0x0 32`, `ld3-cb24-peek 0x0 32`,
  `ld3-flush24 0x0 4294967295`). A PEEK with cb 24 left the records in place
  (the following cb 16 read got both). Whether a non-PEEK cb 24 read drops
  records is not shown.
- GetDeviceState(256): byte[DIK_B] 0x80 held, 0x00 released.
Contrast with DI8 (5): the DI8 device accepts only 24 and answers
E_INVALIDARG to 16/20/0/32.
