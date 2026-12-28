# D378. M9 Task 26: RegisterDragDrop needs OLE initialized in the process, and property atoms (amends D373)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** D1499
- **Superseded by:** —

**Context.** D373 read focus probe run r3's `dd-registerdragdrop-coinit
0x8007000e` as "RegisterDragDrop needs OleInitialize" on the calling
thread. Task 21's com probe runs r3, r5 and r6 (`m9_com_probe`,
`ole-register-drag-coinit-only 0x0`) made the same call on a second thread
that had only CoInitialize while the main thread was OLE-initialized, and
Windows answered S_OK. The focus probe's process had never called
OleInitialize at that point. D366 made window property names atoms;
minwine had no atom table, and kernel32's global atom functions are
post-M9 rows of the ledger.

**Decision.**
- RegisterDragDrop needs OLE initialized somewhere in the process: while
  no thread's OleInitialize is in effect it answers E_OUTOFMEMORY (the
  focus probe); a thread with only CoInitialize may register while
  another thread is OLE-initialized (the com probe). The other checks
  keep D321's order (DRAGDROP_E_INVALIDHWND, E_INVALIDARG,
  CO_E_NOTINITIALIZED without an apartment), then this one, then
  DRAGDROP_E_ALREADYREGISTERED. RegisterDragDrop and RevokeDragDrop leave
  the last error as it was.
- Property names are atoms of a process atom table the runtime keeps with
  the windows (string atoms from 0xC000, compared case-insensitively, at
  most 255 characters, never deleted by RemoveProp: run r3
  `prop-get-after-remove 0 12345`). An integer atom names a property
  directly. When kernel32's global atom functions come (post-M9), they use
  this table, so GetProp by an atom GlobalAddAtom returned finds the
  property, as r3's `prop-get-by-atom` shows; until then r3's four lines
  that start from GlobalAddAtomW are not reproduced.
- EnumProps(Ex) passes properties newest first, a string atom's name in a
  buffer valid during the callback (ANSI for the A forms) and an integer
  atom as its value, and answers the callback's last value, -1 with no
  properties (Windows' documentation).

**Amends D373:** "needs OleInitialize" is process-wide, not per thread.

**Rules out:** a per-thread OleInitialize requirement for RegisterDragDrop;
a second atom table for window properties.
