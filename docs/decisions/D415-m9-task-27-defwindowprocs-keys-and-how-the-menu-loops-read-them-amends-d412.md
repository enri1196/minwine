# D415. M9 Task 27: DefWindowProc's keys and how the menu loops read them (amends D412)

- **Status:** active
- **Recorded:** 2026-11-22
- **Milestone:** M9
- **Amended by:** D446, D1206, D1235
- **Superseded by:** —

**Decision.** user32's DefWindowProc turns keys into system commands as
run r2's `dp-*` lines show, and the menu loops (the bar's, D412, and
TrackPopupMenu's, D370 and D386) read keys as run r3's `mb-*` and `pm-*`
lines show. The details D412 left implicit are fixed here
(`docs/m9-evidence/task27-keyboard-probe-r2-windows`, run 45009912990;
`-r3-windows`, run 45013710640).

**Decision: DefWindowProc** (r2 `dp-*`, r3 `mb-shift-f10`).
- WM_KEYUP or WM_SYSKEYUP of F10 or Alt sends WM_SYSCOMMAND(SC_KEYMENU, 0)
  when the last key-down DefWindowProc saw on the thread was that key's
  (`dp-sysdown-f10` then `dp-keyup-f10`; `dp-alt-tap-*`); any other key-down
  between cancels it (`dp-alt-f-*`), and a release with no down seen does
  nothing (`dp-sysup-f10`).
- WM_SYSCHAR with the Alt context bit (lParam bit 29) sends
  WM_SYSCOMMAND(SC_KEYMENU, character) (`dp-syschar-f`, `-space`); without
  it nothing is sent. (Windows beeps there; the runner's beep failed with
  error 50, `dp-syschar-noalt`; minwine neither beeps nor sets the error.)
- WM_SYSKEYDOWN of F4 with the context bit sends WM_SYSCOMMAND(SC_CLOSE, 0)
  (`dp-sysdown-f4-alt`); WM_SYSKEYDOWN of F10 with Shift down sends
  WM_CONTEXTMENU(window, 0xFFFFFFFF) (`mb-shift-f10`). Other keys and the
  character messages do nothing (`dp-keydown-*`, `dp-char-a`,
  `dp-deadchar`).
- The commands go to the window's top-level ancestor: a control's
  DefWindowProc reaches the dialog (r3 `cc-dlg-alt-tap`).
- WM_SYSCOMMAND(SC_KEYMENU) runs the bar loop (D412); WM_SYSCOMMAND(SC_CLOSE)
  sends WM_CLOSE, as Windows documents for DefWindowProc (Alt+F4 needs it;
  not traced by a probe).

**Decision: the loops' keys.**
- Both loops remove key messages from the queue and act on key-downs. A
  key-down they do not use for navigation goes through TranslateMessage,
  and the WM_CHAR or WM_SYSCHAR it gives chooses by mnemonic (D412: by
  character). Key-ups and characters in the loop are consumed; a key whose
  release comes after the loop ends reaches the window (`mb-f10-esc`:
  `ku:0x1b` after WM_EXITMENULOOP).
- Alt or F10 going down ends either loop at once; under AltGr the right
  Alt ends a TrackPopupMenu before its character arrives
  (`pm-it-altgr-oem1-bracket 0`).
- In the bar loop an unmatched character on the bar sends WM_MENUCHAR and
  ends the loop (`mb-f10-q`, `mb-alt-q`); in an open popup it sends
  WM_MENUCHAR(character, MF_POPUP, popup) and the popup stays open
  (Windows' documented behaviour, not traced). A WM_MENUCHAR answer of
  MNC_EXECUTE (2) chooses the item in its low word.
- The bar loop selects a menu item only when the selection changes (r3
  `mb-f10-e-c`: no second WM_MENUSELECT for Copy, already selected).
- *The system menu's wrapper.* WM_INITMENU and WM_MENUSELECT name the
  system menu through a menu that holds it as its only item (r3
  `menuselect:0x0,0x2090,m`, where `m` is neither the bar nor the system
  menu); minwine creates that wrapper for the loop and destroys it after,
  without destroying the system menu. A command chosen in the system menu
  is posted as WM_SYSCOMMAND(id, 0).
- WM_ENTERIDLE is not sent by the bar loop (none in `mb-*`).
- The bar item's highlight is not drawn on the bar yet; the selection is
  reported by WM_MENUSELECT and the popup opens under its item.

**Decision: the controls, where r3's lines say more than D412 wrote**
(`cc-*`).
- *Edit.* A move without Shift starts from the caret, also after a
  selection: with 6 to 8 selected by Shift+Right (caret at 8), Left gives
  7 and Right gives 9 (`cc-edit-shift-right-2-then-left 7,7`,
  `-then-right 9,9`). D412 read these lines as "to its start or end"; that
  reading, and D394's collapse to the selection's ends (minwine's choice
  while Shift waited for Task 27), are replaced. A page key moves only when
  the view can move: with every line showing nothing changes
  (`cc-medit-shift-pgdn 0,0`). Ctrl+Home and Ctrl+End go to the text's
  ends.
- *ListBox.* In LBS_EXTENDEDSEL and LBS_MULTIPLESEL lists every key that
  moves the caret or selects sends LBN_SELCHANGE, whether the selection
  changed or not (`cc-list-ctrl-space`, `cc-list-space`, `cc-mlist-home`,
  `cc-mlist-shift-down`: one each). Space in LBS_MULTIPLESEL makes the
  toggled item the anchor (`cc-mlist-down-space anchor=1`).
- *ComboBox.* Closing the list with F4 or Alt+Up accepts: CBN_SELENDOK,
  then CBN_CLOSEUP (`cc-combo-alt-up`, `cc-combo-f4-again`), not
  CBN_SELENDCANCEL as D412 wrote; Escape cancels (CBN_SELENDCANCEL). A key
  that changes a closed list's selection sends CBN_SELENDOK then
  CBN_SELCHANGE (`cc-combo-down-closed`, `cc-combo-type-d`). An arrow in
  the open list sends CBN_SELCHANGE at once, and the close neither sends
  it again nor takes the item back (`cc-combo-alt-down-down-enter`,
  `cc-combo-alt-down-up-escape cur=3`).
- *Alt's release* sends SC_KEYMENU only as WM_SYSKEYUP, the form D406 gives
  it when no other key went down while it was held: a key a control
  handled without DefWindowProc still counts (`cc-combo-alt-down`: Alt,
  Down, Alt up, and no WM_SYSCOMMAND).
- *Dialogs.* Shift+Tab moves the focus back (`cc-dlg-shift-tab`).

**Amends D412** with the details above, and **D394** (the Edit's moves
without Shift).

**Rules out:** mnemonics read from virtual keys; key-ups delivered to the
window while a menu loop runs.
