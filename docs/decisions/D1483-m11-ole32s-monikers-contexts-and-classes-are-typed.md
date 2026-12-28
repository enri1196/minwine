# D1483. M11: ole32's monikers, contexts, running objects and classes are typed (amends D1319)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The second group of ole32's files has D1480's types: `reg`, `classes`, `bind`, `moniker` and `parse`. A moniker's methods work on a `Call`, which has the moniker that was called, the context and the moniker to its left; what they had as four numbers in a row is one value with methods.

**An example.** `CreateGenericComposite` was `(first: Ptr, rest: Ptr, out: Ptr)`. It is `(first: GuestPtr<IMoniker>, rest: GuestPtr<IMoniker>, out: GuestPtr<GuestPtr<IMoniker>>)`.

## Defects

`m11_typed_ole32` shows the first on the old DLL, where it hangs; Windows passes it in run D6 (52162518846). The others were found by reading.

| what was wrong | now |
|---|---|
| The program's `AddRef` and `Release` ran while the table of running objects or a bind context was locked. An `AddRef` that waits for another thread, which uses the same table, stopped both for ever. (`tables-wait`) | The tables keep a counted value of ole32's that holds the program's object. The program is called after the lock is given back. |
| When there was no memory for a new entry, the program's object was released under the lock. | Room is made first. |
| Two threads that registered the same moniker at once could both hear that it was new. | One looks and puts its entry in under the same lock, so the second hears `MK_S_MONIKERALREADYREGISTERED`. |
| After 4 294 967 295 registrations a cookie that is in use was given again. | It is passed over. |
| `IBindCtx::SetBindOptions` read the options, changed them and wrote them back in two locked steps, so one of two calls at once was lost. | One step. |
| `CoGetInstanceFromFile` and its like read the program's `MULTI_QI`s and IIDs again after they had loaded the object. | They are read once, before anything is made. |
| A value in the registry that grew between the question for its size and the reading was taken for missing. | It is asked again. |
| A bad address in an argument, whose crash the program catches, cost the object a reference: it never ended. | These methods take no reference before the program's arguments are read. |

## What calls what under a lock

The table of running objects, a bind context and a moniker are each behind an `RwLock`. Under them only the process heap is used, and counts of ole32's own objects. No code of the program's, no other DLL and no loader function is called there.

## What this rules out

No code of these files takes a number for an address, a key or an interface pointer. A program's object is not kept in a table as a bare `Com<I>`, whose copy would call it under the lock.
