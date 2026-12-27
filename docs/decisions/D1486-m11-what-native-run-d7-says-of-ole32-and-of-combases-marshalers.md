# D1486. M11: what native run D7 says of ole32 and of combase's marshalers (amends D1481, D1482 and D1484)

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** ole32 was read once more for four faults that other DLLs had: a handle or cookie that is looked up twice, a pointer into an own buffer without its length, the program's memory or code touched while a lock is held, and a second text that is first touched when the first is already copied. What that found is repaired, and so is what native run D7 (52174655094, `docs/m11-evidence/typed/D7/`) shows to be otherwise in Windows.

## Repairs

| what was wrong | now | shown on the old DLLs by |
|---|---|---|
| When the second of a call's texts was bad, the copy of the first was never freed: `CreateItemMoniker`, `RegisterObjectParam`, property specifiers and names, `OleMetafilePictFromIconAndLabel`; by reading also `CoGetObject`, `CoGetInstanceFromFile`, `MoveElementTo`, `RenameElement` and exclude lists. | All texts are touched up to their ends before the first is copied. | `bad-texts` |
| After a crash in the program's stream or `ILockBytes`, which the program caught, a property set or a storage answered `STG_E_ACCESSDENIED` for ever. | The thread's next call goes on, as on Windows. The lock knows the call that holds it, and whether that still runs. | `program-stream`, `program-bytes` |
| `GetMarshalSizeMax` and `DisconnectObject` of the standard marshaler took references to the object it is a part of. An object that calls one of them in its destructor was destroyed twice. | None, as on Windows. The free-threaded marshaler's methods take none either. | `outer-of-marshaler` |
| `RevokeDragDrop` of a window without a target, in another thread than the window's, was `RPC_E_WRONG_THREAD` (D1484). | `DRAGDROP_E_NOTREGISTERED`. | `target-elsewhere` (it was so only since D1484) |
| Data that a cache got while it was saved counted as saved, and were lost. | They are still to be saved. | `cache-saved-meanwhile` |
| Data that a cache got while it read older ones back from its storage were overwritten by those. | The newer ones stay. | `cache-read-meanwhile` |
| `OleFlushClipboard` could give up a data object that another call had set meanwhile. | It gives up the one it flushed. | reading |
| combase started an apartment's thread while its table was locked. The start of a thread takes the loader's lock, whose holder can be a `DllMain` that waits for the table. | It is started first, and closed again when another call was faster. | reading |

## Where minwine is not as Windows

A program can see these. None of them is what a program can want, so they are left; `m11_typed_ole32 ours` asks them of minwine alone.

| | Windows (runs D6 and D7) | minwine |
|---|---|---|
| A storage's `ILockBytes`, or a set's stream, that calls the storage or set which is calling it | is let in; the set is damaged then (`STG_E_INVALIDHEADER`) | reads of a set are let in, all else is `STG_E_ACCESSDENIED` |
| Another thread after a crash in them | waits for ever | goes on after the first thread's next call |
| A cache that got newer data while it was saved | says it has nothing to save | says it has |
| `SetData` while the same cache reads its storage | `E_PENDING` | `S_OK` |
| A link that its source unbinds while it is bound | `MK_E_NOOBJECT`, and the connection stays | `S_OK`, and the connection ends |
| A clipboard that is set while it is flushed | is empty then | has the new object |
| `RevokeDragDrop` in the target's `AddRef` | `S_OK`, and a reference is lost | `DRAGDROP_E_NOTREGISTERED`, and the target is registered |
| `DisconnectObject` of the free-threaded marshaler in the object's destructor | destroys the object twice | once |

## What this rules out

A lock that is held while the program's code runs is never one that only its holder's return ends. The frame is looked at only while it is in the thread's present stack: a call on a fiber's stack that never came back still holds the lock.
