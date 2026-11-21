# D403. M9 Task 26: physical desktop fixes: children repainted after a parent erase, the clipboard offer waits for the keyboard (amends D366, D368)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D404
- **Superseded by:** —

**Context.** Task 26's physical desktop runs, with the user present on
COSMIC (`docs/m9-evidence/task26-physical-wayland`), found two faults. A
window's controls disappeared when it was resized. The clipboard exchange
with another client failed both ways: `wl-paste` printed the previous
selection, and minwine could not read `wl-copy`'s text.

**Decision: children repaint after their parent's whole client is
erased** (amends D366).
- *The fault.* A SetWindowPos that changes a window's size or frame sets
  its next paint to erase the whole client (D336). Without
  WS_CLIPCHILDREN, that erase paints over the children. The children were
  invalidated only when area was gained (`kick`), so shrinking left them
  blank. A restore from maximized is a shrink.
- *The fix.* Whenever the whole client is to be erased, the visible
  descendants are invalidated too, frames included (WM_NCPAINT, for a
  WS_EX_CLIENTEDGE edge). Windows keeps them visible across such a
  resize. A reproduction (maximize, then restore) showed the edit and the
  button blank before and drawn after.
- *No regression:* the window, message, GDI, DPI and focus cases' traces
  are unchanged.

**Decision: the clipboard offer waits for the keyboard focus** (amends
D368).
- *The fault.* The compositor ignores `wl_data_device.set_selection`
  without an input serial of the focused client.
  - minwine offered the clipboard at CloseClipboard. A program that sets
    it right after creating its window did so before the compositor's
    `wl_keyboard.enter`, with serial 0: COSMIC ignored it.
  - SDL keeps its own data source as the selection until the compositor
    cancels it, which a refused source never is. It then answers every
    clipboard read from that source instead of receiving the other
    client's offer.
  - So both directions failed.
- *The fix.*
  - The NT layer's input state has `keyboard`: one of the process's
    surfaces holds the compositor's keyboard focus (its last focus event
    was a gain). `native` is not that: it starts true by D367's startup
    rule.
  - Without the keyboard, CloseClipboard keeps the offer as `deferred`
    and logs the `clipboard-unfocused-set` restriction once.
  - The offer is made when the process next has the keyboard, at its
    next message retrieval, with the focus's serial.
  - A newer selection from another client drops a deferred offer, so the
    user's later copy is not overwritten.
- *Verified* both ways with `wl-paste` and `wl-copy`, by the user and by a
  script (`clipboard-*-trace.txt`).
- *What stays.* D376's rows: the selection is seen only while focused, and
  it is gone after the owner exits (no clipboard keeper, the user's
  choice, D400).

**Still open.**
- When window B creates a child, the activation moves to window A
  (`act-create-child-trace`, then `act-setfocus-child-trace`). It shows on
  every run, unlocked or not, and the fixture counts it as noise. It looks
  like a compositor focus answer minwine takes as the user's choice
  (D377); it is to be investigated.
- The dropped combo box's look needs a click (Task 28).

**Amends D366** (children repaint after a parent's whole client is erased)
**and D368** (the offer waits for the keyboard focus).
