# D386. M9 Task 26: popup menus, system classes and the menu loop as built (amends D370, D371)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** D411, D430, D446
- **Superseded by:** —

**Context.** Slice 6b builds D370's TrackPopupMenu loop and the `#32768`
menu window, shown as an SDL popup. The `m9_focus_probe` output under
minwine now matches native run r3 (run 44389690549) on:
- every `menu-track-*` line;
- `menu-window-*` but its size;
- `ctl-classinfo-menu`.

The traces differ only by the undocumented theme messages 0x93 and 0x94.

On the COSMIC desktop a demo program opened a menu over its window. The
popup showed past the window's edge, with its labels, an accelerator, a
check mark, a separator, a grayed item and the keyboard's selection.

**Decision: system classes** (amends D371 as built).
- user32 now has a DllMain. At process attach it registers its system
  classes through op::REGISTER with flag 2. This slice registers only
  `#32768`, with r3's class data (style 0x20808, 24 extra bytes, no cursor,
  brush COLOR_MENU + 1); slice 7 adds the controls' classes.
- A system class has no instance and is found by any module.
- The program's own classes are searched first, then the system classes.
- A `#n` name has the integer atom n (32768).
- A system class cannot be unregistered: ERROR_ACCESS_DENIED.

**Decision: the menu window.**
- *Creation.* TrackPopupMenu creates the window with r3's styles (0x94800000
  once shown, extended 0x189), no parent and no owner, and shows it with
  SW_SHOWNA. The activation, focus and capture stay with the owner.
- *Position.* The point is moved by TPM_CENTERALIGN, TPM_RIGHTALIGN,
  TPM_VCENTERALIGN and TPM_BOTTOMALIGN, then kept in its monitor's work
  area. Where the menu does not fit, it flips to the other side of the
  point, else it is pushed back inside. TPMPARAMS is checked (cbSize 20)
  but its exclusion rectangle is not used.
- *The SDL popup.* While its thread tracks a menu, the window is an SDL
  popup menu of the owner's toplevel, placed at its screen position less
  that toplevel's native rectangle (in the parent's logical units).
  - It is created *not focusable*. A shown popup menu otherwise takes SDL's
    keyboard focus, which the owner would see as a focus loss. The keys go
    to the menu loop, as D370 says.
  - SDL destroys a popup with its parent, so `sys` forgets the parent's
    popups when the parent goes.
- *Its frame.* A popup has no compositor frame, so its native rectangle is
  its whole window rectangle (`own_frame`): minwine draws the 3-pixel
  frame of its styles.
- *Size.* A row is 22 pixels at 96 DPI, or the font's height plus 6 when
  that is taller; a separator is 9.
  - r3's three items made a 140 by 72 window: three rows of 22 plus the
    frame.
  - Columns: 32 pixels for the check mark; the labels; a 24-pixel gap
    before the accelerators (the text after a tab); then 61 pixels on the
    right for the submenu arrow. The 61 was fitted to r3's 140 using
    Segoe UI's widths.
  - With the installed fonts the window may be a few pixels larger than
    Windows': 144 by 78 here.
- *Painting.* The window's procedure is user32's. It asks the host to
  paint through the window DC:
  - the menu colour, inside a 1-pixel COLOR_BTNSHADOW border;
  - the selected item in COLOR_MENUHILIGHT, with COLOR_HIGHLIGHTTEXT;
  - grayed items in COLOR_GRAYTEXT;
  - separators as an etched line;
  - check marks and the submenu arrow as text (✓, ● for a radio check, ▸),
    not Windows' OBM bitmaps.
- *Its procedure* also answers WM_MOUSEACTIVATE with MA_NOACTIVATE. A close
  request (the compositor's `popup_done`, which SDL turns into WM_CLOSE)
  ends the menu.

**Decision: the loop** (D370's, with these details).
- *Keys.* The loop reads WM_KEYDOWN itself. TranslateMessage and keyboard
  layouts are Task 27's, so letters and digits match mnemonics by their
  virtual-key code.
  - A single match is chosen, if it is enabled.
  - With no `&` mnemonics, an item's first letter counts (r3: 'G' chose
    "Gamma").
  - Key-ups and characters are consumed.
- *Idle.* WM_ENTERIDLE(MSGF_MENU, menu window) is sent once each time the
  queue becomes empty.
- *Waiting.* The loop waits 100 ms at a time and checks whether the menu
  was ended, so EndMenu from another place and a focus change need no
  message.
- *Quitting.* WM_QUIT is posted again and ends the loop.
- *Ending a menu.* A menu ends on:
  - Enter;
  - Escape;
  - EndMenu;
  - WM_CANCELMODE (DefWindowProc's WM_CANCELMODE now also calls EndMenu);
  - the native focus going to another of the process's toplevels;
  - the process losing the native focus;
  - the popup's close request.
- *Messages at the end.*
  - WM_CAPTURECHANGED reaches the owner only when it still holds the
    capture (WM_CANCELMODE released it already).
  - WM_MENUSELECT(0, 0xFFFF) is sent even under TPM_NONOTIFY, as r3 shows.
- *The result.* The loop ends with last error 0 and returns the command
  under TPM_RETURNCMD. Otherwise it posts WM_COMMAND, or WM_MENUCOMMAND
  under MNS_NOTIFYBYPOS.
- *One menu per thread.* A second TrackPopupMenu on a thread is
  ERROR_POPUP_ALREADY_ACTIVE (1446).

**Not built:**
- submenus: Enter on a submenu item opens nothing;
- the system menu's commands as WM_SYSCOMMAND;
- the mouse, which is Task 28's;
- TPMPARAMS' exclusion rectangle.

**Fix.** FillRect with a `COLOR_* + 1` brush now converts the system
colour from a COLORREF to RGB, as brushes do. Task 24's grays were
unaffected; COLOR_HIGHLIGHT came out with its red and blue swapped.

**Differences kept** (for the fixture's rules):
- the theme messages 0x91 to 0x94;
- the menu window's size, which depends on the installed font;
- `menu-destroy-window-trace`: there r3 sends A no deactivation, while
  minwine deactivates the active window it destroys as in
  `act-destroy-active`. r3 shows no state line before it to explain the
  difference.

**Amends D370** (the details above) **and D371** (system classes as
built: a DllMain registers them).
