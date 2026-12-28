# D1496. M11: A COM server that an activation is in is not asked whether it can go (amends D1481)

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`CoFreeUnusedLibraries` asks a server's `DllCanUnloadNow` only when no activation is in the DLL. D1481 had the answer count
when no activation began since the question and none was in the DLL at the end. An activation that was in it before the
question can have made an object that the server had not counted when it was asked: it said `S_OK`, the activation ended, and
the DLL went away under the object.

Whether an activation is in the DLL, and how many there ever were, are read together under the lock under which an activation
begins. `DllCanUnloadNow` runs without it, as before. A server that is always busy is asked at a later call; Windows keeps a
server of the multithreaded apartment for minutes anyway. `CoFreeAllLibraries` unloads in any case, and an apartment's end uses
the same function as `CoFreeUnusedLibraries`.

Shown by `asked-meanwhile` of `m11_typed_combase`, whose server `m11_typed_unload_server.dll` holds both calls until the wrong
moment has come: the DLL before this unloads it every time, in both widths.
