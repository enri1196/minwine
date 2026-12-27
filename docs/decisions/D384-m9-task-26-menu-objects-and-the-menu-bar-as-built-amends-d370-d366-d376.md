# D384. M9 Task 26: menu objects and the menu bar as built (amends D370, D366, D376)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** D385, D1314
- **Superseded by:** —

**Context.** Slice 6a builds D370's menu objects, the system menu,
LoadMenuW and the menu bar. Under minwine, the `m9_focus_probe` output
matches native run r3 (run 44389690549) on every `menu-*` line outside
TrackPopupMenu, except two frame traces. Those two differ only by the
undocumented theme messages 0x91 to 0x94 that Windows sends while it
draws a themed menu bar.

The bar needs D366's native rectangle, which slice 3 had not built.
minwine has no text output yet: D335 left text and fonts out of GDI, and
D371's drawing helpers assume it.

**Decision: the objects.**
- *Handles.* Menus live in their own table, not in D369's cursor and icon
  table. A handle has the same shape (`mark << 48 | generation << 16 |
  index + 1`) with mark 0x4D4E, so a destroyed menu's handle never
  becomes valid again.
- *Finding items.* An item named by command is searched in the menu and
  then in its submenus, depth first.
- *Values r3 shows that D370 did not spell out:*
  - GetMenuItemID past the end gives -1 with ERROR_INVALID_PARAMETER
    (`menu-id-out-of-range -1 87`).
  - GetMenuState, CheckMenuItem and EnableMenuItem give -1 for a missing
    item and set no error.
  - DeleteMenu, RemoveMenu and SetMenuDefaultItem answer FALSE for a
    missing item and set no error.
  - ModifyMenu, GetMenuStringW, GetMenuItemInfoW, SetMenuItemInfoW and
    CheckMenuRadioItem set ERROR_MENU_ITEM_NOT_FOUND.
  - CheckMenuRadioItem's three items must be in one menu.
  - SetMenu and DrawMenuBar end with last error 0 (`menu-setmenu 1 0`).
- *The system menu's items* show bit 0x20000000 in GetMenuState for
  restore, minimize, maximize and close, the items with a system bitmap
  (`menu-system-items`). minwine shows the bit there and nowhere else.
  GetMenuItemInfoW's fType does not include it. The strings are an en-US
  Windows' (D371).
- *Replacing an item.* ModifyMenu replaces the whole item, and a submenu
  the item opened is destroyed (Windows documentation). SetMenuItemInfoW
  changes only the fields in its mask.
- *Creating a window.*
  - A top-level window's hMenu must be a menu, else
    ERROR_INVALID_MENU_HANDLE.
  - A top-level window created without one gets its class's lpszMenuName,
    loaded from the class's module (Windows documentation of WNDCLASS).
  - DestroyWindow destroys the window's current menu bar and its system
    menu copy.
- *Left out.* MENUITEMINFOA, GetMenuStringA and LoadMenuIndirect are not
  exported: no target imports them. AppendMenuA, InsertMenuA, ModifyMenuA
  and LoadMenuA are.

**Decision: the native rectangle as built** (amends D366).
- A top-level window's SDL window and frame cover its client plus the
  menu bar's band above it. The band is SM_CYMENU at the window's DPI (20
  pixels at 96 DPI: a 19-pixel bar and a 1-pixel line, `menu-barinfo-height
  19`). It exists while the window has a menu bar and is not minimized.
- The client sits at (0, band) in the frame:
  - children and client DCs are offset by it;
  - a top-level window's client DC is clipped to its client;
  - a compositor size less the band is the client's size, and the size
    asked of the compositor is the client's plus the band.
- *Window DCs.* GetWindowDC of a top-level window starts at the window
  rectangle as on Windows and is clipped to the native rectangle, so its
  caption and borders, which the compositor draws, take no pixels (D366).
- *Not built yet.* D366 also puts the client edge and the window's own
  scroll bars in the native rectangle. They stay inside the client until
  slice 7 needs them.

**Decision: the bar.**
- DefWindowProc's WM_NCPAINT paints the bar through the window DC: the
  bar in COLOR_MENUBAR and the line under it in COLOR_WINDOW.
- *No item text yet.* Item text is not drawn, because minwine has no text
  output. The runtime logs the restriction `menu-text absent` once (a new
  row of D376's matrix).
- *Estimated item widths.* GetMenuBarInfo's item rectangles come from a
  layout that estimates each item: its visible characters (up to a tab,
  `&` prefixes dropped) at 7 pixels each, plus 6 pixels on either side.
  Text metrics will replace the estimate.
- *One row.* The bar is laid out in one row; it does not wrap into more
  rows.
- *OBJID_SYSMENU* is ERROR_NOT_SUPPORTED: its rectangle is in the
  caption, which the compositor draws.
- *Theme messages.* minwine does not send the theme messages 0x91 to 0x94;
  the fixture leaves them out of its comparisons.

The new row of D376's matrix:

| Row | Kind | What minwine does | Decision |
|---|---|---|---|
| `menu-text`: menu item text | Absent (minwine) | The bar and its items are laid out and painted without text until minwine has text output | D384 |

**Amends D370** (the table and the values above), **D366** (the native
rectangle as built, window DCs) **and D376** (the `menu-text` row).
