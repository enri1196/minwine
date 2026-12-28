# Native run D6 of the typing work

Run 52162518846 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit f1c723322 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included. Both
widths answer the same.

`m11_typed_ole32` asks what ole32 was suspected of (D1482), one process for each part:

- A crash in the program's buffer leaves a byte array (`CreateILockBytesOnHGlobal`) usable by every thread; the
  block's lock count stays raised. A compound file's stream keeps its position and its size, and stays locked for
  other threads.
- Two threads that read or write one stream of a compound file get different parts of it. A list of a storage's
  elements is of one moment. Two threads that name two new properties make two.
- `ADVF_ONLYONCE`: a sink that sends the next notice itself hears that one too (6 of 6); the connection ends after it.
- The AddRef of a sink, a site, a running object or a drop target may wait for another thread that uses the same
  object.
- `IOleCacheControl::OnRun` takes no reference, and while an object runs a second one is S_OK and changes nothing.
- The data cache's methods take no reference to the object it is a part of. Of the free-threaded marshaler's three
  that were called one does. The part for `CoGetStdMarshalEx` crashed in the test itself.
- `ReleaseStgMedium` clears `tymed` after the Release, and `pUnkForRelease` too.
- `StgOpenStorage` releases the priority storage also when the file then cannot be opened, not for a bad mode.
- `DoDragDrop` holds references to the data object, none to the source. `RevokeDragDrop` in another thread than the
  window's is RPC_E_WRONG_THREAD.
- A link whose source crashed while it was bound can be bound again.
- A storage in the program's own `ILockBytes` answers a call from within them, and after a crash in them.

`m11_typed_bstr_probe` allocates strings over freed memory that held 0xFF. An odd count of bytes is followed by three
zero bytes, and `VariantCopy` keeps the count; `PropVariantCopy` rounds it up to a whole unit. A string without a
source (`SysAllocStringByteLen(NULL, n)`, `SysAllocStringLen(NULL, n)`) has what the memory held, and its NUL.
