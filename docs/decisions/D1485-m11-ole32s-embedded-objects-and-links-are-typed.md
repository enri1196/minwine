# D1485. M11: ole32's embedded objects and links are typed (amends D1319)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The last group of ole32's files has D1480's types: `embed`, `link` and `create`, with the 23 functions that make, load, save and run objects. With it ole32 has no number for an address, a handle or an interface pointer, and the bridge for its unconverted files (`old.rs`) is gone.

**An example.** The twelve arguments of `OleCreateEx` were nine `Ptr` and three `u32`. They have their types, and become a `Wanted`, in which what to cache is one of `Nothing`, `Draw(format)`, `Formats(list)` and `AsIs`.

## Defects

`m11_typed_ole32` shows those with a name in brackets on the old DLL. Windows passes these parts in run D6 (52162518846). The others were found by reading.

| what was wrong | now |
|---|---|
| The `AddRef` of the client site ran while the object was locked: one that asks the object stopped it for ever. (`site-waits`) | The object keeps a counted value that holds the site. |
| A link whose source crashed while it was bound, which the program caught, said `E_FAIL` for ever. (`link-crash`) | The link knows which call binds it. A call from within that one is `E_FAIL` as before; when the call is gone, the next one binds. |
| When the source's code, or another thread, ended the link while its cache was being connected, the cache kept the address of a source that was released. | The cache holds a link's source, and is disconnected when the link has another one by then. |
| Another source that was set while the document's moniker changed could get the relative moniker of the one before. | The link looks again whether its source is the same. |
| `DUnadvise` read the connection's number and removed it in two steps. | One. |
| The formats and `ADVF`s of the `Ex` functions were read again for each entry, after the program's code had run. | Once, before anything is made. |
| A wrong address of a site, a sink or a storage left a half made object. | It crashes in the caller before there is one. |

## What calls what under a lock

Under the lock of an embedded object: the process heap, and counts of ole32's own objects.

## What this rules out

A link does not remember that it is being bound by a flag alone: the program's code runs meanwhile and may never come back.
