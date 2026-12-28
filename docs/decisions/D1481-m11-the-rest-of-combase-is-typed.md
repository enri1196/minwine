# D1481. M11: the rest of combase is typed, and what native runs D1 to D5 say (amends D318 to D321 and D1480)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1486, D1496
- **Superseded by:** —

**Decision.** combase's apartments, calls, activation, marshaler, class objects and error objects are written with D1480's types. A reference, a stub, marshal data, a server DLL in use and a member of the multithreaded apartment are each an owner that gives back what it has when it drops. The tables have no limit, no program code runs while one of them is locked, and an apartment's number never comes back. Where Learn is silent, native Windows was asked: runs D1 to D5 (`docs/m11-evidence/typed/`).

**An example.** `CoMarshalInterface` was `(stm: Ptr, riid: Ptr, unk: Ptr, ctx: u32, dest: Ptr, flags: u32)`. It is `(stream: GuestPtr<IStream>, iid: GuestPtr<Guid>, object: GuestPtr<IUnknown>, context: u32, dest: GuestPtr<u8>, flags: u32)`.

## A method that takes no reference to its object

This answers suspect *a* of D1480: a method that `implement!` writes holds a reference to its object, and when it crashes on the program's bad pointer and the program catches that, the reference is never given back.

- The default stays the counted method. `fn read_bytes(s: Uncounted, …)` opts out, in sight.
- The rule: a method may opt out only if nothing it does can release the object. It calls no code of the program's, directly or by dropping the program's reference, once it has changed anything that it still needs.
- The streams' methods opt out, all but `CopyTo`, and so do the contexts' that call nobody, the error object's and the free-threaded marshaler's that only answer.
- `object.rs`'s `interface!`, which ole32 and oleaut32 still use, is as it was: the leak goes from them file by file.

## Repairs in `object.rs`

The user agreed to these three on 2026-12-27, each only if a test shows the defect.

- **b, repaired.** `Enum::next` puts the position back only if no other thread has moved it, and clears the elements it has undone. Learn (`IEnumConnections::Next`): "If an error value is returned, no entries in the array are valid on exit, and therefore no release is required". That the position is back where it was after a failure is inferred from Learn's example for `IEnumVARIANT::Next`: a native run could not be brought to fail there.
- **c, repaired.** A method of an aggregated object holds the outer object, which the program counts. `AddRef`, `Release` and a method that opts out do not. An aggregated object's method costs 18.5 ns instead of 10.3; one that is not aggregated 10.8 instead of 10.3. Native run D1 shows OLE's default handler taking 2 or 3 references for a method. `CreateStdDispatch`'s object takes none, so its class says `HOLDS_OUTER = false`.
- **d, not repaired.** An object that takes a reference to itself in `Class::end` and keeps it is freed all the same. No class does it, and no test can show it.

Shown by `m11_typed_object`, which fails 4 checks on the old DLLs in both widths.

## Streams, corrected by run D1

- A read or a write whose buffer faults leaves the position where it was. D1480 had inferred that it moves on.
- `CopyTo` from a stream to itself writes each byte where it came from, and the position passes them twice.
- A message filter's registration hands out the old filter before the new one's `AddRef` runs.

A read is again if another call has moved the position meanwhile. Nanoseconds for one call, x64:

| | read 4 | write 4 | read 64 KB | write 64 KB | read 1 MB |
|---|---|---|---|---|---|
| before D1480 | 40 | 69 | 595 | 638 | 14 200 |
| D1480 | 102 | 128 | 1370 | — | 26 200 |
| without the reference | 91 | 89 | 1315 | 1315 | 26 200 |
| now | 101 | 89 | 1310 | 1370 | 26 000 |

What is left over the first row is the second copy, through memory of combase's, and the check of the HGLOBAL's size. Neither can go without the program's memory being touched under a lock.

## What was repaired in combase

`m11_typed_combase` and its 32-bit twin run each part in a process of its own. On the DLL before D1481 18 of the parts below fail in both widths, and `one-host` and `unload`, which need a 64-bit server, in 64 bits. The parts for run D3 and D4 fail there too.

