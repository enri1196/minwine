# D416. M9 Task 27: accelerator tables as built (amends D409)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** D409's tables and TranslateAccelerator are built as below.
Run r3 of `m9_keyboard_probe` (`docs/m9-evidence/task27-keyboard-probe-r3-windows`,
run 45013710640) traces the accel family again with the messages'
parameters, which r1 and r2 did not print; what it adds is marked r3. The
rest are minwine's choices.

**Decision: the table.**
- The host keeps the tables (`nt_layer::accels`), each an array of
  (fVirt, key, cmd) as given, under handles marked "AC" with a generation,
  as D370's menus. A table holds at most 32767 entries and a process at
  most 65535 tables; beyond either the create fails with
  ERROR_NOT_ENOUGH_MEMORY (8). A bad array pointer other than NULL gives
  ERROR_NOACCESS (998).
- Window-bridge operation **105 ACCEL** has four selectors: CREATE
  `[entries*, count]`, COPY `[table, buffer*, count]` (a NULL buffer: the
  count), DESTROY `[table]` and LOAD `[resource*, size]`. The ANSI forms
  convert in user32, through the same functions as D408's character
  messages: CreateAcceleratorTableA converts the key of each entry without
  FVIRTKEY from a byte of the system code page into a heap copy before
  CREATE; CopyAcceleratorTableA converts the copied keys back in the
  caller's buffer (a character the code page lacks becomes `?`).
- LOAD parses an RT_ACCELERATOR resource. Its 8-byte entries are (flags,
  key, cmd, padding), and flag 0x80 ends the table and is dropped. The key
  is kept as the resource holds it, and the resource is found by user32.
  The table is remembered by the address of the resource's data, which a
  loaded module keeps for its lifetime. Another LOAD of that address gives
  the same handle while the table lives (D409's choice). A resource with no
  entries gives NULL and ERROR_RESOURCE_DATA_NOT_FOUND (1812).

**Decision: TranslateAccelerator.**
- The order of checks: the MSG is read first (a NULL one faults, r2
  `ta-null-msg-exception`), then the window (NULL: 0, error untouched;
  bad: 1400), then the table (1403).
- The table is matched in user32 from a copy (heap, freed before
  returning), entry by entry, the first match winning. Shift, Ctrl and Alt
  are GetKeyState's high bits; the ANSI form converts a WM_CHAR's WPARAM to
  UTF-16 (D408) before comparing.
- *The command's menu.* The window's menu bar (none for a child window) is
  searched first: the bar's own items, then each submenu, to a depth of 8.
  When the command is found, WM_INITMENU(bar) is sent, then, for an item
  inside a submenu, WM_INITMENUPOPUP(that submenu, MAKELPARAM(its position
  in its parent, FALSE)) (r3 `ta-ctrl-s`: `initmenupopup:m,0,0`). When the
  bar does not have it and the window has WS_SYSMENU, the system menu is
  searched (only then is GetSystemMenu's copy made). When it is found
  there, WM_INITMENU(system menu) and WM_INITMENUPOPUP(system menu, 0) are
  sent, then WM_SYSCOMMAND. The high word is FALSE here too
  (r3 `ta-alt-f4-sc-close`: `initmenupopup:m,0,0`).
- *The popup's end* (r3). After the command, or after the menu messages
  when no command is sent, WM_UNINITMENUPOPUP(menu, 0) goes to the window
  for the popup that had WM_INITMENUPOPUP (`ta-ctrl-s`,
  `ta-ctrl-d-disabled`, `ta-alt-f4-sc-close`: `uninitpopup:m` last). None
  follows an item of the bar itself (`ta-ctrl-t-top-item`). The probe tags
  these menus only as `m`, so which menu each names is minwine's reading.
- A thread WM_TIMER (`thr.0x113`) appears in some r2 and r3 lines at
  different cases; it is the runner's, not TranslateAccelerator's.
- An item counts as disabled for MF_GRAYED or MF_DISABLED. The command is
  not sent for a disabled item, when IsIconic(window), when the window is
  disabled, or when GetCapture() is the window (D409).

**Amends D409:** the ABI's selectors, WM_UNINITMENUPOPUP, and the points
above.

**Rules out:** matching on the host; converting the A forms on the host
(D408's best fit lives in user32's code page calls).
