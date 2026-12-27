# Native run D7 of the typing work

Run 52174655094 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 6ec26e77f of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included. Both
widths answer the same.

`m11_typed_ole32` again, with the questions that D6 left and those of the repairs since. "FAIL" is a check that was
written for minwine and that Windows does not pass; D1486 has what became of each.

- An object whose end calls the marshaler that is a part of it: `GetUnmarshalClass` and `GetMarshalSizeMax` take no
  reference to it, for the free-threaded and the standard marshaler. `DisconnectObject` takes none for the standard
  one, and one for the free-threaded one, so that the object ends twice.
- `MarshalInterface` of both takes one. `UnmarshalInterface` takes none and three, `ReleaseMarshalData` none and one.
- `RevokeDragDrop` of a window without a target is DRAGDROP_E_NOTREGISTERED also in another thread.
  `RegisterDragDrop` in another thread than the window's succeeds, once.
- `RevokeDragDrop` from the target's `AddRef` is S_OK, and the target keeps a reference for ever.
- `CreateItemMoniker` keeps the first text when the second crashes. The other five functions keep nothing.
- An enumerator that crashed in the program's array begins again with the same element.
- A property set's stream that writes the set while it is written: both are taken, and the set is damaged after that
  (STG_E_INVALIDHEADER). When the stream crashes, the same thread can write again, and another one waits for ever. So
  it is with a storage in the program's bytes.
- A cache that gets newer data while it is saved says that it has nothing to save.
- `SetData` while the same cache reads its storage is E_PENDING.
- A link that its source unbinds while it is bound is MK_E_NOOBJECT; its connection with the source stays.
- An object that sets another one on the clipboard while it is flushed: the other one is gone then.
