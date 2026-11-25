# D446. M9 Task 28: menus by mouse: the bar click, popup hit testing, cascades and the dismissing click (amends D370, D386, D412, D415, D430)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Notepad++ 8.9.9 under minwine ignored every click on its
menu bar (bug report from the Task 46 session, 2026-11-25). D430 decided
that a press on the menu bar runs the menu loop, but it was never built:
- DefWindowProc's WM_NCLBUTTONDOWN handled only the scroll bars.
- Neither loop read the mouse. The bar's keyboard loop (D412, D415) and
  TrackPopupMenu's loop (D370, D386) dispatched every pointer message to
  the owner, which holds the capture.
- Neither loop opened a cascade.

Native run r4 (run 45704776404 from 5d88436, families `menubar` and
`popupmenu`, filed in docs/m9-evidence/task28-mouse-probe-r4-windows)
drove both loops with injected clicks, hovers and drags. Window M has the
bar File (Open, Save, separator, Recent > (One, Two), Gray (grayed),
Exit), Edit and Help (a command). P is TrackPopupMenu's menu: One, Two,
Gray, separator, Sub > (S1, S2). B is another window of the process.

**Decision: the press on the bar.**
- DefWindowProc's WM_NCLBUTTONDOWN with HTMENU sends
  WM_SYSCOMMAND(SC_MOUSEMENU | HTMENU, the screen point), shown as
  `M.ncldown:0x5` then `M.syscmd:0xf090+5`.
- DefWindowProc's SC_MOUSEMENU runs the bar's loop from that point.
- The loop starts as D415's does (`entermenu:0`, `initmenu:bar`), with
  the bar item under the point selected.
- A bar item with a submenu opens it at once, with no item selected
  (`menusel:0x0,0x8090,bar initpopup:file,0,0`).
- A command item on the bar is only selected (`menusel:0x78,0x8080,bar`).
  Releasing the button over it chooses it: WM_COMMAND after the loop
  (`mm-click-help ... exitmenu:0 ... cmd:0x78`). Releasing it anywhere
  else ends the loop with nothing chosen (`mm-press-help-release-client`).
- A right press on the bar starts nothing: `mm-rclick-file` shows only
  `ncrdown` and `ncrup`.

**Decision: the pointer in both loops.**
- The loops read the pointer's messages themselves, by the screen point
  of each message (MSG.pt). They dispatch none of them, with one
  exception: the right button's release, below.
- *Selection by MF_MOUSESELECT.* A selection the pointer makes sends
  WM_MENUSELECT with MF_MOUSESELECT (0x8000) added to D412's flags. Over a
  popup item: `menusel:0x64,0x8080,file`. Over a disabled item:
  `menusel:0x66,0x8081,file`. Over a separator, the id is 0 with
  MF_SEPARATOR, grayed and disabled, and no MF_HILITE:
  `menusel:0x0,0x8803,file`. Over a submenu item: `0x8090`.
  Selections the keyboard makes keep D412's flags without
  MF_MOUSESELECT, for example after Escape: `menusel:0x0,0x90,bar`.
- *Moving over the bar with a popup open* closes that popup
  (WM_UNINITMENUPOPUP). The old item is selected again, then the new one,
  and its popup opens: `uninitpopup:file menusel:0x0,0x8090,bar
  menusel:0x1,0x8090,bar initpopup:edit,1,0`.
- *Moving off every menu* (into the client, for example) selects the
  open popup's bar item again (`menusel:0x0,0x8090,bar`). The popup stays
  open. A TrackPopupMenu popup keeps its selection.
- *A cascade* opens when its item has been hovered for
  SPI_GETMENUSHOWDELAY (400 ms, r4 `menu-show-delay 400`), or at once on
  a press over the item. It opens with WM_INITMENUPOPUP(submenu, position,
  0) and no item selected (`initpopup:recent,3,0`, `initpopup:sub,4,0`).
  The loops keep a stack of open popups. Hit testing looks at the deepest
  popup first.
- *Releasing the left button over an enabled command item chooses it,*
  whatever press began the drag. The popups then close deepest first,
  and the loop ends as D370 and D415 end it:
  - the bar: `uninitpopup:recent uninitpopup:file capchg:0
    menusel:0x0,0xffff,0 exitmenu:0 cmd:0x83`;
  - TrackPopupMenu: `capchg:0 uninitpopup:P menusel:0x0,0xffff,0
    exitmenu:1`, with the result or WM_COMMAND
    (`pmm-press-two-drag-one-release 201`, `pmm-click-two-command`
    `cmd:0xca`).
