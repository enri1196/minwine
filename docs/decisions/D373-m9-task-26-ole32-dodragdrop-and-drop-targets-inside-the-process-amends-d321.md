# D373. M9 Task 26: ole32 DoDragDrop and drop targets inside the process (amends D321)

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D378, D399, D449
- **Superseded by:** —

**Context.** The ledger gives Task 26 ole32's `DoDragDrop`; D321 provided
RegisterDragDrop and RevokeDragDrop with a process table of drop targets.
Native runs r1 and r3 of `m9_focus_probe` (runs 44387504010 and
44389690549) called DoDragDrop with a probe IDropSource and IDataObject:
r1 showed that the loop waits for real mouse or keyboard input, r3 drove it
with posted WM_MOUSEMOVE and VK_ESCAPE (`dd-*`). The pinned SDL 3.4.20 has
drop events for data dropped on a window but no API to start a drag from
one.

**Decision: the rules from r3.**
- DoDragDrop without OLE initialized, or with only CoInitialize, is
  CO_E_NOTINITIALIZED (0x800401F0) and calls nothing; RegisterDragDrop after
  only CoInitialize is E_OUTOFMEMORY (0x8007000E), as on Windows; a NULL
  data object or source is E_INVALIDARG with the effect left untouched.
- RegisterDragDrop stores the target as the window property
  `OleDropTargetInterface` (D366's properties; `dd-prop-droptarget`), and
  RevokeDragDrop removes it; D321's process table moves onto the property,
  so GetProp sees what OLE registered, as it does on Windows.

**Amends D321:** RegisterDragDrop needs OleInitialize; D321 accepted an
apartment from CoInitialize alone, which r3 shows Windows refuses
(`dd-registerdragdrop-coinit 0x8007000e`). The property replaces ole32's
own table.
- The loop asks the source QueryContinueDrag (fEscapePressed, key state)
  for each input it retrieves, and GiveFeedback after each target answer;
  DRAGDROP_S_CANCEL (0x40101) and DRAGDROP_S_DROP (0x40100) end it, and
  the returned effect is the last target's (0 with no target). It calls the
  data object's EnumFormatEtc and QueryGetData at the start (r3's trace);
  the many other QueryInterface, GetData and SetData calls r3 shows come
  from the shell's drag-image helper and are not made by minwine.

**Decision: the loop on Wayland.** DoDragDrop runs on the calling thread
with the capture on a hidden internal window of the thread, retrieving the
thread's mouse and keyboard messages (Task 28 and Task 27 deliver them):
- A drag starts with a button already down, so Wayland's implicit grab
  keeps sending pointer motion to the surface where it was pressed, with
  coordinates relative to that surface even outside it. The loop turns
  them into screen points with that toplevel's logical position (D340) and
  asks WindowFromPoint (D366) for a target: windows of the same toplevel
  and its children, and of popups, can be targets. Other toplevels of the
  process cannot be found reliably, since Wayland gives no toplevel
  positions; points outside the starting toplevel get DROPEFFECT_NONE.
- Targets are called in the target window's apartment as COM requires
  (D320's cross-apartment calls for another thread's target).
- *Out of the process* nothing is dragged: SDL offers no drag source, so
  another client never sees a minwine drag; the restriction matrix (D376)
  lists it. Data dropped on a minwine window by another client
  (`SDL_EVENT_DROP_*`) is not delivered to IDropTarget in this task (no
  target needs it and the ledger does not ask for it).

**Rules out:** answering DRAGDROP_S_DROP for a drop no target received;
starting a Wayland drag outside SDL; reproducing the shell's drag-image
traffic.
