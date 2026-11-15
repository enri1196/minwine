# D322. M9 Task 21: server DLLs, host apartments and table marshal data (amends D319, D320)

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Running the native probe (`tests/guest-progs/m9_com_probe.c`)
under minwine and comparing it line by line with native run r5
(`docs/m9-evidence/task21-com-probe-r5-windows/`) showed details D319 and
D320 got wrong. They are corrected here; the probe's own values are the
evidence, as before.

**Server DLLs (amends D319's "Unloading").** COM keeps one reference to
each server DLL for the process, not one per apartment: run r5's
`CoFreeUnusedLibraries` unloaded the server while combase's host STA (which
had loaded it for an earlier activation) lived. `CoFreeUnusedLibraries(Ex)`
asks every server DLL's `DllCanUnloadNow` and frees those that answer
`S_OK`. An STA's last `CoUninitialize` does the same (asking, not freeing
blindly: another apartment may hold objects); the MTA's end frees nothing
(run r5: the server stayed loaded after the MTA's last thread left).

**Host apartments (amends D319's "Threading models").** combase's host
STA and host main STA never become the application's main STA: an STA an
application thread makes while no application main STA lives becomes main
(run r5: a class without a threading model ran on the activating STA while
the host STA lived). A class without a threading model goes to the
application's main STA when there is one, else to the host main STA. The
MTA objects combase's MTA workers make keep the MTA alive while they live,
without making it visible as an implicit MTA beyond them (run r5:
`CoMarshalInterThreadInterfaceInStream` on an uninitialized thread was
`CO_E_NOTINITIALIZED` after such objects were released). An activation in
another apartment takes the server the caller resolved (its activation
context) with it, so a manifest's class works from any apartment (run r5:
`0x8007007E` for the missing DLL from the MTA, not `REGDB_E_CLASSNOTREG`).

**Marshal data and proxies (amends D320).** Table-strong marshal data keeps
its own reference to the object: after `CoDisconnectObject`, unmarshaling
it reconnects the object (run r5: both unmarshals succeeded after the
disconnection). A proxy used from another apartment is
`RPC_E_WRONG_THREAD` even for an interface it holds already. Shrinking the
HGLOBAL stream shrinks its HGLOBAL (`GlobalSize` follows `SetSize`) and
growing it reads zeros (run r5's garbage case is `RPC_E_INVALID_OBJREF`).

**Differences kept and recorded.**
- `CLSIDFromProgID` of a ProgID an activation context declares returns,
  on Windows, a CLSID that changes from run to run (runs r4 and r5), not
  the `comClass`'s; minwine returns the `comClass`'s CLSID, which
  activates the same class. Programs that compare it with the manifest's
  CLSID see a difference from Windows.
- Windows marshals IDropTarget with a built-in proxy (run r5); it is
  outside D320's subset, so a cross-apartment request for it is
  `E_NOINTERFACE` in minwine.
- The guest DLLs' development build turns a write through a NULL guest
  pointer into a guest-DLL panic (`STATUS_INTERNAL_ERROR`) instead of the
  access violation Windows raises; the release build (the native runs' and
  real programs') raises the access violation. This is guest_common's
  pointer helpers in debug builds, not COM's, and is reported, not changed
  here.
