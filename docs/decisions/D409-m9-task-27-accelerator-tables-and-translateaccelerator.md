# D409. M9 Task 27: accelerator tables and TranslateAccelerator

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D416
- **Superseded by:** —

**Decision.** An accelerator table is a USER object kept by the host,
holding its ACCEL entries exactly as given. TranslateAccelerator runs in
user32: it matches the message against the entries with the thread's key
state, sends the menu initialization messages for a command that is a menu
item, and sends WM_COMMAND or WM_SYSCOMMAND to the window named in the
call. The rules are the `accel` family of `m9_keyboard_probe`, runs r1 and
r2 (`docs/m9-evidence/task27-keyboard-probe-r1-windows`, run 45009438854;
`-r2-windows`, run 45009912990), by line.

**Decision: tables** (`acc-*`).
- CreateAcceleratorTableW/A copy the entries; fVirt, key and cmd come back
  from CopyAcceleratorTable as given, bits outside the FVIRTKEY, FSHIFT,
  FCONTROL, FALT and FNOINVERT flags included (`acc-copy`: 0x41 kept). A
  count of 0 or less gives NULL and ERROR_INVALID_PARAMETER (87); a NULL
  array gives NULL with the last error left alone.
- CopyAcceleratorTable with a NULL buffer returns the count, otherwise the
  number copied, at most the count asked for (0 for 0); the last error is
  left alone. A destroyed or bad table gives 0 and
  ERROR_INVALID_ACCEL_HANDLE (1403).
- DestroyAcceleratorTable returns TRUE once; then, or for NULL or a bad
  handle, FALSE and 1403.
- The A forms convert a character entry's key through the system code page
  (D408).
- LoadAccelerators(W/A) reads an RT_ACCELERATOR resource (documented
  format: 8-byte entries, bit 0x80 of the flags ending the table) into a
  table. A missing resource gives NULL and 1812 (`acc-load-missing*`),
  also for a NULL module that lacks it. Loading the same resource of the
  same module again returns the same table while it lives (minwine's
  choice: not observed).

**Decision: matching** (`ta-*`).
- Modifiers are read from the thread's key state (D406), not from the
  message: an FALT entry matches a WM_KEYDOWN with Alt down
  (`ta-alt-x-key`) and not a WM_SYSKEYDOWN without it
  (`ta-alt-x-sys-nostate`). The entry's Shift, Ctrl and Alt must equal the
  state exactly (`ta-ctrl-shift-s 0`).
- An FVIRTKEY entry matches WM_KEYDOWN or WM_SYSKEYDOWN with that virtual
  key, repeats included (`ta-f5-repeat`); key-ups never match.
- An entry without FVIRTKEY matches WM_CHAR with that character, case
  sensitive (`ta-char-a 1`, `ta-char-A 0`), with its modifier flags
  compared to the key state (`ta-ctrl-char-b-lower 1`,
  `ta-ctrl-char-b 0`); WM_SYSCHAR does not match it (`ta-syschar-a 0`).
- The first matching entry wins (`ta-f5`: 101 before 108).

**Decision: what it sends.**
- The command is looked up in the window's menu bar and its submenus. When
  it is an item there, WM_INITMENU(bar) is sent, then
  WM_INITMENUPOPUP for the submenu holding it (none for an item of the bar
  itself, `ta-ctrl-t-top-item`), then, if the item is enabled,
  WM_COMMAND(MAKEWPARAM(cmd, 1), 0) (`ta-ctrl-s`).
- A command that is a system menu item (SC_CLOSE) sends WM_INITMENU,
  WM_INITMENUPOPUP and WM_SYSCOMMAND(cmd, 0x10000)
  (`ta-alt-f4-sc-close`).
- A command in no menu sends WM_COMMAND only (`ta-f5`).
- A disabled item, a minimized window, a disabled window and a window
  holding the capture get the menu messages and no command
  (`ta-ctrl-d-disabled`, `ta-minimized-ctrl-s`, `ta-disabled-ctrl-s`,
  `ta-captured-ctrl-s`); Windows' documentation describes these cases
  otherwise, and the runs win.
- The messages go to the window in the call, whatever window the message
  was for (`ta-msg-for-b`).
- The result is 1 when an entry matched, whether a command was sent or not,
  else 0; the last error is left alone. A NULL window gives 0 with the
  error left alone, a bad one 0 and 1400, a NULL or bad table 0 and 1403;
  a NULL MSG faults.

**ABI.** Window-bridge operation **105 ACCEL** (create, copy, destroy, load
registration); listed in `docs/abi.md` with the implementation.

**Rules out:** normalizing a table's flags; taking modifiers from the
message's lParam; a command for a disabled item.
