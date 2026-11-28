# D365. M9 Task 26: scope, the child-window model and the user's standing approvals

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D430, D435
- **Superseded by:** —

**Decision.** Task 26 covers its 36 ledger rows (35 user32 and ole32
`DoDragDrop`), the user32 groups that are plainly Task 26's, the
dialog manager with MessageBox and the user32 built-in controls, and a
new `comctl32.dll` guest DLL with the comctl32 functions the targets
import. Win32 child windows are host-side windows drawn inside their
top-level window's frame; menus, drop-downs and tooltips are SDL popup
windows; owned and dialog windows are SDL toplevels with a transient
parent. The user made these calls on 2026-11-18, before any code, and
also granted a standing approval for this task's native runs and for
physical-desktop runs that need no hands.

**Scope, in detail** (from `target/m9/task-26/targets-missing-imports.tsv`,
regenerated from Task 22's copies of the targets with
`x86_64-w64-mingw32-objdump -p`: 349 user32, ole32, imm32 and comctl32
imports, 240 of them missing at `cf9914e`):

- *The ledger's 36 rows:* menus (`AppendMenuA/W`, `CreatePopupMenu`,
  `DestroyMenu`, `TrackPopupMenu(Ex)`), focus and activation
  (`AttachThreadInput`, `Get/SetActiveWindow`, `Get/SetFocus`,
  `Get/SetForegroundWindow`), capture (`Get/SetCapture`,
  `ReleaseCapture`), the clipboard (eleven functions), cursors and icons
  (`LoadCursorA/W`, `LoadIconA/W`, `Get/SetCursor`, `DestroyCursor`,
  `DestroyIcon`) and `DoDragDrop`.
- *Window relations and activation:* `GetWindow`, `GetAncestor`,
  `IsChild`, `EnumChildWindows`, `EnumThreadWindows`, `FindWindow(Ex)W`,
  `GetLastActivePopup`, `BringWindowToTop`, `AllowSetForegroundWindow`,
  `FlashWindowEx`, `WindowFromPoint` (Task 25 left it here),
  `ChildWindowFromPointEx`, `WindowFromDC`, `GetWindowInfo`,
  `GetClassNameA/W`, `GetClassInfoExW`, `LockWindowUpdate`.
- *Window properties:* `Get/Set/RemovePropW`.
- *Clipboard extras:* the format listeners, the viewer chain,
  `GetClipboardFormatNameA`, `GetClipboardSequenceNumber`.
- *Cursors, icons and images:* `LoadImageW`, `CopyImage`,
  `CreateIconIndirect`, `CreateIconFromResource`, `GetIconInfo`,
  `DrawIconEx`, `ShowCursor`, `LoadBitmapW`.
- *The caret* and *the menu functions* the targets import (menu bars,
  item queries and changes, system menu, `LoadMenuW`).
- *Dialogs and controls:* the dialog functions (`DialogBox*`,
  `CreateDialog*`, `EndDialog`, `IsDialogMessageW`), the dialog-item
  helpers, `MessageBoxA/W`, the scroll-bar functions, the drawing helpers
  (`DrawEdge`, `DrawFocusRect`, `DrawFrameControl`, `DrawText(Ex)W`,
  `FrameRect`, `GetSysColor(Brush)`), `LoadStringA/W`; and the built-in
  classes Button, Static, Edit, ListBox, ComboBox and ScrollBar, to the
  extent the targets' dialogs use them.
- *comctl32:* a new guest DLL, preferred base `0x3FF8_1100_0000` (the next
  slot after shcore's in `docs/abi.md`), with `InitCommonControlsEx`, the
  `ImageList_*` functions the targets import, `_TrackMouseEvent` only as a
  forwarder once Task 28 implements `TrackMouseEvent`, and
  `CreatePropertySheetPageW` as far as the property sheet the target uses
  needs.
- *Cheap helpers no task owns:* the rectangle helpers, the `Char*`/`IsChar*`
  and OEM conversions, `wsprintfW`, `RegisterWindowMessageA/W`,
  `MessageBeep`.

**Boundaries.**
- `SetCapture`, `GetCapture` and `ReleaseCapture` record the capture
  window and send WM_CAPTURECHANGED, which menus and buttons need; pointer
  confinement, relative mode and the mouse messages capture routes are
  Task 28's.
- Keyboard state, translation, accelerators and IME (`Imm*`) are Task
  27's; `GetCursorPos`, `SetCursorPos`, `ClipCursor`, `TrackMouseEvent`,
  `SendInput` and raw input are Task 28's.
- Left out (no owner yet, to be raised when a target reaches them): window
  hooks (`SetWindowsHookExW`, `CallNextHookEx`, `UnhookWindowsHookEx`),
  DDE, `NotifyWinEvent`, `SetWindowRgn`, `SetLayeredWindowAttributes`,
  `RegisterDeviceNotificationW`, `ChangeWindowMessageFilterEx` and ole32
  `PropVariantClear`. A missing static import keeps its logging thunk.

**The child-window model.** A WS_CHILD window is a window record with a
parent and a position in its parent's client area; it has no SDL window.
It paints into its top-level ancestor's frame, clipped to its parent's
client and to its siblings by z-order (WS_CLIPSIBLINGS,
WS_CLIPCHILDREN). Menus, combo-box drop-downs and tooltips are SDL popup
windows (`xdg_popup`) attached to the owner's surface, the only Wayland
surfaces that may extend past the owner and close on an outside click. An
owned top-level window (a dialog, an owned WS_POPUP) is its own SDL
toplevel with the owner's as transient parent, and modal while its owner
is disabled. The details (painting, clipping, hit-testing, activation)
are later Task 26 decisions; this one rules out a native toplevel for a
child window, and drawing menus only inside the owner's frame.

**Standing approvals (the user, 2026-11-18).**
- *Native runs.* This task's probe and fixture runs may push `master` and
  dispatch `m9-inherit-windows` without asking each time; each run is
  reported and filed unedited under `docs/m9-evidence/task26-*`.
- *The physical desktop.* Runs on the physical COSMIC desktop that need no
  input (windows appear, the clipboard changes) may run at any time; steps
  that need the user's hands (focus traversal by keyboard, an outside
  click, a drag) are asked for first.

**Rules out.** A success stub for anything in scope; a native toplevel as a
Win32 child window; Wine or ReactOS code for the controls or the dialog
manager (D1): their behaviour comes from Windows documentation and native
probe runs.
