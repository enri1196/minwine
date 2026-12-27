# Plan: a program's own `IMarshal` (M11, after the typing work)

- **Written:** 2026-12-28.
- **Asked by the user (2026-12-28):** plan it for a later stage. Until then the behaviour stays as D320 and D1481
  have it.
- **Status:** a plan. Nothing of it is implemented, and no decision is recorded yet. The work gets one of its own,
  which amends D320 and D1481.
- **When:** after the typing work (`typed-guest-dlls.md`). Earlier only if a program needs it and the user says so.

## 1. What is missing

An object can say how it is passed to another apartment by implementing `IMarshal`. COM then asks the object, and does
not make its own proxy. Typical uses:

- An object that never changes is copied, so that calls to it do not cross apartments ("marshal by value").
- An object brings a proxy of its own, for an interface that has no registered one.
- An object marshals some interfaces itself and leaves the rest to `CoGetStandardMarshal`.

In minwine (`guest-dlls/combase/src/marshal.rs`):

| function | today | Learn |
|---|---|---|
| `CoMarshalInterface`, `CoMarshalInterThreadInterfaceInStream` | ask an object for `IMarshal` only to see whether it is the free-threaded marshaler's; any other gets standard marshaling, or `REGDB_E_IIDNOTREG` for an interface outside D320's four | calls the object's `GetUnmarshalClass`, writes the class, then calls its `MarshalInterface` |
| `CoUnmarshalInterface`, `CoGetInterfaceAndReleaseStream` | data of another class than the free-threaded marshaler's is `RPC_E_INVALID_OBJREF` | creates an object of the class in the data and calls its `UnmarshalInterface` |
| `CoReleaseMarshalData` | the same refusal | creates that object and calls its `ReleaseMarshalData` |
| `CoGetMarshalSizeMax` | the standard size | asks the object's `GetMarshalSizeMax` and adds what COM itself writes |
| `CoDisconnectObject` | closes the object's stubs | calls the object's `DisconnectObject` if it has an `IMarshal` |

Two paths write no stream at all: activation (`activate.rs`, `serve`) and the results of a call (`stub.rs`, `serve`)
use `marshal::cross`. An object with an `IMarshal` of its own must be asked there too.

## 2. What to ask Windows first

An observation program, `m11_com_own_marshaler_probe`, in both widths. This is not typing work, so **its native runs
need a yes of the user's own**. It prints:

1. Which methods are called, in which order, on which thread, and with which `riid`, object, context and flags; for
   each function of the table, and for activation and a call's results.
2. The bytes before the marshaler's data: the class, the size field, and what the size field holds when the marshaler
   writes less or more than it announced.
3. What happens if a method fails, or if `GetUnmarshalClass` gives a class that is not registered.
4. How the unmarshaling object is created: context, apartment of a class with each threading model, class objects of
   `CoRegisterClassObject`, and whether it is asked for `IMarshal` directly.
5. `UnmarshalInterface` that gives another interface than the caller asked for.
6. Where the stream stands afterwards when the marshaler read less than its data.
7. An `IMarshal` that hands over to `CoGetStandardMarshal`, for an interface with a proxy and for one without.
8. Table data (`MSHLFLAGS_TABLESTRONG`, `TABLEWEAK`): how often each method is called.
9. `CoDisconnectObject` with and without marshaled data, and `IMarshal2`, `INoMarshal` and `IAgileObject` beside it.

## 3. Slices

1. **Probe** and its evidence in `docs/m11-evidence/`; then the decision, which says what is observed and what is
   inferred.
2. **Data.** `crates/com/src/objref.rs`: custom data of any class, with host tests for short, long and damaged
   headers. The free-threaded marshaler's stays as it is.
3. **Marshal, size and disconnect:** `marshal`, `size_max` and `CoDisconnectObject` ask the object.
4. **Unmarshal and release:** the class of the data is created through combase's own activation.
5. **Crossings without a stream:** `Crossing` gets a third form that holds the marshaled data. It is released if it
   never arrives, as when the caller's apartment ends.
6. **Close-out:** cases in both widths, `api/status.txt` (the "D320 subset" remarks), `docs/status.md`.

A handler's side of `CoGetStdMarshalEx`, proxies from `CoRegisterPSClsid`, type library marshaling and other processes
are not part of this plan.

## 4. What must hold

- **The program's methods run with no lock of combase held.** They may call COM again, marshal another object, pump
  messages, disconnect the object, or end their apartment.
- **What a method gives back is checked:** a NULL object after `S_OK` is a failure.
- **Lengths come from the stream, not from the program's word.** The size it announces is no buffer size of ours.
- **Every reference and every piece of data has an owner** that lets go of it when a method fails or faults.
- **Data is not trusted to be of this process.** A class in a stream is created with the program's own rights, as on
  Windows; what COM keeps itself is still found by number, never by an address in the data.
- **An object that never had an `IMarshal` costs no more than today:** it is asked once already (`ftm::is_free`).

## 5. Tests

- By value, by an own proxy, and handed over to the standard marshaler; between two single-threaded apartments and
  between one and the multithreaded one; from activation and as the result of a call.
- Each method failing in turn, with a count of references and of heap blocks before and after.
- Two threads that unmarshal the same data, and `CoDisconnectObject` or the apartment's end during each method.
- With the normal and the freed-memory DLL set (D1406).