- *Releasing over a disabled item, a separator or a submenu item*
  leaves the menu open (`left-open=1`).
- *A second press on the bar item whose popup is open* changed nothing in
  r4 (`mm-click-file-twice` traces as `mm-click-file`). That second press
  fell within the double-click time and rectangle, so minwine ignores
  such a press. A later press on that item ends the loop with nothing
  chosen. That case is Windows' documented toggle and was not probed.
- *The right button.* Without TPM_RIGHTBUTTON, and in the bar's loop,
  the right press is ignored. The right release goes to the owner as
  ordinary input (`M.rup` then DefWindowProc's `M.ctxmenu`), and the menu
  stays open (`pmm-rclick-two`, `mm-click-file-rclick-open`). With
  TPM_RIGHTBUTTON, the right button chooses as the left does
  (`pmm-rclick-two-rightbutton 202`).
- *Escape* closes only the deepest popup. The bar's loop then selects
  its parent item again with D412's flags: `uninitpopup:recent
  menusel:0x3,0x90,file`, then `uninitpopup:file menusel:0x0,0x90,bar`.
  TrackPopupMenu's loop does the same down to its own popup:
  `uninitpopup:sub menusel:0x4,0x90,P`. A further Escape ends the loop as
  D386 and D415 end it.
- *Keyboard in a cascade* (Windows' documented menu keys; r4 did not
  probe them):
  - Right on a submenu item opens the cascade with its first item
    selected.
  - Left closes the deepest cascade.
  - Right on a command item, and Left in the first popup, move along the
    bar as D415 does (r3 `mb-alt-f-right-esc`).

**Decision: the click that ends a menu.**
- A press outside every popup and the bar ends the loop with nothing
  chosen. The popups close, and the capture goes (`capchg:0`).
- *The press is not eaten.* It reaches the window under the point as if
  no menu had been there:
  - over M's client: `M.ldown:0x1,300,170 ... M.lup`;
  - over the process's other window B: `B.mact`, B's activation and
    `B.ldown` (`mm-click-file-click-b`, `pmm-click-b`, `fg=B`).
- The loop read that press under its capture (D430), so the press it
  removed was routed to the owner. Window-bridge operation 107 gains
  selector **REPLAY** (9), with `[button]`. It queues the press again as
  a new pointer record of the current cursor point:
  - routed as D430 routes a record, now that the capture is gone, to the
    top-level surface under the pointer;
  - placed ahead of the rest of that thread's input;
  - leaving the button state, the double-click state and the time as
    the first record set them.
- A press on another client's surface never reaches the process (Wayland
  delivers nothing there, D430). The compositor's `popup_done` already
  ends the menu through WM_CLOSE (D386).

**Decision: hit testing.** Window-bridge operation 100 (MENU) gains two selectors:
- **POPUP_ITEM_AT** (33), with `[window, menu, x, y]`: the item of popup
  menu window `window` at screen point (x, y), by D386's popup layout,
  or -1.
- **BAR_ITEM_AT** (34), with `[hwnd, x, y]`: the bar item of `hwnd` at
  screen point (x, y), by D370's bar spans, or -1.
- **ITEM_RECT** (35), with `[window, menu, item, RECT*]`: the screen
  rectangle of item `item` in popup menu window `window`, by the same
  layout, or 0 for a missing item. GetMenuItemRect needs the rectangle,
  not the item at a point.

user32 exports GetMenuItemRect and MenuItemFromPoint over the same
layouts. A bar item comes from GetMenuBarInfo and BAR_ITEM_AT. A popup
menu's item counts only while one of the process's menu loops shows the
menu in a `#32768` window; user32 keeps a table of those windows.

**Not reproduced.**
- The loops' WM_SETCURSOR(owner, HTCAPTION, 0) after WM_ENTERMENULOOP
  (`setcur:M,2,0x0`).
- WM_NCMOUSELEAVE as the loop takes the capture (`M.ncleave`).

These are cursor and tracking details that no target was seen to need.

**Amends D370 and D386** (TrackPopupMenu reads the pointer, opens
cascades and keeps a stack of popups), **D412 and D415** (the bar's loop
starts from a press too, reads the pointer, and opens cascades from the
keyboard), and **D430** (the press on the bar is built, and the click
that ends a menu is replayed through REPLAY).

**Rules out:**
- dispatching pointer messages inside a menu loop;
- eating the click that dismisses a menu;
- a menu loop on another thread.
