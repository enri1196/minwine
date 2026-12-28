# D1484. M11: ole32's data, cache, clipboard, drag and drop are typed (amends D1319)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1486, D1488
- **Superseded by:** —

**Decision.** The third group of ole32's files has D1480's types: `medium`, `metafile`, `iconic`, `advise`, `cache`, `keep`, `clipboard`, `dragdrop`, `menu`, `small`, and the exports in `lib`. What a medium holds is an enumeration (`On` for the program's, `Content` for ours), each kind of handle has a type and an owner, and a program's object that several calls use is a `Shared<Kept<I>>`: it is counted under a lock without a call of the program's code.

**An example.** `IOleCacheControl::OnRun` was `(data: u64)`. It is `on_run(source: Source)`, where a `Source` is the program's object, which Windows does not count, or a link's, which the link does.

## Defects

`m11_typed_ole32` shows those with a name in brackets on the old DLL. Windows passes these parts in run D6 (52162518846). The others were found by reading.

| what was wrong | now |
|---|---|
| The program's `AddRef` ran while the lists of an advise holder, the cache or the clipboard's data object were locked. One that waits for another thread stopped both for ever. (`holders-wait`, `cache-waits`, `clipboard-waits`) | The lists keep counted values. The program is called after the lock is given back. |
| So did the `AddRef` of `RegisterDragDrop`, under the lock of all drop targets. (`target-waits`) | It is taken before. |
| `RevokeDragDrop` worked in any thread. | `RPC_E_WRONG_THREAD` in another than the window's, as on Windows. |
| A second `OnRun` while an object ran connected that one too and lost the first one's connections. (`cache-on-run`) | `S_OK`, and nothing changes, as on Windows. |
| `DoDragDrop` held a reference to the source and none to the data. (`drag`) | The other way round, as on Windows. |
| A crash in the program's sink, medium or format, which it catches, cost the holder, the cache or the sink a reference. (`after-a-crash`) | The program's arguments are read before a reference is taken. |
| `ReleaseStgMedium` left `pUnkForRelease`, so that a second release of the medium freed the owner twice. | It is NULL after, as on Windows. |
| A picture was drawn, and a bitmap was converted, while the cache was locked. | On data that the drawing shares with the cache. |
| Data that were read back from the storage could replace newer ones that came meanwhile. | Newer ones stay. |
| What changed while `Save` or `DiscardCache` wrote was taken for saved. | The cache counts its changes, and is dirty when there was one meanwhile. |
| A new entry after `Load` could have the number of an entry that was there before. | A cache gives a number once. |
| A connection with the running object that two threads made, or whose entry was gone by then, was never ended. | It is ended at once. |
| The size of a bitmap was computed in 32 bits, and a block of a size that did not match read past its end. | 64 bits, and the block's own size. |
| `OleSetMenuDescriptor` hooked a window twice when it was called twice. | Once. |

`ADVF_ONLYONCE` stays: a sink that causes the next notice itself hears that one too, 6 of 6 on Windows.

## What calls what under a lock

Under the locks of the holders, the cache, the clipboard and the menus: the process heap, and counts of ole32's own objects. Under the turn of the drop targets: user32's `GetPropW`, `SetPropW` and `RemovePropW`, and the last error. No code of the program's, no loader function.

## What this rules out

A sink, a site or a data object is not kept as a bare `Com<I>` in what a lock guards. A method that reads the program's memory reads all of it before it takes a reference or a lock.
