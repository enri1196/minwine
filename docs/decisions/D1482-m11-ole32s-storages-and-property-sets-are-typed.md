# D1482. M11: ole32's storages and property sets are typed, and what native run D6 says (amends D1318)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1486
- **Superseded by:** —

**Decision.** ole32 is converted to D1480's types in groups, each with the repairs its reading surfaces. This is the first: byte arrays, files, compound files, the notes in a storage, property values, property sets and their enumerators (`base`, `lockbytes`, `source`, `storage`, `stamps`, `variant`, `propset`, `enums`). `old.rs` gives the groups that are still to come these functions with numbers; it goes away with the last group.

**An example.** `StgCreateDocfileOnILockBytes` was `(lock_bytes: Ptr, mode: u32, reserved: u32, out: Ptr)`. It is `(bytes: GuestPtr<ILockBytes>, mode: u32, reserved: u32, out: GuestPtr<GuestPtr<IStorage>>)`.

## Defects

Each was shown on the old DLL first, by `m11_typed_ole32` or by reading, and asked of Windows in run D6 (52162518846, `docs/m11-evidence/typed/D6/`).

| what was wrong | now | shown by |
|---|---|---|
| A bad address in the buffer of `Read` or `Write` crashed while the storage, the stream or the byte array was locked. When the program caught that, the object was locked for ever. | Each page of the buffer is touched before anything is locked, and the bytes go through a buffer of ole32's. | `bytes-bad-buffer`, `stream-bad-buffer`, `two-read`, `two-write` |
| A property set was locked while the program's stream was called: another call got `STG_E_ACCESSDENIED`, or waited for the program. | The set can be read meanwhile. A second change is still refused. | `program-bytes`; inferred for a program's own stream, as D6 did not ask |
| Two calls that write two new names at once could give both the same number, so that one value was lost. | A number is reserved with its name until the call is done. | `two-name` |
| Values were read from the program's memory more than once, some of them after the set had been changed. | All of a call's values are read once, first. | reading |
| A `SAFEARRAY` that says its elements are smaller than their type is was read past its end. | `STG_E_INVALIDPARAMETER`; that Windows answers this is inferred. | reading |
| `ILockBytes` on a memory block that the program made smaller read and wrote past its end. | It asks for the block's size each time. Windows crashes there. | `bytes-smaller-block` |
| An enumerator of formats read a device's size twice. | Once. | reading |
| `ReadFmtUserTypeStg` leaked the name when the address for it was bad. | Both addresses are tried first. | reading |

## A deviation that a program can see

A storage over a program's own `ILockBytes` calls it while the storage is locked. When the program's method calls the storage again it gets `STG_E_ACCESSDENIED`, and when the method crashes and the program catches that, the storage stays so. Windows answers `S_OK` to both (run D6). Letting the call in would show it a compound file half written: the storage's tables are changed step by step between calls to the bytes. It is as before, and another thread's call waits, as on Windows.

## What calls what under a lock

`Shared<T>` references, `RwLock` and `Monitor` are the locks. Under a storage's `Monitor`: the heap, `ReadFile` and its like, and the program's `ILockBytes` (above). Under a property set's `RwLock`: the heap and `MultiByteToWideChar`'s family. A set's `busy` is held during calls to the program's stream or storage; who meets it on the same thread is refused rather than stopped.

## What this rules out

No code of this group takes a number for an address, a handle or an interface pointer, and none outside `ptr.rs` and `imports.rs` is `unsafe`. A property set is not changed by two calls at once.