- **Hangs.** The program's `AddRef` and `Release` ran under the lock of the class table, and a crash while its cookie was written kept that lock (`addref-registers`, `crash-in-register`). A call to an apartment that was ending was never answered (`dying-apartment`). Two threads each became the host STA (`one-host`).
- **Crashes.** Data unmarshalled by two threads at once (`taken-once`), while its object was disconnected (`disconnect-meanwhile`), or while another thread let go of the only proxy (`one-proxy`). A server DLL unloaded under an activation that was using it (`unload`).
- **Limits.** 62 apartments, 64 class objects, 256 objects with proxies, 512 marshalled objects, 8 stubs of one object that `CoDisconnectObject` found (`many-apartments`, `many-classes`, `many-proxies`, `many-data`, `disconnect-all`). When the table of objects was full the reference stayed for good.
- **The wrong apartment.** An apartment's index was used again: what the last multithreaded one left ended the next one's objects (`next-mta`), and a proxy worked in an apartment that was not its own (`other-apartment`). Strong data's reference to an STA's object was released on whichever thread released the data (`release-elsewhere`).
- **Lost or stray.** The data of two threads for one object (`two-data`). An event set after the caller had closed it, and its handle was another one's (`replies`). An error object that is set while the thread's old one is released (`error-at-the-end`).
- **The free-threaded marshaler's data** (`free-threaded`). D1480 says that table data "gives its one reference back at every unmarshal". That is wrong: table data held no reference at all, and each unmarshal gave back one that it did not have. Native Windows (runs D1, D2): normal data holds one reference, which the unmarshal or `CoReleaseMarshalData` gives back; strong data holds one until it is released; weak data none. The data is 28 bytes now, 76 with the head that names the class, as on Windows. They have a number of the process's own, so bytes from elsewhere are refused instead of used as an address.

**Only read in the code, not shown by a test:** the strings of an error object read without a lock (`error-strings` passes on the old DLL); `CoDecrementMTAUsage`, whose cookie was checked and cleared in two steps; two threads that both make the pump's event; a stub handed out while its count was 0; `CoMarshalInterThreadInterfaceInStream`, which did not look whether the stream was written; the thread's state made again after it was freed. All are gone with the new code.

## What Windows answered

- **A class object belongs to its apartment** (D3, D4; amends D319). `CoRevokeClassObject` from another apartment is `S_OK` and changes nothing: the class is still found, and is released by its own apartment's revoke or end. Without an apartment it is `CO_E_NOTINITIALIZED`. minwine released it on the thread that asked.
- **The thread's error object** (D2 to D4; amends D318 and D321) is released by the last `CoUninitialize`, still inside the apartment. minwine kept it to the end of the thread.
- **Weak data** (D2; amends D320) names an object as long as somebody else holds the stub: once the first proxy is gone, unmarshalling is `CO_E_OBJNOTREG`. At home it works again and again.
- **`CoDisconnectObject`** (D2; amends D320) reaches only the calling apartment's stub.
- **`PropVariantClear`** (D2) sets the kind to 0 before it releases the object. `VariantClear` does the same, and leaves the pointer: that is for oleaut32.

## Where minwine differs, and stays so

- `CoMarshalInterface` of an object with the free-threaded marshaler writes that marshaler's data for every context. Windows does so only inside the process (`MSHCTX_INPROC`, `MSHCTX_CROSSCTX`). There is no other process here to read it.
- `CoGetMarshalSizeMax` answers 68 or 76, the size there is; Windows a larger bound, 116 or 304.
- Normal data is unmarshalled once. Windows lets a second unmarshal in another apartment succeed, with a proxy that has nothing.
- Normal data whose apartment has ended is refused with `RPC_E_SERVER_DIED_DNE`; Windows answers `S_OK` with a proxy of nothing.
- Strong data released in another apartment gives its reference back at once on the object's thread; Windows when the apartment ends.
- An error object left by a thread that is in no apartment is released with the thread; Windows never releases it.
- Windows itself hangs in `addref-registers`, and crashes in `taken-once`, `error-strings` and when 3 MB are copied into a growing clone. minwine does not. These parts and `error-at-the-end` run only with the argument `ours`, which the conformance cases give.

**Still missing:** a program's own `IMarshal` is not asked, and data of another class than the free-threaded marshaler is `RPC_E_INVALID_OBJREF` (D320's subset). A few places cannot use `implement!`: the proxies, whose `QueryInterface` answers for another object, and `IMalloc`, whose methods answer addresses. They have tables of their own that the compiler checks (`base::table!`).

## Checks

- Native run D5 (52157632873): `m11_typed_com`, `m11_typed_object` and `m11_typed_combase` have no failure in either width.
- minwine: the same, with `ours`. Old and new DLL gave the same answers and bytes to 800,000 random calls on streams, contexts, filters and call contexts.
- What must not compile does not: D1480's list, and a word other than `Uncounted`.

**Ruled out.** Releasing a class object on the thread that revokes it, which the old DLL did and run D3 refutes. Keeping a crashed method's reference in a list to give it back later: nobody can tell when the program has stopped using the object.
