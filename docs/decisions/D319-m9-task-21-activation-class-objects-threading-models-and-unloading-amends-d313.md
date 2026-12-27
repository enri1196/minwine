# D319. M9 Task 21: activation: class objects, threading models and unloading (amends D313)

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D322, D1481
- **Superseded by:** —

**Decision.** `CoGetClassObject`, `CoCreateInstance(Ex)` and
`CoRegisterClassObject` are combase's (D318). A class is looked up in
this order: the class objects the calling apartment registered, the
activation context's COM server section (Task 20, D315's search order:
active frame, process default, system default), then
`HKCR\CLSID\{clsid}\InprocServer32` (D307's merged view). Only
`CLSCTX_INPROC_SERVER` is served; out-of-process and handler contexts
find nothing (D318 rules DCOM out). The server's threading model then
decides where the object lives, and an object from another apartment is
reached through the proxies of D320. Every value below is from the
native probe runs r2 to r5 (`docs/m9-evidence/task21-com-probe-r{2,...,5}-windows/`).

**Class contexts and lookup errors.** `CLSCTX_INPROC_SERVER`,
`CLSCTX_SERVER` and `CLSCTX_ALL` activate an in-process server;
`CLSCTX_LOCAL_SERVER`, `CLSCTX_INPROC_HANDLER`, 0 and unknown bits find
nothing: `REGDB_E_CLASSNOTREG`. Not registered, or `InprocServer32` without
a default value: `REGDB_E_CLASSNOTREG`; a DLL that does not load: its
loader error as an HRESULT (`0x8007007E` for a missing file); a DLL
without `DllGetClassObject`: `CO_E_ERRORINDLL`; `DllGetClassObject`'s
failure is returned as it is (`CLASS_E_CLASSNOTAVAILABLE`), and so is
`CreateInstance`'s (`E_NOINTERFACE`). A NULL out-pointer is `E_INVALIDARG`
(`CoCreateInstance`), a NULL CLSID faults; without an apartment,
`CO_E_NOTINITIALIZED` and the out-pointer NULL. A `COSERVERINFO` with an
in-process context is ignored.

**Factories.** Every activation calls `DllGetClassObject` again (no cache
of factories) and releases the factory after `CreateInstance`.
`CoGetClassObject` returns the factory for any IID it supports.
`CoCreateInstanceEx` fills each `MULTI_QI`: some failing is
`CO_S_NOTALLINTERFACES`, all failing `E_NOINTERFACE`; a count of 0 is
`E_INVALIDARG`. An exception leaving `DllGetClassObject` or
`CreateInstance` in the caller's apartment reaches the caller's handlers:
COM catches nothing there (run r5, `fatal-caught-create`).

**Threading models** (`ThreadingModel` in the registry, `threadingModel`
in a manifest; absent means the main STA). From an STA, Apartment, Both
and absent (from the main STA itself) are made on the calling thread and
returned as they are; Free is made in the MTA (on an MTA thread of
combase's when the caller is not in the MTA) and returned as a proxy;
Neutral is made on the calling thread and returned through a neutral
proxy whose calls run on the caller's thread. From the MTA, Free and Both
are direct; Apartment is made in a host STA thread combase starts (one,
shared, as Windows' host STA), absent in the main STA (a host main STA
when the process has none, run r3), each returned as a proxy; Neutral as
from an STA. A proxy answers only the interfaces D320 marshals: asking a
cross-apartment proxy for another is `E_NOINTERFACE`, a neutral proxy
`REGDB_E_IIDNOTREG`; creating with such an IID is `E_NOINTERFACE`. A
class made in an apartment that waits for the main STA blocks the caller
until that STA pumps (run r4: 40 s while the main STA's thread waited
without pumping).

**Aggregation.** The outer unknown is passed to `CreateInstance` as it is
for an object made in the caller's apartment; COM does not check the IID,
the server answers (`CLASS_E_NOAGGREGATION` for an IID other than
IUnknown). An object that would live in another apartment cannot be
aggregated: `CLASS_E_NOAGGREGATION` without calling the server.

**Registered class objects.** `CoRegisterClassObject` needs an apartment
(`CO_E_NOTINITIALIZED`), a factory, a cookie pointer, `CLSCTX` bits and
`REGCLS` flags it knows (`E_INVALIDARG` otherwise); it keeps one
reference, and the same class can be registered again. A class object
registered in an STA serves only that apartment: from the MTA the class
is `REGDB_E_CLASSNOTREG`, and `CoGetClassObject` in the apartment returns
the registered factory itself. `REGCLS_SINGLEUSE` serves one activation.
`CoRevokeClassObject` releases the reference; a cookie that names nothing
(already revoked, never issued, 0) is `S_OK`, one whose registration the
apartment's last `CoUninitialize` released is `CO_E_OBJNOTREG`; revoking
from another thread succeeds.

**Activation contexts** (run r4). A manifest's `comClass` wins over the
registry for the same CLSID (its threading model too); the DLL is the
assembly directory's file named by the enclosing `file` element (a
missing one is `0x8007007E`); a thread made while a context is active
activates through it (D315). `CLSIDFromProgID` sees the `progid`
attribute and element, `ProgIDFromCLSID` the attribute (D318).

**The lookup answer (amends D313).** D313's COM server entry names its
ProgID and DLL name by offsets from the start of the compiled context,
which the `ACTCTX_SECTION_KEYED_DATA` answer did not give. For the COM
server section, `RtlFindActivationContextSectionGuid` now sets
`lpSectionGlobalData` to the compiled context and
`ulSectionGlobalDataLength` to its size; combase reads the entry and the
roster's assembly directory with the `manifest` crate's reader. The
format itself is unchanged.

**Unloading.** Each apartment remembers the server DLLs it loaded (one
`LoadLibraryExW` reference each). `CoFreeUnusedLibraries` and
`CoFreeUnusedLibrariesEx` (any delay) ask each such DLL's
`DllCanUnloadNow` and free those that answer `S_OK` at once (run r3: the
first call unloaded it); the apartment's last `CoUninitialize` frees them
all without asking. A held object or a `LockServer(TRUE)` keeps the DLL
because the server answers `S_FALSE`.

**Rules out:** caching factories; serving `CLSCTX_LOCAL_SERVER` or
`CLSCTX_REMOTE_SERVER` classes; treating every class as free-threaded to
avoid apartments.
