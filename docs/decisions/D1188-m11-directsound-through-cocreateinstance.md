# D1188. M11: DirectSound through CoCreateInstance (amends D818)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `dsound.dll` exports `DllGetClassObject` (ordinal 5) and
`DllCanUnloadNow` (4), and `CLSID_DirectSound` and `CLSID_DirectSound8` are
registered in both registry views (seed level 22). Sound middleware creates
DirectSound this way: Batman: Arkham City, a 32-bit game, holds Wwise's
`CLSID_DirectSound8` and `IID_IDirectSound8` and does not import `dsound.dll`.
Before this, `CoCreateInstance` answered `REGDB_E_CLASSNOTREG` in both widths.

## Behaviour

- An object from the class factory has no device. Until `Initialize`, every
  method but `IUnknown`'s answers `DSERR_UNINITIALIZED`, as Microsoft's
  `IDirectSound8` pages say.
- `Initialize` takes the device GUIDs `DirectSoundCreate` takes, and starts the
  mixing thread. A second call is `DSERR_ALREADYINITIALIZED`. After a failed one
  the object stays uninitialized and may be tried again (inferred).
- `CLSID_DirectSound` makes an object that does not answer `IDirectSound8`, as
  `DirectSoundCreate` does.
- `DllCanUnloadNow` is always `S_FALSE`.
- The class names ("DirectSound Object", "DirectSound 8.0 Object"), the server's
  spelling as `REG_EXPAND_SZ` and `ThreadingModel` `Both` are **inferred**: no
  native run lists these keys.

`m11_dsound` and its no-endpoint case check this in both widths.

## Rules out

- The capture and full-duplex classes, for which dsound has no code (D818).
