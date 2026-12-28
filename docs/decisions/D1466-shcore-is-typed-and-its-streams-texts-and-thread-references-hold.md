# D1466. shcore is typed, and its streams, texts and thread references hold

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** shcore is converted as `docs/plans/typed-guest-dlls.md` says. The defects that this found are repaired, and
where native runs C37 to C40 (`docs/m11-evidence/typed/`) show another answer than ours, Windows' is taken but for the
list below. It amends D1324, which made these functions from Learn, and D1418.

**Types.** `Text` is a text of shcore's own with its length, in the memory that its receiver frees; `Owned<H>` closes a
file, a key, a module or a thread; `Unit` and `Registry` are the two widths of a text and the registry functions of each.
A memory stream is `Contents`, which its clones share, with a position in each `MemoryStream`.

**Races and memory, shown on the old DLL** (`m11_shcore_races`):
1. `CommandLineToArgvW` read the line twice, and wrote behind its block when another thread changed it in between.
2. `SHStrDup`, `SHRegSetPath` and the streams measured a text and then copied it with its end: a text that changed had
   none. A registry stream read one value and wrote another, and a file's stream had the name of another file.
3. After a bad address that the program catches there stayed: the bytes of `SHCreateMemStream`, the open file of
   `SHCreateStreamOnFileEx`, the first of two texts, the name for `Stat`, a clone, a thread's reference with its count.
   A read that faulted lost the bytes.
4. Each time shcore was loaded it took a TLS index and kept it: after 1087 times there were no more.
5. By reading, not shown: the creator of a thread could close the event which that thread was still to set.

**What differed from Windows, and is repaired.** `m11_shcore_repairs` has an example of each.
- *Memory streams.* D1418 read a run wrongly: a clone starts where its stream stands, not at the end. A read gives
  `S_FALSE` only when nothing is left; positions stay below 2 GB; `CopyTo` is one `Write` of all that is left; `Revert` and
  locks are `E_NOTIMPL`.
- *File streams.* `Stat` gives the name without its folder, and the attributes. Regions can be locked; there is no `Clone`.
  The modes that each of the two functions refuses are Windows'. `STGM_DELETEONRELEASE` does nothing; others may delete an
  open file unless it is exclusive.
- *Registry streams.* The last `Release` alone writes the value, always, as `REG_BINARY`, or deletes it when it is empty.
  Without a key `SHOpenRegStream` gives the one stream whose methods answer `E_NOTIMPL`.
- *Texts.* `IStream_WriteStr` stores the length in 16 bits. A text cut to its own width answers 0, and one that is
  missing faults; less room than none leaves an empty text.
- *Registry.* `SHDeleteKey` with an empty name deletes the key too; `SHRegGetIntW` takes no sign and no more than 19
  characters; `SHRegGetPath` takes a value of any type.
- *Threads.* `SHReleaseThreadRef` gives back what `CTF_THREAD_REF` gave the thread, not what `SHSetThreadRef` set. The two
  flags for COM together make no thread.
- *Scaling.* `GetProcessDpiAwareness` takes any handle of the own process.

**What stays different.**
- *Better on purpose.* Windows leaves a memory stream locked for good after a bad address, leaks as in 3, and has the races
  of 1 and 2 (C38): `m11_shcore_races` is minwine's promise, not Windows' behaviour. A file stream here answers an error
  where Windows answers success and does nothing: `SetSize` when it is for reading, a target of `CopyTo` that fails or
  takes nothing more (Windows asks that one for ever), a bad buffer. A read when it is for writing is
  `STG_E_ACCESSDENIED`, not `S_FALSE`. `FILE_FLAG_OVERLAPPED` in the place of attributes is left out: on Windows such a
  stream loses what is written.
- *Missing.* A file stream for writing with `STGM_TRANSACTED` is `STG_E_INVALIDFLAG`. The awareness of another process is
  `E_INVALIDARG`: it needs a question to that process. A memory stream has no `IMarshal` and no `IAgileObject`.
- *Not repaired, as on Windows.* A thread of `SHCreateThread` runs code of shcore, which nothing keeps loaded: unloading
  shcore meanwhile ends the program (C37).

**Locks.** A stream's position is locked before its bytes, never the other way. Under them only the process heap is called.
No memory of the program is touched under a lock, and no other DLL is called.

**Speed**, old and new in turns, x64: a read of 4 bytes from memory 18 to 24 ns, a write 18 to 22, a read of 4096 bytes 80
to 62, of 1 MB 145 to 18 µs; `CommandLineToArgvW` 83 to 113 ns, `SHAnsiToUnicode` 53 to 32. The code grew from 20,166 to
34,150 bytes in 64 bits and from 20,477 to 31,651 in 32.
