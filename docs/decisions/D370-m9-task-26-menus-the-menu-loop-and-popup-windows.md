# D370. M9 Task 26: menus, the menu loop and popup windows

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D384, D386, D411, D446
- **Superseded by:** —

**Context.** D365 put menus, combo-box drop-downs and tooltips in SDL popup
windows (`xdg_popup`) and ruled out drawing menus only inside the owner's
frame. Native run r3 of `m9_focus_probe` (run 44389690549) traced the
`menu-*` family: item queries and changes, the menu bar, the system menu,
and TrackPopupMenu driven by posted keys, a posted WM_CANCELMODE and
EndMenu from a timer. The pinned SDL 3.4.20 source shows that SDL makes
popup windows without an `xdg_popup` grab and turns `popup_done` into a
close request.

**Decision: menu objects.** A menu is a USER object (D369's table): a
list of items, each with type and state bits, an id, a string (UTF-16), an
optional submenu, bitmaps, item data, and MENUINFO (style, max height,
background, data). The rules are r3's lines:
- AppendMenu, InsertMenu(Item), ModifyMenu, DeleteMenu, RemoveMenu,
  CheckMenuItem, CheckMenuRadioItem, EnableMenuItem, SetMenuDefaultItem,
  SetMenuItemBitmaps, Get/SetMenuItemInfoW, Get/SetMenuInfo, GetMenuState,
  GetMenuStringW, GetMenuItemCount, GetMenuItemID and GetSubMenu keep the
  state `menu-items-*` shows (an MF_STRING item with a NULL string is a
  separator, 0x803; GetMenuState of a submenu item is its item count in the
  high byte with MF_POPUP; radio checks set MFT_RADIOCHECK; one default item
  per menu, MFS_DEFAULT). Errors: a bad menu ERROR_INVALID_MENU_HANDLE
  (1401), a missing item ERROR_MENU_ITEM_NOT_FOUND (1456) where r3 shows
  it and a bare failure where it does not (`menu-delete-missing 0 12345`),
  a bad cbSize ERROR_INVALID_PARAMETER.
- DestroyMenu destroys its submenus; RemoveMenu detaches a submenu without
  destroying it (`menu-ismenu-removed-popup 1`). A window's menu bar and
  its submenus are destroyed with the window (`menu-ismenu-*-after-window`).
- *System menu.* GetSystemMenu(FALSE) gives the window's copy of the
  standard seven items (`menu-system-items`), the same handle each time;
  GetSystemMenu(TRUE) reverts and returns 0; a child has none. Its
  commands go to WM_SYSCOMMAND.
- LoadMenuW reads RT_MENU templates (both formats); a missing one is
  ERROR_RESOURCE_DATA_NOT_FOUND.

**Decision: the menu bar** is drawn by minwine inside the window's native
rectangle (D366): SetMenu and DrawMenuBar recompute the frame with
SetWindowPos(SWP_FRAMECHANGED | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER |
SWP_NOACTIVATE) (`menu-setmenu-trace` 0x37), WM_NCCALCSIZE takes the bar's
height from the client (19 pixels plus a 1-pixel line at 96 DPI,
`menu-barinfo-height 19`, `menu-setmenu-client-height-change -20`), and
DefWindowProc's WM_NCPAINT draws it with the system colours and font
(D343's metrics). SetMenu of a child is ERROR_CHILD_WINDOW_MENU (1436).
GetMenuBarInfo answers for the bar (OBJID_MENU) and its items. Clicking and
keyboard access to the bar (F10, Alt and mnemonics) open the same menu
loop below once Task 27 and Task 28 deliver the input; their routing is
theirs.

**Decision: the menu loop.** TrackPopupMenu(Ex) runs a modal loop on the
calling thread, as Windows does, inside user32:
- It sends WM_ENTERMENULOOP(TRUE), WM_INITMENU and WM_INITMENUPOPUP
  (unless TPM_NONOTIFY), sets the capture to the owner window, creates the
  menu window, and retrieves the thread's messages itself: keys move the
  selection (WM_MENUSELECT for each item reached, skipping separators;
  disabled items can be selected but not chosen: Enter on one ends the loop
  with 0, `menu-track-returncmd-down2-enter`), letters choose by mnemonic,
  Escape cancels, a posted WM_CANCELMODE or EndMenu ends it, other
  messages are dispatched, and an empty queue sends WM_ENTERIDLE(MSGF_MENU)
  to the owner unless TPM_NONOTIFY (`menu-track-trace-timer-only`). It
  ends with WM_CAPTURECHANGED(0), WM_UNINITMENUPOPUP, WM_MENUSELECT(0,
  0xFFFF) and WM_EXITMENULOOP; with TPM_RETURNCMD it returns the chosen id
  (0 for none), otherwise it returns TRUE and posts WM_COMMAND (or
  WM_MENUCOMMAND with MNS_NOTIFYBYPOS) after the loop
  (`menu-track-trace-command-down-enter`). A bad menu is 1401, a NULL or
  bad window 1400, a bad TPMPARAMS size 87.
- The focus and activation stay on the owner (`menu-window-active A`,
  `menu-window-focus A`).
- *The menu window* is a window of class `#32768` with style 0x94800000,
  extended style 0x189, no parent or owner, on the calling thread, at the
  point given in screen coordinates adjusted by TPM_* alignment flags and
  kept inside the monitor's work area (`menu-window-*`). Submenus open as
  further `#32768` windows. The class is user32's own (`ctl-classinfo-menu`).

**Decision: popups on Wayland.**
- A menu window, a combo box's drop-down list (`ComboLBox`, D371) and a
  tooltip (when comctl32 makes one) get an SDL popup window
  (`SDL_CreatePopupWindow` with `SDL_WINDOW_POPUP_MENU`, or
  `SDL_WINDOW_TOOLTIP`), parented to the SDL toplevel of the window whose
  input started it (the owner, or the top-level ancestor of the combo box).
  Their logical position is in screen coordinates as on Windows; the popup
  is placed at that position less the parent toplevel's logical position
  (D340's views), and the compositor may slide or flip it to keep it on
  the output, which shows up as a different native position than the
  logical one, kept apart (D341's rule for compositor answers).
- *Closing.* SDL takes no popup grab, so the compositor does not close a
  popup on an outside click. The loop closes it on what it can see: a
  button press on any of the process's surfaces outside the menu windows
  (the press is then not delivered, as Windows' menu eats it), the loss of
  the native keyboard focus by the owner's toplevel (another client was
  chosen, D367, which ends the loop as Windows' deactivation does), a
  `popup_done` close request, Escape, WM_CANCELMODE and EndMenu. A click on
  another client's surface is seen only through that focus loss.
- *Input.* SDL keeps the native keyboard focus on the parent toplevel and
  gives the popup menu SDL's internal focus; minwine routes keys to the
  menu loop, which owns them while it runs (the capture is on the owner, as
  in r3).
- *Painting.* The popup's frame is its own (it is a top-level window in
  Windows' model), drawn by user32's menu window procedure with the menu
  colours and font, presented like any frame (D337).

**Rules out:** an `xdg_popup` for anything but menus, drop-downs and
tooltips; drawing a menu clipped to the owner's frame; a forced keyboard
grab; closing a menu on a guess about other clients' input.
