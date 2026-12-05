# D412. M9 Task 27: the menu bar loop, popup mnemonics and the controls' keys from run r3 (amends D411)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D415, D442, D446, D713
- **Superseded by:** —

**Decision.** The rules D411 asked for are run r3 of `m9_keyboard_probe`
(`docs/m9-evidence/task27-keyboard-probe-r3-windows`, run 45013710640,
Windows Server 2025 build 26100), whose `menubar` and `controls` families
drove real keys with SendInput. minwine's menu bar loop, popup mnemonics,
Edit, ListBox, ComboBox and dialog keys follow them, by line. Where a case
did not start where the probe meant it to (noted below), its line is a
valid observation of what it did and nothing more is taken from it.

**Decision: the menu bar's keyboard loop** (`mb-*`).
- *Opening.* DefWindowProc's WM_SYSCOMMAND(SC_KEYMENU, lParam) (D411; from
  F10 or Alt released after their own key-down, or WM_SYSCHAR) sends
  WM_ENTERMENULOOP(FALSE, 0) and WM_INITMENU(the bar), then:
  - lParam 0: WM_MENUSELECT(0, MF_POPUP | MF_HILITE, bar) on the first
    item, which stays closed (`mb-f10-esc`);
  - a character with a bar mnemonic: that item's popup opens
    (WM_INITMENUPOPUP(popup, position, FALSE), its first item selected) or,
    for a command item on the bar, WM_MENUSELECT on it and the command
    (`mb-alt-f-*`, `mb-alt-h`);
  - a character with no mnemonic: WM_MENUCHAR(character, 0, bar), and the
    loop ends (`mb-alt-q`);
  - a space: the system menu opens (WM_MENUSELECT(0, 0x2090) on the window
    menu, WM_INITMENUPOPUP(system menu, 0, TRUE), its first item
    selected, `mb-alt-space-esc`).
- *Keys in the loop.* Right and Left move along the bar, Left from the
  first item to the system menu (`mb-f10-left-esc`); with a popup open
  they open the neighbour's popup (`mb-alt-f-right-esc`). Down or Enter on
  a bar item opens its popup (`mb-f10-down-down-enter`,
  `mb-f10-enter-enter`); a letter chooses by mnemonic in the bar
  (`mb-f10-e-c`, `mb-f10-h`) and in an open popup (`mb-alt-f-s`). Escape
  closes an open popup back to the bar (WM_UNINITMENUPOPUP, then
  WM_MENUSELECT on the bar item), and on the bar ends the loop; Alt or F10
  ends it at once (`mb-f10-alt`, `mb-f10-f10`, `mb-alt-f-alt`). The loop
  consumes the keys it handles: their key-ups reach the window, as WM_KEYUP
  or WM_SYSKEYUP (`mb-f10-esc`: `ku:0x1b`).
- *Ending.* WM_UNINITMENUPOPUP for an open popup, WM_CAPTURECHANGED(0),
  WM_MENUSELECT(0, 0xFFFF, 0), WM_EXITMENULOOP(FALSE), then the command as
  WM_COMMAND(id, 0) after the loop; Enter on a disabled item ends it with
  no command (`mb-f10-right-down-enter-disabled`).
- *Shift+F10* sends WM_CONTEXTMENU(window, -1) from WM_SYSKEYDOWN and the
  bar loop from the release (`mb-shift-f10`).
- *A window without a bar* runs the loop on its system menu:
  WM_INITMENU(system menu), WM_MENUSELECT(0, 0x2090, system menu), and an
  unmatched letter gives WM_MENUCHAR(character, MF_SYSMENU)
  (`mb-nobar-*`).

**Decision: popup mnemonics** (`pm-*`) match the character the thread's
layout gives the key, not its virtual key: `;` under US (VK_OEM_1), `è`
under Italian, Shift+comma (`;`) under Italian; a letter with Shift
matches the same item. An AltGr character chose nothing
(`pm-it-altgr-oem1-bracket 0`).

**Decision: the Edit control** (`cc-edit-*`, `cc-medit-*`). Shift with the
arrows, Home, End, Up and Down extends the selection from its anchor
(Shift+Page Down in a control showing all its lines changed nothing,
`cc-medit-shift-pgdn 0,0`); Ctrl+Left and Ctrl+Right move by word, Ctrl+Shift extends by word;
a collapsed move after a selection goes to its start (Left) or end
(Right) (`-then-left 7,7`, `-then-right 9,9`). Ctrl+Backspace inserts
U+007F (`cc-edit-ctrl-backspace`), Ctrl+Delete deletes to the end of the
line, Shift+Delete cuts, Ctrl+Insert copies and Shift+Insert pastes, each
with EN_UPDATE then EN_CHANGE. Ctrl+A does not select all in this
single-line control (`cc-edit-ctrl-a 15,15`). Enter and Tab type a line
break and a tab in a multi-line control.

**Decision: the ListBox** (`cc-list-*`, `cc-mlist-*`).
- LBS_EXTENDEDSEL: Down selects the next item alone; Shift extends from the
  anchor; Ctrl+Down moved and selected item 4 alone and Ctrl+Space then
  kept it (r3's line, kept as observed); Ctrl+Shift+Down extends; Shift+Home
  and Shift+End extend to the ends; a letter selects the next item
  starting with it; LBN_SELCHANGE for each change.
- LBS_MULTIPLESEL: Space toggles the caret item; Down, Shift+Down and
  Ctrl+Down move the caret without selecting; a letter moves the caret.

**Decision: the ComboBox** (`cc-combo-*`). Alt+Down, Alt+Up and F4 toggle
the list: opening sends CBN_DROPDOWN; closing sends CBN_SELENDCANCEL (or
CBN_SELENDOK after a change) then CBN_CLOSEUP. Down on a closed list
selects the next item (CBN_SELENDOK, CBN_SELCHANGE); a letter selects by
first letter; Down then Enter in an open list chooses; an arrow in an open list
selects at once (CBN_SELCHANGE), and Escape then closes it with
CBN_SELENDCANCEL, keeping that item (`cc-combo-alt-down-up-escape cur=3`);
Tab leaves an open list open.

**Decision: dialogs** (`cc-dlg-*`). Alt+mnemonic clicks a button without
moving the focus (`cc-dlg-alt-b`); a check box's mnemonic moves the focus
to it and clicks it (`cc-dlg-alt-g-from-edit`, with EN_KILLFOCUS from the
edit); Tab and Shift+Tab move the focus with EN_SETFOCUS and
EN_KILLFOCUS; an Alt tap sends WM_SYSCOMMAND(SC_KEYMENU, 0) to the dialog;
Enter presses the default button; Escape sends IDCANCEL with the Cancel
button. The keyboard cue state answered 0 throughout. The `-g-on-button`
and `-alt-n` cases started with the focus in the edit, so they show typing
into it, not a mnemonic without Alt.

**Amends D411:** these are the rules it left to run r3.

**Rules out:** a bar loop that opens a popup on F10 alone; mnemonics
matched by virtual key.
